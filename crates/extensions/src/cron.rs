//! Penjadwalan cron: ekspresi 5 bidang dan penyimpan tugas terjadwal.
//!
//! Format ekspresi (semua waktu UTC):
//!
//! ```text
//! menit jam tanggal bulan hari-minggu
//! 0-59  0-23  1-31    1-12  0-7 (0 dan 7 = Minggu)
//! ```
//!
//! Setiap bidang menerima `*`, `*/n`, `a-b`, `a-b/n`, `a/n`, daftar
//! koma `a,b,c`, dan nama bulan/hari (Inggris maupun Indonesia, mis.
//! `jan`, `des`, `mon`, `sen`, `jum`). Semantik tanggal vs hari-minggu
//! mengikuti cron klasik: bila keduanya dibatasi (tidak diawali `*`),
//! cukup salah satu yang cocok; selain itu keduanya harus cocok.
//!
//! Tugas terjadwal disimpan sebagai JSON di `<state>/cron.json`.

use monclaw_core::{tulis_aman, Hasil};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Nama berkas penyimpan tugas cron di direktori state.
pub const NAMA_BERKAS_CRON: &str = "cron.json";

const DETIK_SEHARI: u64 = 86_400;
/// Jangkauan pindai maksimum pencarian kejadian berikutnya: 366 hari.
const MAKS_PINDAI_DETIK: u64 = 366 * DETIK_SEHARI;

// ---------- Waktu UTC dari unix timestamp ----------

/// Tanggal/jam sipil UTC hasil penguraian unix timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaktuUtc {
    pub tahun: i64,
    /// 1-12
    pub bulan: u32,
    /// 1-31
    pub tanggal: u32,
    /// 0-23
    pub jam: u32,
    /// 0-59
    pub menit: u32,
    /// 0-59
    pub detik: u32,
    /// 0 = Minggu … 6 = Sabtu
    pub hari_minggu: u32,
}

/// Urai unix timestamp (detik, UTC) menjadi tanggal/jam sipil.
/// Konversi hari→tanggal memakai algoritma civil-from-days (Hinnant),
/// tanpa crate tanggal.
pub fn waktu_utc_dari_unix(unix_ts: u64) -> WaktuUtc {
    let hari = (unix_ts / DETIK_SEHARI) as i64;
    let sisa = unix_ts % DETIK_SEHARI;

    // 1970-01-01 adalah Kamis (4 bila Minggu = 0).
    let hari_minggu = ((hari % 7) + 4).rem_euclid(7) as u32;

    let z = hari + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // hari dalam era [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // tahun dalam era [0, 399]
    let mut tahun = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // hari dalam tahun [0, 365]
    let mp = (5 * doy + 2) / 153; // bulan bergeser [0, 11], Mar = 0
    let tanggal = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let bulan = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    if bulan <= 2 {
        tahun += 1;
    }

    WaktuUtc {
        tahun,
        bulan,
        tanggal,
        jam: (sisa / 3_600) as u32,
        menit: ((sisa % 3_600) / 60) as u32,
        detik: (sisa % 60) as u32,
        hari_minggu,
    }
}

// ---------- Ekspresi cron ----------

/// Ekspresi cron yang sudah diurai; buat lewat [`urai_cron`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EkspresiCron {
    expr: String,
    menit: Vec<bool>,       // indeks 0-59
    jam: Vec<bool>,         // indeks 0-23
    tanggal: Vec<bool>,     // indeks 0-30 untuk tanggal 1-31
    bulan: Vec<bool>,       // indeks 0-11 untuk bulan 1-12
    hari_minggu: Vec<bool>, // indeks 0-6, 0 = Minggu
    tanggal_dibatasi: bool,
    hari_dibatasi: bool,
}

const NAMA_BULAN: &[(&str, u32)] = &[
    ("jan", 1), ("januari", 1),
    ("feb", 2), ("februari", 2),
    ("mar", 3), ("maret", 3),
    ("apr", 4), ("april", 4),
    ("may", 5), ("mei", 5),
    ("jun", 6), ("juni", 6),
    ("jul", 7), ("juli", 7),
    ("aug", 8), ("agu", 8), ("agustus", 8),
    ("sep", 9), ("september", 9),
    ("oct", 10), ("okt", 10), ("oktober", 10),
    ("nov", 11), ("november", 11),
    ("dec", 12), ("des", 12), ("desember", 12),
];

const NAMA_HARI: &[(&str, u32)] = &[
    ("sun", 0), ("min", 0), ("minggu", 0),
    ("mon", 1), ("sen", 1), ("senin", 1),
    ("tue", 2), ("sel", 2), ("selasa", 2),
    ("wed", 3), ("rab", 3), ("rabu", 3),
    ("thu", 4), ("kam", 4), ("kamis", 4),
    ("fri", 5), ("jum", 5), ("jumat", 5),
    ("sat", 6), ("sab", 6), ("sabtu", 6),
];

/// Urai ekspresi cron 5 bidang: `menit jam tanggal bulan hari-minggu`.
pub fn urai_cron(expr: &str) -> Hasil<EkspresiCron> {
    let bidang: Vec<&str> = expr.split_whitespace().collect();
    if bidang.len() != 5 {
        return Err(format!(
            "Ekspresi cron harus 5 bidang (menit jam tanggal bulan hari-minggu), dapat {}: {expr:?}",
            bidang.len()
        ));
    }
    let (menit, _) = urai_bidang(bidang[0], 0, 59, "menit", &[])?;
    let (jam, _) = urai_bidang(bidang[1], 0, 23, "jam", &[])?;
    let (tanggal, tanggal_dibatasi) = urai_bidang(bidang[2], 1, 31, "tanggal", &[])?;
    let (bulan, _) = urai_bidang(bidang[3], 1, 12, "bulan", NAMA_BULAN)?;
    let (hari8, hari_dibatasi) = urai_bidang(bidang[4], 0, 7, "hari-minggu", NAMA_HARI)?;
    // 7 adalah alias Minggu (0): lipat ke indeks 0.
    let mut hari_minggu: Vec<bool> = hari8[..7].to_vec();
    if hari8[7] {
        hari_minggu[0] = true;
    }
    Ok(EkspresiCron {
        expr: expr.trim().to_string(),
        menit,
        jam,
        tanggal,
        bulan,
        hari_minggu,
        tanggal_dibatasi,
        hari_dibatasi,
    })
}

/// Urai satu bidang menjadi vektor boolean terindeks `nilai - min`,
/// plus penanda "dibatasi" (bidang tidak diawali `*`).
fn urai_bidang(
    teks: &str,
    min: u32,
    maks: u32,
    nama_bidang: &str,
    nama_nilai: &[(&str, u32)],
) -> Hasil<(Vec<bool>, bool)> {
    let mut nilai = vec![false; (maks - min + 1) as usize];
    for bagian in teks.split(',') {
        if bagian.is_empty() {
            return Err(format!(
                "Bidang {nama_bidang} cron kosong di daftar: {teks:?}"
            ));
        }
        let (dasar, langkah) = match bagian.split_once('/') {
            Some((dasar, langkah)) => {
                let langkah: u32 = langkah.parse().map_err(|_| {
                    format!("Langkah bidang {nama_bidang} cron tidak valid: {bagian:?}")
                })?;
                if langkah == 0 {
                    return Err(format!(
                        "Langkah bidang {nama_bidang} cron tidak boleh 0: {bagian:?}"
                    ));
                }
                (dasar, langkah)
            }
            None => (bagian, 1),
        };
        let (awal, akhir) = if dasar == "*" {
            (min, maks)
        } else if let Some((a, b)) = dasar.split_once('-') {
            (
                urai_nilai(a, min, maks, nama_bidang, nama_nilai)?,
                urai_nilai(b, min, maks, nama_bidang, nama_nilai)?,
            )
        } else {
            let v = urai_nilai(dasar, min, maks, nama_bidang, nama_nilai)?;
            // "a/n" berarti a..maks dengan langkah n; "a" saja hanya a.
            if bagian.contains('/') {
                (v, maks)
            } else {
                (v, v)
            }
        };
        if awal > akhir {
            return Err(format!(
                "Rentang bidang {nama_bidang} cron terbalik: {bagian:?}"
            ));
        }
        let mut v = awal;
        while v <= akhir {
            nilai[(v - min) as usize] = true;
            v = v.saturating_add(langkah);
        }
    }
    if !nilai.iter().any(|n| *n) {
        return Err(format!("Bidang {nama_bidang} cron tidak memilih nilai: {teks:?}"));
    }
    Ok((nilai, !teks.starts_with('*')))
}

fn urai_nilai(
    teks: &str,
    min: u32,
    maks: u32,
    nama_bidang: &str,
    nama_nilai: &[(&str, u32)],
) -> Hasil<u32> {
    let rendah = teks.to_ascii_lowercase();
    let v = match nama_nilai.iter().find(|(nama, _)| *nama == rendah) {
        Some((_, v)) => *v,
        None => rendah.parse::<u32>().map_err(|_| {
            format!("Nilai bidang {nama_bidang} cron tidak valid: {teks:?}")
        })?,
    };
    if v < min || v > maks {
        return Err(format!(
            "Nilai bidang {nama_bidang} cron di luar {min}-{maks}: {teks:?}"
        ));
    }
    Ok(v)
}

impl EkspresiCron {
    pub fn expr(&self) -> &str {
        &self.expr
    }

    /// Apakah menit yang memuat `unix_ts` (UTC) cocok dengan ekspresi ini?
    /// Detik diabaikan: kecocokan per menit.
    pub fn cocok_pada(&self, unix_ts: u64) -> bool {
        let w = waktu_utc_dari_unix(unix_ts);
        if !self.menit[w.menit as usize]
            || !self.jam[w.jam as usize]
            || !self.bulan[(w.bulan - 1) as usize]
        {
            return false;
        }
        let tanggal_cocok = self.tanggal[(w.tanggal - 1) as usize];
        let hari_cocok = self.hari_minggu[w.hari_minggu as usize];
        if self.tanggal_dibatasi && self.hari_dibatasi {
            tanggal_cocok || hari_cocok
        } else {
            tanggal_cocok && hari_cocok
        }
    }

    /// Kejadian berikutnya yang tegas setelah `dari_ts`, sejajar awal
    /// menit (detik 0). Dipindai per menit sampai 366 hari ke depan;
    /// `None` bila tidak ada kejadian dalam jangkauan itu.
    pub fn berikutnya_setelah(&self, dari_ts: u64) -> Option<u64> {
        let mut t = (dari_ts / 60).saturating_add(1).saturating_mul(60);
        let batas = t.saturating_add(MAKS_PINDAI_DETIK);
        while t <= batas {
            if self.cocok_pada(t) {
                return Some(t);
            }
            if t >= batas {
                break;
            }
            t = t.saturating_add(60);
        }
        None
    }
}

/// Apakah ekspresi cron cocok pada `unix_ts` (UTC)? Ekspresi tidak
/// valid menghasilkan `false`.
pub fn cocok(expr: &str, unix_ts: u64) -> bool {
    urai_cron(expr).map(|e| e.cocok_pada(unix_ts)).unwrap_or(false)
}

/// Kejadian berikutnya yang tegas setelah `dari_ts` (UTC, detik 0),
/// dipindai per menit sampai 366 hari. `None` untuk ekspresi tidak
/// valid atau tanpa kejadian dalam jangkauan.
pub fn berikutnya(expr: &str, dari_ts: u64) -> Option<u64> {
    urai_cron(expr).ok()?.berikutnya_setelah(dari_ts)
}

// ---------- Tugas terjadwal & penyimpan ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TugasCron {
    pub id: String,
    pub expr: String,
    pub prompt: String,
    #[serde(default = "aktif_bawaan")]
    pub enabled: bool,
    /// Unix timestamp eksekusi terakhir; `None` bila belum pernah jalan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<u64>,
}

fn aktif_bawaan() -> bool {
    true
}

impl TugasCron {
    pub fn baru(id: &str, expr: &str, prompt: &str) -> Self {
        Self {
            id: id.to_string(),
            expr: expr.to_string(),
            prompt: prompt.to_string(),
            enabled: true,
            last_run: None,
        }
    }

    /// Apakah tugas ini jatuh tempo pada `sekarang` (unix, UTC)?
    ///
    /// Tugas nonaktif dan ekspresi tidak valid tidak pernah jatuh tempo.
    /// Yang belum pernah jalan hanya jatuh tempo bila menit sekarang
    /// cocok. Yang sudah pernah jalan jatuh tempo bila ada kejadian
    /// terjadwal di `(last_run, sekarang]` — jadi kejadian yang terlewat
    /// saat daemon mati tetap dikejar sekali, dan tugas yang baru saja
    /// jalan tidak jatuh tempo lagi di menit yang sama.
    pub fn jatuh_tempo_pada(&self, sekarang: u64) -> bool {
        if !self.enabled {
            return false;
        }
        let Ok(ekspresi) = urai_cron(&self.expr) else {
            return false;
        };
        match self.last_run {
            None => ekspresi.cocok_pada(sekarang),
            Some(terakhir) => {
                if terakhir >= sekarang {
                    return false;
                }
                let mulai = terakhir.max(sekarang.saturating_sub(MAKS_PINDAI_DETIK));
                ekspresi
                    .berikutnya_setelah(mulai)
                    .map(|t| t <= sekarang)
                    .unwrap_or(false)
            }
        }
    }

    /// Kejadian terjadwal berikutnya yang tegas setelah `dari_ts`.
    pub fn berikutnya_setelah(&self, dari_ts: u64) -> Option<u64> {
        berikutnya(&self.expr, dari_ts)
    }
}

/// Tugas-tugas yang jatuh tempo pada `sekarang` (unix, UTC), sebagai
/// salinan supaya pemanggil bebas memperbarui `last_run`-nya.
pub fn jatuh_tempo(tugas: &[TugasCron], sekarang: u64) -> Vec<TugasCron> {
    tugas
        .iter()
        .filter(|t| t.jatuh_tempo_pada(sekarang))
        .cloned()
        .collect()
}

/// Jalur berkas penyimpan cron di direktori state.
pub fn jalur_cron(state: &Path) -> PathBuf {
    state.join(NAMA_BERKAS_CRON)
}

/// Muat daftar tugas cron dari `<state>/cron.json`. Berkas belum ada
/// atau kosong berarti daftar kosong. Format simpan adalah larik JSON;
/// bentuk objek `{"tugas": [...]}` / `{"jobs": [...]}` juga diterima
/// saat memuat.
pub fn muat_tugas_cron(state: &Path) -> Hasil<Vec<TugasCron>> {
    let jalur = jalur_cron(state);
    if !jalur.exists() {
        return Ok(Vec::new());
    }
    let isi = fs::read_to_string(&jalur)
        .map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
    if isi.trim().is_empty() {
        return Ok(Vec::new());
    }
    let nilai: serde_json::Value = serde_json::from_str(&isi)
        .map_err(|e| format!("Cron {} tidak valid: {e}", jalur.display()))?;
    let larik = if nilai.is_array() {
        nilai
    } else if let Some(objek) = nilai.as_object() {
        objek
            .get("tugas")
            .or_else(|| objek.get("jobs"))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Cron {} tidak valid: objek tanpa kunci \"tugas\"/\"jobs\"",
                    jalur.display()
                )
            })?
    } else {
        return Err(format!(
            "Cron {} tidak valid: harus larik tugas",
            jalur.display()
        ));
    };
    serde_json::from_value(larik)
        .map_err(|e| format!("Cron {} tidak valid: {e}", jalur.display()))
}

/// Simpan daftar tugas cron ke `<state>/cron.json` (larik JSON,
/// direktori state dibuat bila perlu).
pub fn simpan_tugas_cron(state: &Path, tugas: &[TugasCron]) -> Hasil<()> {
    fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let isi = serde_json::to_string_pretty(tugas).map_err(|e| e.to_string())?;
    tulis_aman(&jalur_cron(state), &(isi + "\n"))
}

/// Penyimpan tugas cron yang terikat pada satu direktori state.
#[derive(Debug, Clone)]
pub struct PenyimpanCron {
    state: PathBuf,
}

impl PenyimpanCron {
    pub fn baru(state: &Path) -> Self {
        Self {
            state: state.to_path_buf(),
        }
    }

    pub fn jalur(&self) -> PathBuf {
        jalur_cron(&self.state)
    }

    pub fn muat(&self) -> Hasil<Vec<TugasCron>> {
        muat_tugas_cron(&self.state)
    }

    pub fn simpan(&self, tugas: &[TugasCron]) -> Hasil<()> {
        simpan_tugas_cron(&self.state, tugas)
    }

    /// Tugas yang jatuh tempo pada `sekarang` (unix, UTC).
    pub fn jatuh_tempo(&self, sekarang: u64) -> Hasil<Vec<TugasCron>> {
        Ok(jatuh_tempo(&self.muat()?, sekarang))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cap waktu UTC yang diketahui (dihitung di luar kode ini).
    const KAMIS_1970_00_00: u64 = 0; // 1970-01-01 00:00 Kamis
    const KABISAT_2024_02_29_12_30: u64 = 1_709_209_800; // 2024-02-29 12:30 Kamis
    const SENIN_2026_01_05_08_15: u64 = 1_767_600_900; // 2026-01-05 08:15 Senin
    const JUMAT_2026_12_25_09_00: u64 = 1_798_189_200; // 2026-12-25 09:00 Jumat
    const JUMAT_2027_01_01_00_00: u64 = 1_798_761_600; // 2027-01-01 00:00 Jumat

    #[test]
    fn waktu_utc_dari_unix_benar() {
        let w = waktu_utc_dari_unix(KAMIS_1970_00_00);
        assert_eq!((w.tahun, w.bulan, w.tanggal), (1970, 1, 1));
        assert_eq!((w.jam, w.menit, w.detik, w.hari_minggu), (0, 0, 0, 4));
        let w = waktu_utc_dari_unix(KABISAT_2024_02_29_12_30 + 45);
        assert_eq!((w.tahun, w.bulan, w.tanggal), (2024, 2, 29));
        assert_eq!((w.jam, w.menit, w.detik, w.hari_minggu), (12, 30, 45, 4));
        let w = waktu_utc_dari_unix(JUMAT_2026_12_25_09_00);
        assert_eq!((w.tahun, w.bulan, w.tanggal, w.hari_minggu), (2026, 12, 25, 5));
    }

    #[test]
    fn cocok_bidang_dasar() {
        assert!(cocok("* * * * *", KAMIS_1970_00_00));
        assert!(cocok("0 0 * * 4", KAMIS_1970_00_00)); // Kamis
        assert!(!cocok("0 0 * * 0", KAMIS_1970_00_00));
        assert!(cocok("30 12 29 2 *", KABISAT_2024_02_29_12_30));
        assert!(!cocok("31 12 29 2 *", KABISAT_2024_02_29_12_30));
        // Detik diabaikan: masih menit yang sama.
        assert!(cocok("30 12 29 2 *", KABISAT_2024_02_29_12_30 + 59));
    }

    #[test]
    fn cocok_langkah_rentang_daftar_dan_nama() {
        // Senin 08:15: di luar jam 9-17; 09:15 di dalam.
        assert!(!cocok("*/15 9-17 * * 1-5", SENIN_2026_01_05_08_15));
        assert!(cocok("*/15 9-17 * * 1-5", SENIN_2026_01_05_08_15 + 3_600));
        assert!(cocok("15,45 8 * * sen", SENIN_2026_01_05_08_15));
        assert!(!cocok("0,30 8 * * sen", SENIN_2026_01_05_08_15));
        assert!(cocok("0 9 * des jum", JUMAT_2026_12_25_09_00));
        assert!(cocok("0 9 * dec fri", JUMAT_2026_12_25_09_00));
        // "a/n": mulai dari a sampai maksimum.
        assert!(cocok("5/10 8 * * *", SENIN_2026_01_05_08_15));
        assert!(!cocok("0/10 8 * * *", SENIN_2026_01_05_08_15));
    }

    #[test]
    fn cocok_tanggal_atau_hari_minggu() {
        // Keduanya dibatasi: cukup salah satu cocok (cron klasik).
        let jumat_25_00_00 = JUMAT_2026_12_25_09_00 - 9 * 3_600;
        assert!(cocok("0 0 25 12 1", jumat_25_00_00)); // tanggal cocok, hari tidak
        assert!(cocok("0 0 25 12 1", jumat_25_00_00 + 3 * DETIK_SEHARI)); // Senin 28: hari cocok
        assert!(!cocok("0 0 25 12 1", jumat_25_00_00 + DETIK_SEHARI)); // Sabtu 26: dua-duanya tidak
        // Hari-minggu 7 adalah alias Minggu.
        let minggu_27_00_00 = jumat_25_00_00 + 2 * DETIK_SEHARI;
        assert!(cocok("0 0 * * 7", minggu_27_00_00));
        assert!(cocok("0 0 * * 0", minggu_27_00_00));
    }

    #[test]
    fn berikutnya_mencari_kejadian_selanjutnya() {
        // Tegas setelah dari_ts: tepat di kejadian berarti kejadian besoknya.
        assert_eq!(
            berikutnya("0 9 * * *", JUMAT_2026_12_25_09_00),
            Some(JUMAT_2026_12_25_09_00 + DETIK_SEHARI)
        );
        assert_eq!(
            berikutnya("0 9 * * *", JUMAT_2026_12_25_09_00 - 1),
            Some(JUMAT_2026_12_25_09_00)
        );
        assert_eq!(
            berikutnya("0 0 1 1 *", JUMAT_2026_12_25_09_00),
            Some(JUMAT_2027_01_01_00_00)
        );
        // 29 Februari berikutnya 4 tahun lagi: di luar pindai 366 hari.
        assert_eq!(berikutnya("30 12 29 2 *", KABISAT_2024_02_29_12_30), None);
        assert_eq!(
            berikutnya("30 12 29 2 *", KABISAT_2024_02_29_12_30 - 60),
            Some(KABISAT_2024_02_29_12_30)
        );
    }

    #[test]
    fn ekspresi_tidak_valid_ditolak() {
        for expr in [
            "",
            "* * * *",
            "* * * * * *",
            "61 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-2 * * * *",
            "a * * * *",
            "1,,2 * * * *",
        ] {
            assert!(urai_cron(expr).is_err(), "harusnya ditolak: {expr:?}");
            assert!(!cocok(expr, KAMIS_1970_00_00));
            assert_eq!(berikutnya(expr, KAMIS_1970_00_00), None);
        }
    }

    fn dir_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "monclaw-extensions-test-{nama}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn penyimpan_cron_simpan_muat() {
        let state = dir_sementara("cron-simpan");
        // Berkas belum ada: daftar kosong, bukan kesalahan.
        assert_eq!(muat_tugas_cron(&state).unwrap().len(), 0);

        let tugas = vec![
            TugasCron::baru("pagi", "0 9 * * *", "ringkas berita"),
            TugasCron {
                enabled: false,
                last_run: Some(JUMAT_2026_12_25_09_00),
                ..TugasCron::baru("mati", "0 10 * * *", "jangan jalan")
            },
        ];
        let penyimpan = PenyimpanCron::baru(&state);
        penyimpan.simpan(&tugas).unwrap();
        assert_eq!(penyimpan.jalur(), state.join("cron.json"));
        assert_eq!(penyimpan.muat().unwrap(), tugas);

        // Bentuk objek {"jobs": [...]} juga diterima saat memuat, dan
        // enabled yang tidak ditulis berarti aktif.
        fs::write(
            state.join("cron.json"),
            r#"{"jobs":[{"id":"x","expr":"* * * * *","prompt":"halo"}]}"#,
        )
        .unwrap();
        let dimuat = muat_tugas_cron(&state).unwrap();
        assert_eq!(dimuat.len(), 1);
        assert!(dimuat[0].enabled);
        assert_eq!(dimuat[0].last_run, None);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn jatuh_tempo_memilih_yang_sudah_waktunya() {
        let sekarang = JUMAT_2026_12_25_09_00;
        let tugas = vec![
            // Terlewat kemarin: dikejar.
            TugasCron {
                last_run: Some(sekarang - DETIK_SEHARI),
                ..TugasCron::baru("kejar", "0 9 * * *", "a")
            },
            // Belum pernah jalan dan menit sekarang cocok.
            TugasCron::baru("baru-cocok", "0 9 * * *", "b"),
            // Belum pernah jalan dan belum waktunya.
            TugasCron::baru("baru-belum", "0 10 * * *", "c"),
            // Baru saja jalan di menit ini.
            TugasCron {
                last_run: Some(sekarang),
                ..TugasCron::baru("sudah", "0 9 * * *", "d")
            },
            // Nonaktif walau waktunya tiba.
            TugasCron {
                enabled: false,
                ..TugasCron::baru("mati", "0 9 * * *", "e")
            },
            // Ekspresi rusak tidak pernah jatuh tempo.
            TugasCron {
                last_run: Some(0),
                ..TugasCron::baru("rusak", "bukan cron", "f")
            },
        ];
        let tempo: Vec<String> = jatuh_tempo(&tugas, sekarang)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        assert_eq!(tempo, vec!["kejar", "baru-cocok"]);
    }
}
