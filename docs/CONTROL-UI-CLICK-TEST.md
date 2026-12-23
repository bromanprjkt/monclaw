# Uji klik Control UI

Control UI bawaan disajikan gateway Rust dan menggunakan
protokol v4, tetapi interaksi klik di browser belum
diuji di browser. Harness untuk itu
ada di `apps/control-ui-test/`; dokumen ini ringkasannya.

## Harness

`click-test.mjs` (Node >= 22, tanpa dependensi npm) menjalankan
Chromium/Chrome headless dan mengendalikan halaman lewat Chrome
DevTools Protocol: navigasi, tunggu selector/teks, klik mouse
sungguhan (`Input.dispatchMouseEvent`), isi field
(`Input.insertText`), screenshot PNG, tangkap galat
konsol/exception, tulis `out/latest/report.json`.

```sh
cd apps/control-ui-test
# gateway sementara (state temp, mock/mock, loopback, tanpa token):
node click-test.mjs --gateway-bin ../../target/release/monclaw \
  --ui-dir <path-dist-control-ui>
# atau gateway yang sudah jalan:
node click-test.mjs --url http://127.0.0.1:18789/
```

Skenario JSON (`scenario.default.json`): langkah `goto`,
`waitForSelector/Text`, `clickSelector/Text`, `fillSelector`,
`assertText/NoText`, `screenshot`, `sleep`; `optional: true` untuk
langkah yang boleh dilewati (label tab berubah antar-build/bahasa,
jadi klik tab bawaan opsional — naikkan jadi wajib sesuai build).
`failOnConsoleError` membuat galat konsol menggagalkan uji.
Kode keluar: 0 lolos, 1 langkah wajib gagal, 2 Chromium tidak
ada, 3 preflight gagal.

## Status verifikasi

- `--preflight-only` melawan gateway lokal + `dist/control-ui`:
  `/health` 200, index 200 (judul "MonClaw Control"), 12/12 aset
  JS/CSS yang dirujuk index menjawab 200. Ini membuktikan UI
  tersaji, **bukan** bahwa klik bekerja.
- Mode klik tanpa Chromium keluar kode 2 dengan pesan eksplisit
  dan laporan `clickTest: "not-run-no-chromium"` — tidak ada klaim kelulusan.
- `protocol-smoke.mjs` (WebSocket tanpa browser) lulus:
  connect.challenge -> connect -> hello-ok protocol 4 ->
  health -> chat.send -> event chat final, model mock.

## Yang masih harus dibuktikan di lingkungan ber-Chromium

1. Shell Control UI boot tanpa galat konsol fatal dan terhubung
   ke gateway (hello-ok) dari browser sungguhan.
2. Navigasi antar-tab (Chat/Sessions/Agents/Cron/Channels/Config)
   benar-benar berpindah dan memanggil metode gateway yang ada.
3. Kirim pesan dari UI sampai balasan tampil (model mock dulu,
   baru provider asli).
4. Alur token/pairing dari UI bila gateway bertoken
   (`--local-storage` atau langkah `fillSelector`; harness tidak
   menebak kunci penyimpanan token build UI).

Sampai keempatnya jalan dan laporannya `clickTest: "passed"`,
status saat ini: UI tersaji + protokol terbukti,
uji klik belum.
