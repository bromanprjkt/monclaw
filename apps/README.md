# MonClaw apps (scaffolding)

Status jujur per 23 Des 2026: ini **scaffolding**, bukan aplikasi jadi.
Tidak ada APK/IPA/binary desktop yang dibangun di VM Linux ini
(tidak ada Android SDK, Xcode, atau Chromium; Tauri belum di-`cargo build`).

| Direktori | Isi | Terverifikasi di VM ini | Belum |
|---|---|---|---|
| `shared/monclaw-client/` | Crate Rust klien protokol gateway v4 (frame req/res/event, connect/hello-ok, chat.send, URL, backoff, transport trait + mock) | `cargo test --offline` (crate standalone, di luar workspace utama) | Transport WebSocket nyata per platform, tanda tangan perangkat Ed25519, pairing UI |
| `desktop/` | Skeleton Tauri v2 (Linux/macOS/Windows) + UI web polos yang bicara WS ke gateway | JSON/TOML terurai, `node --check` UI, `main.rs`/`lib.rs` hanya lolos parse rustc (dependensi belum ter-resolve) | `cargo tauri build` (butuh webkit2gtk/gtk di Linux, Xcode CLT di macOS, MSVC+WebView2 di Windows), ikon bundle, signing/updater |
| `android/` | Skeleton Kotlin + OkHttp WebSocket, manifest, Gradle Kotlin DSL | XML well-formed saja | Gradle wrapper tidak disertakan, tidak ada Android SDK/JDK di VM, belum pernah dikompilasi |
| `ios/` | Skeleton SwiftUI + `URLSessionWebSocketTask`, `Package.swift`, `project.yml` (XcodeGen) | Plist terurai saja | Butuh macOS + Xcode; belum pernah dikompilasi. macOS native: pakai `desktop/` (Tauri) atau port `GatewayClient.swift` |
| `control-ui-test/` | Harness klik Control UI via CDP headless Chromium (Node, tanpa dependensi npm) | `node --check`, mode `--preflight-only` jalan melawan gateway lokal | Klik sungguhan butuh Chromium — **tidak ada di VM ini**, jadi belum pernah jalan ujung-ke-ujung |

Semua klien bicara protokol yang sama dengan gateway Rust
(`crates/gateway/src/protocol.rs`): WebSocket ke origin gateway
(bawaan `ws://127.0.0.1:18789/`), server mengirim event
`connect.challenge`, frame pertama wajib `req connect`
(min/maxProtocol 4, `client{id,version,platform,mode}`, `role`
operator/node, `scopes`, `auth.token` opsional), balasan
`hello-ok`, lalu `req`/`res`/`event` (mis. `health`, `chat.send`
dengan `sessionKey`+`idempotencyKey`, event `chat` delta/final).

Token gateway tidak pernah ditulis ke berkas di sini: klien
memintanya saat jalan (input password / Keychain / EncryptedSharedPreferences
di implementasi penuh nanti) dan tidak menyimpannya dalam scaffolding ini.
Detail: `../docs/APPS.md` dan `../docs/CONTROL-UI-CLICK-TEST.md`.
