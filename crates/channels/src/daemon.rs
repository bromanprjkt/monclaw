//! Pengikat daemon langganan persisten untuk kanal yang sebelumnya
//! hanya punya pengurai peristiwa masuk: Nostr/Buzz (REQ relay
//! WebSocket + AUTH NIP-42), Tlon (SSE Eyrie), ClickClack (backlog
//! REST + WebSocket realtime), dan Reef (polling, di `reef.rs`).
//! Polanya sama dengan daemon Discord/IRC/Telegram yang sudah ada:
//! loop sampai bendera `berhenti`, batas pesan opsional untuk uji,
//! sambung-ulang dengan jeda, balasan penangan dikirim ke asal pesan.
//!
//! Batasan jujur: ini pengikat di level crate kanal — CLI/gateway
//! yang memilih kanal mana yang dijalankan sebagai daemon berada di
//! crate lain. Dedup id pesan hanya di memori (kapasitas terbatas),
//! jadi restart daemon bisa memproses ulang peristiwa yang relay
//! kirim lagi sesudah `since`/kursor awal.

use crate::nostr::buat_event_ditandatangani;
use crate::{agen_waktu_unix, PenanganPesan, PesanMasuk};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Pengaturan loop daemon langganan.
#[derive(Debug, Clone)]
pub struct OpsiLangganan {
    /// Berhenti sesudah sekian pesan tertangani (None = jalan terus).
    pub maks_pesan: Option<usize>,
    /// Batas sambung-ulang sesudah putus/gagal (None = tanpa batas).
    pub maks_sambung_ulang: Option<usize>,
    pub jeda_sambung_ulang: Duration,
    /// Jeda polling untuk daemon berbasis tarik (Reef/ClickClack backlog).
    pub jeda_polling: Duration,
    /// Awal jendela peristiwa (unix detik) untuk langganan relay;
    /// None = sejak daemon mulai (hanya pesan baru).
    pub sejak_unix: Option<u64>,
}

impl Default for OpsiLangganan {
    fn default() -> Self {
        Self {
            maks_pesan: None,
            maks_sambung_ulang: None,
            jeda_sambung_ulang: Duration::from_secs(5),
            jeda_polling: Duration::from_secs(5),
            sejak_unix: None,
        }
    }
}

pub(crate) fn tidur_terputus(jeda: Duration, berhenti: &AtomicBool) {
    let mut sisa = jeda;
    while !sisa.is_zero() && !berhenti.load(Ordering::Relaxed) {
        let potong = sisa.min(Duration::from_millis(50));
        std::thread::sleep(potong);
        sisa -= potong;
    }
}

pub(crate) fn selesai(opsi: &OpsiLangganan, berhenti: &AtomicBool, tertangani: usize) -> bool {
    berhenti.load(Ordering::Relaxed)
        || opsi.maks_pesan.map(|m| tertangani >= m).unwrap_or(false)
}

/// Dedup id pesan berkapasitas terbatas (FIFO).
#[derive(Debug)]
pub(crate) struct DedupPesan {
    terlihat: HashSet<String>,
    urutan: VecDeque<String>,
    kapasitas: usize,
}

impl DedupPesan {
    pub(crate) fn baru(kapasitas: usize) -> Self {
        Self {
            terlihat: HashSet::new(),
            urutan: VecDeque::new(),
            kapasitas: kapasitas.max(1),
        }
    }
    /// true bila id baru (dan dicatat), false bila duplikat.
    pub(crate) fn catat_bila_baru(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return true;
        }
        if self.terlihat.contains(id) {
            return false;
        }
        self.terlihat.insert(id.to_string());
        self.urutan.push_back(id.to_string());
        while self.urutan.len() > self.kapasitas {
            if let Some(lama) = self.urutan.pop_front() {
                self.terlihat.remove(&lama);
            }
        }
        true
    }
}

pub(crate) type SoketWs =
    tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

pub(crate) fn atur_timeout_ws(soket: &mut SoketWs, timeout: Duration) {
    use tungstenite::stream::MaybeTlsStream;
    match soket.get_mut() {
        MaybeTlsStream::Plain(aliran) => {
            let _ = aliran.set_read_timeout(Some(timeout));
        }
        MaybeTlsStream::NativeTls(aliran) => {
            let _ = aliran.get_ref().set_read_timeout(Some(timeout));
        }
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

/// Baca satu frame teks; Ok(None) = timeout (cek bendera berhenti),
/// Err = koneksi putus. Ping dijawab Pong di sini.
pub(crate) fn baca_frame_ws(soket: &mut SoketWs) -> Hasil<Option<String>> {
    match soket.read() {
        Ok(tungstenite::Message::Text(teks)) => Ok(Some(teks)),
        Ok(tungstenite::Message::Ping(data)) => {
            let _ = soket.send(tungstenite::Message::Pong(data));
            Ok(None)
        }
        Ok(tungstenite::Message::Close(_)) => Err("WebSocket ditutup lawan.".into()),
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(e))
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(format!("WebSocket putus: {e}")),
    }
}

/// Jalankan `satu_koneksi` berulang dengan sambung-ulang terbatas.
/// `satu_koneksi` mengembalikan Ok(jumlah pesan koneksi itu) bila
/// berhenti rapi, Err bila putus dan boleh menyambung ulang.
pub(crate) fn jalankan_dengan_sambung_ulang<F>(
    nama: &str,
    opsi: &OpsiLangganan,
    berhenti: &AtomicBool,
    mut satu_koneksi: F,
) -> Hasil<usize>
where
    F: FnMut(usize) -> Hasil<usize>,
{
    let mut total = 0usize;
    let mut sambung_ulang = 0usize;
    loop {
        if selesai(opsi, berhenti, total) {
            return Ok(total);
        }
        match satu_koneksi(total) {
            Ok(jumlah) => {
                total += jumlah;
                return Ok(total);
            }
            Err(e) => {
                if selesai(opsi, berhenti, total) {
                    return Ok(total);
                }
                sambung_ulang += 1;
                if opsi
                    .maks_sambung_ulang
                    .map(|m| sambung_ulang > m)
                    .unwrap_or(false)
                {
                    return Err(format!(
                        "Daemon {nama} putus dan batas sambung-ulang tercapai: {e}"
                    ));
                }
                tidur_terputus(opsi.jeda_sambung_ulang, berhenti);
            }
        }
    }
}

/// Satu koneksi langganan relay bergaya Nostr (dipakai Nostr + Buzz):
/// kirim REQ, tangani AUTH NIP-42 (tandatangani kind 22242 lalu kirim
/// ulang REQ), serahkan EVENT ke `urai`, balasan penangan ke `balas`.
/// Ok = berhenti rapi (bendera/maks pesan), Err = putus.
#[allow(clippy::too_many_arguments)]
pub(crate) fn satu_koneksi_relay_nostr(
    relay_url: &str,
    rahasia: &[u8; 32],
    filter: Value,
    opsi: &OpsiLangganan,
    berhenti: &AtomicBool,
    sudah_tertangani: usize,
    dedup: &mut DedupPesan,
    urai: &mut dyn FnMut(&Value) -> Hasil<Option<PesanMasuk>>,
    balas: &mut dyn FnMut(&PesanMasuk, &str) -> Hasil<()>,
    penangan: &mut dyn PenanganPesan,
) -> Hasil<usize> {
    let (mut soket, _respons) = crate::sambung_websocket(relay_url)
        .map_err(|e| format!("gagal menyambung relay {relay_url}: {e}"))?;
    atur_timeout_ws(&mut soket, Duration::from_millis(500));
    let id_langganan = format!("monclaw-{}", agen_waktu_unix());
    let kirim_req = |soket: &mut SoketWs| -> Hasil<()> {
        soket
            .send(tungstenite::Message::Text(
                json!(["REQ", id_langganan, filter]).to_string(),
            ))
            .map_err(|e| format!("gagal mengirim REQ ke relay: {e}"))
    };
    kirim_req(&mut soket)?;
    let mut tertangani = 0usize;
    let mut sudah_auth = false;
    loop {
        if selesai(opsi, berhenti, sudah_tertangani + tertangani) {
            let _ = soket.send(tungstenite::Message::Text(
                json!(["CLOSE", id_langganan]).to_string(),
            ));
            let _ = soket.close(None);
            return Ok(tertangani);
        }
        let Some(teks) = baca_frame_ws(&mut soket)? else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&teks) else {
            continue;
        };
        let Some(array) = v.as_array() else { continue };
        match array.first().and_then(Value::as_str) {
            Some("EVENT") => {
                let Some(event) = array.get(2) else { continue };
                let id_event = event.get("id").and_then(Value::as_str).unwrap_or_default();
                if !dedup.catat_bila_baru(id_event) {
                    continue;
                }
                // Event rusak/palsu dilewati, bukan membunuh daemon.
                let pesan = match urai(event) {
                    Ok(pesan) => pesan,
                    Err(_) => continue,
                };
                if let Some(pesan) = pesan {
                    if let Some(balasan) = penangan.tangani(&pesan)? {
                        balas(&pesan, &balasan)?;
                    }
                    tertangani += 1;
                }
            }
            Some("AUTH") if !sudah_auth => {
                let tantangan = array.get(1).and_then(Value::as_str).unwrap_or_default();
                let auth_event = buat_event_ditandatangani(
                    rahasia,
                    22242,
                    vec![
                        vec!["relay".into(), relay_url.to_string()],
                        vec!["challenge".into(), tantangan.to_string()],
                    ],
                    "",
                    agen_waktu_unix(),
                )?;
                soket
                    .send(tungstenite::Message::Text(
                        json!(["AUTH", auth_event]).to_string(),
                    ))
                    .map_err(|e| format!("gagal mengirim AUTH ke relay: {e}"))?;
                sudah_auth = true;
                kirim_req(&mut soket)?;
            }
            Some("OK") => {
                // OK untuk AUTH: langganan mungkin perlu REQ ulang
                // (sudah dikirim sesudah AUTH; kirim lagi aman).
                if sudah_auth && array.get(2).and_then(Value::as_bool) == Some(true) {
                    let _ = kirim_req(&mut soket);
                }
            }
            Some("CLOSED") => {
                let alasan = array.get(2).and_then(Value::as_str).unwrap_or("");
                return Err(format!("relay menutup langganan: {alasan}"));
            }
            // EOSE/NOTICE/dll: abaikan, koneksi tetap hidup.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_berkapasitas() {
        let mut dedup = DedupPesan::baru(2);
        assert!(dedup.catat_bila_baru("a"));
        assert!(!dedup.catat_bila_baru("a"));
        assert!(dedup.catat_bila_baru("b"));
        assert!(dedup.catat_bila_baru("c")); // a terbuang
        assert!(dedup.catat_bila_baru("a"));
        assert!(dedup.catat_bila_baru("")); // id kosong selalu lewat
    }

    #[test]
    fn sambung_ulang_terbatas() {
        let opsi = OpsiLangganan {
            maks_sambung_ulang: Some(1),
            jeda_sambung_ulang: Duration::from_millis(1),
            ..OpsiLangganan::default()
        };
        let berhenti = AtomicBool::new(false);
        let mut percobaan = 0;
        let hasil = jalankan_dengan_sambung_ulang("uji", &opsi, &berhenti, |_| {
            percobaan += 1;
            if percobaan < 2 {
                Err("putus".into())
            } else {
                Ok(3)
            }
        });
        assert_eq!(hasil.unwrap(), 3);
        let hasil = jalankan_dengan_sambung_ulang("uji", &opsi, &berhenti, |_| {
            Err::<usize, String>("selalu putus".into())
        });
        assert!(hasil.unwrap_err().contains("batas sambung-ulang"));
    }

    #[test]
    fn langganan_nostr_mock_auth_dm_dan_balas() {
        use crate::nostr::{buat_event_ditandatangani, enkripsi_nip04, Nostr};
        use crate::secp256k1::{bytes_ke_heks, kunci_publik_xonly};
        // Relay mock: koneksi 1 = langganan (REQ -> AUTH -> EVENT DM),
        // koneksi 2 = terbit balasan DM (EVENT -> OK).
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let mut kunci_kita = [0u8; 32];
        kunci_kita[31] = 3;
        let mut kunci_lawan = [0u8; 32];
        kunci_lawan[31] = 11;
        let publik_kita = kunci_publik_xonly(&kunci_kita).unwrap();
        let dm = buat_event_ditandatangani(
            &kunci_lawan,
            4,
            vec![vec!["p".into(), bytes_ke_heks(&publik_kita)]],
            &enkripsi_nip04(&kunci_lawan, &publik_kita, "hai bot").unwrap(),
            crate::agen_waktu_unix(),
        )
        .unwrap();
        let pegangan = std::thread::spawn(move || {
            let mut catatan = Vec::new();
            // Koneksi langganan.
            let (aliran, _) = pendengar.accept().unwrap();
            let mut soket = tungstenite::accept(aliran).unwrap();
            let req = soket.read().unwrap().into_text().unwrap();
            catatan.push(req);
            soket
                .send(tungstenite::Message::Text(
                    json!(["AUTH", "tantangan-1"]).to_string(),
                ))
                .unwrap();
            // AUTH lalu REQ ulang (urutan bisa AUTH, REQ).
            for _ in 0..2 {
                let pesan = soket.read().unwrap().into_text().unwrap();
                catatan.push(pesan);
            }
            soket
                .send(tungstenite::Message::Text(
                    json!(["EVENT", "monclaw", dm]).to_string(),
                ))
                .unwrap();
            // Koneksi terbit balasan.
            let (aliran2, _) = pendengar.accept().unwrap();
            let mut soket2 = tungstenite::accept(aliran2).unwrap();
            let terbit = soket2.read().unwrap().into_text().unwrap();
            catatan.push(terbit.clone());
            let v: Value = serde_json::from_str(&terbit).unwrap();
            soket2
                .send(tungstenite::Message::Text(
                    json!(["OK", v[1]["id"], true, ""]).to_string(),
                ))
                .unwrap();
            catatan
        });
        let nostr = Nostr::baru(
            &bytes_ke_heks(&kunci_kita),
            vec![format!("ws://{alamat}")],
        )
        .unwrap();
        let opsi = OpsiLangganan {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(1),
            ..OpsiLangganan::default()
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |pesan: &PesanMasuk| {
            assert_eq!(pesan.teks, "hai bot");
            assert_eq!(pesan.kanal, "nostr");
            Ok(Some("hai juga".to_string()))
        };
        assert_eq!(
            nostr.jalankan_langganan(&opsi, &berhenti, &mut penangan).unwrap(),
            1
        );
        let catatan = pegangan.join().unwrap();
        assert!(catatan[0].contains("\"REQ\""), "{}", catatan[0]);
        assert!(catatan.iter().any(|c| c.contains("\"AUTH\"") && c.contains("22242")));
        assert!(catatan.last().unwrap().contains("\"kind\":4"));
    }

    #[test]
    fn langganan_buzz_mock_ruang_dan_balas() {
        use crate::buzz::{buat_tag_buzz, Buzz};
        use crate::nostr::buat_event_ditandatangani;
        use crate::secp256k1::bytes_ke_heks;
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let mut kunci_lawan = [0u8; 32];
        kunci_lawan[31] = 12;
        let event = buat_event_ditandatangani(
            &kunci_lawan,
            9,
            buat_tag_buzz("ruang-1", None, None),
            "halo ruang",
            crate::agen_waktu_unix(),
        )
        .unwrap();
        let pegangan = std::thread::spawn(move || {
            let (aliran, _) = pendengar.accept().unwrap();
            let mut soket = tungstenite::accept(aliran).unwrap();
            let req = soket.read().unwrap().into_text().unwrap();
            soket
                .send(tungstenite::Message::Text(
                    json!(["EVENT", "monclaw", event]).to_string(),
                ))
                .unwrap();
            let (aliran2, _) = pendengar.accept().unwrap();
            let mut soket2 = tungstenite::accept(aliran2).unwrap();
            let terbit = soket2.read().unwrap().into_text().unwrap();
            let v: Value = serde_json::from_str(&terbit).unwrap();
            soket2
                .send(tungstenite::Message::Text(
                    json!(["OK", v[1]["id"], true, ""]).to_string(),
                ))
                .unwrap();
            (req, terbit)
        });
        let mut kunci_kita = [0u8; 32];
        kunci_kita[31] = 5;
        let buzz = Buzz::baru(format!("ws://{alamat}"), &bytes_ke_heks(&kunci_kita)).unwrap();
        let opsi = OpsiLangganan {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(1),
            ..OpsiLangganan::default()
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |pesan: &PesanMasuk| {
            assert_eq!(pesan.teks, "halo ruang");
            assert_eq!(pesan.chat_id, "ruang-1");
            Ok(Some("balasan ruang".to_string()))
        };
        assert_eq!(
            buzz.jalankan_langganan(Some("ruang-1"), &opsi, &berhenti, &mut penangan)
                .unwrap(),
            1
        );
        let (req, terbit) = pegangan.join().unwrap();
        assert!(req.contains("\"#h\""), "{req}");
        assert!(terbit.contains("balasan ruang"), "{terbit}");
        // Tanpa ruang ditolak jujur.
        assert!(buzz
            .jalankan_langganan(None, &opsi, &berhenti, &mut penangan)
            .is_err());
    }

    #[test]
    fn langganan_clickclack_mock_backlog_ws_dan_balas() {
        use crate::clickclack::ClickClack;
        use std::io::{Read, Write};
        // Satu listener untuk HTTP (/api/me, backlog, balasan) + WS realtime.
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let mut catatan: Vec<String> = Vec::new();
            loop {
                let (mut aliran, _) = pendengar.accept().unwrap();
                let _ = aliran.set_read_timeout(Some(Duration::from_secs(10)));
                // Intip kepala permintaan.
                let mut penyangga = Vec::new();
                let mut potongan = [0u8; 4096];
                let mut kepala_lengkap = false;
                while !kepala_lengkap {
                    let n = aliran.read(&mut potongan).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    penyangga.extend_from_slice(&potongan[..n]);
                    kepala_lengkap = penyangga.windows(4).any(|j| j == b"\r\n\r\n");
                }
                let kepala = String::from_utf8_lossy(&penyangga).into_owned();
                if kepala.to_lowercase().contains("upgrade: websocket") {
                    catatan.push(kepala.clone());
                    // Serahkan aliran + byte yang sudah terbaca ke tungstenite
                    // lewat accept_hdr tidak bisa; pakai trik: tulis ulang
                    // tidak mungkin, jadi handshake dilakukan manual di
                    // bawah memakai kunci dari kepala.
                    let kunci = kepala
                        .lines()
                        .find_map(|b| {
                            let (nama, nilai) = b.split_once(':')?;
                            if nama.trim().eq_ignore_ascii_case("sec-websocket-key") {
                                Some(nilai.trim().to_string())
                            } else {
                                None
                            }
                        })
                        .unwrap();
                    // Sec-WebSocket-Accept = base64(sha1(kunci+GUID)).
                    use sha1::{Digest, Sha1};
                    let mut hasher = Sha1::new();
                    hasher.update(format!(
                        "{kunci}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
                    ));
                    let terima = crate::base64_encode(&hasher.finalize());
                    let respons = format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {terima}\r\n\r\n"
                    );
                    aliran.write_all(respons.as_bytes()).unwrap();
                    let mut soket = tungstenite::WebSocket::from_raw_socket(
                        aliran,
                        tungstenite::protocol::Role::Server,
                        None,
                    );
                    soket
                        .send(tungstenite::Message::Text(
                            json!({
                                "cursor": "c1", "type": "message.created",
                                "payload": {"message": {
                                    "id": "m1", "channel_id": "chan1",
                                    "author_id": "u1", "body": "halo cc"
                                }}
                            })
                            .to_string(),
                        ))
                        .unwrap();
                    // Tunggu klien menutup sesudah maks_pesan tercapai;
                    // balasan HTTP datang di koneksi lain, ditangani
                    // utas terpisah di bawah tidak bisa karena loop ini
                    // sibuk — jadi baca dengan timeout pendek lalu lanjut.
                    catatan.push("ws-terkirim".into());
                    // Kembali ke accept untuk balasan HTTP; soket WS
                    // dibiarkan tertutup saat drop.
                    drop(soket);
                    continue;
                }
                // HTTP biasa: baca badan sesuai Content-Length.
                let panjang: usize = kepala
                    .to_lowercase()
                    .lines()
                    .find_map(|b| b.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                let awal_badan = penyangga
                    .windows(4)
                    .position(|j| j == b"\r\n\r\n")
                    .map(|p| p + 4)
                    .unwrap_or(penyangga.len());
                while penyangga.len() < awal_badan + panjang {
                    let n = aliran.read(&mut potongan).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    penyangga.extend_from_slice(&potongan[..n]);
                }
                let permintaan = String::from_utf8_lossy(&penyangga).into_owned();
                catatan.push(permintaan.clone());
                let badan = if permintaan.contains("/api/me") {
                    r#"{"user":{"id":"bot1","display_name":"BotMon"}}"#.to_string()
                } else if permintaan.contains("include_tail=true") {
                    r#"{"events":[],"tail_cursor":"c0"}"#.to_string()
                } else if permintaan.contains("/api/realtime/events") {
                    r#"{"events":[]}"#.to_string()
                } else {
                    r#"{"message":{"id":"m2","body":"balasan"}}"#.to_string()
                };
                let respons = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{badan}",
                    badan.len()
                );
                let _ = aliran.write_all(respons.as_bytes());
                if permintaan.contains("/api/channels/chan1/messages") {
                    break;
                }
            }
            catatan
        });
        let cc = ClickClack::baru(format!("http://{alamat}"), "token-uji")
            .unwrap()
            .dengan_workspace("ws1");
        let opsi = OpsiLangganan {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(1),
            ..OpsiLangganan::default()
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |pesan: &PesanMasuk| {
            assert_eq!(pesan.teks, "halo cc");
            assert_eq!(pesan.chat_id, "chan1");
            Ok(Some("balasan cc".to_string()))
        };
        assert_eq!(
            cc.jalankan_langganan(&opsi, &berhenti, &mut penangan).unwrap(),
            1
        );
        let catatan = pegangan.join().unwrap();
        assert!(catatan.iter().any(|c| c.contains("include_tail=true")));
        assert!(catatan
            .iter()
            .any(|c| c.to_lowercase().contains("authorization: bearer token-uji")
                && c.contains("/api/realtime/ws")));
        assert!(catatan
            .iter()
            .any(|c| c.contains("/api/channels/chan1/messages") && c.contains("balasan cc")));
    }

    #[test]
    fn langganan_tlon_mock_sse() {
        use crate::tlon::Tlon;
        use std::io::{Read, Write};
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let mut catatan = Vec::new();
            for i in 0..3 {
                let (mut aliran, _) = pendengar.accept().unwrap();
                let _ = aliran.set_read_timeout(Some(Duration::from_secs(10)));
                let mut data = Vec::new();
                let mut penyangga = [0u8; 4096];
                loop {
                    let n = aliran.read(&mut penyangga).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&penyangga[..n]);
                    let teks = String::from_utf8_lossy(&data).into_owned();
                    if let Some(posisi) = teks.find("\r\n\r\n") {
                        let panjang: usize = teks[..posisi]
                            .to_lowercase()
                            .lines()
                            .find_map(|b| b.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        if data.len() >= posisi + 4 + panjang {
                            break;
                        }
                    }
                }
                catatan.push(String::from_utf8_lossy(&data).into_owned());
                if i == 0 {
                    let _ = aliran.write_all(
                        b"HTTP/1.1 204 No Content\r\nSet-Cookie: urbauth-~bot=0v123; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                } else if i == 1 {
                    let _ = aliran.write_all(
                        b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                } else {
                    // Aliran SSE: satu peristiwa DM lalu tahan sampai
                    // klien menutup (maks_pesan tercapai).
                    let peristiwa = json!({
                        "id": 1, "response": "diff",
                        "json": {
                            "whom": "~lawan",
                            "id": "writ-1",
                            "essay": {
                                "author": "~lawan",
                                "content": [{"inline": ["halo tlon"]}],
                                "sent": 1234
                            }
                        }
                    });
                    let badan = format!("id: 1\ndata: {peristiwa}\n\n");
                    let kepala = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                    let _ = aliran.write_all(kepala.as_bytes());
                    let _ = aliran.write_all(badan.as_bytes());
                    let _ = aliran.flush();
                    // Tunggu klien pergi.
                    let mut sisa = [0u8; 1024];
                    let _ = aliran.read(&mut sisa);
                }
            }
            catatan
        });
        let tlon = Tlon::baru(format!("http://{alamat}"), "~bot", "kode-uji").unwrap();
        let opsi = OpsiLangganan {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(1),
            ..OpsiLangganan::default()
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |pesan: &PesanMasuk| {
            assert_eq!(pesan.teks, "halo tlon");
            assert_eq!(pesan.chat_id, "~lawan");
            assert_eq!(pesan.pengirim, "~lawan");
            Ok(None)
        };
        assert_eq!(
            tlon.jalankan_langganan(&opsi, &berhenti, &mut penangan).unwrap(),
            1
        );
        let catatan = pegangan.join().unwrap();
        assert!(catatan[0].contains("/~/login"), "{}", catatan[0]);
        assert!(catatan[1].contains("\"subscribe\""), "{}", catatan[1]);
        assert!(catatan[1].contains("\"/v3\"") && catatan[1].contains("\"/v2\""));
        assert!(catatan[2].contains("text/event-stream"), "{}", catatan[2]);
    }
}
