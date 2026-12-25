(() => {
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;
  const emit = tauri?.event?.emit;

  const island = document.getElementById("island");
  const islandArt = document.getElementById("islandArt");
  const islandLyric = document.getElementById("islandLyric");
  const islandEq = document.getElementById("islandEq");
  const expTrackFocus = document.getElementById("expTrackFocus");
  const expTitle = document.getElementById("expTitle");
  const expArtist = document.getElementById("expArtist");
  const expTime = document.getElementById("expTime");
  const expNextLyric = document.getElementById("expNextLyric");
  const expProgressFill = document.getElementById("expProgressFill");
  const compactProgress = document.getElementById("compactProgress");
  const ctlPrev = document.getElementById("ctlPrev");
  const ctlPlay = document.getElementById("ctlPlay");
  const ctlPlayIcon = document.getElementById("ctlPlayIcon");
  const ctlNext = document.getElementById("ctlNext");
  const ctlMute = document.getElementById("ctlMute");
  const ctlVolIcon = document.getElementById("ctlVolIcon");
  const ctlVolume = document.getElementById("ctlVolume");

  let lastLyric = "";
  let collapseTimer = null;

  function formatTime(sec) {
    if (!Number.isFinite(sec) || sec <= 0) return "0:00";
    const s = Math.floor(sec);
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  }

  function sendControl(action, value = null) {
    if (!invoke) return;
    invoke("send_overlay_command", { action, value }).catch(() => {});
  }

  function reportInteractiveRect() {
    if (!invoke) return;
    const rect = island.getBoundingClientRect();
    invoke("set_overlay_interactive_rect", {
      rect: {
        x: rect.left,
        y: rect.top,
        width: rect.width,
        height: rect.height,
        scale: window.devicePixelRatio || 1,
      },
    }).catch(() => {});
  }

  function scheduleRectReports() {
    reportInteractiveRect();
    setTimeout(reportInteractiveRect, 120);
    setTimeout(reportInteractiveRect, 260);
    setTimeout(reportInteractiveRect, 420);
  }

  // Smooth hover expansion
  island.addEventListener("mouseenter", () => {
    clearTimeout(collapseTimer);
    island.classList.add("expanded");
    scheduleRectReports();
  });

  island.addEventListener("mouseleave", () => {
    clearTimeout(collapseTimer);
    collapseTimer = setTimeout(() => {
      island.classList.remove("expanded");
      scheduleRectReports();
    }, 240);
  });

  island.addEventListener("transitionend", reportInteractiveRect);

  // Controls (non-activating on Windows via WS_EX_NOACTIVATE + WM_MOUSEACTIVATE)
  ctlPrev.addEventListener("click", (e) => {
    e.stopPropagation();
    sendControl("prev");
  });
  ctlPlay.addEventListener("click", (e) => {
    e.stopPropagation();
    sendControl("toggle_play");
  });
  ctlNext.addEventListener("click", (e) => {
    e.stopPropagation();
    sendControl("next");
  });
  ctlMute.addEventListener("click", (e) => {
    e.stopPropagation();
    sendControl("toggle_mute");
  });
  ctlVolume.addEventListener("input", () => {
    const v = Number(ctlVolume.value);
    ctlVolume.style.setProperty("--vol", `${Math.round(v * 100)}%`);
    sendControl("volume", v);
  });
  expTrackFocus.addEventListener("click", () => {
    if (invoke) invoke("show_main_window").catch(() => {});
  });

  function updateVolumeUI(volume, muted) {
    const eff = muted ? 0 : Math.max(0, Math.min(1, Number(volume) || 0));
    ctlVolume.value = String(eff);
    ctlVolume.style.setProperty("--vol", `${Math.round(eff * 100)}%`);
    if (muted || eff <= 0.01) {
      ctlVolIcon.innerHTML = `<path d="M11 5 6 9H3v6h3l5 4z"/><path d="m22 9-6 6M16 9l6 6"/>`;
    } else {
      ctlVolIcon.innerHTML = `<path d="M11 5 6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/>`;
    }
  }

  function applyState(payload) {
    if (!payload) return;
    if (typeof payload.overlay_opacity === "number") {
      document.documentElement.style.setProperty(
        "--island-bg",
        `rgba(9, 9, 11, ${Math.max(0.45, Math.min(1, payload.overlay_opacity))})`
      );
    }

    const track = payload.track;
    const playing = Boolean(payload.playing);
    const pos = Number(payload.position) || 0;
    const dur = Number(payload.duration) || 0;
    const ratio = dur > 0 ? Math.max(0, Math.min(1, pos / dur)) : 0;

    compactProgress.style.transform = `scaleX(${ratio})`;
    expProgressFill.style.width = `${ratio * 100}%`;
    expTime.textContent = dur > 0 ? `${formatTime(pos)} / ${formatTime(dur)}` : formatTime(pos);

    islandEq.classList.toggle("paused", !playing);
    ctlPlayIcon.innerHTML = playing
      ? `<rect x="6.5" y="5" width="4" height="14" rx="1"/><rect x="13.5" y="5" width="4" height="14" rx="1"/>`
      : `<path d="M7 5v14l11-7z"/>`;

    if (typeof payload.volume === "number") {
      updateVolumeUI(payload.volume, Boolean(payload.muted));
    }

    if (!track) {
      island.classList.remove("has-lyric");
      islandLyric.textContent = "YTBG Player · Siap memutar";
      expTitle.textContent = "Belum ada lagu";
      expArtist.textContent = "Buka YTBG Player untuk mulai";
      expNextLyric.textContent = "";
      islandArt.innerHTML = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>`;
      scheduleRectReports();
      return;
    }

    island.classList.toggle("has-lyric", Boolean(payload.lyric));
    const displayLine = payload.lyric || track.title;
    if (displayLine !== lastLyric) {
      lastLyric = displayLine;
      islandLyric.classList.add("swap");
      setTimeout(() => {
        islandLyric.textContent = displayLine;
        islandLyric.classList.remove("swap");
        scheduleRectReports();
      }, 120);
    }

    expTitle.textContent = track.title;
    expArtist.textContent = track.artist;
    expNextLyric.textContent = payload.has_synced && payload.next_lyric && payload.next_lyric !== track.artist
      ? `↳ ${payload.next_lyric}`
      : "";

    if (track.thumbnail) {
      if (islandArt.dataset.src !== track.thumbnail) {
        islandArt.dataset.src = track.thumbnail;
        islandArt.innerHTML = `<img src="${track.thumbnail.replace(/"/g, "&quot;")}" alt="" />`;
      }
    } else {
      islandArt.dataset.src = "";
      islandArt.innerHTML = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>`;
    }
  }

  // Subscribe to player events from main window
  if (listen) {
    listen("player://state", (ev) => applyState(ev.payload));
    listen("player://volume", (ev) => {
      const { volume, muted } = ev.payload || {};
      if (typeof volume === "number") updateVolumeUI(volume, Boolean(muted));
    });
    listen("settings://updated", (ev) => {
      if (ev.payload && typeof ev.payload.overlay_opacity === "number") {
        document.documentElement.style.setProperty(
          "--island-bg",
          `rgba(9, 9, 11, ${Math.max(0.45, Math.min(1, ev.payload.overlay_opacity))})`
        );
      }
    });
  }

  // Report initial bounding box & request initial state
  window.addEventListener("load", () => {
    scheduleRectReports();
    if (emit) {
      emit("player://control", { action: "request_state" });
    }
  });
  window.addEventListener("resize", scheduleRectReports);
  setInterval(reportInteractiveRect, 1200);
})();
