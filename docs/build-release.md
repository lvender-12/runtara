# Build dan release

Versi aplikasi dikelola di `Cargo.toml` dan harus sama dengan `APP_VERSION` di `installer/runtara.nsi`. Versi saat ini `0.4.0`.

## Prasyarat

- Windows x64.
- Rust stable dengan target MSVC.
- Visual Studio Build Tools, workload Desktop development with C++, dan Windows SDK.
- NSIS untuk menghasilkan installer.
- SignTool dari Windows SDK dan sertifikat code-signing jika artifact akan ditandatangani.

## Development

Dari root repository:

```powershell
cargo fmt --all
cargo check
cargo test
cargo run
```

## Release executable

```powershell
cargo build --release
```

Executable berada di `target\release\runtara.exe`. Untuk membandingkan penggunaan memori aplikasi tanpa parent Cargo, jalankan executable itu langsung.

## Installer NSIS

Setelah release executable berhasil dibuat dan NSIS tersedia:

```powershell
Push-Location installer
makensis runtara.nsi
Pop-Location
```

Script menghasilkan `installer\Runtara-Setup.exe`. Installer hanya menginstal executable Runtara dan membuat folder mutable. Catalog Packages dan Tools diunduh dari GitHub saat aplikasi berjalan dan disimpan di cache lokal. Runtime pihak ketiga diunduh terpisah melalui katalog Runtara. Users diberi hak modify pada `config`, `bin`, `tools`, `downloads`, `data`, dan `logs`.

Runtime pihak ketiga tidak dibundel dalam installer ini. Pengguna mengunduhnya melalui Runtara setelah instalasi.

## Code signing

Urutan signing:

1. Build `target\release\runtara.exe`.
2. Sign executable release.
3. Compile installer NSIS agar installer membawa executable yang sudah ditandatangani.
4. Sign `Runtara-Setup.exe`.
5. Verifikasi tanda tangan kedua file.

Contoh dengan sertifikat code-signing yang tersedia di certificate store Windows:

```powershell
signtool sign /a /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 target\release\runtara.exe
signtool sign /a /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 installer\Runtara-Setup.exe
signtool verify /pa /v target\release\runtara.exe
signtool verify /pa /v installer\Runtara-Setup.exe
```

Jangan commit private key atau password sertifikat. Sertifikat self-signed hanya cocok untuk pengujian pada mesin yang sudah mempercayai sertifikat tersebut.

## Status validasi

`cargo test` menguji suite otomatis non-UI. `cargo build --release` membangun executable optimized, sedangkan NSIS mengemas executable itu menjadi installer. Instalasi dan startup tetap perlu dicek pada Windows. File executable dan installer harus ditandatangani ulang saat sertifikat code-signing tersedia.
