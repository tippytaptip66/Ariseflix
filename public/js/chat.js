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
    if (countEl) countEl.textContent = String(list.length);
    if (!list.length) {
      messagesBox.innerHTML = '<p class="muted" style="margin:auto;text-align:center;font-size:12px">No messages yet.</p>';
      return;
    }

    messagesBox.innerHTML = '';
    list.forEach((m) => {
      const item = document.createElement('div');
      item.className = 'watch-chat-msg';

      const userSpan = document.createElement('span');
      userSpan.className = 'watch-chat-msg-user';
      userSpan.textContent = m.username;

      const timeSpan = document.createElement('span');
      timeSpan.className = 'watch-chat-msg-time';
      timeSpan.textContent = formatTime(m.created_at);

      const head = document.createElement('div');
      head.className = 'watch-chat-msg-head';
      head.appendChild(userSpan);
      head.appendChild(timeSpan);

      const body = document.createElement('div');
      body.className = 'watch-chat-msg-text';
      body.textContent = m.message;

      item.appendChild(head);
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
      if (sendForm) sendForm.classList.remove('hidden');
      if (authPanel) authPanel.classList.add('hidden');
      if (userBar) {
        userBar.innerHTML = '';
        const nameEl = document.createElement('span');
        nameEl.className = 'watch-chat-username';
        nameEl.textContent = username;
        const btn = document.createElement('button');
        btn.id = 'chat-logout-btn';
        btn.className = 'watch-chat-logout';
        btn.type = 'button';
        btn.textContent = 'Sign out';
        btn.addEventListener('click', handleLogout);
        userBar.appendChild(nameEl);
        userBar.appendChild(btn);
      }
    } else {
      if (sendForm) sendForm.classList.add('hidden');
      if (authPanel) authPanel.classList.remove('hidden');
      if (userBar) {
        userBar.innerHTML = '<span class="muted" style="font-size:12px">Guest</span>';
      }
    }
  }

  async function checkSession() {
    try {
      const res = await fetch('/api/chat/me');
      if (!res.ok) return;
      const data = await res.json();
      setSignedInUI(data.authenticated ? data.username : null);
    } catch {
      // ignore
    }
  }

  async function handleLogout() {
    await fetch('/api/chat/logout', { method: 'POST' });
    setSignedInUI(null);
  }

  if (tabSignin && tabRegister) {
    tabSignin.addEventListener('click', () => {
      authMode = 'login';
      tabSignin.classList.add('active');
      tabRegister.classList.remove('active');
      if (authSubmit) authSubmit.textContent = 'Sign In';
      if (authHint) authHint.textContent = 'Sign in to chat while watching.';
      if (authError) authError.classList.add('hidden');
    });
    tabRegister.addEventListener('click', () => {
      authMode = 'register';
      tabRegister.classList.add('active');
      tabSignin.classList.remove('active');
      if (authSubmit) authSubmit.textContent = 'Create Account';
      if (authHint) authHint.textContent = 'Create credentials to chat from any network.';
      if (authError) authError.classList.add('hidden');
    });
  }

  if (authForm) {
    authForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      if (authError) authError.classList.add('hidden');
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
        if (authError) {
          authError.textContent = msg || 'Authentication failed.';
          authError.classList.remove('hidden');
        }
      }
    });
  }

  if (sendForm) {
    sendForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      if (sendError) sendError.classList.add('hidden');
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
        if (sendError) {
          sendError.textContent = msg || 'Failed to send.';
          sendError.classList.remove('hidden');
        }
        if (res.status === 401) {
          setSignedInUI(null);
        }
      }
    });
  }

  if (refreshBtn) {
    refreshBtn.addEventListener('click', loadMessages);
  }

  checkSession();
  loadMessages();
  setInterval(loadMessages, 3000);
})();
