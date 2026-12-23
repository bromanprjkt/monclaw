# monclaw-client

Logika protokol gateway v4 yang dipakai bersama app desktop/mobile,
tanpa transport: platform menyediakan WebSocket-nya sendiri lewat
trait `Transport` (Tauri: crate WS di sisi Rust; Android/iOS: native,
crate ini jadi acuan bentuk frame-nya).

Yang ada: parse/normalisasi URL gateway, frame req/res/event,
builder `connect` (token teredaksi di `Debug`), parse `hello-ok`,
`chat.send`, korelasi id request, antrean event, backoff reconnect,
`MockTransport` untuk tes.

Yang belum (jujur): WebSocket/TLS nyata, tanda tangan perangkat
Ed25519 + pairing (gateway memverifikasinya bila `params.device`
dikirim; scaffolding ini tidak mengirim device, jadi jalur auth-nya
token gateway / tanpa auth di loopback), penyimpanan token aman.

Tes: `cargo test --offline` di direktori ini.
