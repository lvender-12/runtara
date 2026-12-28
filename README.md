<p align="center">
  <img src="resources/icons/icon.png" alt="Logo Runtara" width="160">
</p>

# Runtara

Versi aplikasi: **0.4.0**.

Runtara adalah aplikasi desktop Windows untuk mengelola runtime pengembangan lokal. Services menampilkan runtime yang sudah terpasang, sedangkan Packages dan Tools menyediakan katalog pemasangan terpisah.

Runtara mengambil katalog JSON dari GitHub. Manifest disimpan dalam cache lokal agar katalog terakhir tetap tersedia saat offline. Runtime dan tools diunduh hanya ketika pengguna memilih versi dan memasangnya.

## Fitur

- Workspace/project dengan env, `.env`, runtime per project, terminal project, URL lokal, dan konfigurasi PHP.
- Banyak versi runtime berdampingan (`package@version`) dengan pilihan aktif eksplisit.
- Katalog Packages untuk Apache, MySQL, MariaDB, PHP, Redis, PostgreSQL, Node.js, dan package lain di manifest GitHub.
- Katalog Tools untuk phpMyAdmin, Composer, Adminer, dan tool lain di manifest GitHub; instalasi tool web di `tools/` dengan Alias Apache.
- Penelusuran katalog berdasarkan Packages dan Tools.
- Import runtime lokal (PHP, MySQL, Apache), snapshot konfigurasi, serta ekspor/impor setup project.
- Composer workflow, hosts lokal (`*.test`), dan diagnostik sekali klik.
- Services menampilkan runtime terpasang dengan status, port, dan kontrol ON/OFF.
- Shutdown aman: menutup Runtara menghentikan service dan process tree terkait.
- Progres download/ekstraksi dan output workflow di panel Activity.
- Update Manifest yang terpisah dari update aplikasi Runtara.
- Terminal PowerShell dengan PATH runtime (global atau per project).

## Katalog dan cache manifest

Sumber katalog utama:

`https://raw.githubusercontent.com/lvender-12/runtara/main/package/manifests/`

Runtara membaca `index.json`, manifest item, dan manifest versi dari GitHub. Cache lokal berada di `%LOCALAPPDATA%\Runtara\manifests`. Katalog terakhir yang valid dapat dibaca saat offline. Update Manifest tidak memperbarui software yang sudah terpasang.

## Persyaratan pengembangan

- Windows x64.
- Rust stable dengan target MSVC.
- Visual Studio Build Tools dengan workload Desktop development with C++ dan Windows SDK.
- NSIS untuk membuat installer.

## Teknologi

- Rust 2024.
- GPUI 0.3 untuk antarmuka desktop.
- Tokio untuk operasi asynchronous dan pengelolaan proses.
- reqwest untuk mengambil manifest dan mengunduh package.
- Serde JSON dan TOML untuk manifest serta registry lokal.
- SHA-256 untuk validasi download dan ZIP untuk ekstraksi.

## Menjalankan dari source

```powershell
cargo check
cargo run
```

Jalankan suite test otomatis dengan `cargo test`. Test komponen GPUI dan alur klik UI belum ditambahkan; test yang ada memeriksa logika package, project, terminal, proses, dan diagnostik.

Untuk membangun executable release:

```powershell
cargo build --release
.\target\release\runtara.exe
```

## Penggunaan

Services adalah dashboard runtime terpasang. Gunakan kontrol ON/OFF untuk menjalankan atau menghentikan service. Menu titik tiga pada service menyediakan tindakan sesuai status, termasuk membuka folder dan menghapus runtime. Menutup aplikasi menghentikan service yang sedang berjalan.

Menu titik tiga di kanan atas membuka Packages, Tools, dan Update Manifest. Pilih katalog, item, lalu versi untuk melihat tindakan Download & Install atau Remove.

## Penyimpanan

Root data aplikasi dapat ditentukan dengan `RUNTARA_HOME`. Installer menandai direktori instalasi dengan `.runtara-root`; saat development, Runtara memakai direktori repository.

| Path | Isi |
| --- | --- |
| `%LOCALAPPDATA%\Runtara\manifests` | Cache manifest GitHub |
| `bin/` | Runtime yang dipasang |
| `tools/` | Tool yang dipasang (phpMyAdmin, Adminer, Composer, …) |
| `downloads/` | Arsip download sementara |
| `data/mysql/`, `data/mariadb/`, `data/redis/`, `data/postgresql/` | Data database |
| `config/` | Registry, projects, runtime aktif, snapshot, ekspor, dan konfigurasi lokal |
| `logs/` | Output service, error log, dan diagnostik |

Menghapus runtime tidak menghapus data database.

## Installer

Installer NSIS hanya menyertakan executable Runtara. Installer tidak membundel manifest JSON/TOML, runtime package, atau tools. Runtime dan tools diunduh dari katalog setelah aplikasi dijalankan.

Panduan ada di [build dan release](docs/build-release.md), [arsitektur](docs/architecture.md), dan [panduan pengguna](docs/user-guide.md).

## Lisensi

Source Runtara menggunakan MIT. Runtime dan tools pihak ketiga memiliki lisensi masing-masing. Lihat [third-party notices](THIRD_PARTY_NOTICES.md).
