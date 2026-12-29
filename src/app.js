(() => {
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;
  const emit = tauri?.event?.emit;

  const audio = document.getElementById("audioEl");

  const state = {
    view: "home",
    activePlaylistId: null,
    selectedArtist: null,
    selectedAlbum: null,
    homeFeed: null,
    homeLoading: false,
    library: {
      liked_songs: [],
      recently_added: [],
      playlists: [],
      settings: {
        volume: 0.72,
        muted: false,
        autoplay_radio: true,
        overlay_enabled: true,
        overlay_lyrics: true,
        overlay_click_through: true,
        topmost_guard_enabled: true,
        topmost_guard_ms: 1500,
        overlay_opacity: 0.94,
        audio_quality: "best",
        profile_name: "Local Listener",
        check_updates_on_start: true,
        custom_ytdlp_path: "",
      },
      last_query: "",
    },
    ytdlpStatus: { installed: false, path: null, version: null, source: "missing" },
    appInfo: { name: "YTBG Player", version: "0.1.0", repo: "https://github.com/aril100707-sudo/apk_dekstop", appdata_path: "" },
    updateInfo: null,
    searchResults: null,
    searching: false,
    queue: [],
    queueIndex: -1,
    playedIds: new Set(),
    shuffle: false,
    repeat: "off", // off | all | one
    currentTrack: null,
    isPlaying: false,
    isLoadingTrack: false,
    lyrics: null,
    activeLyricIdx: -1,
    drawerOpen: false,
    drawerTab: "lyrics",
    radioFetching: false,
    lastSeedKeyword: "",
    seeking: false,
    lastEmitTs: 0,
    playSeq: 0,
    lastEngine: "",
    retriedTrackIds: new Set(),
  };

  // DOM refs
  const els = {
    contentScroll: document.getElementById("contentScroll"),
    sidebarPlaylists: document.getElementById("sidebarPlaylists"),
    likedCount: document.getElementById("likedCount"),
    profileAvatar: document.getElementById("profileAvatar"),
    profileName: document.getElementById("profileName"),
    ytdlpMiniStatus: document.getElementById("ytdlpMiniStatus"),
    searchForm: document.getElementById("searchForm"),
    searchInput: document.getElementById("searchInput"),
    searchKindBadge: document.getElementById("searchKindBadge"),
    searchClearBtn: document.getElementById("searchClearBtn"),
    searchSubmitBtn: document.getElementById("searchSubmitBtn"),
    btnRadioBadge: document.getElementById("btnRadioBadge"),
    btnIslandBadge: document.getElementById("btnIslandBadge"),
    railToggleOverlay: document.getElementById("railToggleOverlay"),
    railToggleLyrics: document.getElementById("railToggleLyrics"),
    updateBanner: document.getElementById("updateBanner"),
    updateTitle: document.getElementById("updateTitle"),
    updateDesc: document.getElementById("updateDesc"),
    btnOpenRelease: document.getElementById("btnOpenRelease"),
    btnDismissUpdate: document.getElementById("btnDismissUpdate"),
    ytdlpBanner: document.getElementById("ytdlpBanner"),
    btnDownloadYtdlp: document.getElementById("btnDownloadYtdlp"),
    btnRecheckYtdlp: document.getElementById("btnRecheckYtdlp"),
    sideDrawer: document.getElementById("sideDrawer"),
    drawerBody: document.getElementById("drawerBody"),
    btnCloseDrawer: document.getElementById("btnCloseDrawer"),
    nowThumb: document.getElementById("nowThumb"),
    nowTitle: document.getElementById("nowTitle"),
    nowArtist: document.getElementById("nowArtist"),
    btnLikeCurrent: document.getElementById("btnLikeCurrent"),
    btnShuffle: document.getElementById("btnShuffle"),
    btnPrev: document.getElementById("btnPrev"),
    btnPlayPause: document.getElementById("btnPlayPause"),
    playPauseIcon: document.getElementById("playPauseIcon"),
    btnNext: document.getElementById("btnNext"),
    btnRepeat: document.getElementById("btnRepeat"),
    currentTimeLabel: document.getElementById("currentTimeLabel"),
    durationLabel: document.getElementById("durationLabel"),
    seekSlider: document.getElementById("seekSlider"),
    btnMute: document.getElementById("btnMute"),
    volumeIcon: document.getElementById("volumeIcon"),
    volumeSlider: document.getElementById("volumeSlider"),
    btnDrawerLyrics: document.getElementById("btnDrawerLyrics"),
    btnDrawerQueue: document.getElementById("btnDrawerQueue"),
    btnNewPlaylistSidebar: document.getElementById("btnNewPlaylistSidebar"),
    btnLogout: document.getElementById("btnLogout"),
    modalBackdrop: document.getElementById("modalBackdrop"),
    modalTitle: document.getElementById("modalTitle"),
    modalContent: document.getElementById("modalContent"),
    modalCloseBtn: document.getElementById("modalCloseBtn"),
    toastStack: document.getElementById("toastStack"),
  };

  const QUICK_SEEDS = [
    "Hindia",
    ".Feast",
    "Reality Club",
    "Nadin Amizah",
    "Lomba Sihir",
    "Tulus",
    "Bernadya",
    "Lo-Fi Beats",
  ];

  // Helpers
  function escapeHtml(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function formatTime(sec) {
    if (!Number.isFinite(sec) || sec <= 0) return "0:00";
    const s = Math.floor(sec);
    const m = Math.floor(s / 60);
    const r = s % 60;
    return `${m}:${String(r).padStart(2, "0")}`;
  }

  function isLiked(id) {
    return state.library.liked_songs.some((t) => t.id === id);
  }

  function toast(msg, kind = "") {
    const el = document.createElement("div");
    el.className = `toast ${kind}`;
    el.textContent = msg;
    els.toastStack.appendChild(el);
    setTimeout(() => el.remove(), 3400);
  }

  function setSliderProgress(input, pct) {
    const clamped = Math.max(0, Math.min(100, pct || 0));
    input.style.setProperty("--progress", `${clamped}%`);
  }

  function detectInputBadge(raw) {
    const v = raw.trim().toLowerCase();
    if (!v) return null;
    if (v.includes("open.spotify.com/") || v.startsWith("spotify:")) {
      return { text: "Spotify Link", cls: "" };
    }
    if (v.includes("music.youtube.com/")) {
      return { text: "YT Music", cls: "youtube" };
    }
    if (v.includes("youtube.com/") || v.includes("youtu.be/")) {
      return { text: "YouTube Link", cls: "youtube" };
    }
    return null;
  }

  async function callCmd(name, args = {}) {
    if (!invoke) {
      throw new Error("Tauri API tidak tersedia (jalankan di dalam aplikasi desktop YTBG Player).");
    }
    return invoke(name, args);
  }

  function syncPlayerEvent(force = false) {
    const now = performance.now();
    if (!force && now - state.lastEmitTs < 220) return;
    state.lastEmitTs = now;
    if (!emit) return;
    const duration = audio.duration || state.currentTrack?.duration || 0;
    const position = audio.currentTime || 0;
    emit("player://state", {
      track: state.currentTrack,
      playing: state.isPlaying,
      loading: state.isLoadingTrack,
      position,
      duration,
      volume: state.library.settings.volume,
      muted: state.library.settings.muted,
      overlay_lyrics: state.library.settings.overlay_lyrics,
      overlay_opacity: state.library.settings.overlay_opacity,
      lyric: getCurrentLyricText(position),
      next_lyric: getNextLyricText(position),
      has_synced: Boolean(state.lyrics?.synced?.length),
    });
  }

  function getCurrentLyricIndex(pos) {
    const lines = state.lyrics?.synced;
    if (!lines || !lines.length) return -1;
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].time <= pos + 0.18) idx = i;
      else break;
    }
    return idx;
  }

  function getCurrentLyricText(pos) {
    if (!state.currentTrack) return "";
    if (!state.library.settings.overlay_lyrics) return state.currentTrack.title;
    const idx = getCurrentLyricIndex(pos);
    if (idx >= 0) return state.lyrics.synced[idx].text;
    if (state.lyrics?.instrumental) return "♪ Instrumental";
    return state.currentTrack.title;
  }

  function getNextLyricText(pos) {
    if (!state.currentTrack) return "";
    if (!state.library.settings.overlay_lyrics) return state.currentTrack.artist;
    const idx = getCurrentLyricIndex(pos);
    if (idx >= 0 && state.lyrics.synced[idx + 1]) {
      return state.lyrics.synced[idx + 1].text;
    }
    return state.currentTrack.artist;
  }

  // Modal Helpers
  function openModal(title, html, onMount) {
    els.modalTitle.textContent = title;
    els.modalContent.innerHTML = html;
    els.modalBackdrop.classList.remove("hidden");
    if (onMount) onMount(els.modalContent);
  }

  function closeModal() {
    els.modalBackdrop.classList.add("hidden");
    els.modalContent.innerHTML = "";
  }

  els.modalCloseBtn.addEventListener("click", closeModal);
  els.modalBackdrop.addEventListener("click", (e) => {
    if (e.target === els.modalBackdrop) closeModal();
  });

  // UI Sync Helpers
  function updateHeaderIndicators() {
    const s = state.library.settings;
    els.btnRadioBadge.classList.toggle("active", Boolean(s.autoplay_radio));
    els.btnIslandBadge.classList.toggle("active", Boolean(s.overlay_enabled));
    els.railToggleOverlay.classList.toggle("active", Boolean(s.overlay_enabled));
    els.railToggleLyrics.classList.toggle("active", state.drawerOpen && state.drawerTab === "lyrics");
    els.profileName.textContent = s.profile_name || "Local Listener";
    els.profileAvatar.textContent = (s.profile_name || "L").charAt(0).toUpperCase();
    els.likedCount.textContent = String(state.library.liked_songs.length);
  }

  function updateVolumeUI() {
    const s = state.library.settings;
    const effective = s.muted ? 0 : s.volume;
    audio.volume = Math.max(0, Math.min(1, s.volume));
    audio.muted = Boolean(s.muted);
    els.volumeSlider.value = String(effective);
    setSliderProgress(els.volumeSlider, effective * 100);
    if (s.muted || s.volume <= 0.01) {
      els.volumeIcon.innerHTML = `<path d="M11 5 6 9H3v6h3l5 4z"/><path d="m22 9-6 6M16 9l6 6"/>`;
    } else if (s.volume < 0.5) {
      els.volumeIcon.innerHTML = `<path d="M11 5 6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/>`;
    } else {
      els.volumeIcon.innerHTML = `<path d="M11 5 6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M19 5a9.5 9.5 0 0 1 0 14"/>`;
    }
  }

  function updateTransportUI() {
    if (state.isLoadingTrack) {
      els.playPauseIcon.innerHTML = `<circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="2.4" stroke-dasharray="32 18"/>`;
    } else if (state.isPlaying) {
      els.playPauseIcon.innerHTML = `<rect x="6.5" y="5" width="4" height="14" rx="1"/><rect x="13.5" y="5" width="4" height="14" rx="1"/>`;
    } else {
      els.playPauseIcon.innerHTML = `<path d="M7 5v14l11-7z"/>`;
    }
    els.btnShuffle.classList.toggle("active", state.shuffle);
    els.btnRepeat.classList.toggle("active", state.repeat !== "off");
    els.btnRepeat.title =
      state.repeat === "one" ? "Repeat: One" : state.repeat === "all" ? "Repeat: All" : "Repeat: Off";

    if (state.currentTrack) {
      els.nowTitle.textContent = state.currentTrack.title;
      els.nowArtist.textContent = state.currentTrack.artist;
      els.btnLikeCurrent.disabled = false;
      const liked = isLiked(state.currentTrack.id);
      els.btnLikeCurrent.classList.toggle("active", liked);
      els.btnLikeCurrent.innerHTML = liked
        ? `<svg viewBox="0 0 24 24" width="17" height="17" fill="currentColor"><path d="M12 20.5s-7.5-4.7-9.2-9C1.4 8 3.6 4.5 7.4 4.5c2 0 3.6 1 4.6 2.5 1-1.5 2.6-2.5 4.6-2.5 3.8 0 6 3.5 4.6 7-1.7 4.3-9.2 9-9.2 9Z"/></svg>`
        : `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M12 20.5s-7.5-4.7-9.2-9C1.4 8 3.6 4.5 7.4 4.5c2 0 3.6 1 4.6 2.5 1-1.5 2.6-2.5 4.6-2.5 3.8 0 6 3.5 4.6 7-1.7 4.3-9.2 9-9.2 9Z"/></svg>`;
      els.nowThumb.innerHTML = state.currentTrack.thumbnail
        ? `<img src="${escapeHtml(state.currentTrack.thumbnail)}" alt="" />`
        : `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>`;
    } else {
      els.btnLikeCurrent.disabled = true;
    }

    // Highlight active row in table without full re-render
    document.querySelectorAll(".track-row").forEach((row) => {
      const id = row.dataset.trackId;
      const active = state.currentTrack && id === state.currentTrack.id;
      row.classList.toggle("active", Boolean(active));
      const idxCell = row.querySelector(".col-idx");
      if (idxCell) {
        if (active) {
          idxCell.innerHTML = `<span class="eq-bars ${state.isPlaying ? "" : "paused"}"><i></i><i></i><i></i></span>`;
        } else {
          idxCell.textContent = idxCell.dataset.num || "";
        }
      }
    });
  }

  function renderSidebarPlaylists() {
    els.sidebarPlaylists.innerHTML = state.library.playlists
      .map(
        (pl) => `
      <button class="nav-item ${state.view === "playlist" && state.activePlaylistId === pl.id ? "active" : ""}" data-playlist-id="${escapeHtml(pl.id)}">
        <span class="pl-dot"></span>
        <span>${escapeHtml(pl.name)}</span>
        <span class="nav-count">${pl.tracks.length}</span>
      </button>
    `
      )
      .join("");

    els.sidebarPlaylists.querySelectorAll("[data-playlist-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.view = "playlist";
        state.activePlaylistId = btn.dataset.playlistId;
        renderAll();
      });
    });
  }

  function updateActiveNav() {
    document.querySelectorAll("[data-view]").forEach((btn) => {
      const match = btn.dataset.view === state.view;
      btn.classList.toggle("active", match);
    });
    renderSidebarPlaylists();
  }

  // Rendering Views
  function renderTrackTable(tracks, opts = {}) {
    if (!tracks.length) {
      return `
        <div class="empty-state">
          <h4>${escapeHtml(opts.emptyTitle || "Belum ada lagu di sini")}</h4>
          <p>${escapeHtml(opts.emptyDesc || "Gunakan kolom pencarian di atas untuk mencari lagu, artis, atau tempel tautan YouTube / Spotify.")}</p>
          <div class="seed-chips">
            ${QUICK_SEEDS.map((s) => `<button class="seed-chip" data-seed="${escapeHtml(s)}">${escapeHtml(s)}</button>`).join("")}
          </div>
        </div>
      `;
    }

    const rows = tracks
      .map((t, i) => {
        const active = state.currentTrack && state.currentTrack.id === t.id;
        const liked = isLiked(t.id);
        const sourceTag =
          t.source === "spotify"
            ? "Spotify Match"
            : t.source === "radio"
            ? "Radio Mix"
            : t.source === "catalog"
            ? "HD Catalog"
            : "YouTube Audio";
        return `
          <tr class="track-row ${active ? "active" : ""}" data-track-id="${escapeHtml(t.id)}" data-idx="${i}">
            <td class="col-idx" data-num="${i + 1}">
              ${
                active
                  ? `<span class="eq-bars ${state.isPlaying ? "" : "paused"}"><i></i><i></i><i></i></span>`
                  : i + 1
              }
            </td>
            <td class="col-title">
              <div class="track-cell-title">
                <div class="row-thumb">
                  ${
                    t.thumbnail
                      ? `<img src="${escapeHtml(t.thumbnail)}" loading="lazy" alt="" />`
                      : `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M9 18V5l12-2v13"/></svg>`
                  }
                </div>
                <div class="row-text">
                  <div class="row-name">${escapeHtml(t.title)}</div>
                  <div class="row-badge">${escapeHtml(sourceTag)}</div>
                </div>
              </div>
            </td>
            <td class="col-artist"><div class="ellipsis">${escapeHtml(t.artist)}</div></td>
            <td class="col-album"><div class="ellipsis">${escapeHtml(t.album || "Single")}</div></td>
            <td class="col-dur">${formatTime(t.duration)}</td>
            <td class="col-act">
              <div class="row-actions">
                <button class="row-icon-btn ${liked ? "liked" : ""}" data-row-action="like" data-idx="${i}" title="Sukai">
                  <svg viewBox="0 0 24 24" width="15" height="15" fill="${liked ? "currentColor" : "none"}" stroke="currentColor" stroke-width="2"><path d="M12 20.5s-7.5-4.7-9.2-9C1.4 8 3.6 4.5 7.4 4.5c2 0 3.6 1 4.6 2.5 1-1.5 2.6-2.5 4.6-2.5 3.8 0 6 3.5 4.6 7-1.7 4.3-9.2 9-9.2 9Z"/></svg>
                </button>
                <button class="row-icon-btn" data-row-action="${opts.playlistId ? "remove_pl" : "add_pl"}" data-idx="${i}" title="${opts.playlistId ? "Hapus dari Playlist" : "Tambah ke Playlist"}">
                  ${
                    opts.playlistId
                      ? `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14"/></svg>`
                      : `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 5v14M5 12h14"/></svg>`
                  }
                </button>
              </div>
            </td>
          </tr>
        `;
      })
      .join("");

    return `
      <div class="table-wrap">
        <table class="track-table">
          <thead>
            <tr>
              <th class="col-idx">#</th>
              <th class="col-title">Judul</th>
              <th class="col-artist">Artis / Status</th>
              <th class="col-album">Album</th>
              <th class="col-dur">Durasi</th>
              <th class="col-act"></th>
            </tr>
          </thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
    `;
  }

  function bindTrackTableEvents(container, tracks, opts = {}) {
    container.querySelectorAll("[data-seed]").forEach((btn) => {
      btn.addEventListener("click", () => {
        els.searchInput.value = btn.dataset.seed;
        handleSearch(btn.dataset.seed);
      });
    });

    container.querySelectorAll(".track-row").forEach((row) => {
      row.addEventListener("mouseenter", () => {
        const idx = Number(row.dataset.idx);
        const track = tracks[idx];
        if (track) scheduleHoverPrefetch(track);
      });
      row.addEventListener("click", (e) => {
        const actionBtn = e.target.closest("[data-row-action]");
        if (actionBtn) {
          e.stopPropagation();
          const idx = Number(actionBtn.dataset.idx);
          const track = tracks[idx];
          if (!track) return;
          if (actionBtn.dataset.rowAction === "like") {
            toggleLike(track);
          } else if (actionBtn.dataset.rowAction === "add_pl") {
            openAddToPlaylistModal(track);
          } else if (actionBtn.dataset.rowAction === "remove_pl" && opts.playlistId) {
            removeTrackFromPlaylist(opts.playlistId, track.id);
          }
          return;
        }
        const idx = Number(row.dataset.idx);
        playQueueFromList(tracks, idx, opts.seedKeyword || tracks[idx]?.artist || "");
      });
    });
  }

  function renderHero({ eyebrow, title, sub, thumb, tracks, seedKeyword, extraButtons = "" }) {
    const imgHtml = thumb
      ? `<img src="${escapeHtml(thumb)}" alt="" />`
      : `<svg viewBox="0 0 24 24" width="38" height="38" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="3" y="8" width="18" height="8" rx="4"/><path d="M8 12h.01M11 12h5"/></svg>`;
    return `
      <section class="hero-banner">
        <div class="hero-art">${imgHtml}</div>
        <div class="hero-info">
          <div class="hero-eyebrow">${escapeHtml(eyebrow)}</div>
          <h1 class="hero-title">${escapeHtml(title)}</h1>
          <div class="hero-sub">${escapeHtml(sub)}</div>
          <div class="hero-actions">
            ${
              tracks && tracks.length
                ? `<button class="btn-hero-play" id="heroPlayAllBtn">
                    <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><path d="M7 5v14l11-7z"/></svg>
                    <span>Putar Semua</span>
                  </button>
                  <button class="btn-sm btn-secondary" id="heroRadioBtn">Mulai Radio</button>`
                : ""
            }
            ${extraButtons}
          </div>
        </div>
      </section>
    `;
  }

  function groupBy(tracks, keyFn) {
    const map = new Map();
    for (const t of tracks) {
      const k = (keyFn(t) || "Unknown").trim();
      if (!map.has(k)) map.set(k, []);
      map.get(k).push(t);
    }
    return [...map.entries()].sort((a, b) => b[1].length - a[1].length);
  }

  function allKnownTracks() {
    const seen = new Set();
    const out = [];
    const sources = [
      ...state.library.recently_added,
      ...state.library.liked_songs,
      ...state.library.playlists.flatMap((p) => p.tracks),
      ...(state.searchResults?.tracks || []),
    ];
    for (const t of sources) {
      if (!seen.has(t.id)) {
        seen.add(t.id);
        out.push(t);
      }
    }
    return out;
  }

  function getGreeting() {
    const h = new Date().getHours();
    if (h < 11) return "Selamat pagi";
    if (h < 15) return "Selamat siang";
    if (h < 18) return "Selamat sore";
    return "Selamat malam";
  }

  let hoverPrefetchTimer = null;
  function prefetchTrack(track) {
    if (!track || !track.id || !invoke) return;
    callCmd("prefetch_track", {
      trackId: track.id,
      title: track.title || "",
      artist: track.artist || "",
      sourceUrl: track.source_url || "",
    }).catch(() => {});
  }

  function scheduleHoverPrefetch(track) {
    clearTimeout(hoverPrefetchTimer);
    hoverPrefetchTimer = setTimeout(() => prefetchTrack(track), 160);
  }

  async function loadHomeFeed(forceRefresh = false) {
    if (state.homeLoading) return;
    state.homeLoading = true;
    if (state.view === "home") renderView();
    try {
      const feed = await callCmd("get_home_feed", { forceRefresh });
      state.homeFeed = feed;
      state.homeLoading = false;
      if (state.view === "home") renderView();

      // Silently pre-warm top 3 recommendations so first click plays nearly instantaneously
      const warm = (feed?.quick_picks || []).slice(0, 3);
      warm.forEach((t, idx) => setTimeout(() => prefetchTrack(t), 400 + idx * 700));
    } catch (_) {
      state.homeLoading = false;
      if (state.view === "home") renderView();
    }
  }

  function renderHomeView(c) {
    const greeting = getGreeting();
    if (state.homeLoading && !state.homeFeed) {
      c.innerHTML = `
        <div class="home-header">
          <div>
            <h1 class="home-greeting">${escapeHtml(greeting)}</h1>
            <div class="home-sub">Memuat rekomendasi lagu real-time…</div>
          </div>
        </div>
        <div class="quick-grid">
          ${Array.from({ length: 6 }).map(() => `<div class="skeleton skel-quick"></div>`).join("")}
        </div>
        <div class="shelf-section">
          <div class="shelf-title">Trending di Indonesia</div>
          <div class="shelf-scroll">
            ${Array.from({ length: 6 }).map(() => `<div class="skeleton skel-card"></div>`).join("")}
          </div>
        </div>
      `;
      return;
    }

    const feed = state.homeFeed;
    const recent = state.library.recently_added || [];
    const quick = feed?.quick_picks?.length ? feed.quick_picks : recent.slice(0, 6);
    const sections = [];

    if (recent.length) {
      sections.push({
        id: "home_recent",
        title: "Lanjut Dengarkan",
        subtitle: "Baru saja kamu putar",
        tracks: recent.slice(0, 12),
      });
    }
    if (feed?.sections?.length) {
      sections.push(...feed.sections);
    }

    const playSvg = `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M7 5v14l11-7z"/></svg>`;
    const pauseSvg = `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><rect x="6.5" y="5" width="4" height="14" rx="1"/><rect x="13.5" y="5" width="4" height="14" rx="1"/></svg>`;

    c.innerHTML = `
      <div class="home-header">
        <div>
          <h1 class="home-greeting">${escapeHtml(greeting)}</h1>
          <div class="home-sub">Rekomendasi instan tanpa perlu mencari · Klik lagu untuk langsung memutar</div>
        </div>
        <button class="btn-sm btn-secondary" id="btnRefreshHome" title="Segarkan Rekomendasi">↻ Segarkan</button>
      </div>

      ${
        quick.length
          ? `<div class="quick-grid">
              ${quick
                .map((t, i) => {
                  const active = state.currentTrack && state.currentTrack.id === t.id;
                  return `
                    <div class="quick-card ${active ? "active" : ""}" data-qp-idx="${i}">
                      <div class="quick-cover">${t.thumbnail ? `<img src="${escapeHtml(t.thumbnail)}" loading="lazy" alt=""/>` : "♫"}</div>
                      <div class="quick-meta">
                        <div class="quick-title">${escapeHtml(t.title)}</div>
                        <div class="quick-artist">${escapeHtml(t.artist)}</div>
                      </div>
                      <button class="hover-play-fab" aria-label="Putar">${active && state.isPlaying ? pauseSvg : playSvg}</button>
                    </div>
                  `;
                })
                .join("")}
            </div>`
          : ""
      }

      ${
        sections.length
          ? sections
              .map(
                (sec, sIdx) => `
              <section class="shelf-section">
                <div class="shelf-header">
                  <div>
                    <div class="shelf-title">${escapeHtml(sec.title)}</div>
                    <div class="shelf-sub">${escapeHtml(sec.subtitle || "")}</div>
                  </div>
                  <button class="btn-sm btn-ghost" data-play-shelf="${sIdx}">Putar Semua</button>
                </div>
                <div class="shelf-scroll">
                  ${sec.tracks
                    .map((t, tIdx) => {
                      const active = state.currentTrack && state.currentTrack.id === t.id;
                      return `
                        <div class="rec-card ${active ? "active" : ""}" data-sidx="${sIdx}" data-tidx="${tIdx}">
                          <div class="rec-cover-wrap">
                            ${t.thumbnail ? `<img src="${escapeHtml(t.thumbnail)}" loading="lazy" alt=""/>` : escapeHtml((t.title || "♪").charAt(0))}
                            <button class="rec-play-btn" aria-label="Putar">${active && state.isPlaying ? pauseSvg : playSvg}</button>
                          </div>
                          <div class="rec-title">${escapeHtml(t.title)}</div>
                          <div class="rec-artist">${escapeHtml(t.artist)}</div>
                        </div>
                      `;
                    })
                    .join("")}
                </div>
              </section>
            `
              )
              .join("")
          : `<div class="empty-state">
              <h4>Rekomendasi belum tersedia</h4>
              <p>Periksa koneksi internet Anda lalu klik Segarkan, atau cari lagu lewat kolom pencarian di atas.</p>
              <div class="seed-chips">
                ${QUICK_SEEDS.map((s) => `<button class="seed-chip" data-seed="${escapeHtml(s)}">${escapeHtml(s)}</button>`).join("")}
              </div>
            </div>`
      }

      ${feed?.source_note ? `<div class="home-foot-note">${escapeHtml(feed.source_note)}</div>` : ""}
    `;

    c.querySelector("#btnRefreshHome")?.addEventListener("click", () => {
      loadHomeFeed(true);
      toast("Menyegarkan rekomendasi…");
    });

    c.querySelectorAll("[data-seed]").forEach((btn) => {
      btn.addEventListener("click", () => {
        els.searchInput.value = btn.dataset.seed;
        handleSearch(btn.dataset.seed);
      });
    });

    c.querySelectorAll("[data-qp-idx]").forEach((card) => {
      const idx = Number(card.dataset.qpIdx);
      const track = quick[idx];
      card.addEventListener("mouseenter", () => scheduleHoverPrefetch(track));
      card.addEventListener("click", () => playQueueFromList(quick, idx, track?.artist || ""));
    });

    c.querySelectorAll("[data-play-shelf]").forEach((btn) => {
      const sIdx = Number(btn.dataset.playShelf);
      const sec = sections[sIdx];
      btn.addEventListener("click", () => {
        if (sec?.tracks?.length) playQueueFromList(sec.tracks, 0, sec.tracks[0]?.artist || sec.title);
      });
    });

    c.querySelectorAll("[data-sidx]").forEach((card) => {
      const sIdx = Number(card.dataset.sidx);
      const tIdx = Number(card.dataset.tidx);
      const sec = sections[sIdx];
      const track = sec?.tracks?.[tIdx];
      card.addEventListener("mouseenter", () => scheduleHoverPrefetch(track));
      card.addEventListener("click", () => {
        if (sec?.tracks?.length) playQueueFromList(sec.tracks, tIdx, track?.artist || sec.title);
      });
    });
  }

  function renderView() {
    const c = els.contentScroll;
    if (state.searching) {
      c.innerHTML = `
        <div class="empty-state">
          <h4>Mencari lagu…</h4>
          <p>Mengambil katalog cepat & mencocokkan audio terbaik.</p>
        </div>
      `;
      return;
    }

    if (state.view === "home") {
      renderHomeView(c);
      return;
    }

    if (state.view === "search" && state.searchResults) {
      const sr = state.searchResults;
      const thumb = sr.tracks[0]?.thumbnail || state.currentTrack?.thumbnail || "";
      c.innerHTML =
        renderHero({
          eyebrow: sr.kind.startsWith("spotify") ? "Spotify Bridge" : "Hasil Pencarian",
          title: sr.label,
          sub: `${sr.tracks.length} lagu audio siap diputar · Autoplay Radio ${state.library.settings.autoplay_radio ? "Aktif" : "Nonaktif"}`,
          thumb,
          tracks: sr.tracks,
          seedKeyword: sr.query,
        }) +
        renderTrackTable(sr.tracks, {
          seedKeyword: sr.query,
          emptyTitle: "Tidak ada hasil ditemukan",
          emptyDesc: "Coba kata kunci lain atau periksa tautan YouTube / Spotify Anda.",
        });
      bindHeroActions(sr.tracks, sr.query);
      bindTrackTableEvents(c, sr.tracks, { seedKeyword: sr.query });
      return;
    }

    if (state.view === "recently_added") {
      const tracks = state.library.recently_added;
      const thumb = state.currentTrack?.thumbnail || tracks[0]?.thumbnail || "";
      c.innerHTML =
        renderHero({
          eyebrow: "Recently Added",
          title: state.currentTrack ? state.currentTrack.title : "YTBG Player",
          sub: state.currentTrack
            ? `${state.currentTrack.artist} · Mode Audio-Only Ringan`
            : `${tracks.length} riwayat lagu lokal · Tempel link YouTube / YT Music / Spotify untuk mulai.`,
          thumb,
          tracks,
          seedKeyword: tracks[0]?.artist || "Hindia",
          extraButtons: `<button class="btn-sm btn-secondary" id="heroQuickHindia">Putar Radio Hindia</button>`,
        }) +
        `<div class="seed-chips">${QUICK_SEEDS.map((s) => `<button class="seed-chip" data-seed="${escapeHtml(s)}">${escapeHtml(s)}</button>`).join("")}</div>` +
        renderTrackTable(tracks, {
          emptyTitle: "Riwayat masih kosong",
          emptyDesc: "Cari lagu atau klik salah satu chip artis di atas untuk mulai memutar audio.",
        });
      bindHeroActions(tracks, tracks[0]?.artist || "");
      c.querySelector("#heroQuickHindia")?.addEventListener("click", () => {
        els.searchInput.value = "Hindia";
        handleSearch("Hindia", true);
      });
      bindTrackTableEvents(c, tracks);
      return;
    }

    if (state.view === "liked") {
      const tracks = state.library.liked_songs;
      c.innerHTML =
        renderHero({
          eyebrow: "Koleksi Favorit",
          title: "Liked Songs",
          sub: `${tracks.length} lagu disimpan lokal di AppData JSON.`,
          thumb: tracks[0]?.thumbnail || "",
          tracks,
        }) + renderTrackTable(tracks, { emptyTitle: "Belum ada Liked Songs", emptyDesc: "Klik ikon hati pada lagu mana pun untuk menyimpannya di sini." });
      bindHeroActions(tracks, tracks[0]?.artist || "");
      bindTrackTableEvents(c, tracks);
      return;
    }

    if (state.view === "artists") {
      const all = allKnownTracks();
      const groups = groupBy(all, (t) => t.artist);
      if (state.selectedArtist) {
        const list = groups.find(([k]) => k === state.selectedArtist)?.[1] || [];
        c.innerHTML =
          renderHero({
            eyebrow: "Artist",
            title: state.selectedArtist,
            sub: `${list.length} lagu di perpustakaan lokal.`,
            thumb: list[0]?.thumbnail || "",
            tracks: list,
            extraButtons: `<button class="btn-sm btn-ghost" id="btnBackArtists">← Semua Artis</button>`,
          }) + renderTrackTable(list, { seedKeyword: state.selectedArtist });
        c.querySelector("#btnBackArtists")?.addEventListener("click", () => {
          state.selectedArtist = null;
          renderView();
        });
        bindHeroActions(list, state.selectedArtist);
        bindTrackTableEvents(c, list, { seedKeyword: state.selectedArtist });
        return;
      }

      c.innerHTML =
        renderHero({
          eyebrow: "Library",
          title: "Artists",
          sub: `${groups.length} artis dari riwayat, favorit, dan playlist lokal Anda.`,
          thumb: groups[0]?.[1]?.[0]?.thumbnail || "",
          tracks: [],
        }) +
        (groups.length
          ? `<div class="cards-grid">${groups
              .map(([name, list]) => {
                const img = list[0]?.thumbnail;
                return `
                  <div class="media-card" data-artist="${escapeHtml(name)}">
                    <div class="card-cover round">${img ? `<img src="${escapeHtml(img)}" alt=""/>` : escapeHtml(name.charAt(0).toUpperCase())}</div>
                    <div class="card-title">${escapeHtml(name)}</div>
                    <div class="card-sub">${list.length} lagu</div>
                  </div>
                `;
              })
              .join("")}</div>`
          : `<div class="empty-state"><h4>Belum ada artis</h4><p>Putar beberapa lagu agar daftar artis otomatis terisi.</p></div>`);

      c.querySelectorAll("[data-artist]").forEach((card) => {
        card.addEventListener("click", () => {
          state.selectedArtist = card.dataset.artist;
          renderView();
        });
      });
      return;
    }

    if (state.view === "albums") {
      const all = allKnownTracks();
      const groups = groupBy(all, (t) => t.album || "Single");
      if (state.selectedAlbum) {
        const list = groups.find(([k]) => k === state.selectedAlbum)?.[1] || [];
        c.innerHTML =
          renderHero({
            eyebrow: "Album",
            title: state.selectedAlbum,
            sub: `${list.length} lagu`,
            thumb: list[0]?.thumbnail || "",
            tracks: list,
            extraButtons: `<button class="btn-sm btn-ghost" id="btnBackAlbums">← Semua Album</button>`,
          }) + renderTrackTable(list);
        c.querySelector("#btnBackAlbums")?.addEventListener("click", () => {
          state.selectedAlbum = null;
          renderView();
        });
        bindHeroActions(list, list[0]?.artist || "");
        bindTrackTableEvents(c, list);
        return;
      }

      c.innerHTML =
        renderHero({
          eyebrow: "Library",
          title: "Albums",
          sub: `${groups.length} album/koleksi terdeteksi.`,
          thumb: groups[0]?.[1]?.[0]?.thumbnail || "",
          tracks: [],
        }) +
        (groups.length
          ? `<div class="cards-grid">${groups
              .map(([name, list]) => {
                const img = list[0]?.thumbnail;
                return `
                  <div class="media-card" data-album="${escapeHtml(name)}">
                    <div class="card-cover">${img ? `<img src="${escapeHtml(img)}" alt=""/>` : "♪"}</div>
                    <div class="card-title">${escapeHtml(name)}</div>
                    <div class="card-sub">${escapeHtml(list[0]?.artist || "")} · ${list.length} lagu</div>
                  </div>
                `;
              })
              .join("")}</div>`
          : `<div class="empty-state"><h4>Belum ada album</h4><p>Mulai putar lagu untuk mengelompokkan koleksi album Anda.</p></div>`);

      c.querySelectorAll("[data-album]").forEach((card) => {
        card.addEventListener("click", () => {
          state.selectedAlbum = card.dataset.album;
          renderView();
        });
      });
      return;
    }

    if (state.view === "playlists") {
      const list = state.library.playlists;
      c.innerHTML =
        renderHero({
          eyebrow: "Playlist Lokal",
          title: "Playlists",
          sub: `${list.length} playlist tersimpan aman dalam JSON di AppData.`,
          thumb: list[0]?.tracks?.[0]?.thumbnail || "",
          tracks: [],
          extraButtons: `<button class="btn-hero-play" id="btnCreatePlaylistHero">+ Buat Playlist</button>`,
        }) +
        (list.length
          ? `<div class="cards-grid">${list
              .map(
                (pl) => `
                <div class="media-card" data-open-pl="${escapeHtml(pl.id)}">
                  <div class="card-cover">${pl.tracks[0]?.thumbnail ? `<img src="${escapeHtml(pl.tracks[0].thumbnail)}" alt=""/>` : "♫"}</div>
                  <div class="card-title">${escapeHtml(pl.name)}</div>
                  <div class="card-sub">${pl.tracks.length} lagu${pl.description ? ` · ${escapeHtml(pl.description)}` : ""}</div>
                </div>
              `
              )
              .join("")}</div>`
          : `<div class="empty-state"><h4>Belum ada playlist</h4><p>Buat playlist lokal pertama Anda untuk mengelompokkan lagu favorit.</p></div>`);

      c.querySelector("#btnCreatePlaylistHero")?.addEventListener("click", openCreatePlaylistModal);
      c.querySelectorAll("[data-open-pl]").forEach((card) => {
        card.addEventListener("click", () => {
          state.view = "playlist";
          state.activePlaylistId = card.dataset.openPl;
          renderAll();
        });
      });
      return;
    }

    if (state.view === "playlist") {
      const pl = state.library.playlists.find((p) => p.id === state.activePlaylistId);
      if (!pl) {
        state.view = "playlists";
        renderAll();
        return;
      }
      c.innerHTML =
        renderHero({
          eyebrow: "Playlist Lokal",
          title: pl.name,
          sub: `${pl.description ? pl.description + " · " : ""}${pl.tracks.length} lagu`,
          thumb: pl.tracks[0]?.thumbnail || "",
          tracks: pl.tracks,
          extraButtons: `
            <button class="btn-sm btn-secondary" id="btnRenamePl">Ubah Nama</button>
            <button class="btn-sm btn-danger" id="btnDeletePl">Hapus</button>
          `,
        }) +
        renderTrackTable(pl.tracks, {
          playlistId: pl.id,
          emptyTitle: "Playlist ini masih kosong",
          emptyDesc: "Cari lagu lalu tekan tombol + pada baris lagu untuk menambahkannya.",
        });
      bindHeroActions(pl.tracks, pl.tracks[0]?.artist || pl.name);
      bindTrackTableEvents(c, pl.tracks, { playlistId: pl.id });
      c.querySelector("#btnRenamePl")?.addEventListener("click", () => openRenamePlaylistModal(pl));
      c.querySelector("#btnDeletePl")?.addEventListener("click", () => confirmDeletePlaylist(pl));
      return;
    }

    if (state.view === "made_for_you") {
      const topArtists = groupBy(allKnownTracks(), (t) => t.artist).slice(0, 4).map(([name]) => name);
      const mixes = [
        ...(topArtists.length ? topArtists : ["Hindia", ".Feast", "Reality Club", "Nadin Amizah"]),
        "Lofi Coding Night",
        "Indonesian Indie Radio",
      ];
      c.innerHTML =
        renderHero({
          eyebrow: "Autoplay & Radio",
          title: "Made For You",
          sub: "Mix otomatis berdasarkan riwayat dengar Anda. Saat antrean habis, Mode Radio akan menyambung lagu segenre tanpa pengulangan.",
          thumb: state.currentTrack?.thumbnail || "",
          tracks: state.library.recently_added.slice(0, 12),
        }) +
        `<div class="cards-grid">${mixes
          .map(
            (seed, i) => `
          <div class="media-card" data-mix-seed="${escapeHtml(seed)}">
            <div class="card-cover" style="background: linear-gradient(145deg, hsl(${(i * 47 + 135) % 360} 32% 18%), #121216);">
              <span>${i < 4 ? "◉" : "♫"}</span>
            </div>
            <div class="card-title">${escapeHtml(seed)} Mix</div>
            <div class="card-sub">Radio tanpa henti · Audio-only</div>
          </div>
        `
          )
          .join("")}</div>`;

      bindHeroActions(state.library.recently_added.slice(0, 12), mixes[0]);
      c.querySelectorAll("[data-mix-seed]").forEach((card) => {
        card.addEventListener("click", () => {
          const seed = card.dataset.mixSeed;
          els.searchInput.value = seed;
          handleSearch(seed, true);
        });
      });
      return;
    }

    if (state.view === "settings") {
      renderSettingsView(c);
      return;
    }
  }

  function renderSettingsView(c) {
    const s = state.library.settings;
    c.innerHTML = `
      <section class="hero-banner">
        <div class="hero-info">
          <div class="hero-eyebrow">Konfigurasi</div>
          <h1 class="hero-title">Settings</h1>
          <div class="hero-sub">Semua preferensi & library tersimpan otomatis di <code>${escapeHtml(state.appInfo.appdata_path || "AppData/YTBG Player/library.json")}</code></div>
        </div>
      </section>

      <div class="settings-grid">
        <div class="settings-card">
          <h3>Audio & Radio</h3>
          <div class="setting-row">
            <label>Autoplay & Mode Radio<small>Otomatis lanjut ke lagu segenre saat antrean habis</small></label>
            <label class="switch"><input type="checkbox" id="setAutoplay" ${s.autoplay_radio ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Kualitas Streaming Audio<small>Ekstraksi audio-only via yt-dlp</small></label>
            <select class="setting-select" id="setQuality">
              <option value="best" ${s.audio_quality === "best" ? "selected" : ""}>Best (m4a / opus)</option>
              <option value="high" ${s.audio_quality === "high" ? "selected" : ""}>High</option>
              <option value="saver" ${s.audio_quality === "saver" ? "selected" : ""}>Hemat Kuota (≤96kbps)</option>
            </select>
          </div>
          <div class="setting-row">
            <label>Nama Profil Lokal<small>Ditampilkan di sidebar bawah</small></label>
            <input type="text" class="setting-input" id="setProfileName" value="${escapeHtml(s.profile_name)}" />
          </div>
          <div class="setting-row">
            <label>Volume Default (${Math.round(s.volume * 100)}%)<small>Tersinkron dengan Bottom Bar & Dynamic Island</small></label>
            <input type="range" class="range-slider volume-slider" id="setDefaultVol" min="0" max="1" step="0.01" value="${s.volume}" />
          </div>
        </div>

        <div class="settings-card">
          <h3>Dynamic Island Overlay (Win32)</h3>
          <div class="setting-row">
            <label>Aktifkan Dynamic Island<small>Kapsul atas-tengah transparan, frameless, skip taskbar</small></label>
            <label class="switch"><input type="checkbox" id="setOverlayEnabled" ${s.overlay_enabled ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Lirik Real-time (LRCLIB)<small>Fallback ke judul lagu jika lirik tidak tersedia</small></label>
            <label class="switch"><input type="checkbox" id="setOverlayLyrics" ${s.overlay_lyrics ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Click-Through Area Transparan<small>Klik di luar kapsul langsung menembus ke game/app</small></label>
            <label class="switch"><input type="checkbox" id="setClickThrough" ${s.overlay_click_through ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Topmost Guard<small>Menegaskan ulang posisi topmost secara berkala</small></label>
            <label class="switch"><input type="checkbox" id="setTopmostGuard" ${s.topmost_guard_enabled ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Interval Topmost Guard (ms)<small>Rekomendasi: 1200–2500 ms</small></label>
            <input type="number" class="setting-input" id="setGuardMs" min="400" max="10000" step="100" value="${s.topmost_guard_ms}" style="width:96px" />
          </div>
          <div class="setting-row">
            <label>Opasitas Kapsul (${Math.round(s.overlay_opacity * 100)}%)</label>
            <input type="range" class="range-slider volume-slider" id="setOpacity" min="0.5" max="1" step="0.02" value="${s.overlay_opacity}" />
          </div>
          <div class="callout-info">
            <strong>Catatan Fullscreen Windows:</strong> Pada game mode <em>Exclusive Fullscreen</em>, Windows dapat menyembunyikan overlay Win32 topmost dibanding mode <em>Borderless Windowed</em> atau <em>Windowed Fullscreen</em>. Gunakan mode <strong>Borderless Windowed</strong> agar Dynamic Island selalu tampil dan tidak mencuri fokus (<code>WS_EX_NOACTIVATE</code>).
          </div>
        </div>

        <div class="settings-card">
          <h3>Mesin Audio (yt-dlp)</h3>
          <div class="setting-row">
            <label>Status yt-dlp<small>${escapeHtml(state.ytdlpStatus.installed ? `Ditemukan (${state.ytdlpStatus.source}) · v${state.ytdlpStatus.version || "?"}` : "Belum terpasang")}</small></label>
            <button class="btn-sm btn-green" id="setBtnDlYtdlp">${state.ytdlpStatus.installed ? "Perbarui yt-dlp" : "Unduh yt-dlp"}</button>
          </div>
          <div class="setting-row">
            <label>Path Kustom (opsional)<small>Kosongkan untuk deteksi otomatis / sidecar</small></label>
            <input type="text" class="setting-input" id="setYtdlpPath" placeholder="C:\\tools\\yt-dlp.exe" value="${escapeHtml(s.custom_ytdlp_path || "")}" />
          </div>
        </div>

        <div class="settings-card">
          <h3>Pembaruan & Tentang</h3>
          <div class="setting-row">
            <label>Versi Aplikasi<small>YTBG Player v${escapeHtml(state.appInfo.version)}</small></label>
            <button class="btn-sm btn-secondary" id="setBtnCheckUpd">Cek Pembaruan</button>
          </div>
          <div class="setting-row">
            <label>Cek Update saat Startup<small>Via GitHub Releases API (tanpa server tambahan)</small></label>
            <label class="switch"><input type="checkbox" id="setCheckStart" ${s.check_updates_on_start ? "checked" : ""} /><span class="switch-track"></span></label>
          </div>
          <div class="setting-row">
            <label>Repositori GitHub<small>${escapeHtml(state.appInfo.repo)}</small></label>
            <button class="btn-sm btn-ghost" id="setBtnOpenRepo">Buka</button>
          </div>
        </div>
      </div>
    `;

    const volSlider = c.querySelector("#setDefaultVol");
    const opSlider = c.querySelector("#setOpacity");
    setSliderProgress(volSlider, s.volume * 100);
    setSliderProgress(opSlider, ((s.overlay_opacity - 0.5) / 0.5) * 100);

    const commitSettings = async (patch) => {
      const next = { ...state.library.settings, ...patch };
      try {
        const saved = await callCmd("save_settings", { settings: next });
        state.library.settings = saved;
        updateHeaderIndicators();
        updateVolumeUI();
        syncPlayerEvent(true);
      } catch (err) {
        toast(String(err), "error");
      }
    };

    c.querySelector("#setAutoplay").addEventListener("change", (e) => commitSettings({ autoplay_radio: e.target.checked }));
    c.querySelector("#setQuality").addEventListener("change", (e) => commitSettings({ audio_quality: e.target.value }));
    c.querySelector("#setProfileName").addEventListener("change", (e) => commitSettings({ profile_name: e.target.value }));
    c.querySelector("#setOverlayEnabled").addEventListener("change", (e) => commitSettings({ overlay_enabled: e.target.checked }));
    c.querySelector("#setOverlayLyrics").addEventListener("change", (e) => commitSettings({ overlay_lyrics: e.target.checked }));
    c.querySelector("#setClickThrough").addEventListener("change", (e) => commitSettings({ overlay_click_through: e.target.checked }));
    c.querySelector("#setTopmostGuard").addEventListener("change", (e) => commitSettings({ topmost_guard_enabled: e.target.checked }));
    c.querySelector("#setGuardMs").addEventListener("change", (e) => commitSettings({ topmost_guard_ms: Number(e.target.value) || 1500 }));
    c.querySelector("#setCheckStart").addEventListener("change", (e) => commitSettings({ check_updates_on_start: e.target.checked }));
    c.querySelector("#setYtdlpPath").addEventListener("change", async (e) => {
      await commitSettings({ custom_ytdlp_path: e.target.value.trim() });
      refreshYtDlpStatus();
    });
    volSlider.addEventListener("input", (e) => {
      const v = Number(e.target.value);
      setSliderProgress(volSlider, v * 100);
      applyVolume(v, false);
    });
    opSlider.addEventListener("input", (e) => {
      const v = Number(e.target.value);
      setSliderProgress(opSlider, ((v - 0.5) / 0.5) * 100);
      commitSettings({ overlay_opacity: v });
    });

    c.querySelector("#setBtnDlYtdlp").addEventListener("click", downloadYtDlp);
    c.querySelector("#setBtnCheckUpd").addEventListener("click", async () => {
      toast("Memeriksa GitHub Releases…");
      try {
        const info = await callCmd("check_update");
        handleUpdateResult(info, true);
      } catch (err) {
        toast(String(err), "error");
      }
    });
    c.querySelector("#setBtnOpenRepo").addEventListener("click", () => {
      callCmd("open_external_url", { url: state.appInfo.repo }).catch(() => {});
    });
  }

  function bindHeroActions(tracks, seedKeyword) {
    document.getElementById("heroPlayAllBtn")?.addEventListener("click", () => {
      if (tracks.length) playQueueFromList(tracks, 0, seedKeyword);
    });
    document.getElementById("heroRadioBtn")?.addEventListener("click", async () => {
      if (!tracks.length) return;
      await playQueueFromList(tracks, 0, seedKeyword);
      if (!state.library.settings.autoplay_radio) {
        const next = { ...state.library.settings, autoplay_radio: true };
        state.library.settings = await callCmd("save_settings", { settings: next });
        updateHeaderIndicators();
      }
      toast("Mode Radio aktif — lagu segenre akan ditambahkan otomatis.", "ok");
    });
  }

  // Right Drawer (Lyrics & Queue)
  function renderDrawer() {
    els.sideDrawer.classList.toggle("hidden", !state.drawerOpen);
    els.btnDrawerLyrics.classList.toggle("active", state.drawerOpen && state.drawerTab === "lyrics");
    els.btnDrawerQueue.classList.toggle("active", state.drawerOpen && state.drawerTab === "queue");
    els.railToggleLyrics.classList.toggle("active", state.drawerOpen && state.drawerTab === "lyrics");
    document.querySelectorAll(".drawer-tab").forEach((t) => {
      t.classList.toggle("active", t.dataset.tab === state.drawerTab);
    });
    if (!state.drawerOpen) return;

    if (state.drawerTab === "lyrics") {
      if (!state.currentTrack) {
        els.drawerBody.innerHTML = `<div class="empty-state"><h4>Lirik Sinkron</h4><p>Putar lagu untuk memuat lirik real-time dari LRCLIB.</p></div>`;
        return;
      }
      const lyr = state.lyrics;
      if (lyr?.synced?.length) {
        els.drawerBody.innerHTML = lyr.synced
          .map(
            (line, i) =>
              `<div class="lyric-line ${i === state.activeLyricIdx ? "active" : ""}" data-ltime="${line.time}">${escapeHtml(line.text)}</div>`
          )
          .join("");
        els.drawerBody.querySelectorAll("[data-ltime]").forEach((el) => {
          el.addEventListener("click", () => {
            audio.currentTime = Number(el.dataset.ltime) || 0;
            syncPlayerEvent(true);
          });
        });
      } else if (lyr?.plain) {
        els.drawerBody.innerHTML = lyr.plain
          .split("\n")
          .map((line) => `<div class="lyric-line">${escapeHtml(line || " ")}</div>`)
          .join("");
      } else {
        els.drawerBody.innerHTML = `<div class="empty-state"><h4>${escapeHtml(state.currentTrack.title)}</h4><p>${lyr?.instrumental ? "Lagu instrumental." : "Lirik tidak ditemukan di LRCLIB — menampilkan judul lagu di Dynamic Island."}</p></div>`;
      }
    } else {
      if (!state.queue.length) {
        els.drawerBody.innerHTML = `<div class="empty-state"><h4>Antrean Kosong</h4><p>Putar lagu dari hasil pencarian atau playlist.</p></div>`;
        return;
      }
      els.drawerBody.innerHTML = state.queue
        .map(
          (t, i) => `
          <div class="queue-item ${i === state.queueIndex ? "active" : ""}" data-qidx="${i}">
            <div class="queue-thumb">${t.thumbnail ? `<img src="${escapeHtml(t.thumbnail)}" alt=""/>` : ""}</div>
            <div class="queue-meta">
              <div class="queue-title">${escapeHtml(t.title)}</div>
              <div class="queue-artist">${escapeHtml(t.artist)}</div>
            </div>
            <span class="time-label">${formatTime(t.duration)}</span>
          </div>
        `
        )
        .join("");
      els.drawerBody.querySelectorAll("[data-qidx]").forEach((el) => {
        el.addEventListener("click", () => {
          const idx = Number(el.dataset.qidx);
          playIndex(idx);
        });
      });
    }
  }

  function renderAll() {
    updateActiveNav();
    updateHeaderIndicators();
    renderView();
    renderDrawer();
    updateTransportUI();
  }

  // Search
  async function handleSearch(query, autoPlayFirst = false) {
    const q = query.trim();
    if (!q) return;
    if (typeof fastSearchTimer !== "undefined") clearTimeout(fastSearchTimer);
    state.searching = true;
    state.view = "search";
    updateActiveNav();
    renderView();
    try {
      const res = await callCmd("search_music", { query: q });
      state.searchResults = res;
      state.searching = false;
      renderView();
      if (autoPlayFirst && res.tracks.length) {
        playQueueFromList(res.tracks, 0, q);
      }
    } catch (err) {
      state.searching = false;
      state.searchResults = { query: q, kind: "error", label: "Gagal memuat", tracks: [] };
      toast(String(err), "error");
      renderView();
    }
  }

  // Playback
  async function playQueueFromList(list, index, seedKeyword = "") {
    if (!list || !list.length) return;
    state.queue = list.slice();
    state.lastSeedKeyword = seedKeyword || list[index]?.artist || "";
    await playIndex(Math.max(0, Math.min(list.length - 1, index)));
  }

  async function playIndex(index, opts = {}) {
    const track = state.queue[index];
    if (!track) return;
    const forceRefresh = Boolean(opts.forceRefresh);
    const resumeTime = Number(opts.resumeTime) || 0;
    const seq = ++state.playSeq;

    state.queueIndex = index;
    state.currentTrack = track;
    state.playedIds.add(track.id);
    if (!forceRefresh) state.retriedTrackIds.delete(track.id);
    state.isLoadingTrack = true;
    state.lyrics = null;
    state.activeLyricIdx = -1;
    updateTransportUI();
    renderDrawer();
    syncPlayerEvent(true);

    try {
      const stream = await callCmd("get_audio_stream", {
        trackId: track.id,
        title: track.title || "",
        artist: track.artist || "",
        sourceUrl: track.source_url || "",
        forceRefresh,
      });
      // Ignore stale response if user already clicked another song
      if (seq !== state.playSeq) return;

      state.lastEngine = stream.engine || "";
      els.nowTitle.title = `${track.title} · Engine: ${state.lastEngine || "auto"}`;
      if (stream.duration > 0 && !track.duration) {
        track.duration = stream.duration;
      }

      audio.src = stream.stream_url + (forceRefresh ? `?r=${Date.now()}` : "");
      audio.load();
      if (resumeTime > 1) {
        audio.addEventListener(
          "loadedmetadata",
          () => {
            if (seq === state.playSeq && Number.isFinite(audio.duration) && resumeTime < audio.duration - 2) {
              audio.currentTime = resumeTime;
            }
          },
          { once: true }
        );
      }

      await audio.play();
      if (seq !== state.playSeq) return;
      state.isPlaying = true;
      state.isLoadingTrack = false;
      updateTransportUI();
      syncPlayerEvent(true);

      // Save recent history
      callCmd("record_recent", { track })
        .then((recents) => {
          state.library.recently_added = recents;
        })
        .catch(() => {});

      // Fetch synced lyrics from LRCLIB in background
      callCmd("get_lyrics", {
        trackId: track.id,
        title: track.title,
        artist: track.artist,
        duration: track.duration || stream.duration || 0,
      })
        .then((lyr) => {
          if (state.currentTrack && state.currentTrack.id === track.id) {
            state.lyrics = lyr;
            state.activeLyricIdx = getCurrentLyricIndex(audio.currentTime || 0);
            renderDrawer();
            syncPlayerEvent(true);
          }
        })
        .catch(() => {});

      // Pre-warm next 2 songs in queue so Next starts instantly
      for (let offset = 1; offset <= 2; offset++) {
        const upcoming = state.queue[index + offset];
        if (upcoming) {
          setTimeout(() => prefetchTrack(upcoming), offset * 600);
        }
      }

      // Pre-fetch Radio queue when nearing end
      if (state.library.settings.autoplay_radio && state.queue.length - state.queueIndex <= 2) {
        replenishRadioQueue(track);
      }
    } catch (err) {
      if (seq !== state.playSeq) return;
      // One automatic retry with alternate YouTube candidate before showing error
      if (!forceRefresh && !state.retriedTrackIds.has(track.id)) {
        state.retriedTrackIds.add(track.id);
        return playIndex(index, { forceRefresh: true, resumeTime });
      }
      state.isLoadingTrack = false;
      state.isPlaying = false;
      toast(`Gagal memutar lagu: ${err}`, "error");
      updateTransportUI();
      syncPlayerEvent(true);
    }
  }

  async function replenishRadioQueue(seedTrack) {
    if (state.radioFetching) return;
    state.radioFetching = true;
    try {
      const exclude = [...state.playedIds, ...state.queue.map((t) => t.id)];
      const recs = await callCmd("fetch_radio_tracks", {
        seedId: seedTrack?.id || null,
        seedArtist: seedTrack?.artist || state.lastSeedKeyword || "Hindia",
        seedTitle: seedTrack?.title || "",
        excludeIds: exclude,
      });
      if (recs && recs.length) {
        const existing = new Set(state.queue.map((t) => t.id));
        const fresh = recs.filter((r) => !existing.has(r.id) && !state.playedIds.has(r.id));
        if (fresh.length) {
          state.queue.push(...fresh);
          renderDrawer();
        }
      }
    } catch (_) {
      // silent fallback
    } finally {
      state.radioFetching = false;
    }
  }

  async function playNext(fromAutoEnd = false) {
    if (!state.queue.length) return;
    if (fromAutoEnd && state.repeat === "one") {
      audio.currentTime = 0;
      await audio.play().catch(() => {});
      return;
    }

    if (state.shuffle && state.queue.length > 1) {
      let nextIdx = state.queueIndex;
      for (let i = 0; i < 6; i++) {
        const cand = Math.floor(Math.random() * state.queue.length);
        if (cand !== state.queueIndex && !state.playedIds.has(state.queue[cand].id)) {
          nextIdx = cand;
          break;
        }
      }
      if (nextIdx === state.queueIndex) {
        nextIdx = (state.queueIndex + 1) % state.queue.length;
      }
      await playIndex(nextIdx);
      return;
    }

    if (state.queueIndex + 1 < state.queue.length) {
      await playIndex(state.queueIndex + 1);
      return;
    }

    if (state.library.settings.autoplay_radio && state.currentTrack) {
      toast("Radio: mengambil lagu terkait berikutnya…");
      await replenishRadioQueue(state.currentTrack);
      if (state.queueIndex + 1 < state.queue.length) {
        await playIndex(state.queueIndex + 1);
        return;
      }
    }

    if (state.repeat === "all") {
      await playIndex(0);
    } else {
      state.isPlaying = false;
      updateTransportUI();
      syncPlayerEvent(true);
    }
  }

  async function playPrev() {
    if (!state.queue.length) return;
    if (audio.currentTime > 4) {
      audio.currentTime = 0;
      syncPlayerEvent(true);
      return;
    }
    const prevIdx = state.queueIndex > 0 ? state.queueIndex - 1 : state.repeat === "all" ? state.queue.length - 1 : 0;
    await playIndex(prevIdx);
  }

  async function togglePlayPause() {
    if (!state.currentTrack) {
      if (state.library.recently_added.length) {
        await playQueueFromList(state.library.recently_added, 0);
      } else if (state.searchResults?.tracks?.length) {
        await playQueueFromList(state.searchResults.tracks, 0);
      }
      return;
    }
    if (audio.paused) {
      await audio.play().catch((e) => toast(String(e), "error"));
      state.isPlaying = true;
    } else {
      audio.pause();
      state.isPlaying = false;
    }
    updateTransportUI();
    syncPlayerEvent(true);
  }

  let volSaveTimer = null;
  function applyVolume(volume, muted) {
    const clean = Math.max(0, Math.min(1, Number(volume)));
    state.library.settings.volume = clean;
    state.library.settings.muted = Boolean(muted);
    updateVolumeUI();
    clearTimeout(volSaveTimer);
    volSaveTimer = setTimeout(() => {
      callCmd("set_volume", { volume: clean, muted: Boolean(muted) }).catch(() => {});
    }, 120);
  }

  // Library mutations
  async function toggleLike(track) {
    try {
      const [liked, list] = await callCmd("toggle_like_track", { track });
      state.library.liked_songs = list;
      toast(liked ? `Disimpan ke Liked Songs` : `Dihapus dari Liked Songs`, liked ? "ok" : "");
      updateHeaderIndicators();
      updateTransportUI();
      if (["liked", "recently_added", "search", "playlist", "artists", "albums"].includes(state.view)) {
        renderView();
      }
    } catch (err) {
      toast(String(err), "error");
    }
  }

  function openCreatePlaylistModal() {
    openModal(
      "Buat Playlist Baru",
      `
        <label style="font-size:12px;color:var(--text-muted)">Nama Playlist</label>
        <input type="text" class="setting-input" id="plNameInput" placeholder="Mis. Santai Malam" autofocus />
        <label style="font-size:12px;color:var(--text-muted)">Deskripsi (opsional)</label>
        <input type="text" class="setting-input" id="plDescInput" placeholder="Indie lokal & akustik" />
        <div class="modal-actions">
          <button class="btn-sm btn-ghost" id="plCancelBtn">Batal</button>
          <button class="btn-sm btn-green" id="plSaveBtn">Buat</button>
        </div>
      `,
      (root) => {
        const nameEl = root.querySelector("#plNameInput");
        const descEl = root.querySelector("#plDescInput");
        root.querySelector("#plCancelBtn").addEventListener("click", closeModal);
        const submit = async () => {
          const name = nameEl.value.trim();
          if (!name) return;
          const pl = await callCmd("create_playlist", { name, description: descEl.value.trim() });
          state.library.playlists.unshift(pl);
          closeModal();
          toast(`Playlist "${pl.name}" dibuat`, "ok");
          state.view = "playlist";
          state.activePlaylistId = pl.id;
          renderAll();
        };
        root.querySelector("#plSaveBtn").addEventListener("click", submit);
        nameEl.addEventListener("keydown", (e) => e.key === "Enter" && submit());
      }
    );
  }

  function openRenamePlaylistModal(pl) {
    openModal(
      "Ubah Playlist",
      `
        <label style="font-size:12px;color:var(--text-muted)">Nama Baru</label>
        <input type="text" class="setting-input" id="plRenName" value="${escapeHtml(pl.name)}" />
        <label style="font-size:12px;color:var(--text-muted)">Deskripsi</label>
        <input type="text" class="setting-input" id="plRenDesc" value="${escapeHtml(pl.description || "")}" />
        <div class="modal-actions">
          <button class="btn-sm btn-ghost" id="plRenCancel">Batal</button>
          <button class="btn-sm btn-green" id="plRenSave">Simpan</button>
        </div>
      `,
      (root) => {
        root.querySelector("#plRenCancel").addEventListener("click", closeModal);
        root.querySelector("#plRenSave").addEventListener("click", async () => {
          const updated = await callCmd("rename_playlist", {
            playlistId: pl.id,
            newName: root.querySelector("#plRenName").value,
            newDescription: root.querySelector("#plRenDesc").value,
          });
          const idx = state.library.playlists.findIndex((p) => p.id === pl.id);
          if (idx >= 0) state.library.playlists[idx] = updated;
          closeModal();
          renderAll();
        });
      }
    );
  }

  function confirmDeletePlaylist(pl) {
    openModal(
      "Hapus Playlist?",
      `
        <p style="color:var(--text-muted);font-size:13px">Playlist <strong>${escapeHtml(pl.name)}</strong> akan dihapus dari penyimpanan lokal.</p>
        <div class="modal-actions">
          <button class="btn-sm btn-ghost" id="plDelCancel">Batal</button>
          <button class="btn-sm btn-danger" id="plDelOk">Hapus</button>
        </div>
      `,
      (root) => {
        root.querySelector("#plDelCancel").addEventListener("click", closeModal);
        root.querySelector("#plDelOk").addEventListener("click", async () => {
          await callCmd("delete_playlist", { playlistId: pl.id });
          state.library.playlists = state.library.playlists.filter((p) => p.id !== pl.id);
          closeModal();
          state.view = "playlists";
          renderAll();
          toast("Playlist dihapus");
        });
      }
    );
  }

  function openAddToPlaylistModal(track) {
    const pls = state.library.playlists;
    openModal(
      "Tambah ke Playlist",
      `
        <p style="font-size:12px;color:var(--text-muted)">${escapeHtml(track.title)} — ${escapeHtml(track.artist)}</p>
        ${
          pls.length
            ? pls
                .map(
                  (pl) => `
                <div class="pl-pick-item" data-pick-pl="${escapeHtml(pl.id)}">
                  <span>${escapeHtml(pl.name)}</span>
                  <span style="color:var(--text-dim);font-size:11.5px">${pl.tracks.length} lagu</span>
                </div>
              `
                )
                .join("")
            : `<p style="font-size:12.5px;color:var(--text-dim)">Belum ada playlist.</p>`
        }
        <div class="modal-actions">
          <button class="btn-sm btn-secondary" id="pickNewPl">+ Playlist Baru</button>
          <button class="btn-sm btn-ghost" id="pickCancel">Tutup</button>
        </div>
      `,
      (root) => {
        root.querySelector("#pickCancel").addEventListener("click", closeModal);
        root.querySelector("#pickNewPl").addEventListener("click", () => {
          closeModal();
          openCreatePlaylistModal();
        });
        root.querySelectorAll("[data-pick-pl]").forEach((row) => {
          row.addEventListener("click", async () => {
            const updated = await callCmd("add_track_to_playlist", {
              playlistId: row.dataset.pickPl,
              track,
            });
            const idx = state.library.playlists.findIndex((p) => p.id === updated.id);
            if (idx >= 0) state.library.playlists[idx] = updated;
            closeModal();
            renderSidebarPlaylists();
            toast(`Ditambahkan ke "${updated.name}"`, "ok");
          });
        });
      }
    );
  }

  async function removeTrackFromPlaylist(playlistId, trackId) {
    try {
      const updated = await callCmd("remove_track_from_playlist", { playlistId, trackId });
      const idx = state.library.playlists.findIndex((p) => p.id === updated.id);
      if (idx >= 0) state.library.playlists[idx] = updated;
      renderAll();
      toast("Lagu dihapus dari playlist");
    } catch (err) {
      toast(String(err), "error");
    }
  }

  // yt-dlp & updater
  async function refreshYtDlpStatus() {
    try {
      const st = await callCmd("check_ytdlp");
      state.ytdlpStatus = st;
      els.ytdlpBanner.classList.toggle("hidden", Boolean(st.installed));
      els.ytdlpMiniStatus.textContent = st.installed
        ? `yt-dlp ${st.version || "aktif"}`
        : "yt-dlp belum ada";
    } catch (_) {
      els.ytdlpMiniStatus.textContent = "Mode preview UI";
    }
  }

  async function downloadYtDlp() {
    els.btnDownloadYtdlp.disabled = true;
    els.btnDownloadYtdlp.textContent = "Mengunduh…";
    toast("Mengunduh yt-dlp resmi dari GitHub…");
    try {
      const st = await callCmd("download_ytdlp_binary");
      state.ytdlpStatus = st;
      els.ytdlpBanner.classList.toggle("hidden", Boolean(st.installed));
      els.ytdlpMiniStatus.textContent = `yt-dlp ${st.version || "aktif"}`;
      toast("yt-dlp berhasil dipasang di AppData!", "ok");
      if (state.view === "settings") renderView();
    } catch (err) {
      toast(String(err), "error");
    } finally {
      els.btnDownloadYtdlp.disabled = false;
      els.btnDownloadYtdlp.textContent = "Unduh yt-dlp Otomatis";
    }
  }

  function handleUpdateResult(info, showToastIfLatest = false) {
    if (!info) return;
    state.updateInfo = info;
    if (info.has_update) {
      els.updateTitle.textContent = `YTBG Player ${info.latest_version} tersedia!`;
      els.updateDesc.textContent = info.release_notes || `Versi terpasang: v${info.current_version}`;
      els.updateBanner.classList.remove("hidden");
    } else if (showToastIfLatest) {
      if (info.error) {
        toast(info.error, "error");
      } else {
        toast(`Sudah menggunakan versi terbaru (v${info.current_version}).`, "ok");
      }
    }
  }

  // Event Listeners
  document.querySelectorAll("[data-view]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.view = btn.dataset.view;
      state.selectedArtist = null;
      state.selectedAlbum = null;
      renderAll();
    });
  });

  document.querySelector('[data-action="focus-search"]')?.addEventListener("click", () => {
    els.searchInput.focus();
    els.searchInput.select();
  });

  let fastSearchTimer = null;
  els.searchInput.addEventListener("input", () => {
    const val = els.searchInput.value;
    els.searchClearBtn.classList.toggle("hidden", !val);
    const badge = detectInputBadge(val);
    if (badge) {
      els.searchKindBadge.textContent = badge.text;
      els.searchKindBadge.className = `search-kind-badge ${badge.cls}`;
      clearTimeout(fastSearchTimer);
      return;
    }
    els.searchKindBadge.className = "search-kind-badge hidden";
    const trimmed = val.trim();
    clearTimeout(fastSearchTimer);
    if (trimmed.length >= 2) {
      fastSearchTimer = setTimeout(async () => {
        if (els.searchInput.value.trim() !== trimmed) return;
        try {
          const tracks = await callCmd("fast_search", { query: trimmed });
          if (els.searchInput.value.trim() !== trimmed) return;
          if (tracks && tracks.length) {
            state.searchResults = {
              query: trimmed,
              kind: "search",
              label: `Hasil pencarian untuk "${trimmed}"`,
              tracks,
            };
            state.searching = false;
            state.view = "search";
            updateActiveNav();
            renderView();
          }
        } catch (_) {
          // ignore transient typing errors
        }
      }, 280);
    }
  });

  els.searchClearBtn.addEventListener("click", () => {
    clearTimeout(fastSearchTimer);
    els.searchInput.value = "";
    els.searchClearBtn.classList.add("hidden");
    els.searchKindBadge.className = "search-kind-badge hidden";
    els.searchInput.focus();
  });

  els.searchForm.addEventListener("submit", (e) => {
    e.preventDefault();
    clearTimeout(fastSearchTimer);
    handleSearch(els.searchInput.value, false);
  });

  els.btnRadioBadge.addEventListener("click", async () => {
    const next = { ...state.library.settings, autoplay_radio: !state.library.settings.autoplay_radio };
    try {
      state.library.settings = await callCmd("save_settings", { settings: next });
      updateHeaderIndicators();
      toast(next.autoplay_radio ? "Autoplay & Mode Radio aktif" : "Mode Radio dimatikan", next.autoplay_radio ? "ok" : "");
    } catch (err) {
      toast(String(err), "error");
    }
  });

  const toggleIslandHandler = async () => {
    const target = !state.library.settings.overlay_enabled;
    try {
      await callCmd("toggle_overlay", { enabled: target });
      state.library.settings.overlay_enabled = target;
      updateHeaderIndicators();
      toast(target ? "Dynamic Island aktif" : "Dynamic Island disembunyikan");
    } catch (err) {
      toast(String(err), "error");
    }
  };
  els.btnIslandBadge.addEventListener("click", toggleIslandHandler);
  els.railToggleOverlay.addEventListener("click", toggleIslandHandler);

  els.btnOpenRelease.addEventListener("click", () => {
    const url = state.updateInfo?.release_url || `${state.appInfo.repo}/releases`;
    callCmd("open_external_url", { url }).catch(() => {});
  });
  els.btnDismissUpdate.addEventListener("click", () => els.updateBanner.classList.add("hidden"));
  els.btnDownloadYtdlp.addEventListener("click", downloadYtDlp);
  els.btnRecheckYtdlp.addEventListener("click", refreshYtDlpStatus);

  // Drawer
  const openDrawer = (tab) => {
    if (state.drawerOpen && state.drawerTab === tab) {
      state.drawerOpen = false;
    } else {
      state.drawerOpen = true;
      state.drawerTab = tab;
    }
    renderDrawer();
  };
  els.btnDrawerLyrics.addEventListener("click", () => openDrawer("lyrics"));
  els.railToggleLyrics.addEventListener("click", () => openDrawer("lyrics"));
  els.btnDrawerQueue.addEventListener("click", () => openDrawer("queue"));
  els.btnCloseDrawer.addEventListener("click", () => {
    state.drawerOpen = false;
    renderDrawer();
  });
  document.querySelectorAll(".drawer-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      state.drawerTab = tab.dataset.tab;
      renderDrawer();
    });
  });

  // Transport
  els.btnPlayPause.addEventListener("click", togglePlayPause);
  els.btnNext.addEventListener("click", () => playNext(false));
  els.btnPrev.addEventListener("click", playPrev);
  els.btnLikeCurrent.addEventListener("click", () => {
    if (state.currentTrack) toggleLike(state.currentTrack);
  });
  els.btnShuffle.addEventListener("click", () => {
    state.shuffle = !state.shuffle;
    updateTransportUI();
  });
  els.btnRepeat.addEventListener("click", () => {
    state.repeat = state.repeat === "off" ? "all" : state.repeat === "all" ? "one" : "off";
    updateTransportUI();
  });

  // Seekbar
  els.seekSlider.addEventListener("input", () => {
    state.seeking = true;
    const dur = audio.duration || state.currentTrack?.duration || 0;
    const pct = Number(els.seekSlider.value);
    setSliderProgress(els.seekSlider, pct);
    els.currentTimeLabel.textContent = formatTime((pct / 100) * dur);
  });
  els.seekSlider.addEventListener("change", () => {
    const dur = audio.duration || state.currentTrack?.duration || 0;
    if (dur > 0) {
      audio.currentTime = (Number(els.seekSlider.value) / 100) * dur;
    }
    state.seeking = false;
    syncPlayerEvent(true);
  });

  // Volume
  els.volumeSlider.addEventListener("input", () => {
    applyVolume(Number(els.volumeSlider.value), false);
  });
  els.btnMute.addEventListener("click", () => {
    applyVolume(state.library.settings.volume, !state.library.settings.muted);
  });

  // Audio events
  audio.addEventListener("timeupdate", () => {
    const dur = audio.duration || state.currentTrack?.duration || 0;
    const cur = audio.currentTime || 0;
    if (!state.seeking && dur > 0) {
      const pct = (cur / dur) * 100;
      els.seekSlider.value = String(pct);
      setSliderProgress(els.seekSlider, pct);
      els.currentTimeLabel.textContent = formatTime(cur);
      els.durationLabel.textContent = formatTime(dur);
    }

    const lIdx = getCurrentLyricIndex(cur);
    if (lIdx !== state.activeLyricIdx) {
      state.activeLyricIdx = lIdx;
      if (state.drawerOpen && state.drawerTab === "lyrics") {
        els.drawerBody.querySelectorAll(".lyric-line").forEach((el, i) => {
          el.classList.toggle("active", i === lIdx);
          if (i === lIdx) {
            el.scrollIntoView({ behavior: "smooth", block: "center" });
          }
        });
      }
      syncPlayerEvent(true);
    } else {
      syncPlayerEvent(false);
    }
  });

  audio.addEventListener("ended", () => playNext(true));
  audio.addEventListener("pause", () => {
    state.isPlaying = false;
    updateTransportUI();
    syncPlayerEvent(true);
  });
  audio.addEventListener("play", () => {
    state.isPlaying = true;
    updateTransportUI();
    syncPlayerEvent(true);
  });

  // Sidebar actions
  els.btnNewPlaylistSidebar.addEventListener("click", openCreatePlaylistModal);
  els.btnLogout.addEventListener("click", () => {
    openModal(
      "Reset Sesi Lokal?",
      `
        <p style="font-size:13px;color:var(--text-muted)">YTBG Player berjalan lokal tanpa akun cloud. Opsi ini menghentikan pemutaran dan membersihkan antrean sesi.</p>
        <label style="display:flex;align-items:center;gap:8px;font-size:12.5px;margin-top:4px;cursor:pointer">
          <input type="checkbox" id="logoutClearRecent" /> Bersihkan juga daftar Recently Added
        </label>
        <div class="modal-actions">
          <button class="btn-sm btn-ghost" id="logoutCancel">Batal</button>
          <button class="btn-sm btn-danger" id="logoutConfirm">Log Out / Reset</button>
        </div>
      `,
      (root) => {
        root.querySelector("#logoutCancel").addEventListener("click", closeModal);
        root.querySelector("#logoutConfirm").addEventListener("click", async () => {
          const clearRecent = root.querySelector("#logoutClearRecent").checked;
          audio.pause();
          audio.removeAttribute("src");
          state.currentTrack = null;
          state.queue = [];
          state.queueIndex = -1;
          state.playedIds.clear();
          state.isPlaying = false;
          state.lyrics = null;
          const lib = await callCmd("reset_local_session", { clearRecent });
          state.library = lib;
          closeModal();
          renderAll();
          syncPlayerEvent(true);
          toast("Sesi lokal direset.");
        });
      }
    );
  });

  // Keyboard shortcuts
  window.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      els.searchInput.focus();
      els.searchInput.select();
      return;
    }
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (e.code === "Space") {
      e.preventDefault();
      togglePlayPause();
    } else if (e.key === "ArrowRight") {
      audio.currentTime = Math.min(audio.duration || 0, (audio.currentTime || 0) + 5);
    } else if (e.key === "ArrowLeft") {
      audio.currentTime = Math.max(0, (audio.currentTime || 0) - 5);
    }
  });

  // Bootstrap
  async function init() {
    try {
      const [lib, info] = await Promise.all([callCmd("get_library"), callCmd("get_app_info")]);
      if (lib) state.library = lib;
      if (info) state.appInfo = info;
    } catch (_) {
      // Allow browser UI preview gracefully
    }

    updateVolumeUI();
    renderAll();
    loadHomeFeed(false);
    refreshYtDlpStatus();

    if (listen) {
      listen("updater://result", (ev) => handleUpdateResult(ev.payload, false));
      listen("player://control", (ev) => {
        const { action, value } = ev.payload || {};
        if (action === "toggle_play") togglePlayPause();
        else if (action === "next") playNext(false);
        else if (action === "prev") playPrev();
        else if (action === "volume" && typeof value === "number") applyVolume(value, false);
        else if (action === "toggle_mute") applyVolume(state.library.settings.volume, !state.library.settings.muted);
        else if (action === "request_state") syncPlayerEvent(true);
      });
      listen("player://volume", (ev) => {
        const { volume, muted } = ev.payload || {};
        if (typeof volume === "number") {
          state.library.settings.volume = volume;
          state.library.settings.muted = Boolean(muted);
          updateVolumeUI();
        }
      });
      listen("settings://updated", (ev) => {
        if (ev.payload) {
          state.library.settings = ev.payload;
          updateHeaderIndicators();
          updateVolumeUI();
          syncPlayerEvent(true);
        }
      });
    }

    syncPlayerEvent(true);
  }

  init();
})();
