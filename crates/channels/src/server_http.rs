//! Server HTTP/1.1 minimal di atas `std::net`, untuk menerima webhook
//! (WhatsApp, Slack Events, webhook generik) tanpa menarik framework web.
//!
//! Batasan jujur: hanya HTTP polos (di belakang reverse proxy / tunnel TLS
//! untuk pemakaian nyata, karena Meta/Slack mewajibkan HTTPS), badan harus
//! memakai `Content-Length` (chunked ditolak), satu permintaan per koneksi
//! (`Connection: close`), dan permintaan ditangani berurutan satu per satu —
//! cukup untuk daemon pribadi, bukan server publik berlalulintas tinggi.

use monclaw_core::Hasil;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Batas badan permintaan webhook (1 MiB) supaya koneksi jahat tidak
/// menghabiskan memori daemon.
pub const BATAS_BADAN: usize = 1024 * 1024;
const BATAS_KEPALA: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermintaanHttp {
    pub metode: String,
    /// Jalur tanpa query string, mis. "/webhook".
    pub jalur: String,
    /// Query string mentah tanpa '?', kosong bila tidak ada.
    pub kueri: String,
    /// Header dengan nama huruf kecil semua.
    pub header: Vec<(String, String)>,
    pub badan: Vec<u8>,
}

impl PermintaanHttp {
    pub fn header(&self, nama: &str) -> Option<&str> {
        let nama = nama.to_ascii_lowercase();
        self.header
            .iter()
            .find(|(k, _)| *k == nama)
            .map(|(_, v)| v.as_str())
    }

    pub fn badan_teks(&self) -> String {
        String::from_utf8_lossy(&self.badan).into_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponsHttp {
    pub status: u16,
    pub tipe_konten: String,
    pub badan: Vec<u8>,
}

impl ResponsHttp {
    pub fn teks(status: u16, badan: impl Into<String>) -> Self {
        Self {
            status,
            tipe_konten: "text/plain; charset=utf-8".into(),
            badan: badan.into().into_bytes(),
        }
    }

    pub fn json(status: u16, badan: impl Into<String>) -> Self {
        Self {
            status,
            tipe_konten: "application/json".into(),
            badan: badan.into().into_bytes(),
        }
    }

    pub fn kosong(status: u16) -> Self {
        Self::teks(status, "")
    }
}

fn frasa_status(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

/// Baca satu permintaan HTTP dari aliran. Mengembalikan galat berbahasa
/// Indonesia bila bentuknya tidak didukung/tidak valid.
pub fn baca_permintaan(aliran: &mut impl Read) -> Hasil<PermintaanHttp> {
    // Baca sampai akhir kepala (\r\n\r\n), sambil menampung awal badan
    // yang mungkin ikut terbaca dalam potongan yang sama.
    let mut penyangga: Vec<u8> = Vec::new();
    let mut potongan = [0u8; 4096];
    let posisi_akhir_kepala = loop {
        if let Some(p) = cari(&penyangga, b"\r\n\r\n") {
            break p;
        }
        if penyangga.len() > BATAS_KEPALA {
            return Err("Kepala permintaan HTTP terlalu besar.".into());
        }
        let n = aliran
            .read(&mut potongan)
            .map_err(|e| format!("Gagal membaca permintaan HTTP: {e}"))?;
        if n == 0 {
            return Err("Koneksi ditutup sebelum permintaan HTTP lengkap.".into());
        }
        penyangga.extend_from_slice(&potongan[..n]);
    };

    let kepala = String::from_utf8_lossy(&penyangga[..posisi_akhir_kepala]).into_owned();
    let mut baris = kepala.lines();
    let baris_pertama = baris.next().unwrap_or_default();
    let mut bagian = baris_pertama.split_whitespace();
    let metode = bagian.next().unwrap_or_default().to_ascii_uppercase();
    let target = bagian.next().unwrap_or_default().to_string();
    if metode.is_empty() || target.is_empty() {
        return Err(format!("Baris permintaan HTTP tidak valid: {baris_pertama:?}"));
    }
    let (jalur, kueri) = match target.split_once('?') {
        Some((j, k)) => (j.to_string(), k.to_string()),
        None => (target, String::new()),
    };

    let mut header = Vec::new();
    for b in baris {
        if let Some((k, v)) = b.split_once(':') {
            header.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let cari_header = |nama: &str| {
        header
            .iter()
            .find(|(k, _)| k == nama)
            .map(|(_, v)| v.clone())
    };
    if cari_header("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        return Err(
            "Permintaan HTTP chunked tidak didukung server webhook ini; pakai Content-Length."
                .into(),
        );
    }
    let panjang: usize = match cari_header("content-length") {
        Some(v) => v
            .parse()
            .map_err(|_| format!("Content-Length tidak valid: {v:?}"))?,
        None => 0,
    };
    if panjang > BATAS_BADAN {
        return Err(format!(
            "Badan permintaan HTTP {panjang} byte melebihi batas {BATAS_BADAN} byte."
        ));
    }

    let mut badan = penyangga[posisi_akhir_kepala + 4..].to_vec();
    while badan.len() < panjang {
        let mut potongan = vec![0u8; (panjang - badan.len()).min(8192)];
        let n = aliran
            .read(&mut potongan)
            .map_err(|e| format!("Gagal membaca badan permintaan HTTP: {e}"))?;
        if n == 0 {
            return Err("Koneksi ditutup di tengah badan permintaan HTTP.".into());
        }
        badan.extend_from_slice(&potongan[..n]);
    }
    badan.truncate(panjang);

    Ok(PermintaanHttp {
        metode,
        jalur,
        kueri,
        header,
        badan,
    })
}

fn cari(haystack: &[u8], jarum: &[u8]) -> Option<usize> {
    haystack
        .windows(jarum.len())
        .position(|jendela| jendela == jarum)
}

pub fn tulis_respons(aliran: &mut impl Write, respons: &ResponsHttp) -> Hasil<()> {
    let kepala = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        respons.status,
        frasa_status(respons.status),
        respons.tipe_konten,
        respons.badan.len()
    );
    aliran
        .write_all(kepala.as_bytes())
        .and_then(|_| aliran.write_all(&respons.badan))
        .and_then(|_| aliran.flush())
        .map_err(|e| format!("Gagal menulis respons HTTP: {e}"))
}

/// Jalankan server webhook pada `alamat` (mis. "127.0.0.1:8080") sampai
/// `berhenti` menjadi true atau `maks_permintaan` permintaan tertangani
/// (None = tanpa batas, untuk daemon). Mengembalikan jumlah permintaan
/// yang ditangani penangan (permintaan rusak yang dijawab 400 tidak dihitung).
pub fn jalankan_server_http<F>(
    alamat: &str,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    penangan: F,
) -> Hasil<usize>
where
    F: FnMut(&PermintaanHttp) -> ResponsHttp,
{
    let pendengar = TcpListener::bind(alamat)
        .map_err(|e| format!("Gagal membuka server webhook di {alamat}: {e}"))?;
    jalankan_server_http_pada(pendengar, berhenti, maks_permintaan, penangan)
}

/// Sama seperti [`jalankan_server_http`], tapi memakai listener yang sudah
/// terikat — berguna supaya pemanggil tahu port sebenarnya (bind port 0).
pub fn jalankan_server_http_pada<F>(
    pendengar: TcpListener,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    mut penangan: F,
) -> Hasil<usize>
where
    F: FnMut(&PermintaanHttp) -> ResponsHttp,
{
    pendengar
        .set_nonblocking(true)
        .map_err(|e| format!("Gagal mengatur server webhook nonblocking: {e}"))?;
    let mut tertangani = 0usize;
    loop {
        if berhenti.load(Ordering::Relaxed) {
            return Ok(tertangani);
        }
        if maks_permintaan.map(|m| tertangani >= m).unwrap_or(false) {
            return Ok(tertangani);
        }
        match pendengar.accept() {
            Ok((mut aliran, _)) => {
                let _ = aliran.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = aliran.set_write_timeout(Some(Duration::from_secs(10)));
                match baca_permintaan(&mut aliran) {
                    Ok(permintaan) => {
                        let respons = penangan(&permintaan);
                        let _ = tulis_respons(&mut aliran, &respons);
                        tertangani += 1;
                    }
                    Err(pesan) => {
                        let _ = tulis_respons(&mut aliran, &ResponsHttp::teks(400, pesan));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(format!("Server webhook gagal menerima koneksi: {e}")),
        }
    }
}

/// Klien HTTP polos satu permintaan, untuk pengujian server di atas
/// (dan tidak dipakai jalur produksi yang butuh TLS).
pub fn kirim_http_polos(alamat: &str, permintaan_mentah: &str) -> Hasil<String> {
    let mut aliran = TcpStream::connect(alamat)
        .map_err(|e| format!("Gagal menyambung ke {alamat}: {e}"))?;
    let _ = aliran.set_read_timeout(Some(Duration::from_secs(10)));
    aliran
        .write_all(permintaan_mentah.as_bytes())
        .map_err(|e| format!("Gagal mengirim permintaan HTTP: {e}"))?;
    let mut respons = String::new();
    aliran
        .read_to_string(&mut respons)
        .map_err(|e| format!("Gagal membaca respons HTTP: {e}"))?;
    Ok(respons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn urai_permintaan_get_dan_post() {
        let mentah = b"GET /webhook?hub.mode=subscribe&hub.challenge=42 HTTP/1.1\r\nHost: x\r\n\r\n";
        let p = baca_permintaan(&mut Cursor::new(mentah.to_vec())).unwrap();
        assert_eq!(p.metode, "GET");
        assert_eq!(p.jalur, "/webhook");
        assert_eq!(p.kueri, "hub.mode=subscribe&hub.challenge=42");
        assert_eq!(p.header("host"), Some("x"));
        assert!(p.badan.is_empty());

        let badan = r#"{"halo":"dunia"}"#;
        let mentah = format!(
            "POST /hook HTTP/1.1\r\nContent-Type: application/json\r\nX-Hub-Signature-256: sha256=abc\r\nContent-Length: {}\r\n\r\n{}",
            badan.len(),
            badan
        );
        let p = baca_permintaan(&mut Cursor::new(mentah.into_bytes())).unwrap();
        assert_eq!(p.metode, "POST");
        assert_eq!(p.badan_teks(), badan);
        assert_eq!(p.header("x-hub-signature-256"), Some("sha256=abc"));
    }

    #[test]
    fn permintaan_rusak_ditolak() {
        // Chunked tidak didukung.
        let mentah = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
        assert!(baca_permintaan(&mut Cursor::new(mentah.to_vec())).is_err());
        // Badan lebih pendek dari Content-Length lalu koneksi tutup.
        let mentah = b"POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc";
        assert!(baca_permintaan(&mut Cursor::new(mentah.to_vec())).is_err());
        // Bukan HTTP sama sekali.
        let mentah = b"halo\r\n\r\n";
        assert!(baca_permintaan(&mut Cursor::new(mentah.to_vec())).is_err());
    }

    #[test]
    fn server_melayani_dan_berhenti_setelah_maks() {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap().to_string();
        let berhenti = AtomicBool::new(false);
        let utas = std::thread::spawn(move || {
            jalankan_server_http_pada(pendengar, &berhenti, Some(2), |p| {
                ResponsHttp::teks(200, format!("{} {}", p.metode, p.jalur))
            })
        });
        let r = kirim_http_polos(&alamat, "GET /satu HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert!(r.contains("200 OK") && r.ends_with("GET /satu"), "{r}");
        let r = kirim_http_polos(
            &alamat,
            "POST /dua HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\nabc",
        )
        .unwrap();
        assert!(r.ends_with("POST /dua"), "{r}");
        assert_eq!(utas.join().unwrap().unwrap(), 2);
    }
}
