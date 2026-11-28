use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::fs;
use tokio::process::{Child, Command};
use tokio::sync::RwLock;

const HLS_BASE_DIR: &str = "/tmp/ariseflix_hls";
const SESSION_TTL_SECS: u64 = 75;
const MAX_ACTIVE_SESSIONS: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaProbeInfo {
    pub duration: f64,
    pub video_codec: String,
    pub audio_codec: String,
    pub pix_fmt: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HlsStartInfo {
    pub session_id: String,
    pub playlist_url: String,
    pub duration: f64,
    pub start_sec: u64,
    pub mode: String,
}

pub struct HlsSession {
    pub id: String,
    pub movie_id: i64,
    pub viewer_key: String,
    pub dir: PathBuf,
    pub child: Option<Child>,
    pub last_accessed: Instant,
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

    pub async fn probe_movie(&self, port: u16, movie_id: i64) -> Result<MediaProbeInfo, String> {
        if let Some(cached) = self.probe_cache.read().await.get(&movie_id).cloned() {
            return Ok(cached);
        }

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
            "5000000",
            "-analyzeduration",
            "5000000",
            &input_url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start ffprobe: {e}"))?;

        let out = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output())
            .await
            .map_err(|_| "ffprobe timed out".to_string())?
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

        let info = MediaProbeInfo {
            duration,
            video_codec,
            audio_codec,
            pix_fmt,
        };
        self.probe_cache.write().await.insert(movie_id, info.clone());
        Ok(info)
    }

    pub async fn cleanup_stale_and_viewer(&self, viewer_key: Option<&str>) {
        let now = Instant::now();
        let mut to_remove: Vec<(String, PathBuf, Option<Child>)> = Vec::new();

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
                        to_remove.push((sess.id.clone(), sess.dir.clone(), sess.child.take()));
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
                        to_remove.push((sess.id.clone(), sess.dir.clone(), sess.child.take()));
                    }
                } else {
                    break;
                }
            }
        }

        for (_, dir, child_opt) in to_remove {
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

    pub async fn start_session(
        &self,
        port: u16,
        movie_id: i64,
        start_sec: u64,
        allow_hevc: bool,
        viewer_key: &str,
    ) -> Result<HlsStartInfo, String> {
        self.cleanup_stale_and_viewer(Some(viewer_key)).await;

        let probe = self.probe_movie(port, movie_id).await.unwrap_or(MediaProbeInfo {
            duration: 0.0,
            video_codec: "h264".to_string(),
            audio_codec: "ac3".to_string(),
            pix_fmt: "yuv420p".to_string(),
        });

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

        let input_url = format!("http://127.0.0.1:{port}/stream/{movie_id}");
        let is_10bit = probe.pix_fmt.contains("10") || probe.pix_fmt.contains("12");
        let copy_h264 = probe.video_codec == "h264" && !is_10bit;
        let copy_hevc = probe.video_codec == "hevc" && allow_hevc && !is_10bit;
        let is_fmp4 = copy_hevc;
        let copy_audio = matches!(probe.audio_codec.as_str(), "aac" | "mp3");

        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "warning".into(),
            "-re".into(),
            "-rw_timeout".into(),
            "15000000".into(),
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
        } else {
            mode = "Mobile H.264 Transcode".into();
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-tune".into(),
                "zerolatency".into(),
                "-crf".into(),
                "24".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-vf".into(),
                "scale='min(960,iw)':-2".into(),
                "-g".into(),
                "48".into(),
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
                "160k".into(),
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
            "25".into(),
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

        let log_file = std::fs::File::create(dir.join("ffmpeg.log"))
            .map_err(|e| format!("Failed to create ffmpeg log: {e}"))?;

        let mut child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_file))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Failed to start ffmpeg: {e}"))?;

        let start_wait = Instant::now();
        let mut ready = false;
        while start_wait.elapsed() < Duration::from_secs(24) {
            if let Ok(Some(status)) = child.try_wait() {
                let log_txt = fs::read_to_string(dir.join("ffmpeg.log"))
                    .await
                    .unwrap_or_default();
                let _ = fs::remove_dir_all(&dir).await;
                return Err(format!("ffmpeg exited early ({status}): {}", log_txt.trim()));
            }
            if let Ok(m3u8) = fs::read_to_string(&playlist_path).await {
                if m3u8.contains("seg_00000") || m3u8.contains("#EXTINF:") {
                    ready = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        if !ready {
            kill_and_remove_dir(Some(child), &dir).await;
            return Err("Timed out waiting for mobile HLS segments".to_string());
        }

        let session = HlsSession {
            id: session_id.clone(),
            movie_id,
            viewer_key: viewer_key.to_string(),
            dir,
            child: Some(child),
            last_accessed: Instant::now(),
        };
        self.sessions.write().await.insert(session_id.clone(), session);

        Ok(HlsStartInfo {
            playlist_url: format!("/stream/{movie_id}/hls/{session_id}/index.m3u8"),
            session_id,
            duration: probe.duration,
            start_sec,
            mode,
        })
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

        let dir = {
            let mut map = self.sessions.write().await;
            let sess = map.get_mut(session_id)?;
            if sess.movie_id != movie_id {
                return None;
            }
            sess.last_accessed = Instant::now();
            sess.dir.clone()
        };

        let file_path = dir.join(filename);
        let bytes = fs::read(&file_path).await.ok()?;
        Some((bytes, content_type))
    }
}

async fn kill_and_remove_dir(child_opt: Option<Child>, dir: &Path) {
    if let Some(mut child) = child_opt {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    let _ = fs::remove_dir_all(dir).await;
}
