# MonClaw Desktop (Tauri v2, scaffolding)

Satu basis untuk Linux/macOS/Windows. UI polos di `ui/` (tanpa
framework/build step): `protocol.js` logika murni (diuji
`node --test ui/test/protocol.test.mjs`), `main.js` DOM +
WebSocket ke gateway protokol v4, dengan timeout request,
penolakan pending saat putus, tombol putuskan, dan peringatan
`ws://` plaintext non-loopback. CSP mengizinkan `ws:`/`wss:` ke
gateway pilihan pengguna. Sisi Rust (`src-tauri/`) menyediakan
command `gateway_default_url`, `gateway_normalize_url`, dan
`connect_frame_preview` dari crate `../shared/monclaw-client`
(token tidak diterima/dikembalikan command mana pun).

Ikon di `src-tauri/icons/` adalah **placeholder** (tiga cakaran
oranye, dibuat programatis) agar bundling tidak terhalang berkas
hilang — ganti logo final dengan `cargo tauri icon <logo.png>`.

Status jujur: **belum pernah dibangun**. Di VM Linux pembuatnya
crate `tauri` tidak ada di cache offline (`cargo check --offline`
gagal resolusi) dan tidak ada webkit2gtk/gtk; macOS butuh Xcode
CLT, Windows MSVC+WebView2. Yang terverifikasi: sintaks + tes
protokol UI, JSON/TOML terurai, ikon PNG/ICO/ICNS valid.

Untuk membangun di mesin yang siap:

```sh
sh ../scripts/build-desktop.sh   # preflight + cargo tauri build
# atau manual:
cargo install tauri-cli --version "^2"
cargo tauri dev     # dari direktori ini
cargo tauri build
```

Gateway harus jalan terpisah (`monclaw gateway`, bawaan
127.0.0.1:18789); app ini klien, bukan pengganti gateway.
Alternatif lebih sederhana: arahkan webview ke Control UI bawaan
gateway (`http://127.0.0.1:18789/`).
