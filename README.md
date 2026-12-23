# MonClaw

MonClaw adalah agen AI pribadi yang ditulis dalam Rust. MonClaw berjalan
sebagai satu binary mandiri tanpa runtime Node.js, dengan CLI berbahasa
Indonesia, gateway HTTP/WebSocket, dan dukungan banyak kanal pesan serta
penyedia model.

MonClaw berbasis [OpenClaw](https://github.com/openclaw/openclaw) dan
dilisensikan di bawah lisensi MIT. Lihat berkas `LICENSE` untuk detailnya.

## Fitur

- **Agen dan tool** — loop agen dengan pemanggilan tool: baca/tulis/cari
  berkas, eksekusi perintah dengan timeout, `web_search` native
  (DuckDuckGo tanpa kunci; Brave/Exa/Tavily/Firecrawl/SearXNG bila
  kunci/env-nya terisi), `github_search`/`github_read`, browser
  headless berbasis CDP, serta pembuatan gambar, suara, video, dan musik,
  dan transkripsi audio.
- **Penyedia model** — OpenAI dan API kompatibel OpenAI (termasuk
  Responses API), Anthropic, Google Gemini, Azure OpenAI, dan Amazon
  Bedrock, ditambah preset untuk puluhan penyedia kompatibel lainnya.
  Mendukung streaming dan failover antar-model.
- **Kanal pesan** — 28 kanal native, antara lain Telegram, Discord,
  WhatsApp, Slack, Signal, Matrix, IRC, LINE, Mattermost, Google Chat,
  Feishu/Lark, Microsoft Teams, Nextcloud Talk, Synology Chat, Twitch,
  Zalo, SMS (Twilio), Nostr, dan Reef. Daemon kanal membalas pesan masuk
  secara otomatis per sesi, lengkap dengan indikator "sedang mengetik"
  selama agen memproses (Telegram `sendChatAction`, Discord typing,
  WhatsApp typing indicator) dan menu perintah bot yang terdaftar
  otomatis (Telegram `setMyCommands`, slash command Discord):
  `/start`, `/help`, `/status`, `/model`, `/reset`, `/new`, `/ping`.
  Di Telegram, eksekusi tool tampil sebagai satu kartu aktivitas yang
  diedit di tempat selama agen bekerja (⏳ tool jalan, ✅/❌ + durasi
  saat selesai, ditutup ✅ Selesai sebelum balasan final;
  `MONCLAW_TELEGRAM_PROGRESS=0` untuk mematikan).
- **Gateway** — server HTTP/WebSocket yang mengimplementasikan protokol
  gateway v4 (624 metode teriklankan), termasuk sesi, cron, pairing
  perangkat, persetujuan eksekusi, dan node. Gateway juga menyajikan
  Control UI.
- **Persona dan workspace** — `monclaw setup` membuat berkas
  bootstrap ala OpenClaw (`AGENTS.md`, `SOUL.md`, `IDENTITY.md`,
  `USER.md`, `BOOTSTRAP.md`, `MEMORY.md`, `HEARTBEAT.md`) dan agen
  menyusun prompt sistem darinya: asisten natural yang menjawab
  langsung, bukan membuka dengan daftar kemampuan/status. Jawaban
  markdown dirender per kanal: HTML ter-escape di Telegram, markdown
  apa adanya di Discord, ANSI di TUI.
- **Plugin dan skills** — plugin native berbasis manifest JSON, plugin
  JavaScript/TypeScript melalui shim RPC, dan skills berbasis berkas
  `SKILL.md`. Katalog 198 ekstensi bundled terpetakan cakupan
  nativenya; `monclaw plugins discover` memindai ekstensi terpasang
  (termasuk tata letak bundel `extensions/*`) beserta diagnostik
  manifest rusak/ganda.
- **Memori dan penjadwalan** — memori persisten dengan pencarian, cron
  dengan ekspresi lima bidang, heartbeat, antrean pekerjaan persisten,
  dan subagen.
- **Penyimpanan** — state SQLite untuk sesi, pesan, memori, dan cron,
  dengan impor dari basis data SQLite/PostgreSQL versi sebelumnya.
- **Profil dan konfigurasi** — banyak profil terpisah dalam satu
  instalasi, konfigurasi JSON di `~/.monclaw/monclaw.json`, dan
  variabel lingkungan `MONCLAW_HOME`, `MONCLAW_STATE_DIR`,
  `MONCLAW_CONFIG_PATH`, serta `MONCLAW_PROFILE`.
- **Jaringan** — menghormati variabel proxy `HTTPS_PROXY`, `HTTP_PROXY`,
  `ALL_PROXY`, dan `NO_PROXY`.

## Instalasi

### Linux dan macOS

```sh
curl -fsSL https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.sh | sh
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.ps1 | iex
```

Skrip instalasi mengunduh binary rilis terbaru untuk platform Anda,
memverifikasi checksum SHA-256, dan memasangnya ke `~/.local/bin`
(Linux/macOS) atau `%LOCALAPPDATA%\Programs\MonClaw` (Windows).
Versi tertentu dapat dipilih dengan variabel lingkungan
`MONCLAW_VERSION`, misalnya `MONCLAW_VERSION=v0.1.0`.

Binary untuk Linux (x86_64 dan ARM64), macOS (Intel dan Apple
Silicon), dan Windows (x86_64) juga tersedia untuk diunduh manual di
[halaman Releases](https://github.com/bromanprjkt/monclaw/releases).

### Dari kode sumber

Prasyarat: toolchain Rust (edisi 2021).

```sh
cargo build --release
./target/release/monclaw setup
```

## Memulai

Setelah terpasang, jalankan wizard penyiapan:

```sh
monclaw setup
```

Wizard (`monclaw --setup` dan `monclaw onboard` adalah aliasnya)
memandu enam langkah berpanel: provider (pilih dengan panah ↑/↓),
model, **API key**, workspace, gateway, dan kanal pesan
(Telegram/Discord/WhatsApp).

Pada langkah API key, wizard menunjukkan dari mana key didapat
(misalnya Anthropic Console, OpenAI Platform, Google AI Studio),
lalu Anda **menempel key pada prompt 🔑** — ketikan disamarkan
sebagai `••••` dan hanya empat karakter terakhir yang ditampilkan
untuk konfirmasi. Key disimpan di `~/.monclaw/.env` (mode 0600,
misalnya sebagai `ANTHROPIC_API_KEY`) dan dimuat otomatis setiap
MonClaw berjalan; berkas konfigurasi `~/.monclaw/monclaw.json`
hanya menyimpan nama variabel lingkungannya, bukan key itu sendiri.
Provider Ollama dan mock tidak membutuhkan API key.

Untuk pemasangan tanpa prompt (skrip/CI):

```sh
monclaw onboard --non-interactive --accept-risk \
  --provider anthropic --model claude-sonnet-4-5 --api-key <key> \
  --telegram-token <token>
```

Untuk mencoba tanpa API key, gunakan `--provider mock`.

```sh
monclaw doctor
monclaw tui        # chat interaktif: panel, spinner, /help
monclaw agent "halo"
```

Menjalankan gateway beserta Control UI:

```sh
monclaw gateway
# Control UI di http://127.0.0.1:18789/
```

Lokasi berkas Control UI dapat diatur melalui `gateway.ui_dir` pada
konfigurasi atau variabel lingkungan `MONCLAW_UI_DIR`.

Kanal yang tokennya terisi (Telegram/Discord/WhatsApp) menyala
otomatis bersama gateway — tidak perlu daemon kanal manual terpisah
(`monclaw gateway --no-channels` untuk mematikannya).

Agar MonClaw selalu jalan termasuk setelah reboot, pasang sebagai
service sistem (systemd user di Linux, launchd di macOS, Task
Scheduler di Windows; fallback pidfile bila manajer service tidak
tersedia). Wizard `monclaw setup` menawarkan ini di akhir
(non-interaktif: `--autostart`):

```sh
monclaw daemon install   # tulis + daftarkan service
monclaw daemon start     # mulai sekarang juga
monclaw daemon status    # service + fallback pidfile
monclaw daemon stop
monclaw daemon           # foreground: gateway, cron, heartbeat, kanal
```

Memperbarui ke rilis terbaru:

```sh
monclaw update --check   # periksa saja
monclaw update           # unduh, verifikasi checksum, pasang
```

## Perintah CLI

| Perintah | Fungsi |
| --- | --- |
| `monclaw setup` / `onboard` / `--setup` | Wizard penyiapan terpandu |
| `monclaw update [--check]` | Memperbarui dari GitHub Releases |
| `monclaw tui` / `chat` | TUI chat interaktif (panel sesi, gelembung pesan, spinner, perintah `/help`) |
| `monclaw agent [--stream] <pesan>` | Menjalankan agen satu kali |
| `monclaw gateway [--no-channels]` | Gateway HTTP/WebSocket + kanal auto-start |
| `monclaw daemon [install\|start\|stop\|status\|uninstall\|logs]` | Service auto-start / daemon foreground |
| `monclaw plugins\|skills install\|update\|list\|remove` | Plugin/skill dari path lokal, git, atau `npm:<paket>` |
| `monclaw plugins discover [path...] [--json]` | Pindai ekstensi + diagnostik manifest (bawaan: direktori plugin state) |
| `monclaw agents add\|bind\|team` | Multi-agent: tambah agen, ikat kanal, tim |
| `monclaw nodes\|devices\|pair\|qr` | Node, perangkat, pairing, setup code QR |
| `monclaw acp\|infer\|capability` | ACP stdio, inferensi satu kali, kapabilitas |
| `monclaw templates\|database\|storage\|hooks\|secrets\|audit\|triage` | Utilitas state & diagnostik |
| `monclaw status` / `monclaw doctor` | Memeriksa keadaan dan konfigurasi |
| `monclaw config show\|init` | Menampilkan atau membuat konfigurasi |
| `monclaw models` | Menampilkan penyedia dan model yang tersedia |
| `monclaw tools` | Menampilkan tool yang terdaftar |
| `monclaw profile list\|create\|clone\|use\|delete` | Mengelola profil |
| `monclaw channels list\|test\|send\|daemon` | Mengelola kanal pesan |
| `monclaw cron list\|add\|remove\|run-due` | Mengelola tugas terjadwal |
| `monclaw memory add\|search\|list` | Mengelola memori persisten |
| `monclaw subagent <tugas>` | Menjalankan subagen pada sesi terpisah |
| `monclaw migrate [basis-data]` | Memigrasi state dari format sebelumnya |

Token kanal dan API key penyedia dibaca dari variabel lingkungan dan
tidak disimpan di dalam repositori.

## Struktur proyek

```
crates/
  core/        konfigurasi, profil, memori, sesi, SQLite dan migrasi
  providers/   penyedia model, streaming, failover
  tools/       tool berkas, exec, web, browser, media, klien MCP
  agent/       loop agen, subagen, integrasi plugin/skills
  gateway/     HTTP, SSE, WebSocket, protokol gateway, Control UI
  channels/    implementasi kanal pesan dan daemon kanal
  extensions/  plugin, skills, cron, katalog/bundel ekstensi, pencarian web & GitHub native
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

MonClaw masih dalam pengembangan aktif. Beberapa permukaan API dan
integrasi masih dilengkapi, dan aplikasi pendamping desktop/seluler
berada pada tahap scaffold. Lihat `docs/GAP-INVENTORY.md` untuk daftar
pekerjaan yang tersisa.

## Lisensi

MIT. MonClaw berbasis OpenClaw; pemberitahuan hak cipta asal tercantum
pada berkas `LICENSE`.
