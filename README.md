# MonClaw

Agen AI pribadi yang ditulis dalam Rust: satu binary mandiri tanpa
runtime Node.js, CLI berbahasa Indonesia, gateway HTTP/WebSocket,
banyak kanal pesan, dan banyak penyedia model.

Berbasis [OpenClaw](https://github.com/openclaw/openclaw), lisensi MIT
(lihat `LICENSE`). Riwayat perubahan dan penjelasan fitur ada di
[`CHANGELOG.md`](CHANGELOG.md).

## Instalasi

Linux dan macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.ps1 | iex
```

Binary manual tersedia di
[halaman Releases](https://github.com/bromanprjkt/monclaw/releases).
Dari kode sumber: `cargo build --release`.

## Memulai

```sh
monclaw setup     # wizard: provider, model, API key, workspace, gateway, kanal
monclaw doctor
monclaw tui       # chat interaktif
monclaw gateway   # gateway + Control UI di http://127.0.0.1:18789/
monclaw update    # perbarui ke rilis terbaru
```

API key dan token kanal disimpan di `~/.monclaw/.env` (mode 0600),
bukan di berkas konfigurasi atau repositori.

## Perintah utama

| Perintah | Fungsi |
| --- | --- |
| `monclaw setup` / `onboard` / `--setup` | Wizard penyiapan |
| `monclaw tui` / `chat` | Chat interaktif di terminal |
| `monclaw agent <pesan>` | Jalankan agen satu kali |
| `monclaw gateway` | Gateway HTTP/WebSocket + kanal |
| `monclaw daemon install\|start\|stop\|status` | Service auto-start |
| `monclaw channels list\|test\|send` | Kanal pesan |
| `monclaw models` / `monclaw tools` | Penyedia model / tool |
| `monclaw status` / `monclaw doctor` | Periksa keadaan |
| `monclaw update [--check]` | Pembaruan dari GitHub Releases |

Daftar perintah lengkap: `monclaw --help`.

## Struktur proyek

```
crates/
  core/        konfigurasi, profil, memori, sesi, SQLite
  providers/   penyedia model, streaming, failover
  tools/       tool berkas, exec, web, browser, media, MCP
  agent/       loop agen, subagen, plugin/skills
  gateway/     HTTP, WebSocket, protokol gateway, Control UI
  channels/    kanal pesan dan daemon kanal
  extensions/  plugin, skills, cron, katalog ekstensi
  cli/         binary monclaw
apps/          klien pendamping desktop dan seluler
docs/          dokumentasi tambahan
```

## Pengembangan

```sh
cargo test --workspace
cargo build --release
```

## Status

Dalam pengembangan aktif; aplikasi pendamping masih tahap scaffold.
Sisa pekerjaan: `docs/GAP-INVENTORY.md`.

## Lisensi

MIT. Berbasis OpenClaw; pemberitahuan hak cipta asal ada di `LICENSE`.
