# YTBG Player

Aplikasi pemutar musik desktop **native Windows** ringan berbasis **Rust + Tauri v2** (frontend HTML5 / CSS3 / Vanilla JS murni tanpa framework berat) dengan streaming audio-only via `yt-dlp`, Autoplay/Mode Radio, playlist lokal JSON di AppData, serta overlay **Dynamic Island** ala iPhone dengan lirik sinkron real-time dari LRCLIB.

## Fitur Utama

### 1. Antarmuka Dark Graphite Minimalis & Beranda Rekomendasi (Ala Spotify)
- **Halaman Home** langsung menampilkan rekomendasi tanpa perlu mencari: *Quick-Pick Grid*, *Lanjut Dengarkan*, **Trending di Indonesia** (Apple Music Charts ID), **Top Hits Global** (Deezer Charts), **Indie & Alternatif Indonesia**, serta **Santai & Late Night Chill** dengan cover art HD.
- Dominasi hitam pekat (`#09090b`) dan panel abu-abu grafit/arang bersudut membulat dengan aksen hijau (`#1ed760`).
- **Quick-Access Pill Rail** di sisi paling kiri untuk berpindah cepat antara Home, pencarian, favorit, playlist, radio, toggle Dynamic Island, panel lirik, dan pengaturan.
- **Sidebar Kiri**: `Home`, `Recently Added`, `Artists`, `Albums`, `Liked Songs`, `Playlists` (+ buat playlist cepat), `Made For You`, `Settings`, dan `Log Out` (reset sesi lokal).
- **Kolom Pencarian Terpadu & Instan**: ketik untuk hasil katalog instan (~200–350 ms via Deezer + iTunes open API) atau tempel tautan **YouTube**, **YouTube Music**, atau **Spotify** (dengan deteksi otomatis).
- **Banner Hero Ringkas & Tabel Lagu**: indikator equalizer hijau aktif pada lagu yang sedang diputar, lengkap dengan tombol favorit dan tambah ke playlist.
- **Bottom Player Bar Tipis**: thumbnail, judul & artis, tombol hati, Shuffle / Prev / Play-Pause / Next / Repeat, seekbar aksen hijau, serta kontrol volume & panel lirik/antrean.

### 2. Pemutar Audio-Only Cepat Multi-Engine & Katalog Lokal
- **Katalog Open API Tanpa Key**: mengambil chart, pencarian, dan cover HD dari **Apple Music RSS Charts (ID)**, **Deezer Public API**, dan **iTunes Search API**. *(Catatan: audio full-track Spotify sendiri bersifat DRM tertutup sehingga tidak tersedia sebagai API open-source; YTBG Player menggunakan katalog open API + resolver audio full-track real-time.)*
- **Multi-Engine Audio Resolver (Cepat & Tahan Gagal)**:
  1. **Memory Stream Cache** (0 ms untuk replay/seek/prefetch).
  2. **Pure-Rust YouTube Innertube Direct** (`VISIONOS` → `IOS` → `ANDROID_VR 1.65.10` + `cpn` anti-throttle) tanpa overhead startup Python/subprocess (~300–600 ms langsung menyala!).
  3. **Fallback `yt-dlp` Multi-Client** (`--print`, `--ignore-config`, client fallback) untuk video terenkripsi/SABR & playlist YouTube.
  4. **Auto-Fallback Multi-Kandidat & Auto-Retry**: jika kandidat video #1 ditolak/403/410, backend otomatis mencoba kandidat audio padanan berikutnya (dan frontend menyambung ulang di posisi waktu terakhir).
- **Hover & Queue Prefetching**: otomatis memanaskan stream lagu saat kursor diarahkan ke kartu/baris, 3 lagu teratas Home, serta 2 lagu berikutnya di antrean agar klik **Play** dan **Next** terasa instan.
- **Favorit, Riwayat, Playlist (buat/ubah nama/hapus/tambah/hapus lagu)**, dan pengaturan **volume** disimpan otomatis dalam file JSON atomik di `%APPDATA%\YTBG Player\library.json`.
- **Autoplay & Mode Radio**: saat antrean hampir habis, otomatis mengambil lagu terkait dari katalog cepat, YouTube Mix (`list=RD<id>`), atau pencarian Innertube tanpa mengulang lagu yang sudah diputar.

### 3. Dynamic Island Overlay (Win32 API via Rust)
- Jendela terpisah transparan, frameless, skip taskbar di posisi atas tengah layar.
- Animasi kapsul buka/tutup/hover mulus ala iPhone dengan lirik sinkron real-time via **LRCLIB** (fallback ke judul lagu bila lirik tidak tersedia), tombol Prev / Play-Pause / Next, dan slider volume singkat.
- Integrasi **Win32 API (`windows-sys`)**:
  - `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`, `WS_EX_LAYERED`, `WS_EX_NOACTIVATE` (+ subclass `WM_MOUSEACTIVATE -> MA_NOACTIVATE`) agar klik kontrol tidak mencuri fokus game.
  - **Dynamic Click-Through**: area transparan di luar kapsul memakai `WS_EX_TRANSPARENT` dan hanya dinonaktifkan sementara saat kursor berada di atas kapsul.
  - **Topmost Guard**: interval ringan yang dapat diatur di Settings (default 1500 ms) untuk menegaskan ulang posisi topmost.
  - **DWM Transition Disable** untuk animasi tampil/sembunyi instan tanpa kedip.

> **Catatan Exclusive Fullscreen:** Pada game Windows dengan mode **Exclusive Fullscreen**, sistem dapat membatasi atau menyembunyikan jendela overlay Win32 topmost dibandingkan mode **Borderless Windowed**. Gunakan mode *Borderless Windowed* agar Dynamic Island selalu tampil di atas layar game.

### 4. Cek Update Ringan & Build Otomatis
- Saat startup, aplikasi memeriksa sekali ke GitHub Releases API:
  `https://api.github.com/repos/aril100707-sudo/apk_dekstop/releases/latest`
  Bila tersedia tag versi yang lebih baru, muncul banner kecil dengan info versi dan tombol **Buka Rilis**.
- Workflow GitHub Actions berada di `.github/workflows/build-windows.yml` (`windows-latest`), menjalankan `cargo test`, `npx tauri build`, mengunggah artifact **`YTBG-Player-windows-x64`** (portable `.exe`, NSIS `.exe`, MSI `.msi`), serta otomatis melampirkannya ke GitHub Release saat tag `v*` di-push.

## Struktur Proyek

```text
.
├── .github/workflows/build-windows.yml
├── package.json
├── src/
│   ├── index.html          # Jendela utama YTBG Player
│   ├── styles.css          # Tema dark graphite minimalis
│   ├── app.js              # Logika player, katalog, radio, lirik, updater
│   ├── overlay.html        # Jendela Dynamic Island
│   ├── overlay.css         # Animasi morphing kapsul
│   └── overlay.js          # Kontrol overlay & pelaporan rect click-through
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/
    ├── icons/
    └── src/
        ├── main.rs         # Entrypoint Windows GUI subsystem
        ├── lib.rs          # Tauri v2 builder, commands, system tray
        ├── models.rs       # Struktur data bersama
        ├── storage.rs      # Persistensi JSON atomik di AppData
        ├── ytdlp.rs        # Mesin yt-dlp, Spotify bridge, Radio, Audio Proxy
        ├── lyrics.rs       # Klien LRCLIB & parser timestamp LRC
        ├── updater.rs      # Cek versi GitHub Releases API
        └── overlay_win.rs  # Win32 API topmost, noactivate, click-through, guard
```

## Build & Rilis Windows

### Build otomatis via GitHub Actions
1. Push kode ke branch `main` → artifact **`YTBG-Player-windows-x64`** otomatis tersedia di tab **Actions**.
2. Untuk membuat **GitHub Release** beserta installer `.exe` / `.msi`:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```

### Build lokal (Windows)
Prasyarat: Rust stable (MSVC), Node.js 22+, WebView2 Runtime.
```powershell
npm install
npx tauri dev    # mode pengembangan
npx tauri build  # menghasilkan .exe portable & installer NSIS/MSI
```

### Pengujian Unit Rust
```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib
```