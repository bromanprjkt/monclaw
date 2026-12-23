# MonClaw Android (scaffolding)

Skeleton Kotlin satu Activity: input URL gateway + token, tombol
hubungkan/health/kirim, log. WebSocket memakai OkHttp; frame
protokol v4 dibangun dengan `org.json` mengikuti bentuk yang sama
dengan `../shared/monclaw-client` (crate Rust itu acuan, bukan
di-link ke Android — FFI/UniFFI belum ada).

Status jujur: **belum pernah dikompilasi**. VM ini tidak punya JDK,
Android SDK, maupun Gradle; gradle wrapper juga tidak disertakan
(buat dengan `gradle wrapper` di mesin yang punya Gradle, atau buka
di Android Studio dan biarkan ia membuatnya). Versi plugin/dependensi
di berkas Gradle adalah titik awal wajar per akhir 2026, wajib
dicek ulang saat build pertama.

Catatan jaringan: emulator mencapai host lewat `10.0.2.2`, jadi URL
bawaan emulator `ws://10.0.2.2:18789/`; perangkat fisik butuh alamat
LAN gateway + token, dan `ws://` plaintext hanya untuk LAN tepercaya
(produksi: `wss://` di belakang TLS). Token scaffolding ini hanya di
memori; implementasi penuh wajib EncryptedSharedPreferences/Keystore.
