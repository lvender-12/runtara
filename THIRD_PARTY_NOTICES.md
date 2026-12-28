# Pemberitahuan pihak ketiga

Binary Runtara memakai crate open-source pihak ketiga yang tercantum di `Cargo.toml` dan dikunci versinya di `Cargo.lock`: GPUI, gpui_platform, Tokio, Reqwest, futures-util, sha2, serde, toml, zip, uuid, dan embed-resource. Setiap crate memiliki lisensi serta pemberitahuan upstream sendiri. Periksa metadata paket dan file lisensi versi yang tercatat di `Cargo.lock` sebelum mendistribusikan binary.

Installer NSIS saat ini tidak membundel Apache, MySQL, MariaDB, PHP, Redis, PostgreSQL, Node.js, atau tools seperti phpMyAdmin/Composer/Adminer. Manifest package menunjuk ke sumber vendor dan Runtara mengunduh arsip ketika pengguna memasang package. Hak penggunaan dan redistribusi setiap runtime tetap mengikuti lisensi dari vendornya; keberadaan URL atau checksum di manifest bukan izin redistribusi.

Catatan singkat sumber:

- Node.js: unduhan resmi `nodejs.org` (lisensi MIT); SHA-256 dari `SHASUMS256.txt` resmi.
- PostgreSQL: binary Windows dari EnterpriseDB; lisensi PostgreSQL License. SHA-256 di manifest ditandai `unverified` sampai hash resmi dari EDB dapat dikonfirmasi.
- Apache, MySQL, MariaDB, PHP, Redis, Composer, Adminer, phpMyAdmin: mengikuti lisensi dan sumber yang tercantum di masing-masing manifest versi.

Source Runtara sendiri dilisensikan di bawah MIT melalui file `LICENSE`.
