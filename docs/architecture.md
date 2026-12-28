# Arsitektur

Runtara adalah aplikasi desktop Rust 2024 untuk Windows. Antarmuka dibuat dengan GPUI. Tokio menjalankan operasi jaringan, ekstraksi, dan service tanpa memblokir UI.

## Alur aplikasi

```text
GPUI dashboard
    -> workspace / project store
    -> package manager atau tools manager
    -> remote catalog dan local cache
    -> downloader, checksum validator, dan archive extractor
    -> process manager / composer / diagnostics / hosts
    -> Windows process, dialog, elevation, dan browser integration
```

`AppState` menyediakan HTTP client, Tokio handle, dan `ProcessManager` kepada dashboard. `ProcessManager` dibuat di luar loop GPUI agar shutdown service tetap bisa diselesaikan setelah event loop keluar.

## Project / workspace

Profil project disimpan di `config/projects.toml` (`schema_version` saat ini 1). Setiap project menyimpan:

- root folder;
- pilihan runtime per package (`php`, `mysql`, `node`, …) sebagai `package@version` yang terpasang;
- env override dan opsi membaca `.env` (parser terbatas, tanpa eksekusi shell; nilai rahasia tidak dicatat);
- konfigurasi web (document root relatif, port) dan PHP per project;
- domain lokal opsional.

Terminal project, Composer, dan path runtime memakai versi yang dipilih project. Versi aktif global tersimpan terpisah di `config/active_runtimes.toml` dan tidak otomatis memilih versi tertinggi.

## Manifest dan katalog

Sumber manifest adalah branch `main` pada repository Runtara melalui raw GitHub URL. `index.json` mencantumkan item Packages dan Tools. Setiap item mempunyai manifest dan daftar manifest versi.

Saat aplikasi dibuka, Runtara membaca cache `%LOCALAPPDATA%\Runtara\manifests`, lalu mencoba mengambil katalog terbaru. Cache lama tetap digunakan saat jaringan tidak tersedia. Update Manifest hanya mengganti katalog dan definisi instalasi; software yang sudah terpasang tidak diperbarui otomatis.

`schema_version` diperiksa sebelum manifest diaktifkan. Manifest diparsing dan divalidasi sebelum cache baru menggantikan cache aktif. Executable installer tidak menyertakan manifest.

## Modul utama

- `ui/`: dashboard Services, menu Packages/Tools/Workspace, katalog, progres Activity.
- `ui/workspace.rs`: aksi project (terminal, URL, Composer, snapshot, hosts, import/export).
- `project/`: model project, `.env`, web/PHP config, Composer, snapshot, export/import setup.
- `package/catalog.rs`: pengambilan, validasi, cache, dan pembaruan katalog.
- `package/manager.rs`: registry `package@version`, migrasi kunci legacy, unduh, checksum, pemasangan, penghapusan, runtime aktif. Tool web seperti Adminer dipaksa ke `tools/<id>` meskipun cache katalog masih menunjuk path lama.
- `package/import.rs`: deteksi dan registrasi runtime lokal (PHP, MySQL, Apache) tanpa menyalin sumber.
- `package/archive.rs`: ekstraksi ZIP terbatasi ke staging sebelum publikasi.
- `tools/manager.rs`: phpMyAdmin dan Adminer di `tools/<nama>`, Alias Apache (`/phpmyadmin/`, `/adminer/`), plus migrasi dari salinan lama di `bin/apache/htdocs/`.
- `process/manager.rs`: start/stop Apache, PHP FastCGI, MySQL, MariaDB, Redis, dan PostgreSQL sebagai child process. Di Windows tiap service masuk Job Object (`KILL_ON_JOB_CLOSE`) dan dihentikan dengan `taskkill /T` bila perlu. Node.js tidak dijalankan sebagai service.
- `process/win_job.rs`: helper Windows Job Object untuk memastikan process tree ikut mati.
- `terminal/`: PowerShell eksternal dengan PATH runtime (global atau per project).
- `hosts/`: entri hosts bertanda `# runtara:<project-id>`; penulisan dilindungi meminta elevasi UAC secara eksplisit.
- `diagnostics/`: pemeriksaan sekali klik dengan redaksi secret; laporan ke Activity dan `logs/diagnostics-latest.txt`.
- `config/`: root aplikasi dan path konfigurasi.
- `platform/windows/`: folder/URL, dialog folder/teks, dan elevasi file terlindungi.

Services hanya berisi runtime terpasang yang dapat di-start. Tools dan Node.js disimpan terpisah dari service ON/OFF.

## Pemasangan

Installer NSIS menaruh executable Runtara dan membuat folder data lokal. Installer tidak menyalin manifest atau runtime pihak ketiga. Katalog diambil dari GitHub; package dan tool diunduh setelah pengguna memilih versinya.

Download diverifikasi dengan SHA-256 dari manifest sebelum ekstraksi. Entri dengan `sha256: "unverified"` ditolak di UI sampai hash resmi tersedia. Isi arsip melewati validasi path, diekstrak ke staging, lalu dipindahkan ke tujuan.

Registry lama dengan kunci bare (`php`) dimigrasikan ke `php@version` tanpa menghapus instalasi atau data.

## Process dan data

Service dijalankan oleh `ProcessManager`. Konfigurasi service diambil dari versi manifest yang tersimpan dalam cache lokal atau dari import. Database memakai direktori data tersendiri (`data/mysql`, `data/mariadb`, `data/redis`, `data/postgresql`) di luar folder executable.

Saat aplikasi keluar:

1. handler `on_app_quit` memanggil `stop_all` (GPUI hanya menunggu sekitar 200 ms);
2. setelah event loop selesai, `shutdown_blocking` menunggu hingga 10 detik lalu memaksa sisa process tree;
3. penutupan Job Object dan `Drop` pada `ProcessManager` menjadi cadangan terakhir agar worker (misalnya `php-cgi` atau child Apache) tidak tertinggal.

Remove package menghapus file runtime dan entri registry versi terkait. Data database tetap berada di direktori data. Remove tool menghapus versi tool yang dipilih. phpMyAdmin dan Adminer tidak lagi dipasang di dalam `bin/apache/htdocs/`; instalasi hidup di `tools/` dan dilayani lewat Alias Apache.

## Hosts lokal

Runtara hanya menambah/menghapus baris bertanda `# runtara:<project-id>`. Preview dan konfirmasi `YES` ditampilkan sebelum menerapkan. Jika write biasa gagal, Windows meminta izin administrator lewat UAC; elevasi tidak dilakukan diam-diam. Cadangan hosts disimpan di `config/hosts-backups/`.

## Snapshot dan ekspor setup

Snapshot menyimpan metadata dan salinan file konfigurasi Apache/PHP/project di `config/snapshots/` (tanpa data database kecuali dipilih eksplisit). Restore menampilkan daftar file yang diganti dan membutuhkan konfirmasi.

Ekspor setup project memakai `schema_version` format setup (saat ini 1) di `config/exports/`. Secret `.env` tidak disertakan secara default. Import hanya memperbarui profil project; tidak memasang runtime atau mengubah sistem.

## Batas dukungan

- Target package saat ini Windows x64.
- Service dijalankan sebagai child process, bukan Windows Service.
- Instalasi dan start membutuhkan executable yang disediakan versi manifest atau hasil import.
- Checksum PostgreSQL belum diverifikasi dari sumber hash resmi EDB; unduhan diblokir sampai `sha256` resmi ditambahkan.
- Build executable dan installer perlu divalidasi terpisah.

## Test

Jalankan `cargo test` untuk suite otomatis yang tersimpan di `tests/unit/`. Suite ini memvalidasi parser, metadata katalog, registry, project, file konfigurasi, dan beberapa helper proses. Ia tidak mengotomatisasi klik dashboard atau validasi visual.
