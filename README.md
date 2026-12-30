# Synaptic Code

Aplikasi desktop ringan berisi beberapa agent AI yang membantu membuat dan memperbaiki program langsung di komputermu. Ditulis penuh dengan Rust, tanpa Tauri dan tanpa Node.js. Terinspirasi dari coding agent [pi](https://github.com/earendil-works/pi).

## Yang bisa dilakukan

- **Beberapa agent sekaligus.** Tiap agent punya model, folder kerja, dan obrolan sendiri.
- **Mudah disambungkan.** Masuk dengan akun SynapticAI lalu pilih key, atau tempel API key sendiri. Daftar model diambil otomatis.
- **Izin dulu.** Agent bertanya sebelum mengubah berkas atau menjalankan perintah. Bisa diubah per agent.
- **Browser sendiri.** Tiap agent memakai Chrome dengan profil terpisah dari browser harianmu.
- **Telegram.** Pasangkan bot, lalu beri tugas dan setujui izin dari HP.
- **HP Android.** Kendalikan agent di komputer dari HP lewat WiFi yang sama, tanpa server (masih baru, belum diuji di HP).
- **Skill.** Petunjuk kerja yang dipanggil dengan `/skill:nama`.
- **Mode terang dan gelap.**

## Memakai Telegram

1. Buat bot lewat @BotFather, lalu salin tokennya.
2. Buka **Pengaturan > Telegram** dan tempel tokennya.
3. Kirim kode yang muncul di aplikasi ke bot itu. Setelah itu hanya akunmu yang dilayani.

Komputer yang benar-benar tidur tidak bisa bekerja. Nyalakan **Pengaturan > Tetap hidup** supaya komputer tidak tertidur, atau jalankan di server:

```
SYNAPTIC_TELEGRAM_TOKEN=... synaptic-code --headless
```

## Memakai HP Android

1. Sambungkan HP dan komputer ke WiFi yang sama.
2. Di komputer, buka **Pengaturan > HP**, lalu nyalakan.
3. Buka aplikasi di HP dan ketik kode yang tampil di komputer.

Isi percakapan terenkripsi dan tidak melewati server. Komputer dan Synaptic Code harus tetap terbuka. Kalau komputer tidak ketemu, isi alamatnya di HP; WiFi tamu biasanya memblokir sambungan antarperangkat.

## Membangun aplikasi Android

Yang dibutuhkan: [Rust](https://rustup.rs) dan Android Studio dengan SDK 36 serta NDK 28.2.13676358 (SDK Manager > SDK Tools > NDK).

```
rustup target add aarch64-linux-android
cargo install cargo-ndk
```

Buka folder `android` di Android Studio, sambungkan HP dengan USB debugging, lalu tekan Run. Dari terminal, dengan Gradle 9.6 atau lebih baru dan `ANDROID_HOME` yang sudah diisi:

```
cd android
gradle installDebug
adb logcat -s SynapticCode RustStdoutStderr AndroidRuntime
```

Untuk emulator di PC Intel/AMD, tambahkan `rustup target add x86_64-linux-android` dan opsi `-Pabi=x86_64`. Tampilan HP juga bisa dicoba di komputer: `cargo run -p synaptic-android --example layar_hp`.

## Membangun di tiap perangkat

Pasang [Rust](https://rustup.rs) lebih dulu, lalu jalankan `cargo build --release`. Hasilnya ada di `target/release`.

| Sistem | Yang juga dibutuhkan | Status |
| --- | --- | --- |
| macOS 11+ | Xcode Command Line Tools. Untuk `.dmg`: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, lalu `packaging/mac.sh` | Teruji di Apple Silicon |
| Windows 10+ | Visual Studio Build Tools (C++) dan CMake | Belum diuji |
| Linux | `build-essential cmake libgl1 libegl1 libxkbcommon0 libxkbcommon-x11-0` | Belum diuji |

Pemasang Windows (belum diuji), dari folder `packaging` dengan [NSIS](https://nsis.sourceforge.io):

```
makensis /DVERSION=0.1.0 /DEXE=..\target\release\synaptic-code.exe /DOUT=SynapticCode-setup.exe windows.nsi
```

## Susunan kode

- `src/domain`: aturan inti, tanpa urusan luar
- `src/application`: alur kerja agent dan daftar port
- `src/adapters/inbound`: jendela, Telegram, HP, terminal
- `src/adapters/outbound`: AI, penyimpanan, browser, akun
- `remote`: bahasa dan sambungan terkunci antara HP dan komputer
- `android`: aplikasi HP, dengan susunan domain, application, dan adapters yang sama

Uji: `cargo test --workspace`, dan `tests/layar.sh folder-gambar` untuk uji layar.

## Lisensi

MIT. Bagian yang diadaptasi dari pi memakai lisensi di `LICENSE-pi`.
