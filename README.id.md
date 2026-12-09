<!-- Modified for Tenkai (2026): rewritten for the fork. Original: LOKA by Aufa Nirsad. -->

<div align="center">

<img src="docs/icon.png" width="96" alt="Ikon Tenkai: cincin Lingkar berwarna amber di atas langit malam">

# Tenkai

**Satu mouse dan keyboard untuk setiap komputer di mejamu.**

**Tenkai** membagikan satu mouse, keyboard, clipboard, dan file ke semua komputer di mejamu.

Sumber dan build uji: **https://github.com/haonlabs/tenkai**

</div>

## Pasang

Unduh build unsigned terbaru dari [halaman Releases](https://github.com/haonlabs/tenkai/releases/latest) — tanpa akun GitHub:

- **macOS (Apple Silicon):** `Tenkai_<version>_aarch64.dmg`
- **Windows (x64):** `Tenkai_<version>_x64-setup.exe` (NSIS) atau `Tenkai_<version>_x64_en-US.msi`

Setiap rilis juga menyertakan `SHA256SUMS.txt`.

Karena build tidak ditandatangani, macOS memblokir peluncuran pertama: klik kanan aplikasi → **Open**, atau izinkan di System Settings › Privacy & Security. Di Windows, SmartScreen menampilkan **More info → Run anyway**.

## Apa yang dilakukannya

- **Mouse dan keyboard bersama, ke arah mana pun.** Komputer yang menjalankan Tenkai bisa saling mengendalikan: dorong kursor melewati tepi layar yang menyala dan kursor pindah ke komputer di sebelahnya.
- **Bezel Portal.** Tentukan bagian tepi layar tempat komputer lain berada. Dorong kursor ke sana untuk pindah, dorong melewati sisi jauhnya untuk kembali. **Ctrl+Alt+Esc** atau ketuk **Ctrl** dua kali selalu membawanya pulang.
- **Keyboard, clipboard, dan file mengikuti kursor.** Ketikan pergi ke komputer tempat kursor berada. Salin di satu komputer, tempel di komputer lain. Seret file melewati tepi atau lepaskan di tepinya; file masuk ke `Downloads/Tenkai`.
- **Hanya jaringan lokal.** Pairing menampilkan kode 6 digit yang sama di kedua layar. Setiap koneksi adalah QUIC di atas TLS 1.3, terikat ke fingerprint sertifikat tiap perangkat. Tanpa akun, tanpa server.
- **Tinggal di tray.** Menutup jendela tidak menghentikan berbagi di latar belakang.

Juga tersedia: Android, berbagi folder/suara/notifikasi/mikrofon, terminal, dan simulator ponsel.

## Build dan jalankan

Butuh Node 22+, Rust stable, dan [prasyarat Tauri](https://v2.tauri.app/start/prerequisites/) untuk OS-mu.

```sh
npm ci
npm run tauri dev        # jalankan aplikasi
npm run sim              # jalankan dengan simulasi ponsel
npm run tauri build      # installer/Tenkai.app di src-tauri/target/release/bundle
```

Tes:

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

## Pembaruan

Mulai 0.9.10, Tenkai memperbarui dirinya sendiri: **About → Check again** (atau prompt saat peluncuran) mengunduh pembaruan bertanda tangan dari [rilis Tenkai terbaru](https://github.com/haonlabs/tenkai/releases/latest), memverifikasinya, memasang, dan membuka ulang. Di macOS, izinkan Accessibility lagi setelah setiap pembaruan (Tenkai → About → Allow Accessibility).

## Lisensi

[Apache License 2.0](LICENSE). File yang diubah membawa header "Modified for Tenkai"; semua perubahan tercatat di [CHANGES.md](CHANGES.md).

## Kredit

Tenkai berdasarkan [LOKA](https://github.com/fanrsd/LOKA) karya **Aufa Nirsad**, Apache-2.0. Kedua aplikasi memakai UDP 53318, jadi hapus LOKA sebelum memasang Tenkai. Perbaikan Mac dari pull request LOKA #3 dan #4 oleh **albarmuzaqi**; maskot "Oka" berasal dari LOKA.
