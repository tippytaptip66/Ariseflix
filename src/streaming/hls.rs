use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::fs;
use tokio::process::{Child, Command};
use tokio::sync::RwLock;

const HLS_BASE_DIR: &str = "/tmp/ariseflix_hls";
const SESSION_TTL_SECS: u64 = 90;
const MAX_ACTIVE_SESSIONS: usize = 3;
const BUFFER_HIGH_WATER_SEGS: i64 = 18;
const BUFFER_LOW_WATER_SEGS: i64 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaProbeInfo {
    pub duration: f64,
    pub video_codec: String,
    pub audio_codec: String,
    pub pix_fmt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HlsStatusState {
    Starting,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HlsStatusResponse {
    pub session_id: String,
    pub status: HlsStatusState,
    pub detail: String,
    pub playlist_url: String,
    pub duration: f64,
    pub start_sec: u64,
    pub mode: String,
    pub error: Option<String>,
}

pub struct HlsSession {
    pub id: String,
    pub movie_id: i64,
    pub viewer_key: String,
    pub dir: PathBuf,
    pub child: Option<Child>,
    pub last_accessed: Instant,
    pub highest_served_seg: i64,
    pub status: HlsStatusState,
    pub detail: String,
    pub duration: f64,
    pub start_sec: u64,
    pub mode: String,
    pub error: Option<String>,
}

pub struct HlsManager {
    sessions: RwLock<HashMap<String, HlsSession>>,
    probe_cache: RwLock<HashMap<i64, MediaProbeInfo>>,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    format: Option<FfprobeFormat>,
    streams: Option<Vec<FfprobeStream>>,
}

#[derive(Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    pix_fmt: Option<String>,
}

impl HlsManager {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            probe_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Try to probe, returning Err on any failure (used internally).
    async fn try_probe_movie(&self, port: u16, movie_id: i64) -> Result<MediaProbeInfo, String> {
        let input_url = format!("http://127.0.0.1:{port}/stream/{movie_id}");
        let mut cmd = Command::new("ffprobe");
        cmd.args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            "-probesize",
            "1500000",
            "-analyzeduration",
            "1500000",
            &input_url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start ffprobe: {e}"))?;

        let out = tokio::time::timeout(Duration::from_secs(25), child.wait_with_output())
            .await
            .map_err(|_| "Timed out reading media metadata (ffprobe)".to_string())?
            .map_err(|e| format!("ffprobe execution failed: {e}"))?;

        if !out.status.success() {
            let err_txt = String::from_utf8_lossy(&out.stderr);
            return Err(format!("ffprobe failed: {}", err_txt.trim()));
        }

        let parsed: FfprobeOutput = serde_json::from_slice(&out.stdout)
            .map_err(|e| format!("Invalid ffprobe JSON: {e}"))?;

        let duration = parsed
            .format
            .and_then(|f| f.duration)
            .and_then(|d| d.parse::<f64>().ok())
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(0.0);

        let mut video_codec = String::new();
        let mut audio_codec = String::new();
        let mut pix_fmt = String::new();

        if let Some(streams) = parsed.streams {
            for s in streams {
                match s.codec_type.as_deref() {
                    Some("video") if video_codec.is_empty() => {
                        video_codec = s.codec_name.unwrap_or_default().to_lowercase();
                        pix_fmt = s.pix_fmt.unwrap_or_default().to_lowercase();
                    }
                    Some("audio") if audio_codec.is_empty() => {
                        audio_codec = s.codec_name.unwrap_or_default().to_lowercase();
                    }
                    _ => {}
                }
            }
        }

        Ok(MediaProbeInfo {
            duration,
            video_codec,
            audio_codec,
            pix_fmt,
        })
    }

    /// Probe movie codec info. Always returns a valid MediaProbeInfo — falls back to
    /// safe defaults (triggers H.264 transcode path) if ffprobe cannot read the stream.
    pub async fn probe_movie(&self, port: u16, movie_id: i64) -> MediaProbeInfo {
        if let Some(cached) = self.probe_cache.read().await.get(&movie_id).cloned() {
            return cached;
        }

        match self.try_probe_movie(port, movie_id).await {
            Ok(info) => {
                self.probe_cache.write().await.insert(movie_id, info.clone());
                info
            }
            Err(err) => {
                tracing::warn!(movie_id, "ffprobe failed, using safe transcode fallback: {err}");
                // Safe fallback: unknown video codec forces libx264 transcode path,
                // ac3 audio forces AAC re-encode — both always work on mobile.
                MediaProbeInfo {
                    duration: 0.0,
                    video_codec: "unknown".to_string(),
                    audio_codec: "ac3".to_string(),
                    pix_fmt: "yuv420p10le".to_string(),
                }
            }
        }
    }

    pub async fn cleanup_stale_and_viewer(&self, viewer_key: Option<&str>) {
        let now = Instant::now();
        let mut to_remove: Vec<(PathBuf, Option<Child>)> = Vec::new();

        {
            let mut map = self.sessions.write().await;
            let keys: Vec<String> = map.keys().cloned().collect();
            for k in keys {
                let expired = map
                    .get(&k)
                    .map(|s| {
                        now.duration_since(s.last_accessed).as_secs() > SESSION_TTL_SECS
                            || viewer_key.is_some_and(|vk| s.viewer_key == vk)
                    })
                    .unwrap_or(false);
                if expired {
                    if let Some(mut sess) = map.remove(&k) {
                        to_remove.push((sess.dir.clone(), sess.child.take()));
                    }
                }
            }

            while map.len() >= MAX_ACTIVE_SESSIONS {
                let oldest_key = map
                    .iter()
                    .min_by_key(|(_, s)| s.last_accessed)
                    .map(|(k, _)| k.clone());
                if let Some(ok) = oldest_key {
                    if let Some(mut sess) = map.remove(&ok) {
                        to_remove.push((sess.dir.clone(), sess.child.take()));
                    }
                } else {
                    break;
                }
            }
        }

        for (dir, child_opt) in to_remove {
            kill_and_remove_dir(child_opt, &dir).await;
        }
    }

    pub async fn stop_session(&self, session_id: &str) {
        let removed = {
            let mut map = self.sessions.write().await;
            map.remove(session_id)
        };
        if let Some(mut sess) = removed {
            kill_and_remove_dir(sess.child.take(), &sess.dir).await;
        }
    }

    pub async fn start_session_async(
        self: &Arc<Self>,
        port: u16,
        movie_id: i64,
        start_sec: u64,
        allow_hevc: bool,
        viewer_key: &str,
    ) -> Result<HlsStatusResponse, String> {
        self.cleanup_stale_and_viewer(Some(viewer_key)).await;

        let session_id = format!(
            "m{}_{}_{}",
            movie_id,
            start_sec,
            chrono::Utc::now().timestamp_millis()
        );
        let dir = PathBuf::from(HLS_BASE_DIR).join(&session_id);
        fs::create_dir_all(&dir)
            .await
            .map_err(|e| format!("Failed to create HLS directory: {e}"))?;

        let initial = HlsSession {
            id: session_id.clone(),
            movie_id,
            viewer_key: viewer_key.to_string(),
            dir: dir.clone(),
            child: None,
            last_accessed: Instant::now(),
            highest_served_seg: -1,
            status: HlsStatusState::Starting,
            detail: "Inspecting video format…".to_string(),
            duration: 0.0,
            start_sec,
            mode: "Mobile Stream".to_string(),
            error: None,
        };
        let initial_resp = session_to_response(&initial);
        self.sessions.write().await.insert(session_id.clone(), initial);

        let mgr = Arc::clone(self);
        let sid = session_id.clone();
        tokio::spawn(async move {
            mgr.run_session_worker(sid, dir, port, movie_id, start_sec, allow_hevc)
                .await;
        });

        Ok(initial_resp)
    }

    async fn set_session_error(&self, session_id: &str, err: String) {
        let mut child_to_kill = None;
        let mut dir_to_clean = None;
        {
            let mut map = self.sessions.write().await;
            if let Some(sess) = map.get_mut(session_id) {
                sess.status = HlsStatusState::Error;
                sess.detail = "Stream preparation failed".to_string();
                sess.error = Some(err);
                sess.last_accessed = Instant::now();
                child_to_kill = sess.child.take();
                dir_to_clean = Some(sess.dir.clone());
            }
        }
        if let Some(dir) = dir_to_clean {
            kill_and_remove_dir(child_to_kill, &dir).await;
        }
    }

    async fn run_session_worker(
        self: Arc<Self>,
        session_id: String,
        dir: PathBuf,
        port: u16,
        movie_id: i64,
        start_sec: u64,
        allow_hevc: bool,
    ) {
        let probe = self.probe_movie(port, movie_id).await;

        if !self.sessions.read().await.contains_key(&session_id) {
            let _ = fs::remove_dir_all(&dir).await;
            return;
        }

        let input_url = format!("http://127.0.0.1:{port}/stream/{movie_id}");
        let copy_h264 = probe.video_codec == "h264";
        let copy_hevc = probe.video_codec == "hevc" && allow_hevc;
        let copy_modern = matches!(probe.video_codec.as_str(), "vp9" | "av1");
        let is_fmp4 = copy_hevc || copy_modern;
        let copy_audio = matches!(probe.audio_codec.as_str(), "aac" | "mp3");

        // Run ffmpeg at full download speed (no -re sleep) with HTTP reconnects;
        // the buffer pacer below pauses/resumes ffmpeg via SIGSTOP/SIGCONT so it stays
        // 30-54s ahead without ever starving playback or filling disk.
        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "warning".into(),
            "-reconnect".into(),
            "1".into(),
            "-reconnect_streamed".into(),
            "1".into(),
            "-reconnect_delay_max".into(),
            "2".into(),
            "-rw_timeout".into(),
            "20000000".into(),
            "-probesize".into(),
            "1500000".into(),
            "-analyzeduration".into(),
            "1500000".into(),
        ];

        if start_sec > 0 {
            args.push("-ss".into());
            args.push(start_sec.to_string());
        }

        args.extend([
            "-i".into(),
            input_url,
            "-map".into(),
            "0:v:0".into(),
            "-map".into(),
            "0:a:0?".into(),
            "-sn".into(),
            "-dn".into(),
        ]);

        let mode: String;
        if copy_h264 {
            mode = if copy_audio {
                "Direct Remux (H.264)".into()
            } else {
                "Video Remux + AAC Audio".into()
            };
            args.extend(["-c:v".into(), "copy".into()]);
        } else if copy_hevc {
            mode = "HEVC Remux + AAC Audio".into();
            args.extend(["-c:v".into(), "copy".into(), "-tag:v".into(), "hvc1".into()]);
        } else if copy_modern {
            mode = "Direct Remux".into();
            args.extend(["-c:v".into(), "copy".into()]);
        } else {
            mode = "Mobile Fast H.264".into();
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-tune".into(),
                "zerolatency".into(),
                "-crf".into(),
                "27".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-vf".into(),
                "scale='min(640,iw)':-2".into(),
                "-g".into(),
                "72".into(),
                "-sc_threshold".into(),
                "0".into(),
                "-threads".into(),
                "2".into(),
            ]);
        }

        if copy_audio {
            args.extend(["-c:a".into(), "copy".into()]);
        } else {
            args.extend([
                "-c:a".into(),
                "aac".into(),
                "-ac".into(),
                "2".into(),
                "-b:a".into(),
                "128k".into(),
            ]);
        }

        let playlist_path = dir.join("index.m3u8");
        args.extend([
            "-avoid_negative_ts".into(),
            "make_zero".into(),
            "-f".into(),
            "hls".into(),
            "-hls_time".into(),
            "3".into(),
            "-hls_list_size".into(),
            "40".into(),
            "-hls_flags".into(),
            "delete_segments+temp_file".into(),
        ]);

        if is_fmp4 {
            let seg_pattern = dir.join("seg_%05d.m4s");
            args.extend([
                "-hls_segment_type".into(),
                "fmp4".into(),
                "-hls_fmp4_init_filename".into(),
                "init.mp4".into(),
                "-hls_segment_filename".into(),
                seg_pattern.to_string_lossy().into_owned(),
            ]);
        } else {
            let seg_pattern = dir.join("seg_%05d.ts");
            args.extend([
                "-hls_segment_filename".into(),
                seg_pattern.to_string_lossy().into_owned(),
            ]);
        }

        args.push(playlist_path.to_string_lossy().into_owned());

        {
            let mut map = self.sessions.write().await;
            if let Some(sess) = map.get_mut(&session_id) {
                sess.duration = probe.duration;
                sess.mode = mode.clone();
                sess.detail = format!("Buffering {mode}…");
                sess.last_accessed = Instant::now();
            } else {
                let _ = fs::remove_dir_all(&dir).await;
                return;
            }
        }

        let log_file = match std::fs::File::create(dir.join("ffmpeg.log")) {
            Ok(f) => f,
            Err(e) => {
                self.set_session_error(&session_id, format!("Failed creating log: {e}"))
                    .await;
                return;
            }
        };

        let mut child = match Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_file))
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                self.set_session_error(&session_id, format!("Failed starting ffmpeg: {e}"))
                    .await;
                return;
            }
        };

        let pid_opt = child.id();

        let start_wait = Instant::now();
        let mut ready = false;
        while start_wait.elapsed() < Duration::from_secs(45) {
            if !self.sessions.read().await.contains_key(&session_id) {
                kill_and_remove_dir(Some(child), &dir).await;
                return;
            }
            if let Ok(Some(status)) = child.try_wait() {
                let log_txt = fs::read_to_string(dir.join("ffmpeg.log"))
                    .await
                    .unwrap_or_default();
                let tail = log_txt
                    .lines()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ");
                let _ = kill_and_remove_dir(None, &dir).await;
                self.set_session_error(&session_id, format!("ffmpeg exited ({status}): {tail}"))
                    .await;
                return;
            }
            if let Ok(m3u8) = fs::read_to_string(&playlist_path).await {
                if m3u8.contains("seg_00000") || m3u8.contains("#EXTINF:") {
                    ready = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        if !ready {
            let log_txt = fs::read_to_string(dir.join("ffmpeg.log"))
                .await
                .unwrap_or_default();
            kill_and_remove_dir(Some(child), &dir).await;
            self.set_session_error(
                &session_id,
                format!("Timed out waiting for segments: {}", log_txt.trim()),
            )
            .await;
            return;
        }

        {
            let mut map = self.sessions.write().await;
            if let Some(sess) = map.get_mut(&session_id) {
                sess.child = Some(child);
                sess.status = HlsStatusState::Ready;
                sess.detail = format!("Ready ({mode})");
                sess.last_accessed = Instant::now();
            } else {
                drop(map);
                kill_and_remove_dir(Some(child), &dir).await;
                return;
            }
        }

        // Background pacer & idle reaper: keep ffmpeg ~30-54s ahead without stalling or filling /tmp
        self.pace_and_reap_loop(&session_id, &dir, pid_opt).await;
    }

    async fn pace_and_reap_loop(&self, session_id: &str, dir: &Path, pid_opt: Option<u32>) {
        let mut paused = false;
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;

            let (expired, served_seg, child_exited) = {
                let mut map = self.sessions.write().await;
                let Some(sess) = map.get_mut(session_id) else {
                    break;
                };
                let idle = Instant::now().duration_since(sess.last_accessed).as_secs() > SESSION_TTL_SECS;
                let exited = sess
                    .child
                    .as_mut()
                    .and_then(|c| c.try_wait().ok())
                    .flatten()
                    .is_some();
                (idle, sess.highest_served_seg, exited)
            };

            if expired {
                self.stop_session(session_id).await;
                break;
            }
            if child_exited {
                break;
            }

            if let Some(pid) = pid_opt {
                if let Some(written) = highest_written_segment(dir).await {
                    let baseline = served_seg.max(0);
                    let ahead = written - baseline;
                    if ahead >= BUFFER_HIGH_WATER_SEGS && !paused {
                        send_unix_signal(pid, "-STOP").await;
                        paused = true;
                    } else if ahead <= BUFFER_LOW_WATER_SEGS && paused {
                        send_unix_signal(pid, "-CONT").await;
                        paused = false;
                    }
                }
            }
        }
    }

    pub async fn get_status(&self, movie_id: i64, session_id: &str) -> Option<HlsStatusResponse> {
        let mut map = self.sessions.write().await;
        let sess = map.get_mut(session_id)?;
        if sess.movie_id != movie_id {
            return None;
        }
        sess.last_accessed = Instant::now();
        Some(session_to_response(sess))
    }

    pub async fn read_hls_file(
        &self,
        movie_id: i64,
        session_id: &str,
        filename: &str,
    ) -> Option<(Vec<u8>, &'static str)> {
        let content_type = if filename == "index.m3u8" {
            "application/vnd.apple.mpegurl"
        } else if filename == "init.mp4" {
            "video/mp4"
        } else if filename.starts_with("seg_")
            && (filename.ends_with(".ts") || filename.ends_with(".m4s"))
            && !filename.contains('/')
            && !filename.contains('\\')
            && !filename.contains("..")
        {
            if filename.ends_with(".ts") {
                "video/mp2t"
            } else {
                "video/iso.segment"
            }
        } else {
            return None;
        };

        let seg_num = parse_seg_number(filename);
        let dir = {
            let mut map = self.sessions.write().await;
            let sess = map.get_mut(session_id)?;
            if sess.movie_id != movie_id {
                return None;
            }
            sess.last_accessed = Instant::now();
            if let Some(n) = seg_num {
                if n > sess.highest_served_seg {
                    sess.highest_served_seg = n;
                }
            }
            sess.dir.clone()
        };

        let file_path = dir.join(filename);
        let bytes = fs::read(&file_path).await.ok()?;
        Some((bytes, content_type))
    }
}

fn parse_seg_number(filename: &str) -> Option<i64> {
    let rest = filename.strip_prefix("seg_")?;
    let digits = rest.split('.').next()?;
    digits.parse::<i64>().ok()
}

async fn highest_written_segment(dir: &Path) -> Option<i64> {
    let mut rd = fs::read_dir(dir).await.ok()?;
    let mut max_num: Option<i64> = None;
    while let Ok(Some(entry)) = rd.next_entry().await {
        if let Some(name) = entry.file_name().to_str() {
            if let Some(n) = parse_seg_number(name) {
                max_num = Some(max_num.map_or(n, |m| m.max(n)));
            }
        }
    }
    max_num
}

#[cfg(unix)]
async fn send_unix_signal(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

#[cfg(not(unix))]
async fn send_unix_signal(_pid: u32, _sig: &str) {}

fn session_to_response(sess: &HlsSession) -> HlsStatusResponse {
    HlsStatusResponse {
        session_id: sess.id.clone(),
        status: sess.status.clone(),
        detail: sess.detail.clone(),
        playlist_url: format!("/stream/{}/hls/{}/index.m3u8", sess.movie_id, sess.id),
        duration: sess.duration,
        start_sec: sess.start_sec,
        mode: sess.mode.clone(),
        error: sess.error.clone(),
    }
}

async fn kill_and_remove_dir(child_opt: Option<Child>, dir: &Path) {
    if let Some(mut child) = child_opt {
        if let Some(pid) = child.id() {
            send_unix_signal(pid, "-CONT").await;
        }
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    let _ = fs::remove_dir_all(dir).await;
}
