# Panduan pengguna

## Katalog Packages dan Tools

Tekan menu titik tiga di kanan atas.

1. Pilih **Packages** atau **Tools**.
2. Pilih item dari katalog.
3. Pilih versinya.
4. Pilih **Download & Install**. Tool yang sudah terpasang dapat dihapus dari baris versi dengan **Remove**.

Katalog diambil dari GitHub dan disimpan di `%LOCALAPPDATA%\Runtara\manifests`. Saat offline, Runtara mencoba menggunakan cache terakhir yang tersedia. Pilih **Update Manifest** untuk memperbarui daftar item dan versi. Tindakan ini tidak mengubah runtime yang sudah dipasang.

Beberapa versi package dapat terpasang berdampingan sebagai `package@version`. Versi tertinggi tidak otomatis aktif; pilih versi aktif global atau versi per project dari menu **Workspace**.

## Workspace / project

Dari menu titik tiga pilih **Workspace**:

1. **Add Project** — pilih folder root project.
2. **Select Project** — aktifkan project dengan ID yang ditampilkan.
3. Tetapkan runtime (**Set Project PHP**, **Set Project Node**, **Set Project DB**).
4. **Project Terminal** membuka PowerShell di folder project dengan PATH dan env project (termasuk `.env` jika diaktifkan).
5. **Web Settings** mengatur document root relatif dan port; **Open Project URL** membuka URL lokal setelah validasi.
6. **Apply PHP Config** menulis `php.ini` khusus project (dengan backup) tanpa mengubah konfigurasi global diam-diam.
7. **Composer Install** menjalankan Composer terkelola Runtara dengan PHP project; output muncul di Activity.
8. **Create Snapshot** / **Restore Snapshot** untuk konfigurasi.
9. **Export Setup** / **Import Setup** untuk berbagi konfigurasi nonrahasia (secret tidak ikut secara default).
10. **Import Runtime** mendaftarkan folder PHP/MySQL/Apache yang sudah ada tanpa menyalin file.
11. **Apply Local Host** / **Remove Local Host** mengelola domain seperti `myapp.test`.

Ringkasan project aktif tampil di atas daftar Services. Tombol **Terminal** dan **Web** di footer memakai project aktif bila ada; **Diagnose** menjalankan pemeriksaan sekali klik.

## Services

Services menampilkan runtime yang sudah terpasang. Package yang belum terpasang hanya muncul di katalog Packages. Node.js dipasang dari katalog tetapi tidak muncul sebagai service ON/OFF; gunakan lewat project terminal.

Gunakan kontrol ON/OFF untuk menjalankan atau menghentikan service. Baris service yang berjalan menampilkan durasi dan port. Panel Activity mencatat status operasi, termasuk progres download dan ekstraksi.

Menu titik tiga pada service menyediakan **Open Folder** dan **Remove**. Service yang sedang berjalan harus dihentikan sebelum dihapus. Menghapus runtime tidak menghapus data database.

MySQL dan MariaDB memakai port default yang sama, 3306, jadi jalankan salah satu saja pada satu waktu. Redis memakai port 6379. PostgreSQL memakai 5432. Apache dan PHP memakai port yang ditentukan manifest versinya.

Menutup jendela Runtara menghentikan semua service yang dikelola aplikasi, termasuk process tree worker (misalnya child Apache atau `php-cgi`).

## Tools

Tools merupakan instalasi terpisah dan tidak otomatis menjadi service. Dari menu **Tools**, pilih tool dan versi. Jika sudah terpasang, pilih **Remove** pada versi tersebut untuk menghapusnya.

phpMyAdmin dipasang di `tools/phpmyadmin` dan dilayani lewat route Apache `/phpmyadmin/`. Untuk membukanya, pasang dan jalankan Apache serta PHP, lalu jalankan MySQL atau MariaDB. Pilih **Open phpMyAdmin** dari menu Tools. Runtara menyiapkan Alias Apache lokal dan membuka browser setelah memeriksa endpoint. Salinan lama di `bin/apache/htdocs/phpmyadmin` dapat dipindahkan ke `tools/phpmyadmin` saat Apache sedang berhenti.

phpMyAdmin memakai autentikasi cookie. Masukkan kredensial database yang berlaku; Runtara tidak mengganti password database.

Adminer dipasang ke `tools/adminer/` (biasanya `index.php` atau `adminer.php`) dan dilayani lewat route `/adminer/`. Alias Apache untuk Adminer dipasang saat Apache di-start jika file Adminer sudah ada. Setelah Apache, PHP, dan server database berjalan, buka `http://localhost/adminer/` di browser. Login menggunakan kredensial database yang berlaku.

## Hosts lokal

**Apply Local Host** menampilkan preview baris hosts dan meminta ketik `YES`. Windows dapat menampilkan dialog UAC karena file hosts dilindungi. Runtara hanya mengubah baris bertanda `# runtara:<project-id>`. Cadangan ada di `config/hosts-backups/`. **Remove Local Host** hanya menghapus entri bertanda Runtara untuk project aktif.

## Diagnostik

**Diagnostics** (menu) atau **Diagnose** (footer) memeriksa root aplikasi, izin config, runtime terpasang, port, cache manifest, dan project. Hasil di-redaksi agar aman disalin; laporan juga disimpan di `logs/diagnostics-latest.txt`.

## Terminal

Pilih **Terminal** pada bar bawah. Jika ada project aktif, terminal dibuka di folder project dengan environment project; jika tidak, terminal dibuka di root Runtara dengan PATH runtime terpasang. Client Redis dijalankan dengan `redis-cli`, bukan `redis`.

PATH hanya berlaku untuk sesi PowerShell yang dibuka Runtara dan child process-nya.

## File lokal

- `%LOCALAPPDATA%\Runtara\manifests`: cache JSON manifest.
- `bin/`: runtime yang dipasang.
- `tools/`: tools yang dipasang (phpMyAdmin, Adminer, Composer, dan tool katalog lain).
- `config/`: registry, `projects.toml`, `active_runtimes.toml`, snapshot, ekspor, cadangan hosts, dan konfigurasi lokal (termasuk Alias Apache di `config/apache/httpd.conf`).
- `data/mysql/`, `data/mariadb/`, `data/redis/`, `data/postgresql/`: data database.
- `downloads/`: arsip sementara.
- `logs/`: output service, error log, dan laporan diagnostik.

`RUNTARA_HOME` dapat dipakai untuk memilih root file aplikasi. Jangan hapus folder `data/` jika ingin mempertahankan database.

## Troubleshooting

| Gejala | Pemeriksaan |
| --- | --- |
| Katalog kosong atau tidak bisa dibuka | Cek koneksi ke GitHub atau cache `%LOCALAPPDATA%\Runtara\manifests`. |
| Download gagal | Periksa koneksi dan pesan di Activity. Download yang belum selesai akan dicoba ulang. |
| Checksum tidak cocok / No checksum | Package ditolak sebelum ekstraksi. Hash resmi belum tersedia (mis. PostgreSQL) atau tidak cocok. |
| Service gagal start | Periksa `logs/<service>.log`, port, executable, dan data/config service. Pilih versi aktif jika banyak versi terpasang. |
| MySQL atau MariaDB gagal start | Pastikan service lain tidak memakai port 3306 dan folder data dapat ditulis. |
| Redis command tidak ditemukan | Buka terminal PowerShell baru dari Runtara lalu gunakan `redis-cli`. |
| phpMyAdmin mengembalikan HTTP 404 atau 500 | Pastikan Apache dan PHP berjalan, instalasi ada di `tools/phpmyadmin`, lalu periksa Alias di `config/apache/httpd.conf` serta log Apache/PHP. |
| Adminer mengembalikan HTTP 404 | Pastikan Adminer ada di `tools/adminer`, Apache sudah di-start ulang setelah instalasi, dan route `/adminer/` ada di `config/apache/httpd.conf`. |
| Proses runtime masih hidup setelah Runtara ditutup | Tutup Runtara sekali lagi dari build terbaru, atau hentikan proses terkait (`httpd`, `php-cgi`, `mysqld`, dan sejenisnya) lewat Task Manager. |
| Hosts gagal ditulis | Konfirmasi UAC; pulihkan dari `config/hosts-backups/` bila perlu. |
| Composer gagal | Pastikan Composer terpasang, PHP project dipilih, dan folder project valid. |
