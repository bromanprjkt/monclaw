//! Kanal iMessage lewat bridge di Mac — STUB JUJUR.
//!
//! iMessage tidak punya API publik; ekstensi TS MonClaw memakai `imsg`
//! di Mac yang sudah login. Di Rust ini tidak ada implementasi native:
//! kanal ini hanya berbicara ke bridge HTTP generik pilihan sendiri
//! (IMESSAGE_BRIDGE_URL, token opsional IMESSAGE_BRIDGE_TOKEN) dengan
//! kontrak sederhana:
//!
//! ```text
//! POST {bridge}/send    {"to": "+62...", "text": "..."}
//!   -> 200 {"id": "..."}            (id opsional)
//! GET  {bridge}/health  -> 200      (untuk uji)
//! Webhook masuk ke server ini: {"from"|"sender", "text",
//!   "chat_id"|"chatId", "id"|"guid"}
//! ```
//!
//! Bridge-nya (imsg/BlueBubbles/dll. di Mac) harus disediakan sendiri
//! dan menerjemahkan kontrak di atas. Tanpa IMESSAGE_BRIDGE_URL,
//! kirim/uji gagal dengan pesan jelas — tidak ada sukses palsu.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, banding_konstan, env_opsional, env_wajib, id_ke_string, pastikan_teks,
    tangani_respons, Kanal, PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "iMessage";
const BATAS_TEKS: usize = 10000;
pub const PESAN_TANPA_BRIDGE: &str = "iMessage butuh bridge di Mac yang sudah login \
    (mis. imsg/BlueBubbles) — tidak ada API publik dan tidak ada implementasi native \
    di sini. Atur IMESSAGE_BRIDGE_URL ke bridge HTTP kamu.";

pub struct IMessage {
    bridge_url: Option<String>,
    bridge_token: Option<String>,
}

impl fmt::Debug for IMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IMessage")
            .field("bridge_url", &self.bridge_url)
            .field("bridge_token", &self.bridge_token.as_ref().map(|_| "***"))
            .finish()
    }
}

impl IMessage {
    pub fn baru(bridge_url: Option<String>, bridge_token: Option<String>) -> Hasil<Self> {
        if let Some(url) = &bridge_url {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(format!(
                    "IMESSAGE_BRIDGE_URL tidak valid: {url:?} (harus diawali http:// atau https://)."
                ));
            }
        }
        Ok(Self {
            bridge_url: bridge_url.map(|u| u.trim_end_matches('/').to_string()),
            bridge_token: bridge_token.filter(|t| !t.is_empty()),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        // Sengaja tidak mewajibkan env di konstruktor supaya `uji`
        // bisa menjelaskan kekurangannya; kirim tetap gagal jujur.
        Self::baru(
            env_opsional("IMESSAGE_BRIDGE_URL"),
            env_opsional("IMESSAGE_BRIDGE_TOKEN"),
        )
    }

    /// Konstruktor ketat untuk pemanggil yang memang mau bridge.
    pub fn wajib_bridge_dari_env() -> Hasil<Self> {
        Self::baru(
            Some(env_wajib("IMESSAGE_BRIDGE_URL").map_err(|_| PESAN_TANPA_BRIDGE.to_string())?),
            env_opsional("IMESSAGE_BRIDGE_TOKEN"),
        )
    }

    fn bridge(&self) -> Hasil<&str> {
        self.bridge_url
            .as_deref()
            .ok_or_else(|| PESAN_TANPA_BRIDGE.to_string())
    }
}

impl Kanal for IMessage {
    fn nama(&self) -> &str {
        "imessage"
    }

    /// `tujuan` diteruskan apa adanya ke bridge (nomor/email/chat id
    /// sesuai bridge-nya).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        if tujuan.trim().is_empty() {
            return Err("Tujuan iMessage kosong.".into());
        }
        let url = format!("{}/send", self.bridge()?);
        let mut req = agen(&url)
            .post(&url)
            .set("Content-Type", "application/json");
        if let Some(token) = &self.bridge_token {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        let hasil = req.send_json(buat_payload_kirim_imessage(tujuan, teks));
        let v = tangani_respons(LAYANAN, hasil, self.bridge_token.as_deref())?;
        Ok(v.get("id")
            .and_then(id_ke_string)
            .unwrap_or_else(|| format!("imessage:{tujuan}")))
    }

    fn uji(&self) -> Hasil<String> {
        let url = format!("{}/health", self.bridge()?);
        let mut req = agen(&url).get(&url);
        if let Some(token) = &self.bridge_token {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        match req.call() {
            Ok(_) => Ok(format!("bridge iMessage di {} menjawab /health", self.bridge()?)),
            Err(ureq::Error::Status(kode, _)) => Err(format!(
                "Bridge iMessage menolak /health: HTTP {kode}. Periksa bridge di Mac kamu."
            )),
            Err(lain) => Err(format!("Bridge iMessage gagal dihubungi: {lain}")),
        }
    }
}

// ---------- Fungsi murni ----------

pub fn buat_payload_kirim_imessage(tujuan: &str, teks: &str) -> Value {
    json!({ "to": tujuan, "text": teks })
}

/// Urai webhook dari bridge (bentuk longgar, lihat dokumentasi modul).
pub fn urai_webhook_imessage(v: &Value) -> Hasil<PesanMasuk> {
    let ambil = |kunci: &[&str]| {
        kunci
            .iter()
            .find_map(|k| v.get(k).and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let teks = ambil(&["text", "teks", "message"])
        .ok_or_else(|| "Payload webhook iMessage tanpa text.".to_string())?;
    let pengirim = ambil(&["from", "sender", "pengirim"]).unwrap_or_else(|| "tidak diketahui".into());
    Ok(PesanMasuk {
        kanal: "imessage".into(),
        chat_id: ambil(&["chat_id", "chatId", "chat"]).unwrap_or_else(|| pengirim.clone()),
        pengirim,
        teks,
        id: ambil(&["id", "guid"]).unwrap_or_default(),

        lampiran: Vec::new(),
    })
}

/// Tangani webhook bridge. Bila token bridge diatur, header
/// Authorization: Bearer <token> wajib cocok. Balasan penangan
/// dikirim balik lewat bridge yang sama.
pub fn tangani_permintaan_imessage(
    permintaan: &PermintaanHttp,
    kanal: Option<&IMessage>,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "POST saja");
    }
    if let Some(token) = kanal.and_then(|k| k.bridge_token.as_deref()) {
        let cocok = permintaan
            .header("authorization")
            .and_then(|h| h.strip_prefix("Bearer "))
            .map(|t| banding_konstan(t.as_bytes(), token.as_bytes()))
            .unwrap_or(false);
        if !cocok {
            return ResponsHttp::teks(401, "Token bridge iMessage tidak cocok.");
        }
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("JSON iMessage tidak valid: {e}")),
    };
    match urai_webhook_imessage(&v) {
        Ok(pesan) => match penangan.tangani(&pesan) {
            Ok(Some(balasan)) => match kanal {
                Some(k) => match k.kirim(&pesan.chat_id, &balasan) {
                    Ok(_) => ResponsHttp::json(200, "{}"),
                    Err(e) => ResponsHttp::teks(502, e),
                },
                None => ResponsHttp::json(200, "{}"),
            },
            Ok(None) => ResponsHttp::json(200, "{}"),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Err(e) => ResponsHttp::teks(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn tanpa_bridge_gagal_jujur() {
        let im = IMessage::baru(None, None).unwrap();
        let err = im.kirim("+62812", "halo").unwrap_err();
        assert!(err.contains("bridge"), "{err}");
        assert!(im.uji().unwrap_err().contains("IMESSAGE_BRIDGE_URL"));
    }

    #[test]
    fn kirim_lewat_bridge_mock_dan_urai_webhook() {
        let (base, pegangan) = server_mock(1, |_| (200, r#"{"id":"guid-1"}"#.to_string()));
        let im = IMessage::baru(Some(base), Some("token-uji".into())).unwrap();
        assert_eq!(im.kirim("+62812", "halo").unwrap(), "guid-1");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/send"));
        assert!(permintaan[0].contains("Bearer token-uji"));

        let pesan = urai_webhook_imessage(
            &json!({"from":"+62812","text":"hai","guid":"g2"}),
        )
        .unwrap();
        assert_eq!(pesan.chat_id, "+62812");
        assert_eq!(pesan.id, "g2");
    }
}
