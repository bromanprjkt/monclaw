//! Kanal Matrix lewat Client-Server API (v3).
//! Homeserver dari MATRIX_HOMESERVER_URL (bawaan https://matrix.org),
//! access token dari MATRIX_ACCESS_TOKEN, user id sendiri (opsional,
//! untuk menyaring pesan sendiri saat sync) dari MATRIX_USER_ID.
//! Alternatif token: [`Matrix::login`] dengan user + kata sandi
//! (MATRIX_USER_ID + MATRIX_PASSWORD lewat [`Matrix::login_dari_env`]).
//!
//! Catatan jujur: enkripsi ujung-ke-ujung (Olm/Megolm) belum didukung —
//! ruangan terenkripsi akan datang sebagai event m.room.encrypted dan
//! dilewati parser sync. Pakai ruangan tidak terenkripsi untuk bot.

use crate::{
    agen, env_wajib, id_ke_string, pastikan_teks, pastikan_token, persen_encode, tangani_respons,
    Kanal, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const LAYANAN: &str = "Matrix";
const BATAS_TEKS: usize = 10000;

pub struct Matrix {
    token: String,
    homeserver: String,
    user_id: Option<String>,
}

impl fmt::Debug for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Matrix")
            .field("token", &"***")
            .field("homeserver", &self.homeserver)
            .field("user_id", &self.user_id)
            .finish()
    }
}

fn normalisasi_homeserver(url: &str) -> Hasil<String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!(
            "MATRIX_HOMESERVER_URL tidak valid: {url:?} (harus diawali http:// atau https://)."
        ));
    }
    Ok(url)
}

impl Matrix {
    pub fn baru(token: impl Into<String>, homeserver: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            homeserver: normalisasi_homeserver(&homeserver.into())?,
            user_id: None,
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let homeserver = std::env::var("MATRIX_HOMESERVER_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://matrix.org".into());
        let mut matrix = Self::baru(env_wajib("MATRIX_ACCESS_TOKEN")?, homeserver)?;
        matrix.user_id = std::env::var("MATRIX_USER_ID")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Ok(matrix)
    }

    /// Login kata sandi ke homeserver, mengembalikan klien siap pakai
    /// (access token hasil login hanya di memori, tidak disimpan).
    pub fn login(homeserver: &str, user: &str, kata_sandi: &str) -> Hasil<Self> {
        let homeserver = normalisasi_homeserver(homeserver)?;
        if user.trim().is_empty() || kata_sandi.is_empty() {
            return Err("User/kata sandi Matrix kosong.".into());
        }
        let payload = buat_payload_login_matrix(user, kata_sandi);
        let url = format!("{homeserver}/_matrix/client/v3/login");
        let v = tangani_respons(LAYANAN, agen(&url).post(&url).send_json(payload), None)?;
        let (token, user_id) = urai_login_matrix(&v)?;
        let mut matrix = Self::baru(token, homeserver)?;
        matrix.user_id = Some(user_id);
        Ok(matrix)
    }

    pub fn login_dari_env() -> Hasil<Self> {
        let homeserver = std::env::var("MATRIX_HOMESERVER_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://matrix.org".into());
        Self::login(
            &homeserver,
            &env_wajib("MATRIX_USER_ID")?,
            &env_wajib("MATRIX_PASSWORD")?,
        )
    }

    pub fn dengan_user_id(mut self, user_id: impl Into<String>) -> Self {
        self.user_id = Some(user_id.into());
        self
    }

    pub fn user_id(&self) -> Option<&str> {
        self.user_id.as_deref()
    }

    fn permintaan(&self, metode: &str, jalur: &str) -> ureq::Request {
        let url = format!("{}{}", self.homeserver, jalur);
        let req = match metode {
            "PUT" => agen(&url).put(&url),
            "POST" => agen(&url).post(&url),
            _ => agen(&url).get(&url),
        };
        req.set("Authorization", &format!("Bearer {}", self.token))
    }

    /// Satu putaran /sync: pesan teks baru sejak `sejak` (None = sync
    /// awal) beserta token next_batch untuk putaran berikutnya. Simpan
    /// token itu (mis. di berkas) supaya pesan lama tidak dibaca ulang.
    /// `timeout_detik` adalah long-poll sisi server.
    pub fn sync(
        &self,
        sejak: Option<&str>,
        timeout_detik: u64,
    ) -> Hasil<(Vec<PesanMasuk>, Option<String>)> {
        let url = format!("{}/_matrix/client/v3/sync", self.homeserver);
        let agen = monclaw_core::agen_http(
            &url, Some(Duration::from_secs(timeout_detik + 15)));
        let mut req = agen
            .get(&url)
            .set("Authorization", &format!("Bearer {}", self.token))
            .query("timeout", &(timeout_detik * 1000).to_string());
        if let Some(sejak) = sejak {
            req = req.query("since", sejak);
        }
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        urai_sync_matrix(&v, self.user_id.as_deref())
    }
}

impl Kanal for Matrix {
    fn nama(&self) -> &str {
        "matrix"
    }

    /// `tujuan` adalah room id (mis. "!abc123:matrix.org"), bukan alias
    /// #ruang:server — selesaikan alias dulu di luar.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let room_id = pastikan_room_id(tujuan)?;
        let payload = buat_payload_kirim_matrix(teks)?;
        static PENGHITUNG: AtomicU64 = AtomicU64::new(0);
        let txn = format!(
            "monclaw-{}-{}",
            monclaw_core::sekarang_unix(),
            PENGHITUNG.fetch_add(1, Ordering::Relaxed)
        );
        let jalur = format!(
            "/_matrix/client/v3/rooms/{}/send/m.room.message/{}",
            persen_encode(&room_id),
            persen_encode(&txn)
        );
        let v = tangani_respons(
            LAYANAN,
            self.permintaan("PUT", &jalur).send_json(payload),
            Some(&self.token),
        )?;
        urai_kirim_matrix(&v)
    }

    fn uji(&self) -> Hasil<String> {
        let v = tangani_respons(
            LAYANAN,
            self.permintaan("GET", "/_matrix/client/v3/account/whoami")
                .call(),
            Some(&self.token),
        )?;
        urai_whoami_matrix(&v)
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

pub fn pastikan_room_id(room_id: &str) -> Hasil<String> {
    let room_id = room_id.trim();
    if room_id.starts_with('#') {
        return Err(format!(
            "Tujuan Matrix {room_id:?} adalah alias ruangan; pakai room id (!...:server)."
        ));
    }
    if !room_id.starts_with('!') || !room_id.contains(':') || room_id.chars().any(|c| c.is_whitespace())
    {
        return Err(format!(
            "Room id Matrix tidak valid: {room_id:?} (bentuknya !abc123:matrix.org)."
        ));
    }
    Ok(room_id.to_string())
}

pub fn buat_payload_kirim_matrix(teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!({ "msgtype": "m.text", "body": teks }))
}

pub fn buat_payload_login_matrix(user: &str, kata_sandi: &str) -> Value {
    json!({
        "type": "m.login.password",
        "identifier": { "type": "m.id.user", "user": user.trim() },
        "password": kata_sandi,
        "initial_device_display_name": "MonClaw"
    })
}

/// Galat Matrix berbentuk {errcode, error}.
fn periksa_galat_matrix(v: &Value) -> Hasil<()> {
    if let Some(pesan) = v.get("error").and_then(|x| x.as_str()) {
        return Err(match v.get("errcode").and_then(|x| x.as_str()) {
            Some(kode) => format!("Matrix menolak permintaan: {pesan} ({kode})"),
            None => format!("Matrix menolak permintaan: {pesan}"),
        });
    }
    Ok(())
}

/// Hasil login: (access_token, user_id).
pub fn urai_login_matrix(v: &Value) -> Hasil<(String, String)> {
    periksa_galat_matrix(v)?;
    let token = v
        .get("access_token")
        .and_then(|x| x.as_str())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "Respons login Matrix tanpa access_token.".to_string())?;
    let user_id = v
        .get("user_id")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    Ok((token.to_string(), user_id))
}

pub fn urai_whoami_matrix(v: &Value) -> Hasil<String> {
    periksa_galat_matrix(v)?;
    v.get("user_id")
        .and_then(|x| x.as_str())
        .map(|u| u.to_string())
        .ok_or_else(|| "Respons whoami Matrix tanpa user_id.".to_string())
}

pub fn urai_kirim_matrix(v: &Value) -> Hasil<String> {
    periksa_galat_matrix(v)?;
    v.get("event_id")
        .and_then(id_ke_string)
        .ok_or_else(|| {
            "Respons Matrix tanpa event_id; pesan mungkin sudah terkirim, periksa ruangan tujuan sebelum mengirim ulang."
                .to_string()
        })
}

/// Urai respons /sync menjadi pesan teks dari ruangan yang diikuti,
/// plus token next_batch. Event terenkripsi, non-teks, dan pesan dari
/// `user_id_sendiri` (bila diketahui) dilewati.
pub fn urai_sync_matrix(
    v: &Value,
    user_id_sendiri: Option<&str>,
) -> Hasil<(Vec<PesanMasuk>, Option<String>)> {
    periksa_galat_matrix(v)?;
    let next_batch = v
        .get("next_batch")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let mut hasil = Vec::new();
    let ruangan = match v
        .get("rooms")
        .and_then(|r| r.get("join"))
        .and_then(|j| j.as_object())
    {
        Some(r) => r,
        None => return Ok((hasil, next_batch)),
    };
    for (room_id, isi) in ruangan {
        let event_daftar = match isi
            .get("timeline")
            .and_then(|t| t.get("events"))
            .and_then(|e| e.as_array())
        {
            Some(e) => e,
            None => continue,
        };
        for event in event_daftar {
            if event.get("type").and_then(|x| x.as_str()) != Some("m.room.message") {
                continue;
            }
            let pengirim = event
                .get("sender")
                .and_then(|x| x.as_str())
                .unwrap_or_default();
            if pengirim.is_empty() || Some(pengirim) == user_id_sendiri {
                continue;
            }
            let konten = match event.get("content") {
                Some(k) => k,
                None => continue,
            };
            if konten.get("msgtype").and_then(|x| x.as_str()) != Some("m.text") {
                continue;
            }
            let teks = match konten.get("body").and_then(|x| x.as_str()) {
                Some(t) if !t.is_empty() => t,
                _ => continue,
            };
            hasil.push(PesanMasuk {
                kanal: "matrix".into(),
                pengirim: pengirim.to_string(),
                chat_id: room_id.clone(),
                teks: teks.to_string(),
                id: event
                    .get("event_id")
                    .and_then(id_ke_string)
                    .unwrap_or_default(),

                lampiran: Vec::new(),
            });
        }
    }
    Ok((hasil, next_batch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_login_kirim_dan_room_id() {
        let p = buat_payload_login_matrix("@emman:matrix.org", "rahasia");
        assert_eq!(p["type"], "m.login.password");
        assert_eq!(p["identifier"]["user"], "@emman:matrix.org");
        assert_eq!(
            buat_payload_kirim_matrix("halo").unwrap(),
            json!({"msgtype": "m.text", "body": "halo"})
        );
        assert!(buat_payload_kirim_matrix(" ").is_err());
        assert_eq!(
            pastikan_room_id("!abc:matrix.org").unwrap(),
            "!abc:matrix.org"
        );
        assert!(pastikan_room_id("#ruang:matrix.org").is_err());
        assert!(pastikan_room_id("bukan-room").is_err());
    }

    #[test]
    fn urai_login_whoami_kirim_galat() {
        let v = json!({"access_token": "syt_uji", "user_id": "@monclaw:matrix.org",
                       "device_id": "ABC"});
        assert_eq!(
            urai_login_matrix(&v).unwrap(),
            ("syt_uji".to_string(), "@monclaw:matrix.org".to_string())
        );
        assert_eq!(
            urai_whoami_matrix(&json!({"user_id": "@monclaw:matrix.org"})).unwrap(),
            "@monclaw:matrix.org"
        );
        assert_eq!(
            urai_kirim_matrix(&json!({"event_id": "$ev1"})).unwrap(),
            "$ev1"
        );
        let galat = json!({"errcode": "M_FORBIDDEN", "error": "Invalid access token"});
        let e = urai_whoami_matrix(&galat).unwrap_err();
        assert!(e.contains("M_FORBIDDEN") && e.contains("Invalid"), "{e}");
        assert!(urai_login_matrix(&galat).is_err());
    }

    #[test]
    fn urai_sync_saring_sendiri_dan_enkripsi() {
        let v = json!({
            "next_batch": "s123",
            "rooms": {"join": {
                "!ruang:matrix.org": {"timeline": {"events": [
                    {"type": "m.room.message", "sender": "@emman:matrix.org",
                     "event_id": "$1",
                     "content": {"msgtype": "m.text", "body": "halo mon"}},
                    {"type": "m.room.message", "sender": "@monclaw:matrix.org",
                     "event_id": "$2",
                     "content": {"msgtype": "m.text", "body": "balasanku"}},
                    {"type": "m.room.encrypted", "sender": "@emman:matrix.org",
                     "event_id": "$3", "content": {"ciphertext": "..."}},
                    {"type": "m.room.message", "sender": "@emman:matrix.org",
                     "event_id": "$4",
                     "content": {"msgtype": "m.image", "body": "gambar.jpg"}}
                ]}}
            }}
        });
        let (pesan, next) = urai_sync_matrix(&v, Some("@monclaw:matrix.org")).unwrap();
        assert_eq!(next.as_deref(), Some("s123"));
        assert_eq!(pesan.len(), 1);
        assert_eq!(pesan[0].kanal, "matrix");
        assert_eq!(pesan[0].chat_id, "!ruang:matrix.org");
        assert_eq!(pesan[0].pengirim, "@emman:matrix.org");
        assert_eq!(pesan[0].teks, "halo mon");
        // Tanpa sync rooms sama sekali: kosong, bukan galat.
        let (pesan, next) = urai_sync_matrix(&json!({"next_batch": "s1"}), None).unwrap();
        assert!(pesan.is_empty());
        assert_eq!(next.as_deref(), Some("s1"));
    }

    #[test]
    fn login_kirim_uji_sync_lewat_mock() {
        let (base, pegangan) = crate::server_mock(4, |permintaan| {
            if permintaan.contains("/login") {
                (
                    200,
                    r#"{"access_token":"syt_uji","user_id":"@monclaw:matrix.org"}"#.to_string(),
                )
            } else if permintaan.contains("/send/m.room.message/") {
                (200, r#"{"event_id":"$ev9"}"#.to_string())
            } else if permintaan.contains("/account/whoami") {
                (200, r#"{"user_id":"@monclaw:matrix.org"}"#.to_string())
            } else if permintaan.contains("/sync") {
                (
                    200,
                    r#"{"next_batch":"s9","rooms":{"join":{"!ruang:matrix.org":{"timeline":{"events":[{"type":"m.room.message","sender":"@emman:matrix.org","event_id":"$1","content":{"msgtype":"m.text","body":"halo"}}]}}}}}"#
                        .to_string(),
                )
            } else {
                (404, r#"{"errcode":"M_NOT_FOUND","error":"tidak dikenal"}"#.to_string())
            }
        });
        let matrix = Matrix::login(&base, "@monclaw:matrix.org", "kata-sandi").unwrap();
        assert_eq!(matrix.user_id(), Some("@monclaw:matrix.org"));
        assert_eq!(matrix.kirim("!ruang:matrix.org", "halo").unwrap(), "$ev9");
        assert_eq!(matrix.uji().unwrap(), "@monclaw:matrix.org");
        let (pesan, next) = matrix.sync(Some("s8"), 0).unwrap();
        assert_eq!(pesan.len(), 1);
        assert_eq!(next.as_deref(), Some("s9"));
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].starts_with("POST /_matrix/client/v3/login"), "{}", permintaan[0]);
        // Room id ter-encode persen di jalur PUT, token di header.
        assert!(
            permintaan[1].contains("/rooms/%21ruang%3Amatrix.org/send/m.room.message/monclaw-"),
            "{}",
            permintaan[1]
        );
        assert!(permintaan[1].contains("Bearer syt_uji"), "{}", permintaan[1]);
        assert!(permintaan[3].contains("since=s8"), "{}", permintaan[3]);
        assert!(!format!("{matrix:?}").contains("syt_uji"));
        assert!(Matrix::baru("token", "matrix.org").is_err());
    }
}
