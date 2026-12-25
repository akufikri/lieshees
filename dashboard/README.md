# Lieshees · Dashboard (Astro)

Dasbor operasi Lieshees: situs Astro statis dengan aset lokal yang terhubung ke API backend Lieshees pada origin yang sama (`/api/v1/...` dan `/health/...`). Tidak ada CDN, aset eksternal, atau telemetri Astro.

## Menjalankan bersama backend lokal

1. Build frontend:

```sh
cd dashboard
npm install
npm run build      # menghasilkan dashboard/dist/
```

2. Jalankan backend Lieshees dengan `static_dir` mengarah ke `dashboard/dist` (path absolut) agar backend menyajikan dasbor dan API pada origin yang sama. Contoh konfigurasi (`config.json`):

```json
{
  "bind": "127.0.0.1:8081",
  "db_path": "/path/ke/data/lieshees.db",
  "snapshot_path": "/path/ke/data/snapshot.json",
  "master_key_path": "/path/ke/data/master.key",
  "static_dir": "/path/ke/lieshees/dashboard/dist",
  "secure_cookies": false
}
```

3. Buat akun admin (password dibaca dari satu baris stdin; keluaran menampilkan secret TOTP dan recovery code sekali):

```sh
printf '%s\n' 'kata-sandi-kuat' | cargo run -p lieshees-backend -- create-admin --config config.json --username admin
cargo run -p lieshees-backend -- serve --config config.json
```

4. Buka `http://127.0.0.1:8081/` (sesuai `bind`).

Catatan `secure_cookies`: default backend adalah `true`, yang memakai cookie `__Host-lieshees_admin` (wajib HTTPS). Untuk pengembangan lokal via `http://localhost`/`http://127.0.0.1`, set `secure_cookies: false` agar cookie sesi `lieshees_admin` bisa dipakai. Di belakang HTTPS, biarkan `true`. Cookie sesi selalu `HttpOnly`, `SameSite=Strict`, `Path=/`.

Untuk pengembangan UI tanpa backend, `npm run dev` (default `http://localhost:4321`) tetap bisa dipakai; layar login akan menampilkan pesan bahwa backend tidak dapat dijangkau karena fetch ke `/api/v1/...` tidak memiliki backend pada origin tersebut.

## Alur autentikasi

- Saat halaman dibuka, dasbor memanggil `GET /api/v1/auth/session` (cookie sesi) untuk memeriksa identitas.
- Jika belum ada sesi (401), backend tidak dapat dijangkau, atau sesi ada tetapi `sessionStorage` tab ini tidak memiliki CSRF token, layar login ditampilkan menggantikan dasbor.
- Login: `POST /api/v1/auth/login` dengan `{username, password, totp_code}` atau `{username, password, recovery_code}`. Pilih metode **Authenticator code (TOTP)** untuk kode 6 digit dari aplikasi autentikator, atau **Recovery code** untuk satu recovery code sekali pakai. Backend menolak bila keduanya diisi atau keduanya kosong.
- Setelah sukses, `csrf_token` dan `user` disimpan di `sessionStorage` tab (`lieshees-csrf`, `lieshees-user`); cookie sesi diset backend sebagai `HttpOnly` sehingga tidak dapat dibaca JavaScript. Semua mutasi mengirim `X-CSRF-Token`; setiap request mengirim `X-Request-Id`.
- Error 401 saat login menampilkan pesan generik; error 429 menampilkan pesan rate limit dan waktu `Retry-After` bila tersedia. Error API lain menampilkan `code` dan `message` dari envelope `{error:{code,message,details,request_id}}`.
- Jika ada respons 401 dari API setelah login, sesi lokal dibersihkan dan layar login muncul lagi.
- Dialog akun menampilkan username dan role asli dari backend, serta tombol **Log out** (`POST /api/v1/auth/logout` dengan `X-CSRF-Token`) yang membersihkan `sessionStorage` dan kembali ke layar login.

## Halaman live

Dasbor tidak memuat data mock, sampel, angka contoh, atau grafik simulasi. Semua angka dan baris operasional berasal dari API backend same-origin; state kosong ditampilkan bila tabel backend memang kosong.

Halaman live (memakai API backend same-origin):

- **Overview** — metrik live dari `/api/v1/metrics` (snapshot version, domain/policy/event/incident/audit), status kesiapan `/health/ready`, ringkasan trafik dari `/api/v1/traffic`, insiden terbaru dan domain terproteksi.
- **Domains** — daftar domain (`GET /api/v1/domains`), tambah domain (`POST /api/v1/domains`, instruksi TXT `name`/`value`/`expires_at` ditampilkan sekali setelah pembuatan), verifikasi (`POST /api/v1/domains/{id}/verify`), ubah upstream (`PATCH /api/v1/domains/{id}`). Tidak ada aksi hapus karena backend belum menyediakannya.
- **Traffic** — agregat event 14 hari dari `/api/v1/traffic` (volume harian, action breakdown, recent events).
- **Security events** — `GET /api/v1/events` dengan paginasi cursor (`next_cursor`), filter lokal, dan modal detail read-only.
- **Incidents** — `GET /api/v1/incidents` dengan paginasi cursor dan modal detail read-only.
- **Policies** — daftar versi policy (`GET /api/v1/policies`), buat draft untuk domain terverifikasi dengan dokumen `{"mode":"observe"}` (`POST /api/v1/policies`), publish (`POST /api/v1/policies/{id}/publish`), rollback ke versi `superseded` (`POST /api/v1/policies/{id}/rollback`), menampilkan state, versi, dan `snapshot_version` dari respons.
- **Rate limiting** — konfigurasi login limiter dan status traffic throttling dari `/api/v1/rate-limits`.
- **Decoy environments** — inventaris sesi decoy dari `/api/v1/decoy`.
- **System health** — status `/health/ready` dan metrik `/api/v1/metrics`.
- **Storage and retention** — ukuran database/WAL/snapshot, jumlah record, dan default retention dari `/api/v1/storage`.
- **Security and keys** — metadata key, token API, sesi aktif, dan recovery code dari `/api/v1/security` (tanpa hash/ciphertext).
- **Audit logs** — `GET /api/v1/audit` dengan paginasi cursor, menampilkan actor, action, target, time, outcome, dan policy version; detail read-only.
- **Settings** — konfigurasi runtime dari `/api/v1/settings`.

Halaman lain:

- **Dungeon challenge** — pratinjau algoritmik sisi klien (lihat bagian di bawah), bukan verifikasi backend.
- **Documentation** dan **Help** — teks panduan statis.

Badge header (**Live backend**, **Client-side preview**, **Static reference**) dan footer menjelaskan status tiap halaman.

## Dungeon challenge

Halaman Dungeon challenge adalah pratinjau latihan sisi klien tanpa data atau statistik palsu: setiap peta dibuat algoritmik dari seed 32-bit, difficulty Easy/Standard, varian Auto atau salah satu dari 8 varian (Braided tunnels, Room network, Cavern, Pillared hall, Concentric rings, Spiral keep, Broken lattice, Serpentine path). Klik area permainan lalu gunakan tombol panah atau kontrol layar; tujuan mencapai bendera. **New layout** membuat seed dan peta baru, **Restart position** mengulang peta sama dari posisi awal. Pada difficulty Standard sebagian seed memakai twist rune gate: bendera terkunci sampai rune diambil. Seed, varian, dan status twist/exit tampil sebagai teks; area feedback mengumumkan dinding, gate terkunci, rune diambil, dan penyelesaian. Tidak ada metrik tingkat penyelesaian, konfigurasi domain, atau verifikasi visitor di halaman ini; backend belum mengeluarkan atau memverifikasi challenge.

## Mengembangkan dan verifikasi

- `src/pages/index.astro` memuat kerangka semantik (layar boot, `#authGate` untuk login, `aside`, `#shell`, `header`, `main#main`, `dialog`, `#toast`) dan memuat aset lokal dari `/assets/`: `css/tailwind.css`, `css/style.css`, `js/icons.js`, `js/dungeon.js`, `js/operational-views.js`, `js/app.js`.
- `public/assets/js/app.js` berisi klien API, gate login, state resource generik, halaman inti, dan integrasi dungeon. `public/assets/js/operational-views.js` berisi view Traffic, Rate limiting, Decoy environments, Storage and retention, Security and keys, dan Settings yang menerima `state` dan helper UI lewat factory `LiesheesOperationalViews.create(ctx)`. `public/assets/js/icons.js` berisi subset SVG Lucide. `public/assets/js/dungeon.js` adalah modul UMD tanpa dependensi (`LiesheesDungeon`: `variants`, `difficulties`, `create`, `begin`, `step`) dengan generator deterministik per varian.
- `public/assets/css/style.css` mengatur visual, breakpoint, serta komponen login gate, badge status halaman (`mode-badge`), grafik batang trafik, state loading/error/empty, dan tabel/form. `public/assets/css/tailwind.css` sudah dikompilasi.
- `astro.config.mjs` memakai `output: "static"`, `prefetch: false`, dan `devToolbar: { enabled: false }`; script npm menonaktifkan telemetri Astro (`ASTRO_TELEMETRY_DISABLED=1`).
- Pengujian modul dungeon ada di `tests/dungeon.test.cjs` dan memuat `../public/assets/js/dungeon.js`:

```sh
node --check public/assets/js/app.js
node --check public/assets/js/operational-views.js
node --test tests/dungeon.test.cjs
npm run build
```

- `npm run preview` menyajikan `dist/` secara lokal. Font DM Sans dan ikon Lucide disertai lisensi di `public/assets/`. Ilustrasi kastel dibuat dengan SVG. Metode desain Unslop oleh Damir Sokolovsky (@heydamir), CC BY 4.0.

Pengujian lokal menggunakan Chromium pada lebar 320, 390, 768, 1120 dan 1440 piksel. Belum ada audit kepatuhan WCAG formal.
