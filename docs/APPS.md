# Aplikasi pendamping MonClaw (desktop/mobile) — scaffolding

Dokumen ini mencatat keadaan `apps/` apa adanya per 24 Des 2026,
sejalan dengan `apps/README.md`. Belum ada aplikasi yang
dibangun/diterbitkan; yang ada scaffolding yang bentuk protokolnya
terverifikasi sebatas yang disebut di bawah.

## Arsitektur yang dipilih

Semua app adalah **klien gateway**, bukan gateway kedua: WebSocket
ke origin gateway Rust (bawaan `ws://127.0.0.1:18789/`), protokol
v4 yang sama dengan Control UI (`crates/gateway/src/protocol.rs`):

1. Server mengirim event `connect.challenge` {nonce, ts}.
2. Klien mengirim frame pertama `req connect`:
   `minProtocol=maxProtocol=4`,
   `client{id,version,platform,mode}`, `role` operator/node,
   `scopes`, `caps`/`commands`/`permissions`, `auth.token` opsional.
3. Server membalas `res` payload `hello-ok` (protocol, fitur
   metode/event, scope, token perangkat bila diterbitkan).
4. Selanjutnya `req`/`res` berkorelasi `id` + `event` tak diminta
   (`chat` delta/final, `health`, `presence`, `tick`, ...).
   `chat.send` memakai `sessionKey` + `idempotencyKey`.

| Bagian | Teknologi | Alasan |
|---|---|---|
| `apps/shared/monclaw-client` | Crate Rust standalone (serde_json saja; fitur `ws` = tungstenite, ws:// saja) | Satu sumber bentuk frame/URL/backoff; dipakai Tauri, jadi acuan Android/iOS |
| `apps/desktop` | Tauri v2 + UI web polos (`ui/protocol.js` murni + `main.js`), ikon placeholder | Satu basis Linux/macOS/Windows, webview sistem, sisi Rust kecil |
| `apps/android` | Kotlin + OkHttp, `GatewayProtocol.kt` terpisah + unit test JVM, ikon adaptif | Native, tanpa lapisan FFI dulu |
| `apps/ios` | SwiftUI + URLSessionWebSocketTask, modul `MonClawProtocol` (Foundation saja) + tes XCTest | Native, tanpa dependensi; `GatewayClient.swift` bisa dipakai ulang di macOS |
| `apps/scripts` | `check.sh` + `build-{desktop,android,ios}.sh` (preflight prasyarat) | Pemeriksaan yang bisa jalan di mesin ini; SKIP dilaporkan apa adanya |
| `apps/ci` | Cuplikan GitHub Actions (`github-actions-apps.yml`) | Belum workflow aktif; salin job ke `.github/workflows/` akar bila pemilik repo mau |
| `apps/control-ui-test` | Harness klik Control UI via CDP headless Chromium (Node) | `protocol-smoke.mjs` melawan gateway lokal; klik sungguhan butuh Chromium |

Crate bersama sengaja **di luar workspace utama** (punya tabel
`[workspace]` sendiri) agar `Cargo.toml` akar tidak berubah;
Tauri mengimpornya lewat path. Android/iOS belum meng-link crate
itu (FFI/UniFFI pekerjaan berikutnya) — mereka meniru bentuk
frame-nya, dan bentuk itu dibuktikan `protocol-smoke.mjs`.

## Yang terverifikasi di VM Linux ini

Jalankan ulang kapan pun: `sh apps/scripts/check.sh`
(tambah `--smoke` untuk protocol-smoke; butuh
`target/release/monclaw`).

- `monclaw-client`: `cargo test --offline --features ws` — 9 tes
  (URL, frame, redaksi token di Debug, handshake+request via mock,
  penolakan pairing, chat/backoff, transport WebSocket nyata).
  Contoh `probe` melawan gateway lokal (model `mock/mock`):
  hello-ok, health, chat.send sampai event `chat` final.
- UI desktop: `node --check` + `node --test` protokol UI (3 tes).
- Bentuk frame skeleton: `apps/control-ui-test/protocol-smoke.mjs`
  melawan gateway Rust lokal (model `mock/mock`): challenge,
  hello-ok protocol 4 (624 metode teriklankan), health, chat.send
  sampai event `chat` final.
- Sintaks: JSON/TOML/XML/plist/YAML terurai (bagian dari
  `check.sh`). Ketiga `build-*.sh` gagal jelas di preflight pada
  VM ini karena prasyarat platformnya memang tidak ada.

## Yang belum (jujur)

- **Tidak ada binary**: APK/AAB (tanpa JDK/Android SDK/Gradle
  wrapper), IPA (tanpa macOS/Xcode), installer desktop (tanpa
  webkit2gtk/gtk, Xcode CLT, MSVC/WebView2; ikon masih
  placeholder, signing/updater belum ada). Kotlin/Swift belum
  pernah dikompilasi; versi plugin Gradle dan API SwiftUI wajib
  dicek pada build pertama di mesin yang siap. `cargo check`
  Tauri juga belum jalan: crate tauri tidak ada di cache offline.
- **CI apps belum pernah dijalankan** di GitHub Actions; cuplikan
  di `apps/ci/` bukan workflow aktif.
- **Pairing perangkat**: gateway memverifikasi tanda tangan
  Ed25519 bila `params.device` dikirim. Scaffolding tidak
  mengirim device, jadi auth-nya token gateway / tanpa auth
  loopback. Implementasi penuh: buat kunci perangkat, tandatangani
  nonce challenge (payload v3), tangani `PAIRING_REQUIRED`,
  simpan token perangkat di Keychain/Keystore.
- **Penyimpanan token**: scaffolding hanya di memori. Produksi:
  Keychain (iOS/macOS), EncryptedSharedPreferences/Keystore
  (Android), keyring OS (desktop). Token tidak ditulis ke berkas
  mana pun di `apps/`.
- **Transport aman**: `ws://` hanya loopback/LAN tepercaya
  (Android scaffolding mengizinkan cleartext, iOS mengizinkan
  jaringan lokal — keduanya ditandai untuk dimatikan). Remote
  wajib `wss://` di belakang TLS; klien memperingatkan ws
  non-loopback (`GatewayUrl::is_loopback`). Fitur `ws` crate
  bersama juga baru ws://, belum wss/TLS.
- Fitur app sesungguhnya (daftar sesi, riwayat, lampiran, push,
  node capabilities seperti kamera/lokasi, exec approval UI)
  belum ada; skeleton baru membuktikan jalur connect/health/chat.

## Langkah berikut yang masuk akal

1. Build desktop di mesin ber-webkit2gtk/Xcode: ganti ikon
   placeholder dengan logo final, `cargo tauri dev`, perbaiki
   yang patah, lalu putuskan UI polos vs webview ke Control UI
   bawaan.
2. Android Studio: buat wrapper, sinkronkan, jalankan di emulator
   (`ws://10.0.2.2:18789/`), perbaiki versi plugin.
3. Mac + XcodeGen: `xcodegen generate`, signing, simulator
   (`ws://127.0.0.1:18789/`).
4. Aktifkan job `apps/ci/` di workflow akar dan perbaiki run
   pertamanya.
5. Baru sesudah ketiganya hidup: pairing Ed25519 + penyimpanan
   aman bersama, lalu fitur sesi/chat yang sebenarnya.
