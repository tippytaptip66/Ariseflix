(function () {
  const form = document.getElementById('gate-form');
  if (!form) return;

  const input = document.getElementById('gate-answer');
  const errEl = document.getElementById('gate-error');
  const submitBtn = document.getElementById('gate-submit');
  const nextUrl = form.dataset.next || '/';

  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    errEl.classList.add('hidden');
    submitBtn.disabled = true;
    try {
      const res = await fetch('/api/gate/verify', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ answer: input.value }),
      });
      if (res.ok) {
        window.location.href = nextUrl;
      } else {
        const msg = await res.text();
        errEl.textContent = msg || 'Incorrect security code.';
        errEl.classList.remove('hidden');
        input.focus();
      }
    } finally {
      submitBtn.disabled = false;
    }
  });
})();
