<div align="center">

<img src="docs/icon.png" width="96" alt="Ikon Tenkai: cincin Lingkar berwarna amber di atas langit malam">

# Tenkai

**Satu mouse dan keyboard untuk setiap komputer di mejamu.**

Tenkai menyatukan komputer-komputer di mejamu dalam satu kendali: satu mouse, keyboard, clipboard, dan kumpulan file yang dipakai bersama di semua mesin.

Sumber dan build uji: **https://github.com/haonlabs/tenkai**

</div>

## Pasang

Tenkai berjalan di macOS (Apple Silicon) dan Windows (x64). Unduh build terbaru dari [halaman Releases](https://github.com/haonlabs/tenkai/releases/latest) — tanpa akun GitHub:

- **macOS (Apple Silicon):** `Tenkai_<version>_aarch64.dmg`
- **Windows (x64):** `Tenkai_<version>_x64-setup.exe` (NSIS)

Setiap rilis juga menyertakan `SHA256SUMS.txt`.

Build tidak ditandatangani, jadi macOS memblokir peluncuran pertama: klik kanan aplikasi → **Open**, atau izinkan di System Settings › Privacy & Security. Di Windows, SmartScreen menampilkan **More info → Run anyway**.

## Apa yang dilakukannya

- **Satu meja, satu penunjuk.** Geser kursor ke tepi layar dan kursor lanjut ke komputer berikutnya, ke arah mana pun. Keyboard ikut berpindah, jadi ketikan mendarat di tempat kursor berada.
- **Bezel Portal.** Pilih bagian tepi layar yang menghadap komputer lain. Dorong kursor ke sana untuk menyeberang, dorong melewati sisi jauhnya untuk kembali. **Ctrl+Alt+Esc** atau ketuk **Ctrl** dua kali selalu membawa kursor pulang.
- **Clipboard dan file ikut pindah.** Salin di satu komputer, tempel di komputer lain. Seret file melewati tepi, atau lepaskan di tepinya, dan file tiba di `Downloads/Tenkai` di mesin tujuan.
- **Dipasangkan secara lokal, tanpa server.** Kedua layar menampilkan kode 6 digit yang sama untuk pairing. Setiap koneksi adalah QUIC di atas TLS 1.3, terikat ke fingerprint sertifikat tiap perangkat. Tanpa akun dan tanpa cloud.
- **Menunggu di tray.** Menutup jendela tidak menghentikan berbagi di latar belakang.

Juga tersedia: berbagi folder, penerusan suara, pencerminan notifikasi, berbagi mikrofon, dan terminal bawaan.

## Build dan jalankan

Tenkai adalah aplikasi desktop Rust murni di atas [GPUI](https://github.com/zed-industries/gpui) (framework native di balik Zed): tanpa WebView, tanpa Node, dan tanpa npm. Butuh Rust stable, Xcode command-line tools di macOS, dan MSVC build tools di Windows.

```sh
cargo run -p tenkai-app                 # jalankan aplikasi
cargo packager --release -p tenkai-app  # Tenkai.app/.dmg atau .exe NSIS di target/release/bundle
```

Pasang packager sekali dengan `cargo install cargo-packager --version 0.11.8 --locked`.

Tes:

```sh
cargo test --workspace
```

## Pembaruan

Mulai 0.9.10, Tenkai memperbarui dirinya sendiri: **About → Check again** (atau prompt saat peluncuran) mengunduh pembaruan bertanda tangan dari [rilis Tenkai terbaru](https://github.com/haonlabs/tenkai/releases/latest), memverifikasinya, memasang, dan membuka ulang. Di macOS, izinkan Accessibility lagi setelah setiap pembaruan (Tenkai → About → Allow Accessibility).

## Pemecahan masalah

Tenkai memakai port UDP 53318. Jalankan hanya satu aplikasi berbagi mouse pada satu waktu; aplikasi kedua di port yang sama tidak bisa melihat jaringan.

## Lisensi

[Apache License 2.0](LICENSE). Setiap perubahan tercatat di [CHANGES.md](CHANGES.md).

## Kredit

Kredit: Tenkai dimulai sebagai fork dari [LOKA](https://github.com/fanrsd/LOKA) karya Aufa Nirsad (Apache-2.0), dengan perbaikan oleh albarmuzaqi. Lihat NOTICE.
