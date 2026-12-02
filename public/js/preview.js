/**
 * AriseFlix Hover Preview
 * Shows a 25-second mid-movie clip with sound when hovering a movie card.
 */
(function () {
  'use strict';

  // ── Shared singleton popup ──────────────────────────────────────────────
  const popup   = document.createElement('div');
  popup.className = 'preview-popup';
  popup.innerHTML = `
    <video class="preview-video" playsinline preload="none"></video>
    <div class="preview-info">
      <div class="preview-title"></div>
      <div class="preview-meta"></div>
    </div>
    <button class="preview-mute-btn" aria-label="Toggle mute">
      <i class="fi fi-rr-volume" aria-hidden="true"></i>
    </button>`;
  document.body.appendChild(popup);

  const video    = popup.querySelector('.preview-video');
  const titleEl  = popup.querySelector('.preview-title');
  const metaEl   = popup.querySelector('.preview-meta');
  const muteBtn  = popup.querySelector('.preview-mute-btn');
  const muteIcon = muteBtn.querySelector('i');

  video.muted  = false;
  video.volume = 0.3;
  video.loop   = false;

  let hoverTimer   = null;
  let activeCard   = null;
  let hideTimer    = null;

  // ── Mute toggle ─────────────────────────────────────────────────────────
  muteBtn.addEventListener('click', (e) => {
    e.preventDefault();
    e.stopPropagation();
    video.muted = !video.muted;
    muteIcon.className = video.muted ? 'fi fi-rr-volume-slash' : 'fi fi-rr-volume';
  });

  // ── Show popup near a card ───────────────────────────────────────────────
  function showPopup(card) {
    const rect   = card.getBoundingClientRect();
    const scrollY = window.scrollY || window.pageYOffset;
    const scrollX = window.scrollX || window.pageXOffset;

    // Position: above the card, centred horizontally
    const popW  = 320;
    const popH  = 200;
    let left    = rect.left + scrollX + rect.width / 2 - popW / 2;
    let top     = rect.top  + scrollY - popH - 12;

    // Clamp to viewport
    const vpW   = document.documentElement.clientWidth;
    if (left < 8)         left = 8;
    if (left + popW > vpW - 8) left = vpW - popW - 8;
    if (top  < scrollY + 8) top  = rect.bottom + scrollY + 12;

    popup.style.left    = left + 'px';
    popup.style.top     = top  + 'px';
    popup.style.opacity = '0';
    popup.style.transform = 'scale(0.95)';
    popup.classList.add('visible');

    // Update info
    const img    = card.querySelector('img');
    titleEl.textContent = img ? (img.alt || '') : '';
    const meta   = card.querySelector('.card-hover-meta');
    metaEl.textContent  = meta ? meta.textContent : '';

    // Load & play (fall back to muted if browser blocks unmuted autoplay before user click)
    const movieId  = card.dataset.movieId;
    const src      = `/stream/${movieId}/preview`;
    if (video.dataset.src !== src) {
      video.dataset.src = src;
      video.src         = src;
    }
    video.currentTime = 0;
    video.play().catch(() => {
      video.muted = true;
      muteIcon.className = 'fi fi-rr-volume-slash';
      video.play().catch(() => {});
    });

    popup.onclick = (e) => {
      if (e.target.closest('.preview-mute-btn')) return;
      if (card && card.href) window.location.href = card.href;
    };

    requestAnimationFrame(() => {
      popup.style.opacity   = '1';
      popup.style.transform = 'scale(1)';
    });
  }

  function hidePopup() {
    popup.classList.remove('visible');
    popup.style.opacity = '0';
    video.pause();
    video.src         = '';
    video.dataset.src = '';
  }

  // ── Card hover listeners (delegated) ────────────────────────────────────
  document.addEventListener('mouseover', (e) => {
    const card = e.target.closest('.nflx-card-16x9[data-movie-id]');
    if (!card || card === activeCard) return;

    clearTimeout(hoverTimer);
    clearTimeout(hideTimer);
    activeCard = card;

    hoverTimer = setTimeout(() => {
      showPopup(card);
    }, 600); // 600 ms delay before preview appears
  });

  document.addEventListener('mouseout', (e) => {
    const card = e.target.closest('.nflx-card-16x9[data-movie-id]');
    if (!card) return;

    // Check if we moved into the popup itself
    const related = e.relatedTarget;
    if (related && (popup.contains(related) || related === popup)) return;

    clearTimeout(hoverTimer);
    activeCard = null;
    hideTimer  = setTimeout(hidePopup, 200);
  });

  // Keep popup alive while mouse is over it
  popup.addEventListener('mouseover', () => clearTimeout(hideTimer));
  popup.addEventListener('mouseout', (e) => {
    if (!popup.contains(e.relatedTarget)) {
      clearTimeout(hoverTimer);
      activeCard = null;
      hideTimer  = setTimeout(hidePopup, 200);
    }
  });
})();
