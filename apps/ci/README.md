# CI untuk apps/

`github-actions-apps.yml` di folder ini adalah **cuplikan**, bukan
workflow aktif: GitHub Actions hanya menjalankan berkas di
`.github/workflows/` akar repo, dan folder `apps/` tidak mengubah
itu. Untuk mengaktifkan, salin job yang diperlukan ke workflow akar
(CI akar saat ini hanya menguji workspace Rust utama).

Isi cuplikan: `shared-client` (check.sh di Ubuntu), `android`
(JDK 17, wrapper dibuat di CI, unit test + APK debug sebagai
artefak), `ios` (macOS, XcodeGen, build simulator tanpa signing +
`swift test`), `desktop` (`cargo check` Tauri di Linux/macOS/
Windows — bukan bundling installer, signing/updater belum ada).

Status: cuplikan ini **belum dijalankan** di GitHub
Actions. Versi action/plugin dan langkah prasyarat wajib dicek pada
run pertama.
