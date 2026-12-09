<!-- Modified for Tenkai (2026): rewritten for the fork. Original: LOKA by Aufa Nirsad. -->

<div align="center">

<img src="docs/icon.png" width="96" alt="Ikon Tenkai: cincin Lingkar berwarna amber di atas langit malam">

# Tenkai

**Satu mouse dan keyboard untuk setiap komputer di mejamu.**

**Tenkai** berdasarkan [LOKA](https://github.com/fanrsd/LOKA) karya **Aufa Nirsad**, digunakan di bawah Apache License 2.0. Ini fork independen, tidak berafiliasi dengan atau didukung oleh proyek LOKA.

Fork ini dimulai dari LOKA 0.9.9 dan berfokus pada dukungan multi-monitor Windows, scroll yang bisa diatur dan halus, serta dua perbaikan Mac dari pull request LOKA #3 dan #4 (oleh **albarmuzaqi**). Lihat [CHANGES.md](CHANGES.md) untuk perubahan sejauh ini.

</div>

## Apa yang dilakukannya

- **Mouse dan keyboard bersama, ke arah mana pun.** Komputer yang menjalankan Tenkai (atau LOKA) bisa saling mengendalikan: dorong kursor melewati tepi layar yang menyala dan kursor pindah ke komputer di sebelahnya.
- **Bezel Portal.** Tentukan bagian tepi layar tempat komputer lain berada. Dorong kursor ke sana untuk pindah, dorong melewati sisi jauhnya untuk kembali. **Ctrl+Alt+Esc** atau ketuk **Ctrl** dua kali selalu membawanya pulang.
- **Keyboard, clipboard, dan file mengikuti kursor.** Ketikan pergi ke komputer tempat kursor berada. Salin di satu komputer, tempel di komputer lain. Seret file melewati tepi atau lepaskan di tepinya; file masuk ke `Downloads/Tenkai`.
- **Hanya jaringan lokal.** Pairing menampilkan kode 6 digit yang sama di kedua layar. Setiap koneksi adalah QUIC di atas TLS 1.3, terikat ke fingerprint sertifikat tiap perangkat. Tanpa akun, tanpa server.
- **Tinggal di tray.** Menutup jendela tidak menghentikan berbagi di latar belakang.

Fitur LOKA lainnya — Android, berbagi folder/suara/notifikasi/mikrofon, terminal, simulator ponsel — masih ada; lihat [dokumentasi LOKA](https://github.com/fanrsd/LOKA) untuk cara kerjanya.

## Kompatibilitas dengan LOKA

Tenkai sengaja mempertahankan pengenal protokol jaringan LOKA (ALPN `loka/2`, nama sertifikat `loka`, penemuan UDP 53318, dan format wire) agar komputer Tenkai tetap bisa pairing dengan komputer yang menjalankan LOKA. Itu pengenal protokol, bukan merek.

Kedua aplikasi memakai UDP 53318, jadi **hapus LOKA sebelum memasang Tenkai** di sebuah komputer. Tenkai memakai bundle id baru (`dev.tenkai.app`), jadi folder datanya mulai dari awal: lakukan pairing ulang.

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

Pembaruan otomatis di dalam aplikasi **dimatikan** di Tenkai: endpoint dan kunci tanda tangan updater LOKA akan memasang LOKA menimpa fork ini. Pasang build Tenkai baru dari tempat fork ini menerbitkannya.

## Kredit

- [LOKA](https://github.com/fanrsd/LOKA) karya **Aufa Nirsad**, proyek aslinya. Tenkai adalah versi modifikasi dari LOKA 0.9.9 (commit `8aeaeb6`).
- **albarmuzaqi** untuk perbaikan Mac di pull request LOKA #3 dan #4.
- Maskot dan karya seni "Oka" berasal dari LOKA.

## Lisensi

[Apache License 2.0](LICENSE). [NOTICE](NOTICE) upstream dipertahankan apa adanya dan bagian Tenkai ditambahkan. File yang diubah membawa header "Modified for Tenkai"; semua perubahan tercatat di [CHANGES.md](CHANGES.md).
