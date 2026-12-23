# monclaw-client

Logika protokol gateway v4 yang dipakai bersama app desktop/mobile.
Platform menyediakan WebSocket-nya lewat trait `Transport`
(Android/iOS native; crate ini acuan bentuk frame-nya).

Yang ada: parse/normalisasi URL gateway (tolak kredensial/query,
peringatan plaintext non-loopback), frame req/res/event, builder
`connect` (token teredaksi di `Debug`), parse `hello-ok`
(termasuk policy tick/maxPayload), `chat.send`/`chat.abort`/
`chat.history`/`sessions.list`, event `chat` terurai
(delta/final/error), korelasi id request, antrean event berplafon
+ `next_event`/`next_chat_event` untuk streaming, backoff
reconnect, `MockTransport` untuk tes.

Fitur `ws` menambah `WsTransport` tungstenite nyata (**ws:// saja,
tanpa TLS**) dan contoh probe:

```sh
cargo test --offline --features ws
cargo run --offline --features ws --example probe -- ws://127.0.0.1:18789/ --chat "halo"
# token bila perlu: MONCLAW_GATEWAY_TOKEN=... (env saja, tidak dicetak)
```

Terverifikasi 24 Des 2026 di VM Linux: 9 tes lulus; probe melawan
gateway lokal model mock/mock sampai event chat final.

Yang belum (jujur): wss/TLS, tanda tangan perangkat Ed25519 +
pairing (gateway memverifikasinya bila `params.device` dikirim;
scaffolding tidak mengirim device, jadi auth-nya token gateway /
tanpa auth di loopback), penyimpanan token aman.
