// Sticky header darken on scroll (matching Netflix 400ms scrim transition)
const header = document.getElementById('site-header');
if (header) {
  const onScroll = () => header.classList.toggle('scrolled', window.scrollY > 20);
  window.addEventListener('scroll', onScroll, { passive: true });
  onScroll();
}

// Highlight active nav pill
const path = window.location.pathname;
document.querySelectorAll('.nflx-nav-pill[data-nav]').forEach((el) => {
  const target = el.getAttribute('data-nav');
  if (target === '/' ? path === '/' : path.startsWith(target)) {
    el.classList.add('active');
  }
});

// Header expandable search bar
const searchWrap = document.getElementById('header-search-form');
const searchToggle = document.getElementById('header-search-toggle');
const headerSearchInput = document.getElementById('header-search-input');

if (searchToggle && searchWrap && headerSearchInput) {
  searchToggle.addEventListener('click', () => {
    searchWrap.classList.toggle('open');
    if (searchWrap.classList.contains('open')) {
      headerSearchInput.focus();
    }
  });

  searchWrap.addEventListener('submit', (e) => {
    e.preventDefault();
    const q = headerSearchInput.value.trim();
    window.location.href = q ? `/movies?q=${encodeURIComponent(q)}` : '/movies';
  });
}

// Horizontal carousel left/right chevron controls
document.querySelectorAll('.nflx-carousel-wrap').forEach((wrap) => {
  const track = wrap.querySelector('.nflx-row-track');
  const left = wrap.querySelector('.nflx-chev.left');
  const right = wrap.querySelector('.nflx-chev.right');
  if (!track) return;

  left?.addEventListener('click', () => {
    track.scrollBy({ left: -Math.max(480, track.clientWidth * 0.75), behavior: 'smooth' });
  });
  right?.addEventListener('click', () => {
    track.scrollBy({ left: Math.max(480, track.clientWidth * 0.75), behavior: 'smooth' });
  });
});

// Live search on /movies page
const searchInput = document.getElementById('movie-search-input');
const moviesGrid = document.getElementById('movies-grid');

async function runCatalogSearch(query) {
  if (!moviesGrid) return;
  const q = encodeURIComponent(query.trim());
  const res = await fetch(`/api/movies/search?q=${q}`);
  if (!res.ok) return;
  const data = await res.json();
  const movies = data.movies || [];
  if (!movies.length) {
    moviesGrid.innerHTML = `
      <div class="empty-catalog-state">
        <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
        <p>No published movies match your search.</p>
        <button type="button" class="nflx-btn-info" onclick="document.getElementById('movie-search-input').value='';document.getElementById('movie-search-input').dispatchEvent(new Event('input'))">Reset Search</button>
      </div>`;
    return;
  }
  moviesGrid.innerHTML = movies
    .map(
      (m) => `
      <a href="/movies/${m.id}" class="nflx-card-16x9 grid-card">
        <img src="${m.poster || '/images/arise-banner.jpg'}" alt="${m.title}" loading="lazy" />
        <span class="card-ribbon">A</span>
        <div class="card-hover-overlay visible-title">
          <div class="card-hover-title">${m.title}</div>
          <div class="card-hover-meta">${m.category} • ${m.release_year || ''}</div>
        </div>
      </a>`
    )
    .join('');
}

if (searchInput && moviesGrid) {
  const initialQ = new URLSearchParams(window.location.search).get('q');
  if (initialQ) {
    searchInput.value = initialQ;
    runCatalogSearch(initialQ);
  }

  let timer;
  searchInput.addEventListener('input', () => {
    clearTimeout(timer);
    timer = setTimeout(() => runCatalogSearch(searchInput.value), 220);
  });
}
