# Synaptic Code

Aplikasi ringan untuk komputer dan HP Android berisi beberapa agent AI yang membantu anda menyelesaikan pekerjaan: membuat program, mengubah berkas, sampai bekerja di server. Ditulis penuh dengan Rust, tanpa Tauri dan tanpa Node.js. Terinspirasi dari coding agent [pi](https://github.com/earendil-works/pi).

## Pasang di Mac

Buka Terminal, tempel perintah ini, lalu tekan Enter. Jenis chip dikenali otomatis, dan perintah yang sama dipakai untuk memperbarui.

```
curl -fsSL https://synapticai.id/instal.sh | bash
```

Butuh macOS 11 atau lebih baru. Skripnya bisa dibaca dulu di [synapticai.id/instal.sh](https://synapticai.id/instal.sh).

## Yang bisa dilakukan

- **Beberapa agent sekaligus.** Tiap agent punya model, folder kerja, dan obrolan sendiri.
- **Mudah disambungkan.** Masuk dengan email dan kata sandi akun SynapticAI lalu pilih key, atau pakai API key SynapticAI. Daftar model diambil otomatis.
- **Izin dulu.** Agent bertanya sebelum mengubah berkas atau menjalankan perintah. Bisa diubah per agent.
- **Browser sendiri.** Tiap agent memakai Chrome dengan profil terpisah dari browser harianmu.
- **Telegram.** Pasangkan bot, lalu beri tugas dan setujui izin dari HP.
- **Server lewat SSH.** Saat membuat agent, pilih Server (SSH), lalu isi IP dan kata sandi. Berkas, perintah, dan build berjalan di server itu. Bisa dari komputer maupun HP.
- **Dokumen.** Baca dan ubah ringan Word serta Excel; baca, gabung, pisah, dan buat PDF. Tulisan di dalam PDF yang sudah jadi tidak bisa diubah.
- **Ganti akun dan perangkat.** Klik nama di kiri atas untuk berpindah akun, komputer lain, atau server. Agent dan obrolan tiap tempat terpisah.
- **Sisa kuota.** Sisa kredit atau token dari key akun SynapticAI tampil di kiri bawah.
- **HP Android.** Agent bisa bekerja langsung di HP, di server, atau mengendalikan komputer lewat WiFi yang sama (masih baru, belum diuji di HP).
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

## Agent di server

Kata sandi atau kunci SSH hanya disimpan di perangkatmu. Identitas server dicatat saat pertama tersambung; kalau berubah, sambungan ditolak sampai kamu sendiri yang menyetujuinya.

## Mengendalikan komputer lain

1. Di komputer yang mau dikendalikan, buka **Pengaturan > Perangkat**, lalu nyalakan izinnya.
2. Di komputer yang kamu pegang, klik nama di kiri atas, pilih **Hubungkan komputer lain**, lalu ketik kodenya.

Keduanya harus di WiFi yang sama dan aplikasinya terbuka. Obrolan dan berkas tetap tersimpan di komputer yang dikendalikan. Daftar komputer mengikuti akun yang sedang aktif.

## Memakai HP Android

Butuh Android 11 atau lebih baru. Agent dibagi menjadi **Di HP ini**, **Di server**, dan **Di komputer**.

Agent di HP butuh izin **akses semua berkas**, yang dibuka dari kartu di beranda. Agent bekerja di folder yang kamu pilih dan bertanya sebelum mengubah apa pun. Biarkan aplikasi terbuka selama agent bekerja, karena Android bisa menghentikan aplikasi di latar belakang. Menulis dan mengubah kode bisa di HP, tetapi alat build seperti Node.js atau Python tidak tersedia di sana; pakai agent server untuk itu.

Untuk mengendalikan komputer:

1. Sambungkan HP dan komputer ke WiFi yang sama.
2. Di komputer, buka **Pengaturan > Perangkat**, lalu nyalakan.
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

- `core/src/domain`: aturan inti, tanpa urusan luar
- `core/src/application`: alur kerja agent dan daftar port
- `core/src/adapters`: AI, penyimpanan, akun, SSH, dan dokumen; dipakai komputer dan HP
- `src/adapters/inbound`: jendela, Telegram, HP, terminal
- `src/adapters/outbound`: browser, pencegah tidur, Telegram
- `remote`: bahasa dan sambungan terkunci antarperangkat
- `android`: aplikasi HP, memakai `core` yang sama

Uji: `cargo test --workspace`, dan `tests/layar.sh folder-gambar` untuk uji layar.

## Code signing policy

See the [code signing policy](CODE_SIGNING.md) and [privacy policy](PRIVACY.md). Rilis Windows saat ini belum ditandatangani.

## Lisensi

MIT. Bagian yang diadaptasi dari pi memakai lisensi di `LICENSE-pi`.
