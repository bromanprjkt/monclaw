# Uji klik Control UI (harness CDP)

`click-test.mjs` — Node >= 22, tanpa dependensi npm. Ia menjalankan
Chromium/Chrome headless, mengendalikan halaman lewat Chrome
DevTools Protocol, dan melakukan klik mouse sungguhan
(`Input.dispatchMouseEvent`, bukan `el.click()`) sesuai langkah di
berkas skenario JSON. Hasil: `out/latest/report.json` + screenshot
PNG, termasuk galat konsol/exception yang tertangkap.

## Status jujur

VM pembuat harness ini **tidak punya Chromium**, jadi jalur klik
belum pernah jalan ujung-ke-ujung di sana. Yang terverifikasi:
`node --check`, dan mode `--preflight-only` melawan gateway Rust
lokal + `dist/control-ui` bawaan (health, index, aset JS/CSS 200).
Preflight bukan bukti klik — laporan menandainya
`clickTest: "not-run-..."` dan tanpa Chromium proses keluar kode 2.

## Cara jalan

Gateway sudah jalan (mis. `monclaw gateway` dengan UI bawaan):

```sh
node click-test.mjs --url http://127.0.0.1:18789/
```

Atau harness yang menyalakan gateway sementara (state temp,
model `mock/mock`, tanpa token, loopback saja):

```sh
node click-test.mjs \
  --gateway-bin ../../target/release/monclaw \
  --ui-dir ~/workspace/monclaw/dist/control-ui
```

Hanya preflight HTTP (tanpa browser):

```sh
node click-test.mjs --preflight-only \
  --gateway-bin ../../target/release/monclaw \
  --ui-dir ~/workspace/monclaw/dist/control-ui
```

Chromium dicari dari `--chrome`, env `MONCLAW_CHROME`/`CHROME_BIN`,
lalu nama umum di PATH. `--headed` untuk melihat jendelanya.
`--local-storage kunci=nilai` (boleh berulang) memasang localStorage
sebelum boot UI — berguna bila build UI menyimpan token di sana;
harness sengaja tidak menebak kunci tokennya. Untuk gateway bertoken,
lebih aman uji di loopback tanpa token dengan state sementara
seperti mode `--gateway-bin`, atau tambah langkah `fillSelector`
ke skenario sendiri.

## Skenario

JSON `{failOnConsoleError, steps:[...]}`. Action: `goto`,
`waitForSelector`, `waitForText`, `clickSelector`, `clickText`
(mencari button/a/role=tab dsb. yang terlihat, cocok substring
tak peka huruf), `fillSelector` (+`value`), `assertText`,
`assertNoText`, `screenshot`, `sleep`. Setiap langkah boleh
`optional: true` (gagal = dilewati, tercatat), `timeoutMs`,
`settleMs`. Skenario bawaan hanya mewajibkan shell termuat +
teks "MonClaw"; klik tab bersifat opsional karena label berubah
antar-build/bahasa — sesuaikan dengan build yang diuji, dan
naikkan langkah penting jadi wajib.

Kode keluar: 0 lolos, 1 langkah wajib gagal, 2 Chromium tidak ada,
3 preflight gagal (gateway/UI tak terjangkau).

`protocol-smoke.mjs` di direktori ini adalah smoke WebSocket tanpa
browser (challenge -> connect -> hello-ok -> health -> chat.send ->
event final) untuk membuktikan bentuk frame skeleton app; ia lulus
melawan gateway lokal, tetapi tetap bukan uji klik.
