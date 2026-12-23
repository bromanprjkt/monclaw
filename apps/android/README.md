# MonClaw Android (kerangka awal)

Kerangka awal Kotlin satu Activity: input URL gateway + token, tombol
hubungkan/putuskan/health/kirim (health/kirim aktif sesudah
hello-ok), log berplafon. WebSocket OkHttp (ping 30 dtk);
bentuk frame di `GatewayProtocol.kt` (murni org.json, cerminan
`../shared/monclaw-client`, diuji `app/src/test/.../
GatewayProtocolTest.kt`). Versi di `gradle/libs.versions.toml`.
Cleartext `ws://` dibatasi `network_security_config.xml` ke
emulator/loopback (10.0.2.2/localhost/127.0.0.1); backup dimatikan,
ikon adaptif placeholder.

Status: **belum terkompilasi**. Lingkungan pengembangan saat ini tidak memiliki JDK, Android SDK, maupun Gradle; gradle wrapper juga tidak
disertakan. Di lingkungan yang memenuhi prasyarat:

```sh
sh ../scripts/build-android.sh  # preflight JDK17+SDK, wrapper, test+APK debug
```

Catatan jaringan: emulator mencapai host lewat `10.0.2.2` (URL
bawaan `ws://10.0.2.2:18789/`). Perangkat fisik ke gateway LAN
butuh entri domain/IP tambahan di network-security-config secara
sadar, atau `wss://` di belakang TLS (produksi wajib wss).
Token kerangka awal hanya di memori; implementasi penuh wajib
EncryptedSharedPreferences/Keystore.
