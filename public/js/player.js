(function () {
  const video = document.getElementById('arise-player');
  if (!video) return;

  const movieId = video.dataset.movieId;
  const mimeType = (video.dataset.mime || '').toLowerCase();
  const directStreamUrl = video.dataset.streamUrl || `/stream/${movieId}`;
  const resumeSeconds = Number.parseFloat(video.dataset.resumeSeconds || '0');
  const resumePill = document.getElementById('resume-pill');
  const fallbackBox = document.getElementById('player-fallback');
  const fallbackMsg = document.getElementById('player-fallback-msg');
  const compatOverlay = document.getElementById('player-compat-overlay');
  const compatText = document.getElementById('player-compat-text');
  const compatToggleBtn = document.getElementById('compat-toggle-btn');
  const compatRetryBtn = document.getElementById('compat-retry-btn');
  const compatSeekWrap = document.getElementById('compat-seek-wrap');
  const compatSeekSlider = document.getElementById('compat-seek-slider');
  const compatTimeLabel = document.getElementById('compat-time-label');
  const compatModeBadge = document.getElementById('compat-mode-badge');

  let seekedToResume = false;
  let lastSavedSec = 0;
  let compatMode = false;
  let compatLoading = false;
  let hlsInstance = null;
  let hlsSessionId = null;
  let hlsStartOffset = 0;
  let hlsTotalDuration = 0;
  let sliderDragging = false;
  let triedSoftwareH264 = false;
  let pollAbort = false;

  const isMobileBrowser = /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent);

  function formatTime(secs) {
    const s = Math.max(0, Math.floor(secs || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const rem = s % 60;
    if (h > 0) {
      return `${h}:${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
    }
    return `${m}:${String(rem).padStart(2, '0')}`;
  }

  function getAbsoluteTime() {
    const cur = Number.isFinite(video.currentTime) ? video.currentTime : 0;
    return compatMode ? hlsStartOffset + cur : cur;
  }

  function getAbsoluteDuration() {
    if (compatMode && hlsTotalDuration > 0) return hlsTotalDuration;
    return Number.isFinite(video.duration) ? video.duration : 0;
  }

  function updateCompatTimeline() {
    if (!compatMode || !compatSeekWrap || hlsTotalDuration <= 0) return;
    const absPos = Math.min(getAbsoluteTime(), hlsTotalDuration);
    if (!sliderDragging && compatSeekSlider) {
      compatSeekSlider.max = String(Math.floor(hlsTotalDuration));
      compatSeekSlider.value = String(Math.floor(absPos));
    }
    if (compatTimeLabel) {
      compatTimeLabel.textContent = `${formatTime(absPos)} / ${formatTime(hlsTotalDuration)}`;
    }
  }

  function setCompatLoading(loading, msg) {
    compatLoading = loading;
    if (compatOverlay) {
      compatOverlay.classList.toggle('hidden', !loading);
    }
    if (compatText && msg) {
      compatText.textContent = msg;
    }
  }

  function showFallback(reason) {
    setCompatLoading(false);
    if (fallbackMsg && reason) {
      fallbackMsg.textContent = reason;
    }
    if (fallbackBox) {
      fallbackBox.classList.remove('hidden');
    }
  }

  function supportsHevcPlayback() {
    const probes = [
      'video/mp4; codecs="hvc1.1.6.L93.B0"',
      'video/mp4; codecs="hev1.1.6.L93.B0"',
      'video/mp4; codecs="hvc1.1.6.L120.90"',
      'video/mp4; codecs="hev1.1.6.L120.90"',
    ];
    for (const p of probes) {
      if (video.canPlayType(p) !== '') return true;
      if (window.MediaSource && typeof MediaSource.isTypeSupported === 'function' && MediaSource.isTypeSupported(p)) {
        return true;
      }
    }
    return false;
  }

  function destroyHls() {
    if (hlsInstance) {
      hlsInstance.destroy();
      hlsInstance = null;
    }
  }

  async function stopActiveHlsSession() {
    pollAbort = true;
    if (!hlsSessionId) return;
    const oldId = hlsSessionId;
    hlsSessionId = null;
    try {
      await fetch(`/api/movies/${movieId}/hls/${encodeURIComponent(oldId)}/stop`, {
        method: 'POST',
        keepalive: true,
      });
    } catch {
      // ignore
    }
  }

  function attachPlaylist(data, autoPlay) {
    hlsStartOffset = Number(data.startSec || 0);
    hlsTotalDuration = Number(data.duration || 0);

    if (compatModeBadge && data.mode) {
      compatModeBadge.textContent = data.mode;
    }
    if (compatSeekWrap) {
      compatSeekWrap.classList.toggle('hidden', hlsTotalDuration <= 0);
    }
    updateCompatTimeline();

    const playlistUrl = data.playlistUrl;
    if (window.Hls && window.Hls.isSupported()) {
      hlsInstance = new window.Hls({
        lowLatencyMode: false,
        startPosition: 0,
        maxBufferLength: 35,
        maxMaxBufferLength: 60,
        liveSyncDurationCount: 12,
        liveMaxLatencyDurationCount: 30,
        backBufferLength: 15,
        fragLoadingTimeOut: 25000,
        fragLoadingMaxRetry: 6,
      });
      hlsInstance.loadSource(playlistUrl);
      hlsInstance.attachMedia(video);
      hlsInstance.on(window.Hls.Events.MANIFEST_PARSED, () => {
        setCompatLoading(false);
        if (autoPlay) {
          video.play().catch(() => {});
        }
      });
      hlsInstance.on(window.Hls.Events.ERROR, (_ev, errData) => {
        if (!errData || !errData.fatal) return;
        if (errData.type === window.Hls.ErrorTypes.MEDIA_ERROR) {
          if (!triedSoftwareH264 && supportsHevcPlayback()) {
            triedSoftwareH264 = true;
            activateCompatStream(Math.floor(getAbsoluteTime()), autoPlay, true);
            return;
          }
          hlsInstance.recoverMediaError();
          return;
        }
        showFallback(`Mobile stream error (${errData.details || errData.type || 'playback failed'}).`);
      });
    } else if (video.canPlayType('application/vnd.apple.mpegurl') !== '') {
      video.src = playlistUrl;
      setCompatLoading(false);
      if (autoPlay) {
        video.play().catch(() => {});
      }
    } else {
      showFallback('Your browser does not support HLS or native container playback.');
    }
  }

  async function waitForHlsReady(sessionId) {
    pollAbort = false;
    for (let i = 0; i < 80; i++) {
      if (pollAbort || hlsSessionId !== sessionId) return null;
      const res = await fetch(`/api/movies/${movieId}/hls/${encodeURIComponent(sessionId)}/status`);
      if (!res.ok) {
        throw new Error(`Status check returned HTTP ${res.status}`);
      }
      const st = await res.json();
      if (st.detail) {
        setCompatLoading(true, st.detail);
      }
      if (st.status === 'ready') {
        return st;
      }
      if (st.status === 'error') {
        throw new Error(st.error || 'Failed to prepare mobile stream');
      }
      await new Promise((r) => setTimeout(r, 350));
    }
    throw new Error('Timed out waiting for mobile stream segments.');
  }

  async function activateCompatStream(startSec, autoPlay, forceSoftwareH264) {
    if (compatLoading && !forceSoftwareH264) return;
    compatMode = true;
    if (fallbackBox) fallbackBox.classList.add('hidden');
    if (compatToggleBtn) compatToggleBtn.classList.add('hidden');
    setCompatLoading(true, 'Starting mobile compatibility stream…');

    destroyHls();
    await stopActiveHlsSession();
    try {
      video.pause();
      video.removeAttribute('src');
      video.load();
    } catch {
      // ignore
    }

    const seekTarget = Math.max(0, Math.floor(startSec || 0));
    const allowHevc = forceSoftwareH264 ? false : supportsHevcPlayback();
    try {
      const res = await fetch(`/api/movies/${movieId}/hls/start`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          ss: seekTarget,
          allow_hevc: allowHevc,
        }),
      });
      if (!res.ok) {
        throw new Error(`Mobile stream endpoint returned HTTP ${res.status}`);
      }
      const startData = await res.json();
      hlsSessionId = startData.sessionId;
      const readyData =
        startData.status === 'ready' ? startData : await waitForHlsReady(startData.sessionId);
      if (readyData) {
        attachPlaylist(readyData, autoPlay);
      }
    } catch (err) {
      showFallback(err && err.message ? err.message : 'Could not start mobile stream.');
    }
  }

  async function saveProgress(force) {
    const pos = Math.floor(getAbsoluteTime());
    const dur = getAbsoluteDuration();
    if (!force && Math.abs(pos - lastSavedSec) < 5) return;
    if (pos <= 0 && !force) return;
    lastSavedSec = pos;
    try {
      const res = await fetch(`/api/watch-history/${movieId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ position_seconds: pos, duration_seconds: dur }),
      });
      if (res.ok && resumePill) {
        const data = await res.json();
        if (data.resumeLabel) resumePill.textContent = data.resumeLabel;
      }
    } catch {
      // ignore transient errors
    }
  }

  video.addEventListener('loadedmetadata', () => {
    if (fallbackBox) fallbackBox.classList.add('hidden');
    if (compatMode) return;
    const isPartyGuest = new URLSearchParams(window.location.search).has('party');
    if (
      !seekedToResume &&
      !isPartyGuest &&
      resumeSeconds >= 5 &&
      Number.isFinite(video.duration) &&
      resumeSeconds < video.duration - 5
    ) {
      seekedToResume = true;
      video.currentTime = resumeSeconds;
    }
  });

  video.addEventListener('timeupdate', () => {
    updateCompatTimeline();
    if (!video.paused) saveProgress(false);
  });

  video.addEventListener('pause', () => saveProgress(true));
  window.addEventListener('beforeunload', () => {
    saveProgress(true);
    stopActiveHlsSession();
  });

  video.addEventListener('error', () => {
    if (!compatMode) {
      const isPartyGuest = new URLSearchParams(window.location.search).has('party');
      const initialStart = !isPartyGuest && resumeSeconds >= 5 ? resumeSeconds : 0;
      if (isMobileBrowser) {
        // On mobile: auto-activate compat stream immediately
        activateCompatStream(initialStart, true, false);
      } else {
        // On desktop: don't auto-activate — show a message so the user can click manually
        showFallback('This file format cannot be played directly. Click "Mobile Stream" to transcode it.');
      }
    } else if (!compatLoading) {
      showFallback('Video playback error in mobile compatibility player.');
    }
  });

  if (compatToggleBtn) {
    compatToggleBtn.addEventListener('click', () => {
      const pos = Math.floor(getAbsoluteTime()) || (resumeSeconds >= 5 ? Math.floor(resumeSeconds) : 0);
      activateCompatStream(pos, true, false);
    });
  }

  if (compatRetryBtn) {
    compatRetryBtn.addEventListener('click', () => {
      const pos = Math.floor(getAbsoluteTime()) || (resumeSeconds >= 5 ? Math.floor(resumeSeconds) : 0);
      activateCompatStream(pos, true, triedSoftwareH264);
    });
  }

  if (compatSeekSlider) {
    compatSeekSlider.addEventListener('input', () => {
      sliderDragging = true;
      if (compatTimeLabel && hlsTotalDuration > 0) {
        compatTimeLabel.textContent = `${formatTime(Number(compatSeekSlider.value))} / ${formatTime(hlsTotalDuration)}`;
      }
    });
    compatSeekSlider.addEventListener('change', () => {
      sliderDragging = false;
      const targetSec = Number(compatSeekSlider.value || 0);
      seekToAbsolute(targetSec);
    });
  }

  function seekToAbsolute(sec) {
    const target = Math.max(0, Number(sec || 0));
    if (!compatMode) {
      if (Number.isFinite(target)) video.currentTime = target;
      return;
    }
    const rel = target - hlsStartOffset;
    if (rel >= 0 && Number.isFinite(video.duration) && rel <= video.duration) {
      video.currentTime = rel;
      return;
    }
    activateCompatStream(target, !video.paused, triedSoftwareH264);
  }

  window.ArisePlayer = {
    getCurrentTime: getAbsoluteTime,
    seekTo: seekToAbsolute,
    isCompatMode: () => compatMode,
  };

  // Decide initial playback strategy without wasting a parallel Telegram download
  const cannotPlayMime = mimeType && video.canPlayType(mimeType) === '';
  if (isMobileBrowser && (cannotPlayMime || mimeType.includes('matroska'))) {
    const isPartyGuest = new URLSearchParams(window.location.search).has('party');
    const initialStart = !isPartyGuest && resumeSeconds >= 5 ? resumeSeconds : 0;
    activateCompatStream(initialStart, false, false);
  } else {
    video.src = directStreamUrl;
  }
})();
