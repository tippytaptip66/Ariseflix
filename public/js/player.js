(function () {
  const video = document.getElementById('arise-player');
  if (!video) return;

  const movieId = video.dataset.movieId;
  const resumeSeconds = Number.parseFloat(video.dataset.resumeSeconds || '0');
  const resumePill = document.getElementById('resume-pill');
  const fallbackBox = document.getElementById('player-fallback');
  let seekedToResume = false;
  let lastSavedSec = 0;

  async function saveProgress(force) {
    const pos = Math.floor(video.currentTime || 0);
    const dur = Number.isFinite(video.duration) ? video.duration : 0;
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
    const isPartyGuest = new URLSearchParams(window.location.search).has('party');
    if (!seekedToResume && !isPartyGuest && resumeSeconds >= 5 && Number.isFinite(video.duration) && resumeSeconds < video.duration - 5) {
      seekedToResume = true;
      video.currentTime = resumeSeconds;
    }
  });

  video.addEventListener('timeupdate', () => {
    if (!video.paused) saveProgress(false);
  });

  video.addEventListener('pause', () => saveProgress(true));
  window.addEventListener('beforeunload', () => saveProgress(true));

  video.addEventListener('error', () => {
    if (fallbackBox) fallbackBox.classList.remove('hidden');
  });
})();
