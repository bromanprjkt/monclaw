# MonClaw Desktop (Tauri v2, scaffolding)

Satu basis untuk Linux/macOS/Windows. UI polos di `ui/` (tanpa
framework/build step) membuka WebSocket langsung ke gateway dan
bicara protokol v4 yang sama dengan Control UI; sisi Rust
(`src-tauri/`) hanya menyediakan command `gateway_default_url` dan
`connect_frame_preview` (memakai crate `../shared/monclaw-client`
untuk membangun frame connect yang benar — token tidak pernah
dikembalikan ke UI/log).

Status jujur: **belum pernah dibangun**. VM ini tidak punya
webkit2gtk/gtk (Linux), Xcode CLT (macOS), atau MSVC/WebView2
(Windows), dan ikon bundle belum ada. Yang terverifikasi hanya
JSON/TOML terurai dan sintaks JS.

Untuk membangun di mesin yang siap:

```sh
cargo install tauri-cli --version "^2"   # atau npm i -D @tauri-apps/cli
# sediakan ikon: cargo tauri icon <logo.png>  (mengisi src-tauri/icons/)
cargo tauri dev     # dari direktori ini
cargo tauri build
```

Prasyarat per OS mengikuti dokumentasi Tauri v2. Gateway harus
jalan terpisah (`monclaw gateway`, bawaan 127.0.0.1:18789); app ini
klien, bukan pengganti gateway. Alternatif yang lebih sederhana
untuk desktop: arahkan webview ke Control UI bawaan gateway
(`http://127.0.0.1:18789/`) — UI polos di sini hanya bukti jalur
protokol untuk app native, bukan tandingan Control UI.
