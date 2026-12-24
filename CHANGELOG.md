# Changelog

Semua perubahan penting MonClaw dicatat di berkas ini.

## Belum dirilis

### Diubah

- **Update merestart daemon** — `monclaw update` (dan `install.sh` saat
  memasang di atas instalasi lama) merestart daemon yang sedang jalan
  secara otomatis setelah binary baru terpasang, lalu memverifikasi
  daemon jalan lagi. Lewati dengan `monclaw update --no-restart`.
- **Control UI tertanam** — tampilan dirombak mengikuti Control UI
  OpenClaw: sidebar navigasi, palet gelap dengan aksen merah, header
  sesi, pesan asisten tanpa gelembung, composer kartu membulat, render
  markdown, dan jawaban streaming.

## v0.1.4 — 2026-12-24

### Ditambahkan

- **Agen dan tool** — loop agen dengan pemanggilan tool: baca/tulis/cari
  berkas, eksekusi perintah dengan timeout, `web_search` native
  (DuckDuckGo tanpa kunci; Brave/Exa/Tavily/Firecrawl/SearXNG bila
  kunci/env-nya terisi), `github_search`/`github_read`, browser
  headless berbasis CDP, pembuatan gambar, suara, video, dan musik,
  serta transkripsi audio.
- **Penyedia model** — OpenAI dan API kompatibel OpenAI (termasuk
  Responses API), Anthropic, Google Gemini, Azure OpenAI, dan Amazon
  Bedrock, ditambah preset untuk puluhan penyedia kompatibel lainnya,
  dengan streaming dan failover antar-model.
- **Kanal pesan** — 28 kanal native, antara lain Telegram, Discord,
  WhatsApp, Slack, Signal, Matrix, IRC, LINE, Mattermost, Google Chat,
  Feishu/Lark, Microsoft Teams, Nextcloud Talk, Synology Chat, Twitch,
  Zalo, SMS (Twilio), Nostr, dan Reef. Daemon kanal membalas pesan masuk
  secara otomatis per sesi.
- **Indikator mengetik** — Telegram `sendChatAction`, Discord typing,
  dan WhatsApp typing indicator selama agen memproses pesan.
- **Menu perintah bot** — terdaftar otomatis saat kanal terhubung
  (Telegram `setMyCommands`, slash command Discord): `/start`,
  `/help`, `/status`, `/model`, `/reset`, `/new`, `/ping`.
- **Kartu aktivitas Telegram** — eksekusi tool tampil sebagai satu
  pesan yang diedit di tempat selama agen bekerja (⏳ tool jalan,
  ✅/❌ + durasi saat selesai, ditutup ✅ Selesai sebelum balasan
  final). Matikan dengan `MONCLAW_TELEGRAM_PROGRESS=0`.
- **Gateway** — server HTTP/WebSocket protokol gateway v4 (624 metode
  teriklankan): sesi, cron, pairing perangkat, persetujuan eksekusi,
  node, dan Control UI.
- **Persona dan workspace** — `monclaw setup` membuat berkas bootstrap
  (`AGENTS.md`, `SOUL.md`, `IDENTITY.md`, `USER.md`, `BOOTSTRAP.md`,
  `MEMORY.md`, `HEARTBEAT.md`); prompt sistem disusun darinya sehingga
  agen menjawab natural, bukan membuka dengan daftar kemampuan/status.
  Markdown dirender per kanal: HTML ter-escape di Telegram, markdown
  tanpa konversi di Discord, ANSI di TUI.
- **Plugin dan skills** — plugin native berbasis manifest JSON, plugin
  JavaScript/TypeScript melalui shim RPC, skills berbasis `SKILL.md`,
  katalog 198 ekstensi bundled, dan `monclaw plugins discover` dengan
  diagnostik manifest rusak/ganda.
- **Memori dan penjadwalan** — memori persisten dengan pencarian, cron
  lima bidang, heartbeat, antrean pekerjaan persisten, dan subagen.
- **Penyimpanan** — state SQLite untuk sesi, pesan, memori, dan cron,
  dengan impor dari basis data SQLite/PostgreSQL versi sebelumnya.
- **Profil dan konfigurasi** — banyak profil terpisah, konfigurasi JSON
  di `~/.monclaw/monclaw.json`, variabel lingkungan `MONCLAW_HOME`,
  `MONCLAW_STATE_DIR`, `MONCLAW_CONFIG_PATH`, `MONCLAW_PROFILE`.
- **Jaringan** — menghormati `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`,
  dan `NO_PROXY`.
- **Wizard penyiapan** — `monclaw setup` / `--setup` / `onboard`:
  enam langkah berpanel (provider, model, API key, workspace, gateway,
  kanal). Langkah API key menunjukkan sumber key, input tersamar
  `••••`, key disimpan di `~/.monclaw/.env` (mode 0600), bukan di
  konfigurasi JSON. Mendukung mode non-interaktif untuk skrip/CI.
- **TUI chat** — panel sesi, gelembung pesan, spinner, render markdown,
  perintah `/help`.
- **Daemon auto-start** — kanal menyala otomatis bersama gateway;
  `monclaw daemon install|start|stop|status` memasang service sistem
  (systemd user, launchd, Task Scheduler; fallback pidfile).
- **Pembaruan mandiri** — `monclaw update [--check]` dari GitHub
  Releases dengan verifikasi checksum SHA-256. Versi binary ditanam
  dari tag rilis saat build.
- **CLI lanjutan** — `plugins|skills install|update`, `agents
  add|bind|team`, `nodes|devices|pair|qr`, `acp|infer|capability`,
  `templates|database|storage|hooks|secrets|audit|triage`.

- **Media kanal** — Telegram, Discord, dan WhatsApp menerima lampiran
  foto/suara/audio/dokumen/video (caption diteruskan ke agen) dan
  mengirim berkas media; reaksi, sunting, dan hapus pesan tersedia
  pada kanal yang mendukungnya melalui `monclaw message`.
- **Tool `edit` dan `apply_patch`** — penggantian teks persis dengan
  guard keunikan dan patch unified multi-berkas di dalam workspace.
- **TTS gateway** — `tts.convert`, `tts.speak`, dan `talk.speak`
  mensintesis suara melalui provider yang terkonfigurasi.
- **Control UI tertanam** — gateway menyajikan antarmuka web dari
  binary bila direktori UI eksternal tidak tersedia; direktori
  `control-ui/` di samping binary tetap didukung.
- **CLI** — `logs`, `security audit`, `uninstall`, serta
  `sessions show|delete|export`.

### Diperbaiki

- Polling Telegram tidak lagi menelan galat diam-diam; galat handler
  tidak membunuh daemon; balasan panjang dipecah sesuai batas kanal.
- Setup menguji token kanal, menulis verify token WhatsApp, dan
  memperingatkan token kosong.
- Versi terpasang tidak lagi tertahan di versi lama setelah update.
