(function () {
  let authMode = 'login'; // 'login' | 'register'

  const messagesBox = document.getElementById('chat-messages');
  const countEl = document.getElementById('chat-count');
  const sendForm = document.getElementById('chat-send-form');
  const chatInput = document.getElementById('chat-input');
  const sendError = document.getElementById('chat-send-error');

  const authPanel = document.getElementById('chat-auth-panel');
  const authForm = document.getElementById('chat-auth-form');
  const authError = document.getElementById('chat-auth-error');
  const authHint = document.getElementById('chat-auth-hint');
  const authSubmit = document.getElementById('chat-auth-submit');
  const tabSignin = document.getElementById('tab-signin');
  const tabRegister = document.getElementById('tab-register');
  const userBar = document.getElementById('chat-user-bar');
  const refreshBtn = document.getElementById('chat-refresh-btn');

  function formatTime(iso) {
    try {
      const d = new Date(iso);
      return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    } catch {
      return '';
    }
  }

  function renderMessages(list) {
    if (!messagesBox) return;
    countEl.textContent = String(list.length);
    if (!list.length) {
      messagesBox.innerHTML = '<p class="muted" style="margin:auto;text-align:center">No messages yet. Say hello!</p>';
      return;
    }

    messagesBox.innerHTML = '';
    list.forEach((m) => {
      const item = document.createElement('div');
      item.className = 'chat-bubble';

      const meta = document.createElement('div');
      meta.className = 'chat-bubble-meta';

      const userSpan = document.createElement('strong');
      userSpan.className = 'chat-bubble-user';
      userSpan.textContent = m.username;

      const timeSpan = document.createElement('span');
      timeSpan.className = 'chat-bubble-time';
      timeSpan.textContent = formatTime(m.created_at);

      meta.appendChild(userSpan);
      meta.appendChild(timeSpan);

      const body = document.createElement('div');
      body.className = 'chat-bubble-text';
      body.textContent = m.message;

      item.appendChild(meta);
      item.appendChild(body);
      messagesBox.appendChild(item);
    });
    messagesBox.scrollTop = messagesBox.scrollHeight;
  }

  async function loadMessages() {
    try {
      const res = await fetch('/api/chat/messages');
      if (!res.ok) return;
      const data = await res.json();
      renderMessages(data.messages || []);
    } catch {
      // ignore transient poll error
    }
  }

  function setSignedInUI(username) {
    if (username) {
      sendForm.classList.remove('hidden');
      authPanel.classList.add('hidden');
      userBar.innerHTML = '';
      const pill = document.createElement('span');
      pill.className = 'chat-user-pill';
      pill.innerHTML = 'Signed in as <strong></strong>';
      pill.querySelector('strong').textContent = username;
      const btn = document.createElement('button');
      btn.id = 'chat-logout-btn';
      btn.className = 'nflx-btn-info';
      btn.type = 'button';
      btn.textContent = 'Sign Out';
      btn.addEventListener('click', handleLogout);
      userBar.appendChild(pill);
      userBar.appendChild(btn);
    } else {
      sendForm.classList.add('hidden');
      authPanel.classList.remove('hidden');
      userBar.innerHTML = '<span class="chat-user-pill muted">Viewing as Guest</span>';
    }
  }

  async function handleLogout() {
    await fetch('/api/chat/logout', { method: 'POST' });
    setSignedInUI(null);
  }

  const existingLogout = document.getElementById('chat-logout-btn');
  if (existingLogout) {
    existingLogout.addEventListener('click', handleLogout);
  }

  if (tabSignin && tabRegister) {
    tabSignin.addEventListener('click', () => {
      authMode = 'login';
      tabSignin.classList.add('active');
      tabRegister.classList.remove('active');
      authSubmit.textContent = 'Sign In';
      authHint.textContent = 'Sign in with your credentials to post in the live chat from any network.';
      authError.classList.add('hidden');
    });
    tabRegister.addEventListener('click', () => {
      authMode = 'register';
      tabRegister.classList.add('active');
      tabSignin.classList.remove('active');
      authSubmit.textContent = 'Create Account & Sign In';
      authHint.textContent = 'Create a username & password you can use on any network.';
      authError.classList.add('hidden');
    });
  }

  if (authForm) {
    authForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      authError.classList.add('hidden');
      const username = document.getElementById('chat-auth-username').value;
      const password = document.getElementById('chat-auth-password').value;
      const url = authMode === 'register' ? '/api/chat/register' : '/api/chat/login';
      const res = await fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password }),
      });
      if (res.ok) {
        const data = await res.json();
        authForm.reset();
        setSignedInUI(data.username);
        loadMessages();
      } else {
        const msg = await res.text();
        authError.textContent = msg || 'Authentication failed.';
        authError.classList.remove('hidden');
      }
    });
  }

  if (sendForm) {
    sendForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      sendError.classList.add('hidden');
      const text = chatInput.value.trim();
      if (!text) return;
      const res = await fetch('/api/chat/messages', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ message: text }),
      });
      if (res.ok) {
        const data = await res.json();
        chatInput.value = '';
        renderMessages(data.messages || []);
      } else {
        const msg = await res.text();
        sendError.textContent = msg || 'Failed to send message.';
        sendError.classList.remove('hidden');
        if (res.status === 401) {
          setSignedInUI(null);
        }
      }
    });
  }

  if (refreshBtn) {
    refreshBtn.addEventListener('click', loadMessages);
  }

  loadMessages();
  setInterval(loadMessages, 3000);
})();
