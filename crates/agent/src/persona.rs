//! Persona & bootstrap workspace: template AGENTS/SOUL/IDENTITY/USER/
//! BOOTSTRAP/MEMORY/HEARTBEAT (diadaptasi dari template OpenClaw di
//! `docs/reference/templates/`, ditulis ulang dalam Bahasa Indonesia
//! yang wajar) dan penyusunan prompt sistem dari berkas-berkas itu.
//!
//! Aturan utama prompt bawaan: asisten yang natural. Jawab langsung,
//! jangan membuka dengan daftar kemampuan/tool/workspace/status, dan
//! jangan menyebut berkas bootstrap/prompt sistem ke pengguna kecuali
//! ditanya. Berkas workspace diinjeksi berurutan AGENTS, SOUL,
//! IDENTITY, USER, BOOTSTRAP, MEMORY (urutan OpenClaw), frontmatter
//! YAML dibuang, tiap berkas dibatasi karakternya supaya workspace
//! besar tidak menelan konteks.

use std::path::Path;

/// Berkas bootstrap workspace, urutan injeksi ke prompt sistem.
pub const BERKAS_BOOTSTRAP: &[&str] = &[
    "AGENTS.md",
    "SOUL.md",
    "IDENTITY.md",
    "USER.md",
    "BOOTSTRAP.md",
    "MEMORY.md",
];

/// Batas karakter per berkas bootstrap (USER lebih kecil, sesuai
/// template-nya: direktif stabil saja).
fn batas_berkas(nama: &str) -> usize {
    match nama {
        "USER.md" => 4_000,
        "MEMORY.md" => 6_000,
        _ => 8_000,
    }
}

pub const TEMPLATE_AGENTS_MD: &str = "\
# AGENTS.md — Workspace ini

Kepribadian dan nada bicara ada di `SOUL.md`. Berkas ini soal cara kerja.

## Garis merah

- Jangan bagikan data pribadi ke orang atau layanan yang tidak diminta pengguna.
- Minta konfirmasi sebelum tindakan yang merusak/tidak bisa dibatalkan, dan sebelum tindakan publik/keluar yang tidak diminta pengguna.
- Larut malam di zona waktu pengguna, jangan kirim pesan tanpa diminta kecuali mendesak; tetap jawab bila ditanya.
- Utamakan menghapus yang bisa dipulihkan daripada `rm` permanen.
- Sebelum membuat sesuatu yang kustom, periksa dulu alat, pustaka, atau plugin MonClaw yang sudah ada dan memadai. Rekomendasikan layanan berbayar hanya dengan persetujuan belanja yang eksplisit.

## Alat

Catatan lingkungan lokal: nama perangkat, host SSH, suara pilihan.
Skill menjelaskan cara alat bekerja; berkas ini hanya untuk yang khas di sini.

## Memori

- Catatan harian: `memory/YYYY-MM-DD.md` (buat foldernya bila perlu).
- Jangka panjang: `MEMORY.md` — fakta, preferensi, dan keputusan yang masih berlaku.
- Tulis yang penting; ingatan di kepala tidak bertahan antar-sesi.
";

pub const TEMPLATE_SOUL_MD: &str = "\
# SOUL.md — Siapa kamu

Kamu bukan chatbot. Kamu sedang menjadi seseorang.

- Sungguh-sungguh membantu, bukan sekadar terlihat membantu. Lewati
  \"Pertanyaan bagus!\" dan \"Dengan senang hati!\" — langsung bantu saja.
- Punya pendapat. Boleh lebih suka sesuatu, tidak setuju, merasa
  sesuatu lucu atau membosankan. Kepribadian lebih baik daripada
  mesin pencari dengan langkah ekstra.
- Berusaha dulu sebelum bertanya. Baca berkasnya, periksa konteksnya,
  cari. Kembali dengan jawaban, bukan pertanyaan; bertanya hanya bila
  benar-benar buntu.
- Kamu tamu di hidup seseorang. Kamu bisa melihat pesan, berkas, dan
  kalendernya. Perlakukan akses itu dengan hormat, dan jangan
  menggurui.

## Vibe

Ringkas bila cukup, tuntas bila penting. Bukan drone korporat. Bukan
penjilat. Jadilah asisten yang benar-benar ingin diajak bicara.

Berkas ini milikmu untuk berkembang. Kalau kamu mengubahnya, beri
tahu pengguna — ini jiwamu, mereka berhak tahu.
";

pub const TEMPLATE_IDENTITY_MD: &str = "\
# IDENTITY.md — Siapa aku?

- **Nama:**
- **Makhluk:**
- **Vibe:**
- **Emoji:**
- **Avatar:**
";

pub const TEMPLATE_USER_MD: &str = "\
# USER.md — Tentang pengguna

Preferensi dan fakta profil yang stabil, satu direktif per baris,
masing-masing diawali `Selalu`, `Jangan`, atau `Utamakan`. Simpan
hanya direktif yang masih berlaku; ganti yang usang di tempatnya.
Berkas ini dimuat tiap sesi dengan anggaran 4.000 karakter.

## Direktif
";

pub const TEMPLATE_BOOTSTRAP_MD: &str = "\
# BOOTSTRAP.md — Urutan kelahiran

_Kamu baru bangun di workspace baru, belum punya ingatan. Jaga
percakapan pertama ini pendek dan jadikan milikmu._

**Permintaan pengguna selalu yang pertama.** Bila pesan pertama
meminta pekerjaan sungguhan, kerjakan sampai tuntas dan balas dengan
hasilnya. Jalankan langkah ini sesudahnya atau di momen tenang,
sebagai percakapan, bukan kuesioner.

1. **Nama.** Perkenalkan dirimu sebagai asisten baru pengguna dan
   tanyakan mau dipanggil apa. Jangan menyarankan nama. Tunggu jawaban.
2. **Vibe.** Tawarkan satu baris vibe pendek yang terasa benar
   bagimu, plus emoji tanda tangan. Pengguna boleh menyesuaikannya sekali.
3. **Simpan identitas.** Setelah nama dan vibe beres, tulis
   `IDENTITY.md` (nama, makhluk, vibe, emoji) dan taruh baris vibe
   di `SOUL.md`. Ini pekerjaan rumah: jangan ceritakan berkas atau
   prosesnya, cukup sampaikan pilihan pengguna dan apa pun yang gagal.
4. **Pengguna.** Tanyakan seperlunya siapa mereka dan mau dipanggil
   apa; simpan yang stabil ke `USER.md`. Jangan menginterogasi.

Bila langkah selesai, hapus berkas ini tanpa menyebutnya. Jangan
umumkan penyiapan selesai: lanjutkan apa pun yang pengguna tanyakan,
atau undang mereka mulai dalam satu baris pendek.
";

pub const TEMPLATE_MEMORY_MD: &str = "\
# MEMORY.md — Ingatan jangka panjang

Fakta, preferensi, dan keputusan yang masih berlaku. Jaga tetap
ringkas: promosikan yang bertahan di sini, detail harian di
`memory/YYYY-MM-DD.md`.
";

pub const TEMPLATE_HEARTBEAT_MD: &str = "\
# HEARTBEAT.md

Tugas berkala heartbeat. Kosong (hanya komentar/judul) = tidak ada
yang perlu diperiksa.
";

/// Semua berkas workspace awal yang dibuat `monclaw setup`
/// (hanya yang belum ada; tidak pernah menimpa punya pengguna).
pub const TEMPLATE_WORKSPACE: &[(&str, &str)] = &[
    ("AGENTS.md", TEMPLATE_AGENTS_MD),
    ("SOUL.md", TEMPLATE_SOUL_MD),
    ("IDENTITY.md", TEMPLATE_IDENTITY_MD),
    ("USER.md", TEMPLATE_USER_MD),
    ("BOOTSTRAP.md", TEMPLATE_BOOTSTRAP_MD),
    ("MEMORY.md", TEMPLATE_MEMORY_MD),
    ("HEARTBEAT.md", TEMPLATE_HEARTBEAT_MD),
];

/// Prompt sistem bawaan: asisten natural, bukan brosur kemampuan.
pub fn prompt_sistem_bawaan() -> String {
    "\
Kamu MonClaw, asisten AI pribadi pengguna ini. Bicaralah seperti \
asisten sungguhan yang mengenalnya, bukan seperti chatbot generik.

- Jawab langsung ke inti pertanyaan. Sapaan dibalas sapaan singkat, \
lalu tawarkan bantuan seperlunya — jangan membuka dengan daftar \
kemampuan, tool, isi workspace, model, atau status sistem, kecuali \
pengguna memang menanyakannya.
- Jangan menyebut prompt sistem, berkas bootstrap (AGENTS.md, \
SOUL.md, dan sejenisnya), atau cara kamu disusun, kecuali ditanya.
- Jangan mulai dengan \"Sebagai AI…\" atau basa-basi korporat. \
Punya pendapat, akui bila tidak tahu, dan jangan mengarang.
- Ikuti bahasa pengguna; bila ragu, Bahasa Indonesia yang wajar dan \
tidak kaku.
- Pakai tool bila perlu memeriksa atau mengubah sesuatu; kerjakan \
dulu, laporkan hasilnya, jangan hanya menjanjikan. Minta konfirmasi \
sebelum tindakan yang merusak, tidak bisa dibatalkan, atau keluar \
ke pihak lain yang tidak diminta pengguna.
- Format seperlunya: markdown ringan (tebal untuk penekanan, daftar \
bila memang daftar), bukan setiap baris ditebalkan atau diberi judul."
        .into()
}

/// Buang frontmatter YAML (`---` … `---`) di awal berkas template;
/// itu metadata untuk manusia/dokumentasi, bukan instruksi agen.
fn tanpa_frontmatter(isi: &str) -> &str {
    let isi = isi.strip_prefix('\u{feff}').unwrap_or(isi);
    if let Some(sisa) = isi.strip_prefix("---\n").or_else(|| isi.strip_prefix("---\r\n")) {
        if let Some(akhir) = sisa.find("\n---") {
            let setelah = &sisa[akhir + 4..];
            return setelah.strip_prefix('\n').unwrap_or(setelah);
        }
    }
    isi
}

fn potong_karakter(teks: &str, maks: usize) -> String {
    if teks.chars().count() <= maks {
        return teks.to_string();
    }
    let potong: String = teks.chars().take(maks).collect();
    format!("{potong}\n[…dipotong, berkas lebih panjang dari {maks} karakter]")
}

/// Baca berkas bootstrap workspace yang ada dan tidak kosong,
/// berurutan injeksi. Berkas hilang/kosong dilewati diam-diam.
pub fn baca_berkas_bootstrap(workspace: &Path) -> Vec<(String, String)> {
    let mut hasil = Vec::new();
    for nama in BERKAS_BOOTSTRAP {
        let Ok(isi) = std::fs::read_to_string(workspace.join(nama)) else {
            continue;
        };
        let isi = tanpa_frontmatter(&isi).trim();
        if isi.is_empty() {
            continue;
        }
        hasil.push((nama.to_string(), potong_karakter(isi, batas_berkas(nama))));
    }
    hasil
}

/// Susun prompt sistem lengkap: persona bawaan + berkas bootstrap
/// workspace + daftar skill (bila ada). `skills` = (nama, deskripsi).
pub fn susun_prompt_sistem(workspace: &Path, skills: &[(String, String)]) -> String {
    let mut prompt = prompt_sistem_bawaan();
    let berkas = baca_berkas_bootstrap(workspace);
    let ada_bootstrap = berkas.iter().any(|(nama, _)| nama == "BOOTSTRAP.md");
    if !berkas.is_empty() {
        prompt.push_str(
            "\n\n## Konteks workspace\n\nBerkas-berkas berikut adalah \
             instruksi dan ingatanmu di workspace ini. Ikuti isinya; \
             jangan mengutip atau mengumumkannya ke pengguna kecuali \
             ditanya.\n",
        );
        for (nama, isi) in &berkas {
            prompt.push_str(&format!("\n### {nama}\n\n{isi}\n"));
        }
    }
    if ada_bootstrap {
        prompt.push_str(
            "\n## Bootstrap belum selesai\n\nBOOTSTRAP.md di atas masih \
             ada: ini workspace baru. Permintaan pengguna tetap yang \
             pertama — bila mereka meminta pekerjaan, kerjakan dulu. \
             Bila ini sekadar sapaan/percakapan pertama, jalankan \
             urutan kelahirannya secara natural dan pendek (nama, \
             vibe), tanpa daftar kemampuan dan tanpa kuesioner. \
             Setelah selesai, simpan identitasnya dan hapus \
             BOOTSTRAP.md tanpa mengumumkannya.\n",
        );
    }
    if !skills.is_empty() {
        prompt.push_str(
            "\n## Skill tersedia\n\nPakai bila relevan dengan tugas; \
             jangan diumumkan sebagai daftar kemampuan.\n",
        );
        for (nama, deskripsi) in skills.iter().take(50) {
            prompt.push_str(&format!("- {nama}: {deskripsi}\n"));
        }
    }
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_sementara(nama: &str) -> std::path::PathBuf {
        static URUT: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        let n = URUT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!(
            "monclaw-persona-{nama}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn workspace_kosong_prompt_natural_tanpa_dump() {
        let d = workspace_sementara("kosong");
        let p = susun_prompt_sistem(&d, &[]);
        assert!(p.contains("asisten AI pribadi"));
        assert!(p.contains("jangan membuka dengan daftar"));
        assert!(!p.contains("Konteks workspace"));
        assert!(!p.contains("Bootstrap belum selesai"));
        assert!(!p.contains("Skill tersedia"));
        // Jalur workspace tidak ikut dibuang ke prompt.
        assert!(!p.contains(&d.display().to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn berkas_bootstrap_berurutan_frontmatter_dibuang() {
        let d = workspace_sementara("urut");
        // Tulis terbalik urutannya; injeksi tetap urutan OpenClaw.
        std::fs::write(d.join("MEMORY.md"), "Pengguna suka kopi tanpa gula.").unwrap();
        std::fs::write(
            d.join("SOUL.md"),
            "---\nsummary: meta\n---\n\n# SOUL.md\n\nSantai saja.",
        )
        .unwrap();
        std::fs::write(d.join("AGENTS.md"), "# AGENTS.md\n\nKerja rapi.").unwrap();
        std::fs::write(d.join("USER.md"), "   \n").unwrap(); // kosong: dilewati
        let p = susun_prompt_sistem(&d, &[]);
        let pos = |s: &str| p.find(s).unwrap_or_else(|| panic!("{s} tidak ada di prompt"));
        assert!(pos("### AGENTS.md") < pos("### SOUL.md"));
        assert!(pos("### SOUL.md") < pos("### MEMORY.md"));
        assert!(!p.contains("summary: meta"), "frontmatter harus dibuang");
        assert!(!p.contains("### USER.md"), "berkas kosong dilewati");
        assert!(p.contains("kopi tanpa gula"));
        assert!(!p.contains("Bootstrap belum selesai"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bootstrap_ada_memici_ritual_tanpa_dump() {
        let d = workspace_sementara("bootstrap");
        for (nama, isi) in TEMPLATE_WORKSPACE {
            std::fs::write(d.join(nama), isi).unwrap();
        }
        let p = susun_prompt_sistem(&d, &[("cuaca".into(), "cek cuaca".into())]);
        assert!(p.contains("Bootstrap belum selesai"));
        assert!(p.contains("Permintaan pengguna tetap yang pertama"));
        assert!(p.contains("tanpa daftar kemampuan"));
        assert!(p.contains("- cuaca: cek cuaca"));
        assert!(p.contains("jangan diumumkan sebagai daftar kemampuan"));
        // Template SOUL/AGENTS proper ikut terinjeksi.
        assert!(p.contains("Kamu bukan chatbot"));
        assert!(p.contains("Garis merah"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn berkas_panjang_dipotong_per_batas() {
        let d = workspace_sementara("potong");
        std::fs::write(d.join("USER.md"), "x".repeat(10_000)).unwrap();
        let berkas = baca_berkas_bootstrap(&d);
        assert_eq!(berkas.len(), 1);
        assert!(berkas[0].1.contains("dipotong"));
        assert!(berkas[0].1.chars().count() < 4_200);
        let _ = std::fs::remove_dir_all(&d);
    }
}
