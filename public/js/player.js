(function () {
  const video = document.getElementById('arise-player');
  if (!video) return;

  const movieId = video.dataset.movieId;
  const mimeType = (video.dataset.mime || '').toLowerCase();
  const resumeSeconds = Number.parseFloat(video.dataset.resumeSeconds || '0');
  const resumePill = document.getElementById('resume-pill');
  const fallbackBox = document.getElementById('player-fallback');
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

  function supportsHevcPlayback() {
    if (video.canPlayType('video/mp4; codecs="hvc1.1.6.L93.B0"') !== '') return true;
    if (window.MediaSource && typeof MediaSource.isTypeSupported === 'function') {
      return MediaSource.isTypeSupported('video/mp4; codecs="hvc1.1.6.L93.B0"');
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

  async function activateCompatStream(startSec, autoPlay) {
    if (compatLoading) return;
    compatMode = true;
    if (fallbackBox) fallbackBox.classList.add('hidden');
    if (compatToggleBtn) compatToggleBtn.classList.add('hidden');
    setCompatLoading(true, 'Optimizing video stream for your device…');

    destroyHls();
    try {
      video.pause();
      video.removeAttribute('src');
      video.load();
    } catch {
      // ignore
    }

    const seekTarget = Math.max(0, Math.floor(startSec || 0));
    try {
      const res = await fetch(`/api/movies/${movieId}/hls/start`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          ss: seekTarget,
          allow_hevc: supportsHevcPlayback(),
        }),
      });
      if (!res.ok) {
        throw new Error(`HTTP ${res.status}`);
      }
      const data = await res.json();
      hlsSessionId = data.sessionId;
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
          maxBufferLength: 18,
          backBufferLength: 10,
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
            hlsInstance.recoverMediaError();
            return;
          }
          setCompatLoading(false);
          if (fallbackBox) fallbackBox.classList.remove('hidden');
        });
      } else if (video.canPlayType('application/vnd.apple.mpegurl') !== '') {
        video.src = playlistUrl;
        setCompatLoading(false);
        if (autoPlay) {
          video.play().catch(() => {});
        }
      } else {
        setCompatLoading(false);
        if (fallbackBox) fallbackBox.classList.remove('hidden');
      }
    } catch {
      setCompatLoading(false);
      if (fallbackBox) fallbackBox.classList.remove('hidden');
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
      activateCompatStream(initialStart, true);
    } else if (!compatLoading && fallbackBox) {
      fallbackBox.classList.remove('hidden');
    }
  });

  if (compatToggleBtn) {
    compatToggleBtn.addEventListener('click', () => {
      const pos = Math.floor(getAbsoluteTime()) || (resumeSeconds >= 5 ? Math.floor(resumeSeconds) : 0);
      activateCompatStream(pos, true);
    });
  }

  if (compatRetryBtn) {
    compatRetryBtn.addEventListener('click', () => {
      const pos = Math.floor(getAbsoluteTime()) || (resumeSeconds >= 5 ? Math.floor(resumeSeconds) : 0);
      activateCompatStream(pos, true);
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
    activateCompatStream(target, !video.paused);
  }

  window.ArisePlayer = {
    getCurrentTime: getAbsoluteTime,
    seekTo: seekToAbsolute,
    isCompatMode: () => compatMode,
  };

  // Proactive compatibility switch on mobile for unsupported containers (e.g. MKV on iOS/Android)
  const cannotPlayMime = mimeType && video.canPlayType(mimeType) === '';
  if (video.error || (isMobileBrowser && (cannotPlayMime || mimeType.includes('matroska')))) {
    const isPartyGuest = new URLSearchParams(window.location.search).has('party');
    const initialStart = !isPartyGuest && resumeSeconds >= 5 ? resumeSeconds : 0;
    activateCompatStream(initialStart, false);
  }
})();
