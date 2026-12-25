# Lieshees · Dashboard prototype (Astro)

Prototipe interaktif untuk satu instalasi self-hosted dengan beberapa domain. Antarmuka berbahasa Inggris dan menggunakan tema terang. Seluruh data, pemeriksaan, peristiwa serta tindakan administratif merupakan simulasi lokal. Proyek ini adalah situs Astro statis dengan aset lokal; tidak ada koneksi ke origin, layanan keamanan, backend, API, CDN, maupun aset eksternal.

## Menjalankan

Prasyarat: Node.js 22.23.4 atau lebih baru dan npm.

```sh
npm install
npm run dev      # server pengembangan lokal
npm run build    # build statis ke dist/
npm run preview  # sajikan hasil dist/ secara lokal
```

`npm run dev` menjalankan server pengembangan lokal (default http://localhost:4321). `npm run build` menghasilkan situs statis di folder `dist/`; folder tersebut dapat disajikan oleh file server statis apa pun tanpa internet. Script npm menonaktifkan telemetri Astro (`ASTRO_TELEMETRY_DISABLED=1`), dan `astro.config.mjs` mematikan dev toolbar serta prefetch.

## Skenario penggunaan

1. Overview — pilih domain di header dan rentang waktu. Grafik membagi volume menjadi 48 interval. Sumbu kiri untuk trafik normal dan kanan untuk tinjauan serta blokir. Arahkan pointer atau fokuskan grafik dan tekan panah kiri/kanan. Tabel menampilkan contoh rekaman dari snapshot 25 Desember 2026 pukul 12.00 UTC.
2. Domains — coba app.example dan https://origin.example. Baris baru menunggu verifikasi. Buka menu baris untuk menyimulasikan dua pemeriksaan, lalu pilih Edit domain untuk mengaktifkan proteksi contoh. Perubahan origin membatalkan status verifikasi.
3. Traffic → Request details → Related event → Related incident. Catat hasil tinjauan, ubah status atau pilih Mark as false positive. Di Security events coba pencarian ID, filter dan Load more.
4. Policies — buat draft, bandingkan dengan versi terbit dan pilih Publish. Pilih Rollback pada versi arsip untuk membuat versi baru berdasarkan arsip tersebut. Setiap draft berisi satu pilihan aturan contoh.
5. Rate limiting — buat atau edit aturan, lalu uji jumlah permintaan pada Simulation preview. Pengecualian hanya berupa catatan contoh.
6. Dungeon challenge — pilih domain dan konfigurasi. Setiap peta dibuat secara algoritmik dari seed 32-bit; pilih difficulty Easy/Standard dan varian Auto atau salah satu dari 8 varian (Braided tunnels, Room network, Cavern, Pillared hall, Concentric rings, Spiral keep, Broken lattice, Serpentine path). Klik area permainan lalu gunakan tombol panah atau kontrol layar. Tujuannya mencapai bendera. Tekan New layout untuk seed dan peta baru, atau Restart position untuk mengulang peta yang sama dari posisi awal. Pada difficulty Standard sebagian seed memakai twist rune gate: bendera terkunci sampai rune diambil. Seed, varian, dan status twist/exit tampil sebagai teks, sementara area feedback mengumumkan dinding, gate terkunci, rune diambil, dan penyelesaian. Gunakan Use alternative untuk melewati permainan. Latihan tidak memiliki batas waktu atau efek gerakan. Parameter sesi hanya bagian dari konfigurasi simulasi.
7. Decoy environments — jelajahi empat template dan batas sumber daya. Tidak ada layanan tiruan yang dijalankan.
8. System health — pilih skenario peringatan. Dampaknya hanya terlihat di halaman tersebut. Cek Storage and retention, Security and keys, Audit logs dan Settings untuk alur administrasi.
9. Ctrl atau Cmd + K membuka pencarian. Escape menutup dialog. Navigasi layar kecil melalui tombol menu.

## Data dan batas penggunaan

Gunakan nilai fiktif. Jangan masukkan password, token, kunci atau informasi pribadi. Seluruh perubahan data dan catatan hanya ada dalam memori tab. Muat ulang untuk mengembalikan contoh awal. localStorage hanya menyimpan pilihan halaman dan status pemberitahuan yang ditutup. Prototipe ini tidak memproses trafik nyata, menyimpan rahasia, menguji keamanan atau menerapkan kebijakan.

## Mengembangkan

- Proyek Astro berada di folder ini. `src/pages/index.astro` memuat kerangka semantik (`aside`, `#shell`, `header`, `main#main`, `dialog`, `#toast`) dan memuat aset lokal dari `/assets/`: `css/tailwind.css`, `css/style.css`, serta script `js/icons.js`, `js/dungeon.js`, dan `js/app.js`.
- `public/assets/` berisi aset runtime browser yang disalin apa adanya ke `dist/assets/` saat build: CSS, JS, font `dm.woff2`, dan lisensi. Astro tidak memproses atau mem-bundle ulang aset tersebut, sehingga perilaku UI tetap sama dan tidak ada CDN.
- `public/assets/js/app.js` berisi data contoh, tampilan, interaksi, dan integrasi dungeon. `public/assets/js/icons.js` berisi subset SVG Lucide.
- `public/assets/js/dungeon.js` adalah modul UMD tanpa dependensi yang mengekspor `LiesheesDungeon` (`variants`, `difficulties`, `create`, `begin`, `step`). Setiap varian konkret memakai algoritma pembangkitan berbeda (braided recursive-backtracker, rooms+corridors, cellular automata, pillared hall, concentric rings, spiral, broken lattice, serpentine) dari seed; seed, difficulty, dan varian selalu deterministik. Modul memvalidasi batas, konektivitas, jarak minimum start ke exit, serta twist rune gate.
- `public/assets/css/style.css` mengatur visual dan breakpoint. Grid dungeon memakai variabel CSS `--cols` yang diisi dari lebar peta (11 untuk Easy, 15 untuk Standard). `public/assets/css/tailwind.css` sudah dikompilasi dan tidak perlu build ulang.
- `astro.config.mjs` memakai `output: "static"`, `prefetch: false`, dan `devToolbar: { enabled: false }`; tidak ada adapter, integrasi, atau CDN. Backend belum terhubung; seluruh data dan aksi tetap simulasi lokal di memori tab.
- Pengujian modul dungeon ada di `tests/dungeon.test.cjs` dan memuat `../public/assets/js/dungeon.js`. Dari folder proyek jalankan `node --test tests/dungeon.test.cjs`. Cek sintaks dapat dilakukan dengan `node --check public/assets/js/dungeon.js` dan `node --check public/assets/js/app.js`.
- Verifikasi build: `npm run build` menghasilkan `dist/index.html` dan `dist/assets/...`; `npm run preview` menyajikan folder `dist/` secara lokal.
- Font DM Sans dan ikon Lucide disertai lisensi di `public/assets/`. Ilustrasi kastel dibuat dengan SVG. Metode desain Unslop oleh Damir Sokolovsky (@heydamir), CC BY 4.0.

Pengujian lokal menggunakan Chromium pada lebar 320, 390, 768, 1120 dan 1440 piksel. Belum ada audit kepatuhan WCAG formal.
