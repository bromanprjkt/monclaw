//! Kanal Tlon/Urbit: login Eyrie (`POST /~/login`, cookie sesi) lalu
//! poke lewat channel (`PUT /~/channel/<id>`) — DM aplikasi `chat`
//! mark `chat-dm-action`, grup aplikasi `channels` mark
//! `channel-action-1`, persis bentuk ekstensi TS `urbit/send.ts`.
//!
//! Env: TLON_URL (mis. https://nama.tlon.network atau ship lokal),
//! TLON_SHIP (mis. ~sampel-palnet), TLON_CODE (+code login ship).
//!
//! Menerima pesan: daemon langganan SSE Eyrie persisten
//! ([`Tlon::jalankan_langganan`], firehose chat/channels).
//! Batasan jujur: butuh ship Urbit yang bisa dihubungi; konfirmasi
//! poke lewat aliran SSE Eyrie tidak ditunggu (PUT diterima = terkirim
//! ke ship, bukan bukti dibaca lawan); story markdown kaya tidak
//! ditiru (teks polos per baris).

use crate::{
    acak_bytes, agen, agen_waktu_unix, env_wajib, form_encode, pastikan_teks, Kanal, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;
use std::sync::Mutex;

const LAYANAN: &str = "Tlon";

pub struct Tlon {
    base_url: String,
    ship: String,
    code: String,
    cookie: Mutex<Option<String>>,
}

impl fmt::Debug for Tlon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tlon")
            .field("base_url", &self.base_url)
            .field("ship", &self.ship)
            .field("code", &"***")
            .finish()
    }
}

pub fn normalisasi_ship(ship: &str) -> Hasil<String> {
    let ship = ship.trim().trim_start_matches('~').to_ascii_lowercase();
    if ship.is_empty()
        || !ship
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!("Nama ship Urbit tidak valid: {ship:?} (mis. ~sampel-palnet)."));
    }
    Ok(format!("~{ship}"))
}

impl Tlon {
    pub fn baru(base_url: impl Into<String>, ship: &str, code: impl Into<String>) -> Hasil<Self> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            return Err(format!("TLON_URL tidak valid: {base_url:?}."));
        }
        let code = code.into();
        if code.trim().is_empty() {
            return Err("TLON_CODE kosong.".into());
        }
        Ok(Self {
            base_url,
            ship: normalisasi_ship(ship)?,
            code,
            cookie: Mutex::new(None),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            env_wajib("TLON_URL")?,
            &env_wajib("TLON_SHIP")?,
            env_wajib("TLON_CODE")?,
        )
    }

    fn login(&self) -> Hasil<String> {
        if let Some(cookie) = self.cookie.lock().unwrap().clone() {
            return Ok(cookie);
        }
        let badan = form_encode(&[("password", &self.code)]);
        let respons = agen(&self.base_url)
            .post(&format!("{}/~/login", self.base_url))
            .set("Content-Type", "application/x-www-form-urlencoded")
            .send_string(&badan);
        let cookie = match respons {
            Ok(resp) => resp
                .header("set-cookie")
                .map(|c| c.split(';').next().unwrap_or(c).trim().to_string())
                .filter(|c| !c.is_empty())
                .ok_or_else(|| "Login Tlon tanpa cookie sesi.".to_string())?,
            Err(ureq::Error::Status(kode, _)) => {
                return Err(format!("Login Tlon ditolak: HTTP {kode} (periksa TLON_CODE)."));
            }
            Err(lain) => return Err(format!("Tlon gagal dihubungi: {lain}")),
        };
        *self.cookie.lock().unwrap() = Some(cookie.clone());
        Ok(cookie)
    }

    fn poke(&self, app: &str, mark: &str, json_poke: Value) -> Hasil<()> {
        let cookie = self.login()?;
        let channel_id = format!(
            "monclaw-{}-{}",
            agen_waktu_unix(),
            crate::secp256k1::bytes_ke_heks(&acak_bytes(4))
        );
        let payload = json!([{
            "id": agen_waktu_unix() * 1000,
            "action": "poke",
            "ship": self.ship,
            "app": app,
            "mark": mark,
            "json": json_poke,
        }]);
        let hasil = agen(&self.base_url)
            .put(&format!("{}/~/channel/{}", self.base_url, channel_id))
            .set("Content-Type", "application/json")
            .set("Cookie", &cookie)
            .send_json(payload);
        match hasil {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(204, _)) => Ok(()),
            Err(ureq::Error::Status(kode, resp)) => Err(crate::galat_status(
                LAYANAN,
                kode,
                &resp.into_string().unwrap_or_default(),
                Some(&self.code),
            )),
            Err(lain) => Err(format!("{LAYANAN} gagal dihubungi: {lain}")),
        }
    }
}

impl Kanal for Tlon {
    fn nama(&self) -> &str {
        "tlon"
    }
    /// `tujuan`: ship lawan (`~nama`) untuk DM, atau
    /// `chat/~host/kanal` untuk grup Tlon.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, 32768)?;
        let tujuan = tujuan.trim();
        let sekarang_ms = agen_waktu_unix() * 1000;
        if let Some(nest) = tujuan.strip_prefix("chat/") {
            let mut bagian = nest.splitn(2, '/');
            let host = normalisasi_ship(bagian.next().unwrap_or_default())?;
            let kanal = bagian.next().unwrap_or_default().trim();
            if kanal.is_empty() || kanal.chars().any(char::is_whitespace) {
                return Err(format!("Tujuan grup Tlon tidak valid: {tujuan:?} (pakai chat/~host/kanal)."));
            }
            let action = buat_poke_grup_tlon(&self.ship, &host, kanal, teks, sekarang_ms);
            self.poke("channels", "channel-action-1", action)?;
            Ok(format!("{}/{sekarang_ms}", self.ship))
        } else {
            let lawan = normalisasi_ship(tujuan)?;
            let (id, action) = buat_poke_dm_tlon(&self.ship, &lawan, teks, sekarang_ms);
            self.poke("chat", "chat-dm-action", action)?;
            Ok(id)
        }
    }
    fn uji(&self) -> Hasil<String> {
        self.login()?;
        Ok(format!("Tlon login sebagai {} di {}", self.ship, self.base_url))
    }
}

/// Story teks polos: satu verse inline per baris.
pub fn buat_story_tlon(teks: &str) -> Value {
    json!(teks
        .lines()
        .map(|baris| json!({ "inline": [baris] }))
        .collect::<Vec<_>>())
}

/// Id writ DM: `<ship>/<@ud dari @da waktu>` — di sini disederhanakan
/// ke milidetik unix (ship menerima id unik; format @da persis tidak
/// ditiru, dicatat jujur di dokumentasi modul).
pub fn buat_poke_dm_tlon(
    dari: &str,
    ke: &str,
    teks: &str,
    sekarang_ms: u64,
) -> (String, Value) {
    let id = format!("{dari}/{sekarang_ms}");
    let action = json!({
        "ship": ke,
        "diff": {
            "id": id,
            "delta": {
                "add": {
                    "memo": {
                        "content": buat_story_tlon(teks),
                        "author": dari,
                        "sent": sekarang_ms,
                    },
                    "kind": null,
                    "time": null,
                }
            }
        }
    });
    (id, action)
}

pub fn buat_poke_grup_tlon(
    dari: &str,
    host: &str,
    kanal: &str,
    teks: &str,
    sekarang_ms: u64,
) -> Value {
    json!({
        "channel": {
            "nest": format!("chat/{host}/{kanal}"),
            "action": {
                "post": {
                    "add": {
                        "content": buat_story_tlon(teks),
                        "author": dari,
                        "sent": sekarang_ms,
                        "kind": "/chat",
                        "blob": null,
                        "meta": null,
                    }
                }
            }
        }
    })
}

/// Urai story masuk jadi teks polos (inline string saja; blok kaya
/// dilewati). Untuk pengurai peristiwa SSE di pemanggil.
pub fn urai_story_tlon(story: &Value) -> String {
    let mut baris = Vec::new();
    if let Some(verses) = story.as_array() {
        for verse in verses {
            if let Some(inline) = verse.get("inline").and_then(Value::as_array) {
                let teks: String = inline
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("");
                if !teks.is_empty() {
                    baris.push(teks);
                }
            }
        }
    }
    baris.join("\n")
}

pub fn urai_pesan_tlon(memo: &Value, chat_id: &str, id: &str) -> Option<PesanMasuk> {
    let teks = memo.get("content").map(urai_story_tlon).unwrap_or_default();
    if teks.trim().is_empty() {
        return None;
    }
    Some(PesanMasuk {
        kanal: "tlon".into(),
        pengirim: memo
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("tidak diketahui")
            .to_string(),
        chat_id: chat_id.to_string(),
        teks,
        id: id.to_string(),

        lampiran: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poke_dm_dan_grup_bentuk_ts() {
        let (id, action) = buat_poke_dm_tlon("~bot", "~lawan", "halo\ntlon", 1234);
        assert_eq!(id, "~bot/1234");
        assert_eq!(action["ship"], "~lawan");
        assert_eq!(action["diff"]["delta"]["add"]["memo"]["content"][0]["inline"][0], "halo");
        let grup = buat_poke_grup_tlon("~bot", "~host", "umum", "hai", 99);
        assert_eq!(grup["channel"]["nest"], "chat/~host/umum");
        assert_eq!(grup["channel"]["action"]["post"]["add"]["kind"], "/chat");
        assert_eq!(normalisasi_ship("sampel-palnet").unwrap(), "~sampel-palnet");
        assert!(normalisasi_ship("~BUKAN SHIP!").is_err());
        let memo = json!({"author":"~lawan","content":[{"inline":["halo ", "dunia"]}]});
        assert_eq!(urai_pesan_tlon(&memo, "~lawan", "1").unwrap().teks, "halo dunia");
    }

    #[test]
    fn login_dan_poke_lewat_mock() {
        // server_mock tidak mengirim Set-Cookie; pakai server khusus.
        use std::io::{Read, Write};
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let mut permintaan = Vec::new();
            for i in 0..2 {
                let (mut aliran, _) = pendengar.accept().unwrap();
                let _ = aliran.set_read_timeout(Some(std::time::Duration::from_secs(5)));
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
                permintaan.push(String::from_utf8_lossy(&data).into_owned());
                let respons = if i == 0 {
                    "HTTP/1.1 204 No Content\r\nSet-Cookie: urbauth-~bot=0v123; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                let _ = aliran.write_all(respons.as_bytes());
            }
            permintaan
        });
        let tlon = Tlon::baru(format!("http://{alamat}"), "~bot", "kode-rahasia").unwrap();
        let id = tlon.kirim("~lawan", "halo tlon").unwrap();
        assert!(id.starts_with("~bot/"));
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/~/login"), "{}", permintaan[0]);
        assert!(permintaan[0].contains("password=kode-rahasia"));
        assert!(permintaan[1].contains("/~/channel/"), "{}", permintaan[1]);
        assert!(permintaan[1].contains("Cookie: urbauth-~bot=0v123"));
        assert!(permintaan[1].contains("chat-dm-action"), "{}", permintaan[1]);
        assert!(!format!("{tlon:?}").contains("kode-rahasia"));
    }
}

// ---------- Daemon langganan SSE Eyrie ----------

/// Urai satu peristiwa firehose Tlon (chat `/v3` / channels `/v2`)
/// jadi PesanMasuk. Bentuk essay/memo dicari rekursif karena diff
/// chat dan channels membungkusnya beda; chat_id = ship lawan untuk
/// DM (`whom`) atau nest `chat/~host/kanal` untuk grup.
pub fn urai_peristiwa_tlon(peristiwa: &Value) -> Option<PesanMasuk> {
    fn cari(
        nilai: &Value,
        whom: Option<&str>,
        nest: Option<&str>,
        id: Option<&str>,
    ) -> Option<PesanMasuk> {
        match nilai {
            Value::Object(peta) => {
                let whom = peta
                    .get("whom")
                    .and_then(Value::as_str)
                    .or(whom);
                let nest = peta.get("nest").and_then(Value::as_str).or(nest);
                let id = peta.get("id").and_then(Value::as_str).or(id);
                for kunci in ["essay", "memo"] {
                    if let Some(isi) = peta.get(kunci) {
                        if let Some(pesan) = urai_pesan_tlon(isi, "", id.unwrap_or_default()) {
                            let chat_id = match (nest, whom) {
                                (Some(n), _) => n.to_string(),
                                (None, Some(w)) => w.to_string(),
                                (None, None) => pesan.pengirim.clone(),
                            };
                            return Some(PesanMasuk { chat_id, ..pesan });
                        }
                    }
                }
                // Objek essay/memo itu sendiri (author + content story).
                if peta.contains_key("author") && peta.contains_key("content") {
                    if let Some(pesan) = urai_pesan_tlon(nilai, "", id.unwrap_or_default()) {
                        let chat_id = match (nest, whom) {
                            (Some(n), _) => n.to_string(),
                            (None, Some(w)) => w.to_string(),
                            (None, None) => pesan.pengirim.clone(),
                        };
                        return Some(PesanMasuk { chat_id, ..pesan });
                    }
                }
                for anak in peta.values() {
                    if let Some(pesan) = cari(anak, whom, nest, id) {
                        return Some(pesan);
                    }
                }
                None
            }
            Value::Array(daftar) => daftar.iter().find_map(|anak| cari(anak, whom, nest, id)),
            _ => None,
        }
    }
    cari(peristiwa, None, None, None)
}

impl Tlon {
    /// Daemon persisten: login Eyrie, buka channel, subscribe firehose
    /// chat `/v3` + channels `/v2` (monitor/index.ts TS), baca aliran
    /// SSE, ack berkala, serahkan pesan orang lain ke penangan dan
    /// balas ke DM/grup asal. Putus = login + subscribe ulang.
    ///
    /// Batasan: baca SSE memblokir di antara peristiwa (ureq tanpa
    /// timeout baca untuk aliran ini), jadi bendera berhenti baru
    /// terlihat saat peristiwa/keepalive berikutnya tiba atau aliran
    /// ditutup ship. Undangan DM/club dan media tidak ditangani.
    pub fn jalankan_langganan(
        &self,
        opsi: &crate::daemon::OpsiLangganan,
        berhenti: &std::sync::atomic::AtomicBool,
        penangan: &mut dyn crate::PenanganPesan,
    ) -> Hasil<usize> {
        let mut dedup = crate::daemon::DedupPesan::baru(4096);
        crate::daemon::jalankan_dengan_sambung_ulang("Tlon", opsi, berhenti, |sudah| {
            self.satu_koneksi_sse(opsi, berhenti, sudah, &mut dedup, penangan)
        })
    }

    fn satu_koneksi_sse(
        &self,
        opsi: &crate::daemon::OpsiLangganan,
        berhenti: &std::sync::atomic::AtomicBool,
        sudah: usize,
        dedup: &mut crate::daemon::DedupPesan,
        penangan: &mut dyn crate::PenanganPesan,
    ) -> Hasil<usize> {
        use std::io::{BufRead, BufReader};
        // Login ulang tiap koneksi: cookie lama bisa kedaluwarsa.
        *self.cookie.lock().unwrap() = None;
        let cookie = self.login()?;
        let channel_id = format!(
            "monclaw-{}-{}",
            agen_waktu_unix(),
            crate::secp256k1::bytes_ke_heks(&acak_bytes(4))
        );
        let url_channel = format!("{}/~/channel/{}", self.base_url, channel_id);
        let langganan = json!([
            {"id": 1, "action": "subscribe", "ship": self.ship, "app": "chat", "path": "/v3"},
            {"id": 2, "action": "subscribe", "ship": self.ship, "app": "channels", "path": "/v2"}
        ]);
        let hasil = agen(&url_channel)
            .put(&url_channel)
            .set("Content-Type", "application/json")
            .set("Cookie", &cookie)
            .send_json(langganan);
        match hasil {
            Ok(_) => {}
            Err(ureq::Error::Status(204, _)) => {}
            Err(ureq::Error::Status(kode, resp)) => {
                return Err(crate::galat_status(
                    LAYANAN,
                    kode,
                    &resp.into_string().unwrap_or_default(),
                    Some(&self.code),
                ));
            }
            Err(lain) => return Err(format!("{LAYANAN} gagal dihubungi: {lain}")),
        }
        // Aliran SSE: agen tanpa timeout keseluruhan.
        let respons = monclaw_core::agen_http(&url_channel, None)
            .get(&url_channel)
            .set("Accept", "text/event-stream")
            .set("Cookie", &cookie)
            .call()
            .map_err(|e| format!("Aliran SSE Tlon gagal dibuka: {e}"))?;
        let mut pembaca = BufReader::new(respons.into_reader());
        let mut tertangani = 0usize;
        let mut data_baris: Vec<String> = Vec::new();
        let mut id_peristiwa: Option<u64> = None;
        let mut sejak_ack = 0usize;
        loop {
            if crate::daemon::selesai(opsi, berhenti, sudah + tertangani) {
                return Ok(tertangani);
            }
            let mut baris = String::new();
            let dibaca = pembaca
                .read_line(&mut baris)
                .map_err(|e| format!("Aliran SSE Tlon putus: {e}"))?;
            if dibaca == 0 {
                return Err("Aliran SSE Tlon ditutup ship.".into());
            }
            let baris = baris.trim_end_matches(['\r', '\n']);
            if baris.is_empty() {
                // Akhir satu peristiwa SSE.
                if !data_baris.is_empty() {
                    let data = data_baris.join("\n");
                    data_baris.clear();
                    if let Ok(nilai) = serde_json::from_str::<Value>(&data) {
                        if nilai.get("response").and_then(Value::as_str) != Some("quit") {
                            let json_peristiwa =
                                nilai.get("json").cloned().unwrap_or(nilai);
                            if let Some(pesan) = urai_peristiwa_tlon(&json_peristiwa) {
                                if pesan.pengirim != self.ship
                                    && dedup.catat_bila_baru(&format!(
                                        "{}:{}",
                                        pesan.chat_id, pesan.id
                                    ))
                                {
                                    if let Some(balasan) = penangan.tangani(&pesan)? {
                                        self.kirim(&pesan.chat_id, &balasan)?;
                                    }
                                    tertangani += 1;
                                }
                            }
                        }
                    }
                }
                sejak_ack += 1;
                if sejak_ack >= 20 {
                    sejak_ack = 0;
                    if let Some(id) = id_peristiwa {
                        let ack = json!([{
                            "id": agen_waktu_unix() * 1000,
                            "action": "ack",
                            "event-id": id
                        }]);
                        let _ = agen(&url_channel)
                            .put(&url_channel)
                            .set("Content-Type", "application/json")
                            .set("Cookie", &cookie)
                            .send_json(ack);
                    }
                }
                continue;
            }
            if let Some(sisa) = baris.strip_prefix("data:") {
                data_baris.push(sisa.strip_prefix(' ').unwrap_or(sisa).to_string());
            } else if let Some(sisa) = baris.strip_prefix("id:") {
                id_peristiwa = sisa.trim().parse().ok().or(id_peristiwa);
            }
        }
    }
}
