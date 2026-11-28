(function () {
  document.querySelectorAll('.star-rating-widget').forEach((widget) => {
    const movieId = widget.dataset.movieId;
    const buttons = Array.from(widget.querySelectorAll('.star-btn'));
    const summaryEl = widget.querySelector('.star-rating-summary');
    let currentUserRating = Number.parseInt(widget.dataset.userRating || '0', 10);

    function paintStars(activeCount) {
      buttons.forEach((btn, idx) => {
        const starVal = idx + 1;
        const icon = btn.querySelector('i');
        const filled = starVal <= activeCount;
        btn.classList.toggle('active', filled);
        if (icon) {
          icon.className = filled ? 'fi fi-sr-star' : 'fi fi-rr-star';
        }
      });
    }

    paintStars(currentUserRating);

    buttons.forEach((btn) => {
      const val = Number.parseInt(btn.dataset.star, 10);
      btn.addEventListener('mouseenter', () => paintStars(val));
      btn.addEventListener('mouseleave', () => paintStars(currentUserRating));
      btn.addEventListener('click', async () => {
        try {
          const res = await fetch(`/api/movies/${movieId}/rate`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ rating: val }),
          });
          if (!res.ok) return;
          const data = await res.json();
          currentUserRating = data.userRating || val;
          widget.dataset.userRating = String(currentUserRating);
          paintStars(currentUserRating);
          if (summaryEl) {
            summaryEl.textContent = `${data.average} / 5 (${data.count}) • Your rating: ${currentUserRating}/5`;
          }
        } catch {
          // ignore transient error
        }
      });
    });
  });
})();
