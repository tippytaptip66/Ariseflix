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
    fb.textContent = 'Synchronizing catalog… (New items stay Pending Approval until you publish them)';
    fb.classList.remove('hidden');
    syncBtn.disabled = true;
    try {
      const res = await fetch('/api/admin/catalog/sync', { method: 'POST' });
      if (res.ok) {
        const data = await res.json();
        fb.textContent = `Sync complete: scanned ${data.report.messages_scanned} messages, added ${data.report.movies_added} pending, updated ${data.report.movies_updated}. Reloading…`;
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

const approveAllBtn = document.getElementById('approve-all-btn');
if (approveAllBtn) {
  approveAllBtn.addEventListener('click', async () => {
    const res = await fetch('/api/admin/movies/approve-all', { method: 'POST' });
    if (res.ok) window.location.reload();
  });
}

const clearChatBtn = document.getElementById('clear-chat-btn');
if (clearChatBtn) {
  clearChatBtn.addEventListener('click', async () => {
    if (!confirm('Clear all chat messages?')) return;
    const res = await fetch('/api/admin/chat/clear', { method: 'POST' });
    if (res.ok) {
      const fb = document.getElementById('sync-feedback');
      if (fb) {
        fb.textContent = 'Chat history cleared.';
        fb.classList.remove('hidden');
      }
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

document.querySelectorAll('.toggle-publish-btn').forEach((btn) => {
  btn.addEventListener('click', async () => {
    const id = btn.dataset.id;
    const is_published = btn.dataset.next === 'true';
    const res = await fetch(`/api/admin/movies/${id}/publish`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ is_published }),
    });
    if (res.ok) window.location.reload();
  });
});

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
        poster: row.dataset.poster || '/images/arise-banner.jpg',
        description: row.dataset.description || '',
        duration: row.dataset.duration ? Number.parseInt(row.dataset.duration, 10) : null,
        is_published: row.dataset.published === 'true',
      }),
    });
    if (res.ok) {
      const label = btn.querySelector('span');
      if (label) {
        label.textContent = 'Saved';
        setTimeout(() => (label.textContent = 'Quick Save'), 1500);
      } else {
        btn.textContent = 'Saved';
        setTimeout(() => (btn.textContent = 'Quick Save'), 1500);
      }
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

// Full Movie Editor Modal
const modal = document.getElementById('edit-movie-modal');
const closeModalBtn = document.getElementById('close-edit-modal');
const cancelModalBtn = document.getElementById('cancel-edit-modal');
const fullEditForm = document.getElementById('full-edit-movie-form');

function closeEditModal() {
  if (modal) modal.classList.add('hidden');
}

if (closeModalBtn) closeModalBtn.addEventListener('click', closeEditModal);
if (cancelModalBtn) cancelModalBtn.addEventListener('click', closeEditModal);

document.querySelectorAll('.open-edit-modal-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    const row = btn.closest('tr');
    document.getElementById('modal-movie-id').value = row.dataset.movieId;
    document.getElementById('modal-movie-title').value = row.querySelector('.edit-title').value;
    document.getElementById('modal-movie-description').value = row.dataset.description || '';
    document.getElementById('modal-movie-category').value = row.querySelector('.edit-cat').value;
    document.getElementById('modal-movie-year').value = row.querySelector('.edit-year').value || '';
    document.getElementById('modal-movie-poster').value = row.dataset.poster || '/images/arise-banner.jpg';
    const preview = document.getElementById('modal-poster-preview');
    if (preview) preview.src = row.dataset.poster || '/images/arise-banner.jpg';
    const statusEl = document.getElementById('modal-poster-status');
    if (statusEl) statusEl.textContent = 'JPG, PNG, or WebP (max 10 MB)';
    document.getElementById('modal-movie-duration').value = row.dataset.duration || '0';
    document.getElementById('modal-movie-published').checked = row.dataset.published === 'true';
    modal.classList.remove('hidden');
  });
});

const posterUrlInput = document.getElementById('modal-movie-poster');
const posterPreview = document.getElementById('modal-poster-preview');
const posterFileInput = document.getElementById('modal-poster-file');
const posterStatus = document.getElementById('modal-poster-status');

if (posterUrlInput && posterPreview) {
  posterUrlInput.addEventListener('input', () => {
    posterPreview.src = posterUrlInput.value || '/images/arise-banner.jpg';
  });
}

if (posterFileInput) {
  posterFileInput.addEventListener('change', async () => {
    const file = posterFileInput.files && posterFileInput.files[0];
    const movieId = document.getElementById('modal-movie-id').value;
    if (!file || !movieId) return;

    if (posterStatus) posterStatus.textContent = 'Uploading photo...';
    try {
      const res = await fetch(`/api/admin/movies/${movieId}/poster`, {
        method: 'POST',
        headers: { 'Content-Type': file.type || 'image/jpeg' },
        body: file,
      });
      if (res.ok) {
        const data = await res.json();
        if (posterUrlInput) posterUrlInput.value = data.poster;
        if (posterPreview) posterPreview.src = data.poster;
        const row = document.querySelector(`tr[data-movie-id="${movieId}"]`);
        if (row) row.dataset.poster = data.poster;
        if (posterStatus) posterStatus.textContent = 'Poster uploaded and saved';
      } else {
        const msg = await res.text();
        if (posterStatus) posterStatus.textContent = msg || 'Upload failed';
      }
    } catch {
      if (posterStatus) posterStatus.textContent = 'Upload failed';
    } finally {
      posterFileInput.value = '';
    }
  });
}

if (fullEditForm) {
  fullEditForm.addEventListener('submit', async (e) => {
    e.preventDefault();
    const id = document.getElementById('modal-movie-id').value;
    const yearRaw = document.getElementById('modal-movie-year').value;
    const durRaw = document.getElementById('modal-movie-duration').value;
    const payload = {
      title: document.getElementById('modal-movie-title').value,
      description: document.getElementById('modal-movie-description').value,
      category: document.getElementById('modal-movie-category').value,
      release_year: yearRaw ? Number.parseInt(yearRaw, 10) : null,
      poster: document.getElementById('modal-movie-poster').value,
      duration: durRaw ? Number.parseInt(durRaw, 10) : null,
      is_published: document.getElementById('modal-movie-published').checked,
    };
    const res = await fetch(`/api/admin/movies/${id}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (res.ok) {
      window.location.reload();
    }
  });
}
