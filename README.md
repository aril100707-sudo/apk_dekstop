# AI Council Bridge

## Build lewat GitHub
1. Buat repository baru di github.com, dengan branch `main`.
2. Ekstrak ZIP, lalu unggah **isi** folder `ai-council-bridge` memakai GitHub Desktop (Add existing repository, buat repository, Publish).
   Jika upload lewat browser, folder `.github` sering terlewat: buat manual dengan Add file > Create new file, ketik `.github/workflows/build-windows.yml`, tempel isinya.
3. Buka tab **Actions** > Build Windows. Setelah hijau, unduh artifact **AI-Council-Bridge-Windows** (ZIP berisi Setup dan Portable `.exe`).
4. Untuk Release: buat tag `v1.0.0` (ganti dengan `v1.3.0`, sesuai `version` di package.json).

## Pemakaian
1. Perlu Google Chrome. Klik **Login / buka di Chrome**, login, lalu tutup semua jendela Chrome itu.
2. Tulis topik, pilih ronde, **Mulai Diskusi**.
3. Selama diskusi, ketik arahan lalu **Kirim ke grup**. Sebut `@chatgpt`, `@gemini`, atau `@claude` untuk memberi giliran tambahan.
4. Jika gagal membaca balasan, edit `selectors.json` (tombol di sidebar). Berlaku pada giliran berikutnya.

## Catatan
- Otomasi web AI dapat melanggar ketentuan layanan penyedia dan berisiko akun dibatasi.
- Google bisa menolak login di browser tertanam.
- Skrip eksekusi **tidak di-sandbox**. Baca sebelum menyetujui.
- `.exe` tidak ditandatangani, jadi SmartScreen mungkin memperingatkan.
