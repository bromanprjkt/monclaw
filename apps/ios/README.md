# MonClaw iOS (scaffolding)

Skeleton SwiftUI satu layar + `GatewayClient` berbasis
`URLSessionWebSocketTask` (tanpa dependensi), bicara protokol
gateway v4 yang sama dengan `../shared/monclaw-client`.

Status jujur: **belum pernah dikompilasi** — butuh macOS + Xcode,
VM ini Linux. `Package.swift` membuat sumbernya bisa dibuka sebagai
paket Swift; `project.yml` adalah spesifikasi XcodeGen untuk target
app iOS (jalankan `xcodegen generate` di Mac, lalu buka proyeknya).
Signing/team/bundle id final urusan pemilik akun Apple.

Catatan: simulator mencapai gateway host di `ws://127.0.0.1:18789/`;
perangkat fisik butuh alamat LAN + token, dan ATS di `Info.plist`
scaffolding ini mengizinkan HTTP lokal saja — produksi wajib
`wss://`. Token hanya di memori; implementasi penuh wajib Keychain.
Kode `GatewayClient.swift` tidak memakai API khusus iOS selain
Foundation, jadi bisa dipakai ulang untuk app macOS native bila
jalur Tauri (`../desktop/`) tidak dipilih.
