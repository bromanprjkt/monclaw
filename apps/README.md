# MonClaw apps (scaffolding)

Status jujur per 24 Des 2026: ini **scaffolding**, bukan aplikasi
jadi. Belum ada APK/IPA/installer desktop. Yang terkompilasi dan
teruji di VM Linux ini: crate bersama (termasuk transport WebSocket
nyata + probe melawan gateway sungguhan) dan logika UI desktop.

| Direktori | Isi | Terverifikasi di VM ini | Belum |
|---|---|---|---|
| `shared/monclaw-client/` | Crate Rust protokol gateway v4: frame, connect/hello-ok, chat.send/abort/history, sessions.list, event chat terurai, URL keras, backoff, transport trait + mock, fitur `ws` (tungstenite, ws:// saja) + contoh `probe` | `cargo test --offline --features ws` 9 tes; `probe` melawan gateway lokal (mock/mock): hello-ok, health, chat.send sampai final | wss/TLS, tanda tangan perangkat Ed25519/pairing, penyimpanan token aman |
| `desktop/` | Tauri v2 + UI web polos (`ui/protocol.js` murni + `main.js`), ikon placeholder | `node --check`, `node --test` protokol UI (3 tes), JSON terurai | `cargo check`/build Tauri: crate tauri tidak di cache offline dan tidak ada webkit2gtk/gtk di VM; ikon placeholder (ganti logo final), signing/updater |
| `android/` | Kotlin + OkHttp, `GatewayProtocol.kt` terpisah + unit test JVM, version catalog, network-security-config, ikon adaptif | XML/TOML terurai saja | Belum pernah dikompilasi: tidak ada JDK/Android SDK/Gradle di VM, wrapper belum disimpan |
| `ios/` | SwiftUI + `URLSessionWebSocketTask`, modul `MonClawProtocol` (Foundation saja) + tes XCTest, `Package.swift`, `project.yml` (XcodeGen) | Plist/YAML terurai saja | Belum pernah dikompilasi: butuh macOS + Xcode |
| `scripts/` | `check.sh` (yang bisa diuji di mesin ini; SKIP dilaporkan apa adanya), `build-{desktop,android,ios}.sh` (preflight prasyarat) | `check.sh --smoke` lulus di VM ini; ketiga build script gagal jelas di preflight | Build sungguhan di mesin siap per platform |
| `ci/` | Cuplikan GitHub Actions untuk apps (salin ke workflow akar) | YAML terurai | Belum pernah dijalankan di Actions; bukan workflow aktif |
| `control-ui-test/` | Harness klik Control UI via CDP headless Chromium (Node) | `node --check`, `protocol-smoke.mjs` melawan gateway lokal | Klik sungguhan butuh Chromium — tidak ada di VM ini |

Jalankan pemeriksaan lokal: `sh scripts/check.sh --smoke`
(`--smoke` butuh `../target/release/monclaw`).

Semua klien bicara protokol yang sama dengan gateway Rust
(`crates/gateway/src/protocol.rs`): WebSocket ke origin gateway
(bawaan `ws://127.0.0.1:18789/`), server mengirim event
`connect.challenge`, frame pertama wajib `req connect`
(min/maxProtocol 4, `client{id,version,platform,mode}`, `role`
operator/node, `scopes`, `auth.token` opsional), balasan
`hello-ok`, lalu `req`/`res`/`event` (mis. `health`, `chat.send`
dengan `sessionKey`+`idempotencyKey`, event `chat` delta/final).

Token gateway tidak pernah ditulis ke berkas di sini: klien
memintanya saat jalan dan tidak menyimpannya dalam scaffolding
ini. `ws://` non-loopback diperingatkan di semua klien (token
plaintext); remote wajib `wss://`. Detail: `../docs/APPS.md`.
