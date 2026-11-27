const loginForm = document.getElementById('admin-login-form');
if (loginForm) {
  loginForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    const errEl = document.getElementById('admin-login-error');
    errEl.classList.add('hidden');
    const username = document.getElementById('admin-username').value;
    const password = document.getElementById('admin-password').value;
    const res = await fetch('/api/admin/login', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username, password }),
    });
    if (res.ok) {
      window.location.href = '/admin';
    } else {
      errEl.textContent = 'Invalid admin credentials.';
      errEl.classList.remove('hidden');
    }
  });
}

const syncBtn = document.getElementById('sync-btn');
if (syncBtn) {
  syncBtn.addEventListener('click', async () => {
    const fb = document.getElementById('sync-feedback');
    fb.textContent = 'Synchronizing public Telegram channel…';
    fb.classList.remove('hidden');
    syncBtn.disabled = true;
    try {
      const res = await fetch('/api/admin/telegram/sync', { method: 'POST' });
      if (res.ok) {
        const data = await res.json();
        fb.textContent = `Sync complete: scanned ${data.report.messages_scanned} messages, added ${data.report.movies_added}, updated ${data.report.movies_updated}. Reloading…`;
        setTimeout(() => window.location.reload(), 1200);
      } else {
        const txt = await res.text();
        fb.textContent = `Sync failed: ${txt}`;
      }
    } finally {
      syncBtn.disabled = false;
    }
  });
}

const logoutBtn = document.getElementById('logout-btn');
if (logoutBtn) {
  logoutBtn.addEventListener('click', async () => {
    await fetch('/api/admin/logout', { method: 'POST' });
    window.location.href = '/admin/login';
  });
}

const addCatForm = document.getElementById('add-category-form');
if (addCatForm) {
  addCatForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    const name = document.getElementById('new-category-name').value;
    const res = await fetch('/api/admin/categories', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name }),
    });
    if (res.ok) window.location.reload();
  });
}

document.querySelectorAll('.save-movie-btn').forEach((btn) => {
  btn.addEventListener('click', async () => {
    const id = btn.dataset.id;
    const row = btn.closest('tr');
    const title = row.querySelector('.edit-title').value;
    const category = row.querySelector('.edit-cat').value;
    const yearRaw = row.querySelector('.edit-year').value;
    const release_year = yearRaw ? Number.parseInt(yearRaw, 10) : null;
    const res = await fetch(`/api/admin/movies/${id}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        title,
        category,
        release_year,
        poster: btn.dataset.poster || '/images/arise-banner.jpg',
        description: btn.dataset.desc || '',
      }),
    });
    if (res.ok) {
      btn.textContent = 'Saved ✓';
      setTimeout(() => (btn.textContent = 'Save'), 1500);
    }
  });
});

document.querySelectorAll('.del-movie-btn').forEach((btn) => {
  btn.addEventListener('click', async () => {
    const id = btn.dataset.id;
    const res = await fetch(`/api/admin/movies/${id}`, { method: 'DELETE' });
    if (res.ok) btn.closest('tr').remove();
  });
});
