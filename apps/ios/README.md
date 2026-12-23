# MonClaw iOS (kerangka awal)

Kerangka awal SwiftUI satu layar + `GatewayClient` berbasis
`URLSessionWebSocketTask` (tanpa dependensi), bicara protokol
gateway v4. Logika murni di modul `MonClawProtocol`
(Foundation saja, cerminan `../shared/monclaw-client`) dengan tes
XCTest di `Tests/MonClawProtocolTests`; `GatewayClient` memakai
`#if canImport` agar bentuk SPM (modul terpisah) dan XcodeGen
(satu target app) dua-duanya jalan. Pending request digagalkan
saat putus/ganti koneksi; soket lama tidak bisa menimpa yang baru.

Status: **belum terkompilasi** — butuh macOS + Xcode,
lingkungan pengembangan Linux. Di Mac:

```sh
sh ../scripts/build-ios.sh  # swift test + xcodegen + build simulator tanpa signing
```

Signing, team, dan bundle id memerlukan akun Apple pengembang.
Simulator mencapai gateway host di `ws://127.0.0.1:18789/`;
perangkat fisik butuh alamat LAN + token, dan ATS di `Info.plist`
mengizinkan HTTP lokal saja — produksi wajib `wss://`. Token
hanya di memori; implementasi penuh wajib Keychain.
`GatewayProtocol`/`GatewayClient` tidak memakai API khusus iOS
selain Foundation, jadi bisa dipakai ulang untuk app macOS native
bila jalur Tauri (`../desktop/`) tidak dipilih.
