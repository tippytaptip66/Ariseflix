(function () {
  const video = document.getElementById('arise-player');
  const bar = document.getElementById('watch-party-bar');
  if (!video || !bar) return;

  const movieId = Number.parseInt(bar.dataset.movieId, 10);
  const idleView = document.getElementById('party-idle-view');
  const activeView = document.getElementById('party-active-view');
  const startBtn = document.getElementById('party-start-btn');
  const joinForm = document.getElementById('party-join-form');
  const joinInput = document.getElementById('party-join-code');
  const partyError = document.getElementById('party-error');

  const codeLabel = document.getElementById('party-code-label');
  const roleLabel = document.getElementById('party-role-label');
  const viewersLabel = document.getElementById('party-viewers-label');
  const copyBtn = document.getElementById('party-copy-btn');
  const leaveBtn = document.getElementById('party-leave-btn');
  const unlockBtn = document.getElementById('party-unlock-btn');

  let clientId = sessionStorage.getItem('ariseflix_party_cid');
  if (!clientId) {
    clientId = Math.random().toString(36).slice(2, 12);
    sessionStorage.setItem('ariseflix_party_cid', clientId);
  }

  let activeCode = null;
  let hostToken = null;
  let pollTimer = null;
  let heartbeatTimer = null;
  let lastState = null;

  function showError(msg) {
    if (!partyError) return;
    if (msg) {
      partyError.textContent = msg;
      partyError.classList.remove('hidden');
    } else {
      partyError.classList.add('hidden');
    }
  }

  function setPartyUI(code, isHost, viewerCount) {
    activeCode = code;
    if (code) {
      idleView.classList.add('hidden');
      activeView.classList.remove('hidden');
      codeLabel.textContent = code;
      roleLabel.textContent = isHost ? 'Host' : 'Synced';
      roleLabel.className = isHost ? 'party-role-pill host' : 'party-role-pill';
      viewersLabel.textContent = `${viewerCount || 1} watching`;
    } else {
      idleView.classList.remove('hidden');
      activeView.classList.add('hidden');
      if (unlockBtn) unlockBtn.classList.add('hidden');
    }
  }

  async function pushHostSync() {
    if (!activeCode || !hostToken) return;
    const pos = window.ArisePlayer ? window.ArisePlayer.getCurrentTime() : video.currentTime || 0;
    try {
      const res = await fetch(`/api/party/${activeCode}/sync`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          host_token: hostToken,
          position_seconds: pos,
          is_playing: !video.paused,
        }),
      });
      if (res.ok) {
        const data = await res.json();
        viewersLabel.textContent = `${data.viewer_count || 1} watching`;
      }
    } catch {
      // ignore transient network error
    }
  }

  function applyRemoteState(state) {
    lastState = state;
    if (state.movie_id && state.movie_id !== movieId) {
      window.location.href = `/watch/${state.movie_id}?party=${activeCode}`;
      return;
    }

    viewersLabel.textContent = `${state.viewer_count || 1} watching`;

    const targetTime = Number(state.position_seconds || 0);
    const curTime = window.ArisePlayer ? window.ArisePlayer.getCurrentTime() : video.currentTime || 0;
    const drift = Math.abs(curTime - targetTime);
    if (drift > 2.2 && Number.isFinite(targetTime)) {
      if (window.ArisePlayer) {
        window.ArisePlayer.seekTo(targetTime);
      } else {
        video.currentTime = targetTime;
      }
    }

    if (state.is_playing && video.paused) {
      const playPromise = video.play();
      if (playPromise && typeof playPromise.catch === 'function') {
        playPromise.catch(() => {
          if (unlockBtn) unlockBtn.classList.remove('hidden');
        });
      }
    } else if (!state.is_playing && !video.paused) {
      video.pause();
    }
  }

  async function pollPartyState() {
    if (!activeCode || hostToken) return;
    try {
      const res = await fetch(
        `/api/party/${activeCode}?client_id=${encodeURIComponent(clientId)}`
      );
      if (res.status === 404) {
        stopTimers();
        setPartyUI(null, false, 0);
        showError('Watch Party ended or not found.');
        return;
      }
      if (!res.ok) return;
      const data = await res.json();
      applyRemoteState(data);
    } catch {
      // ignore transient poll error
    }
  }

  function stopTimers() {
    if (pollTimer) clearInterval(pollTimer);
    if (heartbeatTimer) clearInterval(heartbeatTimer);
    pollTimer = null;
    heartbeatTimer = null;
  }

  function startHostLoops() {
    stopTimers();
    heartbeatTimer = setInterval(pushHostSync, 2000);
  }

  function startViewerLoops() {
    stopTimers();
    pollPartyState();
    pollTimer = setInterval(pollPartyState, 1200);
  }

  function attachHostListeners() {
    ['play', 'pause', 'seeked'].forEach((ev) => {
      video.addEventListener(ev, () => {
        if (activeCode && hostToken) pushHostSync();
      });
    });
  }

  async function enterParty(code) {
    showError('');
    const normalized = code.trim().toUpperCase();
    if (!normalized) return;

    const storedHostToken = sessionStorage.getItem(`ariseflix_party_host_${normalized}`);
    if (storedHostToken) {
      hostToken = storedHostToken;
      setPartyUI(normalized, true, 1);
      startHostLoops();
      pushHostSync();
      return;
    }

    // Verify room exists as viewer
    const res = await fetch(
      `/api/party/${normalized}?client_id=${encodeURIComponent(clientId)}`
    );
    if (!res.ok) {
      showError('Watch Party code not found.');
      return;
    }
    const data = await res.json();
    if (data.movie_id && data.movie_id !== movieId) {
      window.location.href = `/watch/${data.movie_id}?party=${normalized}`;
      return;
    }

    const url = new URL(window.location.href);
    url.searchParams.set('party', normalized);
    window.history.replaceState({}, '', url.toString());

    setPartyUI(normalized, false, data.viewer_count);
    applyRemoteState(data);
    startViewerLoops();
  }

  if (startBtn) {
    startBtn.addEventListener('click', async () => {
      showError('');
      startBtn.disabled = true;
      try {
        const res = await fetch('/api/party/create', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            movie_id: movieId,
            position_seconds: video.currentTime || 0,
            is_playing: !video.paused,
            client_id: clientId,
          }),
        });
        if (!res.ok) {
          showError('Could not start Watch Party.');
          return;
        }
        const data = await res.json();
        hostToken = data.host_token;
        sessionStorage.setItem(`ariseflix_party_host_${data.code}`, data.host_token);

        const url = new URL(window.location.href);
        url.searchParams.set('party', data.code);
        window.history.replaceState({}, '', url.toString());

        setPartyUI(data.code, true, data.viewer_count);
        startHostLoops();
      } finally {
        startBtn.disabled = false;
      }
    });
  }

  if (joinForm) {
    joinForm.addEventListener('submit', (e) => {
      e.preventDefault();
      enterParty(joinInput.value);
    });
  }

  if (copyBtn) {
    copyBtn.addEventListener('click', async () => {
      if (!activeCode) return;
      const inviteUrl = `${window.location.origin}/watch/${movieId}?party=${activeCode}`;
      try {
        await navigator.clipboard.writeText(inviteUrl);
        const span = copyBtn.querySelector('span');
        if (span) {
          span.textContent = 'Copied';
          setTimeout(() => (span.textContent = 'Copy Invite Link'), 1500);
        }
      } catch {
        window.prompt('Share this Watch Party link:', inviteUrl);
      }
    });
  }

  if (leaveBtn) {
    leaveBtn.addEventListener('click', async () => {
      if (activeCode) {
        await fetch(`/api/party/${activeCode}/leave`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ client_id: clientId }),
        });
      }
      stopTimers();
      hostToken = null;
      const url = new URL(window.location.href);
      url.searchParams.delete('party');
      window.history.replaceState({}, '', url.toString());
      setPartyUI(null, false, 0);
    });
  }

  if (unlockBtn) {
    unlockBtn.addEventListener('click', async () => {
      unlockBtn.classList.add('hidden');
      if (lastState && Number.isFinite(lastState.position_seconds)) {
        video.currentTime = lastState.position_seconds;
      }
      try {
        await video.play();
      } catch {
        // ignore
      }
    });
  }

  attachHostListeners();

  const initialParty = new URLSearchParams(window.location.search).get('party');
  if (initialParty) {
    enterParty(initialParty);
  }
})();
