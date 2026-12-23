# GAP-INVENTORY — Ekstensi TS vs MonClaw Rust

Inventaris semua entri `extensions/` MonClaw TS (di `~/workspace/monclaw/extensions`)
dibandingkan dengan crate Rust `crates/extensions` dan `crates/channels`.
Dokumen ini jujur soal gap: tercantum di katalog **tidak** berarti
implementasi Rust-nya ada.

## Ringkasan hitungan

- **198** entri non-hidden di `extensions/` (`ls extensions | wc -l`):
  189 direktori + 9 berkas lepas. Satu berkas hidden (`.npmignore`)
  tidak dihitung; total filesystem 199.
- 187 direktori punya `monclaw.plugin.json`; 2 tidak
  (`image-generation-core`, `test-support`).
- Klasifikasi jenis utama (saling eksklusif, dari bukti manifest,
  prioritas channel > provider > tool > other):

  | Jenis | Jumlah | Aturan |
  |---|---:|---|
  | provider | 107 | `providers`/`providerNames`/`modelCatalog`/`providerCatalogEntry`/`capabilityCatalogEntry`, atau kunci `contracts` mengandung `Provider` (model, speech, search, embedding, media, decision, …) |
  | channel | 28 | `channels` non-kosong atau kategori `channels` |
  | tool | 21 | `contracts.tools` non-kosong atau `toolMetadata` |
  | other | 42 | sisanya, termasuk 9 berkas lepas non-ekstensi dan 2 direktori tanpa manifest |
  | **total** | **198** | |

  Kemampuan sekunder tidak hilang: katalog tertanam menyimpan juga
  `categories`, `channels`, `providers`, dan `tools` per entri, jadi
  mis. `feishu` tetap tercatat membawa 14 tool meski jenis utamanya
  channel, dan provider yang juga membawa tool tetap tercatat tool-nya.

## Katalog tertanam (embedded)

- `crates/extensions/src/katalog.rs` — `KATALOG_EKSTENSI: &[EntriKatalog]`
  dengan `name`/`kind`/`entry` (+ `manifest`, `categories`, `channels`,
  `providers`, `tools`), API `cari_katalog`, `katalog_per_jenis`,
  `hitung_katalog`. Entry relatif terhadap `extensions/`
  (dari `package.json` field `monclaw.extensions`, lalu `index.ts`).
- Dihasilkan, jangan edit tangan:
  `python3 crates/extensions/tools/generate_catalog.py [dir-extensions]`
  (deterministik, terurut nama, tanpa timestamp).

## Siklus hidup pemuat plugin → registri channel

- Penemuan TS kini menerima `monclaw.plugin.json` dan field
  `package.json: monclaw` (selain gaya `openclaw.*`), jadi ekstensi
  bundled ikut terdiscover oleh `temukan_plugin_ts`.
- Shim node menerjemahkan `defineBundledChannelEntry({id, name,
  plugin, registerFull})` menjadi `registerChannel`; `register*` di
  luar shim dicatat (bukan melempar), dan `registerFull` yang gagal
  dicatat sebagai `register-full-error` tanpa menggagalkan metadata.
- `PemuatPlugin::muat_ts` mendaftarkan + mengaktifkan metadata
  `registerChannel` ke `RegistriKanalPlugin`; `tutup_sesi` mencabutnya
  lalu menutup sesi. Bentrok id channel antar-plugin ditolak;
  muat ulang plugin yang sama mengganti entri.
- `RegistriKanalPlugin::daftarkan_katalog[_semua]` mendaftarkan
  metadata channel katalog dengan status `Terdaftar` — metadata saja,
  bukan channel berjalan.
- Batasan jujur: siklus hidup channel plugin TS itu sendiri (gateway,
  inbound/outbound TS) tidak dijalankan; kirim/terima native ada di
  crate `channels` untuk channel di bawah.

## Channel: status native Rust (26 native + 1 bridge dari 28, + webhook generik)

Semua teks saja kecuali disebut lain; token dari env, tidak disimpan
di config dan tidak muncul di pesan galat/Debug.

| Channel | Kirim | Terima/urai | Verifikasi masuk | Env |
|---|---|---|---|---|
| telegram, discord, whatsapp, slack, signal, matrix, irc, webhook | sudah ada sebelumnya | sudah ada | per modul | per modul |
| line | push + reply (`balas`) | webhook events teks | X-Line-Signature HMAC-SHA256 base64 | `LINE_CHANNEL_ACCESS_TOKEN`, `LINE_CHANNEL_SECRET` |
| mattermost | REST v4 posts | outgoing webhook form/JSON | token webhook | `MATTERMOST_BASE_URL`, `MATTERMOST_BOT_TOKEN`, `MATTERMOST_WEBHOOK_TOKEN` |
| googlechat | incoming webhook space **atau** Chat API `spaces/…` | event klasik + `chat.messagePayload` | JWT Google RS256 terverifikasi | `GOOGLE_CHAT_WEBHOOK_URL` / `GOOGLE_CHAT_ACCESS_TOKEN` |
| feishu | tenant token + im/v1 messages | `im.message.receive_v1`, url_verification | verification token; event terenkripsi **ditolak jujur** | `FEISHU_APP_ID`, `FEISHU_APP_SECRET`, `FEISHU_VERIFICATION_TOKEN`, `FEISHU_BASE_URL` (Lark) |
| imessage | **bridge stub**: POST `{bridge}/send` | webhook bridge longgar | Bearer token bridge | `IMESSAGE_BRIDGE_URL`, `IMESSAGE_BRIDGE_TOKEN` |
| msteams | incoming webhook | outgoing webhook | HMAC Authorization | `MSTEAMS_WEBHOOK_URL`, `MSTEAMS_HMAC_SECRET` |
| nextcloud-talk | OCS chat (app password) | bot webhook ActivityStreams | tanda tangan bot HMAC-SHA256 terverifikasi | `NEXTCLOUD_BASE_URL`, `NEXTCLOUD_USER`, `NEXTCLOUD_APP_PASSWORD` |
| synology-chat | incoming webhook bot | outgoing webhook form | — | `SYNOLOGY_CHAT_BASE_URL`, `SYNOLOGY_CHAT_TOKEN` |
| twitch | Helix chat messages | EventSub `channel.chat.message` + challenge | EventSub HMAC | `TWITCH_CLIENT_ID`, `TWITCH_ACCESS_TOKEN`, `TWITCH_SENDER_ID` |
| zalo | OA message/cs | webhook `user_send_text` | — | `ZALO_OA_ACCESS_TOKEN` |
| sms | Twilio Messages | webhook form Twilio | X-Twilio-Signature HMAC-SHA1 terverifikasi | `TWILIO_ACCOUNT_SID`, `TWILIO_AUTH_TOKEN`, `TWILIO_FROM_NUMBER` |

Catatan per kanal: iMessage tidak punya API publik — tanpa bridge di
Mac yang sudah login (imsg/BlueBubbles), kirim/uji gagal dengan pesan
jelas, tidak ada sukses palsu. Teams bukan Bot Framework penuh;
Google Chat jalur webhook hanya satu space dan jalur API tidak
mengurus refresh OAuth; Feishu tool Bitable/Doc/Drive tidak
diimplementasikan; Zalo refresh token OA tidak diurus dan `zalouser`
(sesi pribadi tidak resmi) sengaja tidak diimplementasikan; SMS
berbayar per pesan di akun Twilio pemanggil.

## Channel yang masih gap (2 dari 28)

| Channel | Alasan / langkah berikut |
|---|---|
| reef | butuh envelope E2E Ed25519/X25519 + friendship/pinning + guard model wajib; kirim tanpa guard = bypass, sengaja tidak dilakukan; `kanal_dari_env("reef")` membalas alasan eksplisit |
| zalouser | sesi Zalo pribadi tidak resmi; risiko ToS/keamanan, sengaja dilewati; galat eksplisit mengarahkan ke `zalo` OA |

Tahap 5 menambah native: nostr (BIP-340 Schnorr + NIP-04 AES-256-CBC murni,
relay WS + AUTH NIP-42), buzz (kind 9 di relay Nostr), x (API v2 post/DM/CRC),
a2a (agent card + JSON-RPC SendMessage/GetTask), clickclack (REST bearer +
polling), qa-channel (bus QA loopback saja), raft (wake bridge terverifikasi
token; kirim galat jujur sesuai desain TS), tlon (login Eyrie + poke DM/grup).
Daemon langganan persisten kanal baru (REQ Nostr/Buzz, SSE Tlon, WS
ClickClack) belum diikat ke daemon; kirim/urai/verifikasi/polling teruji mock.

## Provider / tool / other

107 provider, 21 tool, dan 42 other **tidak** diimplementasikan di
dua crate ini: yang ada katalog tertanam + loader plugin TS generik
(tool TS bisa dipanggil lewat shim bila entry-nya kompatibel).
Implementasi provider/tool native adalah wilayah crate
`providers`/`tools` dan tidak diaudit di dokumen ini. Sembilan berkas
lepas (`AGENTS.md`, `ACTIVITY_ICON_SOURCES.md`, `ICON_SOURCES.md`,
`tsconfig*.json` ×3, tiga tes lepas `music-generation-providers.live.test.ts`,
`video-generation-providers.live.test.ts`, `plugin-entry.cli-laziness.test.ts`) bukan ekstensi sama sekali dan
hanya dicatat supaya hitungan 198 jujur.

## Inventaris lengkap (198)

| Nama | Jenis | Entry | Status di Rust (crate extensions/channels) |
|---|---|---|---|
| ACTIVITY_ICON_SOURCES.md | other | `ACTIVITY_ICON_SOURCES.md` | bukan ekstensi (berkas lepas) |
| AGENTS.md | other | `AGENTS.md` | bukan ekstensi (berkas lepas) |
| ICON_SOURCES.md | other | `ICON_SOURCES.md` | bukan ekstensi (berkas lepas) |
| a2a | channel | `a2a/index.ts` | native Rust (crate channels, teks) |
| abliteration | provider | `abliteration/index.ts` | katalog + loader TS generik |
| acpx | other | `acpx/index.ts` | katalog + loader TS generik |
| active-memory | other | `active-memory/index.ts` | katalog + loader TS generik |
| admin-http-rpc | other | `admin-http-rpc/index.ts` | katalog + loader TS generik |
| advisor | other | `advisor/index.ts` | katalog + loader TS generik |
| agent-guidance | other | `agent-guidance/index.ts` | katalog + loader TS generik |
| agentsapi | other | `agentsapi/index.ts` | katalog + loader TS generik |
| alibaba | provider | `alibaba/index.ts` | katalog + loader TS generik |
| amazon-bedrock | provider | `amazon-bedrock/index.ts` | katalog + loader TS generik |
| amazon-bedrock-mantle | provider | `amazon-bedrock-mantle/index.ts` | katalog + loader TS generik |
| anthropic | provider | `anthropic/index.ts` | katalog + loader TS generik |
| anthropic-vertex | provider | `anthropic-vertex/index.ts` | katalog + loader TS generik |
| apple-fm | provider | `apple-fm/index.ts` | katalog + loader TS generik |
| arcee | provider | `arcee/index.ts` | katalog + loader TS generik |
| autoreview | tool | `autoreview/index.ts` | katalog + loader TS generik |
| azure-speech | provider | `azure-speech/index.ts` | katalog + loader TS generik |
| baseten | provider | `baseten/index.ts` | katalog + loader TS generik |
| beam | other | `beam/index.ts` | katalog + loader TS generik |
| bifrost | provider | `bifrost/index.ts` | katalog + loader TS generik |
| bonjour | other | `bonjour/index.ts` | katalog + loader TS generik |
| brave | provider | `brave/index.ts` | katalog + loader TS generik |
| browser | tool | `browser/index.ts` | katalog + loader TS generik |
| buzz | channel | `buzz/index.ts` | native Rust (crate channels, teks) |
| byteplus | provider | `byteplus/index.ts` | katalog + loader TS generik |
| canvas | tool | `canvas/index.ts` | katalog + loader TS generik |
| celeris | provider | `celeris/index.ts` | katalog + loader TS generik |
| cerebras | provider | `cerebras/index.ts` | katalog + loader TS generik |
| chutes | provider | `chutes/index.ts` | katalog + loader TS generik |
| clawrouter | provider | `clawrouter/index.ts` | katalog + loader TS generik |
| clickclack | channel | `clickclack/index.ts` | native Rust (crate channels, teks) |
| cloudflare | provider | `cloudflare/index.ts` | katalog + loader TS generik |
| cloudflare-ai-gateway | provider | `cloudflare-ai-gateway/index.ts` | katalog + loader TS generik |
| code-mode-quickjs | other | `code-mode-quickjs/index.ts` | katalog + loader TS generik |
| codex | provider | `codex/index.ts` | katalog + loader TS generik |
| cohere | provider | `cohere/index.ts` | katalog + loader TS generik |
| comfy | provider | `comfy/index.ts` | katalog + loader TS generik |
| copilot | other | `copilot/index.ts` | katalog + loader TS generik |
| copilot-proxy | provider | `copilot-proxy/index.ts` | katalog + loader TS generik |
| crabbox | provider | `crabbox/index.ts` | katalog + loader TS generik |
| cua-computer | other | `cua-computer/index.ts` | katalog + loader TS generik |
| deep-research | tool | `deep-research/index.ts` | katalog + loader TS generik |
| deepgram | provider | `deepgram/index.ts` | katalog + loader TS generik |
| deepinfra | provider | `deepinfra/index.ts` | katalog + loader TS generik |
| deepseek | provider | `deepseek/index.ts` | katalog + loader TS generik |
| device-pair | other | `device-pair/index.ts` | katalog + loader TS generik |
| diagnostics-otel | other | `diagnostics-otel/index.ts` | katalog + loader TS generik |
| diagnostics-prometheus | other | `diagnostics-prometheus/index.ts` | katalog + loader TS generik |
| diffs | tool | `diffs/index.ts` | katalog + loader TS generik |
| diffs-language-pack | other | `diffs-language-pack/index.ts` | katalog + loader TS generik |
| discord | channel | `discord/index.ts` | native Rust (crate channels, teks) |
| document-extract | other | `document-extract/index.ts` | katalog + loader TS generik |
| duckduckgo | provider | `duckduckgo/index.ts` | katalog + loader TS generik |
| elevenlabs | provider | `elevenlabs/index.ts` | katalog + loader TS generik |
| exa | provider | `exa/index.ts` | katalog + loader TS generik |
| facetime | tool | `facetime/index.ts` | katalog + loader TS generik |
| fal | provider | `fal/index.ts` | katalog + loader TS generik |
| fastino | provider | `fastino/index.ts` | katalog + loader TS generik |
| featherless | provider | `featherless/index.ts` | katalog + loader TS generik |
| feishu | channel | `feishu/index.ts` | native Rust (crate channels, teks) |
| file-transfer | tool | `file-transfer/index.ts` | katalog + loader TS generik |
| firecrawl | provider | `firecrawl/index.ts` | katalog + loader TS generik |
| fireworks | provider | `fireworks/index.ts` | katalog + loader TS generik |
| fish-audio-speech | provider | `fish-audio-speech/index.ts` | katalog + loader TS generik |
| geolocation | other | `geolocation/index.ts` | katalog + loader TS generik |
| github | tool | `github/index.ts` | katalog + loader TS generik |
| github-copilot | provider | `github-copilot/index.ts` | katalog + loader TS generik |
| gmi | provider | `gmi/index.ts` | katalog + loader TS generik |
| google | provider | `google/index.ts` | katalog + loader TS generik |
| google-meet | provider | `google-meet/index.ts` | katalog + loader TS generik |
| googlechat | channel | `googlechat/index.ts` | native Rust (crate channels, teks) |
| gradium | provider | `gradium/index.ts` | katalog + loader TS generik |
| groq | provider | `groq/index.ts` | katalog + loader TS generik |
| huggingface | provider | `huggingface/index.ts` | katalog + loader TS generik |
| image-generation-core | other | `—` | tanpa manifest; katalog saja |
| imap | other | `imap/index.ts` | katalog + loader TS generik |
| imessage | channel | `imessage/index.ts` | bridge stub jujur (butuh Mac) |
| inworld | provider | `inworld/index.ts` | katalog + loader TS generik |
| irc | channel | `irc/index.ts` | native Rust (crate channels, teks) |
| kie | provider | `kie/index.ts` | katalog + loader TS generik |
| kilocode | provider | `kilocode/index.ts` | katalog + loader TS generik |
| kimi-coding | provider | `kimi-coding/index.ts` | katalog + loader TS generik |
| knowledge | tool | `knowledge/index.ts` | katalog + loader TS generik |
| levanto | provider | `levanto/index.ts` | katalog + loader TS generik |
| line | channel | `line/index.ts` | native Rust (crate channels, teks) |
| linux-node | other | `linux-node/index.ts` | katalog + loader TS generik |
| liquid-ai | provider | `liquid-ai/index.ts` | katalog + loader TS generik |
| litellm | provider | `litellm/index.ts` | katalog + loader TS generik |
| llama-cpp | provider | `llama-cpp/index.ts` | katalog + loader TS generik |
| llm-task | tool | `llm-task/index.ts` | katalog + loader TS generik |
| llmman | provider | `llmman/index.ts` | katalog + loader TS generik |
| lmstudio | provider | `lmstudio/index.ts` | katalog + loader TS generik |
| lobster | tool | `lobster/index.ts` | katalog + loader TS generik |
| logbook | other | `logbook/index.ts` | katalog + loader TS generik |
| longcat | provider | `longcat/index.ts` | katalog + loader TS generik |
| matrix | channel | `matrix/index.ts` | native Rust (crate channels, teks) |
| mattermost | channel | `mattermost/index.ts` | native Rust (crate channels, teks) |
| mcp-events | tool | `mcp-events/index.ts` | katalog + loader TS generik |
| mcp-relay | other | `mcp-relay/index.ts` | katalog + loader TS generik |
| memory-core | tool | `memory-core/index.ts` | katalog + loader TS generik |
| memory-lancedb | tool | `memory-lancedb/index.ts` | katalog + loader TS generik |
| memory-wiki | tool | `memory-wiki/index.ts` | katalog + loader TS generik |
| meta | provider | `meta/index.ts` | katalog + loader TS generik |
| microsoft | provider | `microsoft/index.ts` | katalog + loader TS generik |
| microsoft-foundry | provider | `microsoft-foundry/index.ts` | katalog + loader TS generik |
| migrate-claude | provider | `migrate-claude/index.ts` | katalog + loader TS generik |
| migrate-hermes | provider | `migrate-hermes/index.ts` | katalog + loader TS generik |
| minimax | provider | `minimax/index.ts` | katalog + loader TS generik |
| mistral | provider | `mistral/index.ts` | katalog + loader TS generik |
| moonshot | provider | `moonshot/index.ts` | katalog + loader TS generik |
| msteams | channel | `msteams/index.ts` | native Rust (crate channels, teks) |
| muse | other | `muse/index.ts` | katalog + loader TS generik |
| music-generation-providers.live.test.ts | other | `music-generation-providers.live.test.ts` | bukan ekstensi (berkas lepas) |
| mxc | other | `mxc/index.ts` | katalog + loader TS generik |
| nace | provider | `nace/index.ts` | katalog + loader TS generik |
| nextcloud-talk | channel | `nextcloud-talk/index.ts` | native Rust (crate channels, teks) |
| nostr | channel | `nostr/index.ts` | native Rust (crate channels, teks) |
| novita | provider | `novita/index.ts` | katalog + loader TS generik |
| nvidia | provider | `nvidia/index.ts` | katalog + loader TS generik |
| oc-path | other | `oc-path/index.ts` | katalog + loader TS generik |
| ollama | provider | `ollama/index.ts` | katalog + loader TS generik |
| omlx | provider | `omlx/index.ts` | katalog + loader TS generik |
| onepassword | tool | `onepassword/index.ts` | katalog + loader TS generik |
| onnx | provider | `onnx/index.ts` | katalog + loader TS generik |
| openai | provider | `openai/index.ts` | katalog + loader TS generik |
| opencode | provider | `opencode/index.ts` | katalog + loader TS generik |
| opencode-go | provider | `opencode-go/index.ts` | katalog + loader TS generik |
| openrouter | provider | `openrouter/index.ts` | katalog + loader TS generik |
| openshell | other | `openshell/index.ts` | katalog + loader TS generik |
| parallel | provider | `parallel/index.ts` | katalog + loader TS generik |
| particle | provider | `particle/index.ts` | katalog + loader TS generik |
| perplexity | provider | `perplexity/index.ts` | katalog + loader TS generik |
| pixverse | provider | `pixverse/index.ts` | katalog + loader TS generik |
| plugin-entry.cli-laziness.test.ts | other | `plugin-entry.cli-laziness.test.ts` | bukan ekstensi (berkas lepas) |
| policy | other | `policy/index.ts` | katalog + loader TS generik |
| qa-channel | channel | `qa-channel/index.ts` | native Rust (crate channels, teks) |
| qa-lab | provider | `qa-lab/index.ts` | katalog + loader TS generik |
| qianfan | provider | `qianfan/index.ts` | katalog + loader TS generik |
| qwen | provider | `qwen/index.ts` | katalog + loader TS generik |
| radius | provider | `radius/index.ts` | katalog + loader TS generik |
| raft | channel | `raft/index.ts` | native Rust (crate channels, teks) |
| reef | channel | `reef/index.ts` | native Rust tahap 7 (E2E+pinning+guard fail-closed) |
| requesty | provider | `requesty/index.ts` | katalog + loader TS generik |
| rerank | provider | `rerank/index.ts` | katalog + loader TS generik |
| runway | provider | `runway/index.ts` | katalog + loader TS generik |
| searxng | provider | `searxng/index.ts` | katalog + loader TS generik |
| senseaudio | provider | `senseaudio/index.ts` | katalog + loader TS generik |
| session-share | other | `session-share/index.ts` | katalog + loader TS generik |
| sglang | provider | `sglang/index.ts` | katalog + loader TS generik |
| signal | channel | `signal/index.ts` | native Rust (crate channels, teks) |
| skill-workshop | tool | `skill-workshop/index.ts` | katalog + loader TS generik |
| slack | channel | `slack/index.ts` | native Rust (crate channels, teks) |
| slack-huddles | provider | `slack-huddles/index.ts` | katalog + loader TS generik |
| sms | channel | `sms/index.ts` | native Rust (crate channels, teks) |
| stencil | provider | `stencil/index.ts` | katalog + loader TS generik |
| stepfun | provider | `stepfun/index.ts` | katalog + loader TS generik |
| subq | provider | `subq/index.ts` | katalog + loader TS generik |
| synology-chat | channel | `synology-chat/index.ts` | native Rust (crate channels, teks) |
| synthetic | provider | `synthetic/index.ts` | katalog + loader TS generik |
| talk-voice | tool | `talk-voice/index.ts` | katalog + loader TS generik |
| tavily | provider | `tavily/index.ts` | katalog + loader TS generik |
| team-reports | other | `team-reports/index.ts` | katalog + loader TS generik |
| teams-meetings | provider | `teams-meetings/index.ts` | katalog + loader TS generik |
| telegram | channel | `telegram/index.ts` | native Rust (crate channels, teks) |
| tencent | provider | `tencent/index.ts` | katalog + loader TS generik |
| test-support | other | `—` | tanpa manifest; katalog saja |
| tlon | channel | `tlon/index.ts` | native Rust (crate channels, teks) |
| together | provider | `together/index.ts` | katalog + loader TS generik |
| tokenjuice | other | `tokenjuice/index.ts` | katalog + loader TS generik |
| tsconfig.json | other | `tsconfig.json` | bukan ekstensi (berkas lepas) |
| tsconfig.package-boundary.base.json | other | `tsconfig.package-boundary.base.json` | bukan ekstensi (berkas lepas) |
| tsconfig.package-boundary.paths.json | other | `tsconfig.package-boundary.paths.json` | bukan ekstensi (berkas lepas) |
| tts-local-cli | provider | `tts-local-cli/index.ts` | katalog + loader TS generik |
| twitch | channel | `twitch/index.ts` | native Rust (crate channels, teks) |
| typesafe | provider | `typesafe/index.ts` | katalog + loader TS generik |
| vault | other | `vault/index.ts` | katalog + loader TS generik |
| venice | provider | `venice/index.ts` | katalog + loader TS generik |
| vercel-ai-gateway | provider | `vercel-ai-gateway/index.ts` | katalog + loader TS generik |
| video-generation-providers.live.test.ts | other | `video-generation-providers.live.test.ts` | bukan ekstensi (berkas lepas) |
| visitor-access | tool | `visitor-access/index.ts` | katalog + loader TS generik |
| vllm | provider | `vllm/index.ts` | katalog + loader TS generik |
| voice-call | tool | `voice-call/index.ts` | katalog + loader TS generik |
| volcengine | provider | `volcengine/index.ts` | katalog + loader TS generik |
| voyage | provider | `voyage/index.ts` | katalog + loader TS generik |
| vydra | provider | `vydra/index.ts` | katalog + loader TS generik |
| web-readability | other | `web-readability/index.ts` | katalog + loader TS generik |
| whatsapp | channel | `whatsapp/index.ts` | native Rust (crate channels, teks) |
| workboard | tool | `workboard/index.ts` | katalog + loader TS generik |
| x | channel | `x/index.ts` | native Rust (crate channels, teks) |
| xai | provider | `xai/index.ts` | katalog + loader TS generik |
| xiaomi | provider | `xiaomi/index.ts` | katalog + loader TS generik |
| zai | provider | `zai/index.ts` | katalog + loader TS generik |
| zalo | channel | `zalo/index.ts` | native Rust (crate channels, teks) |
| zalouser | channel | `zalouser/index.ts` | sengaja dilewati (ToS); pakai zalo OA |
| zoom-meetings | provider | `zoom-meetings/index.ts` | katalog + loader TS generik |

## Verifikasi

```text
python3 crates/extensions/tools/generate_catalog.py   # 198 entries, counts provider=107 channel=28 tool=21 other=42
cargo test -p monclaw-extensions -p monclaw-channels
```

Tes mencakup: hitungan/keunikan/urutan katalog, registri channel
(daftar/aktif/cabut/bentrok/katalog), siklus hidup bundled channel
TS ujung-ke-ujung lewat node (discover manifest monclaw →
registerChannel → registri Aktif → tutup → tercabut), dan per kanal
baru payload/urai webhook/verifikasi tanda tangan/kirim lewat server
mock lokal. Tidak ada panggilan ke API sungguhan dalam tes.
