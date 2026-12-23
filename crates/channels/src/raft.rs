//! Kanal Raft: jembatan "wake" CLI lokal, persis desain ekstensi TS.
//! Raft CLI yang sudah login di host yang sama membangunkan agen lewat
//! POST loopback /wake (header x-raft-bridge-token); isi pesan TIDAK
//! ikut wake — agen membaca & membalas sendiri lewat
//! `raft --profile <profil> message check|send`. Karena itu
//! `Kanal::kirim` di sini sengaja galat jujur (bukan sukses palsu):
//! MonClaw TS pun tidak mengirim teks final agen ke Raft.
//!
//! Env: RAFT_PROFILE (wajib), RAFT_CLI_BIN opsional (bawaan "raft"),
//! RAFT_BRIDGE_TOKEN opsional untuk verifikasi wake masuk.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{banding_konstan, env_opsional, env_wajib, Kanal, PenanganPesan, PesanMasuk};
use monclaw_core::Hasil;
use serde_json::Value;
use std::fmt;

pub const TEKS_WAKE_RAFT: &str =
    "Raft wake hint received. Check Raft for pending messages, then reply through the Raft CLI.";

const KUNCI_TERLARANG: [&str; 7] = [
    "body", "content", "message", "messages", "preview", "snippet", "text",
];

pub struct Raft {
    profile: String,
    cli_bin: String,
    bridge_token: Option<String>,
}

impl fmt::Debug for Raft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Raft")
            .field("profile", &self.profile)
            .field("cli_bin", &self.cli_bin)
            .field("bridge_token", &self.bridge_token.as_ref().map(|_| "***"))
            .finish()
    }
}

impl Raft {
    pub fn baru(profile: impl Into<String>) -> Hasil<Self> {
        let profile = profile.into().trim().to_string();
        if profile.is_empty() || profile.chars().any(char::is_whitespace) {
            return Err(format!("RAFT_PROFILE tidak valid: {profile:?}."));
        }
        Ok(Self {
            profile,
            cli_bin: "raft".into(),
            bridge_token: None,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut raft = Self::baru(env_wajib("RAFT_PROFILE")?)?;
        if let Some(bin) = env_opsional("RAFT_CLI_BIN") {
            raft.cli_bin = bin;
        }
        raft.bridge_token = env_opsional("RAFT_BRIDGE_TOKEN");
        Ok(raft)
    }
    pub fn dengan_bridge_token(mut self, token: impl Into<String>) -> Self {
        self.bridge_token = Some(token.into());
        self
    }
    /// Perintah CLI yang harus dipakai agen untuk membaca/membalas.
    pub fn perintah_cli(&self, aksi: &str) -> String {
        format!("{} --profile {} message {}", self.cli_bin, self.profile, aksi)
    }
    fn cli_ada(&self) -> bool {
        if self.cli_bin.contains('/') {
            return std::path::Path::new(&self.cli_bin).is_file();
        }
        std::env::var_os("PATH")
            .map(|path| {
                std::env::split_paths(&path).any(|dir| dir.join(&self.cli_bin).is_file())
            })
            .unwrap_or(false)
    }
}

impl Kanal for Raft {
    fn nama(&self) -> &str {
        "raft"
    }
    fn kirim(&self, _tujuan: &str, _teks: &str) -> Hasil<String> {
        Err(format!(
            "Raft tidak menerima kirim langsung dari kanal (desain wake bridge): agen harus membalas lewat `{}` di host yang sama.",
            self.perintah_cli("send")
        ))
    }
    fn uji(&self) -> Hasil<String> {
        if self.cli_ada() {
            Ok(format!(
                "Raft CLI '{}' ditemukan untuk profil {} (login profil tidak diuji)",
                self.cli_bin, self.profile
            ))
        } else {
            Err(format!(
                "Raft CLI '{}' tidak ditemukan di PATH; instal Raft CLI di host gateway dan login profil {}.",
                self.cli_bin, self.profile
            ))
        }
    }
}

fn mengandung_isi_pesan(v: &Value) -> bool {
    match v {
        Value::Array(daftar) => daftar.iter().any(mengandung_isi_pesan),
        Value::Object(peta) => peta.iter().any(|(kunci, anak)| {
            KUNCI_TERLARANG.contains(&kunci.to_ascii_lowercase().as_str())
                || mengandung_isi_pesan(anak)
        }),
        _ => false,
    }
}

/// Urai payload wake Raft jadi PesanMasuk petunjuk (tanpa isi pesan).
/// Payload yang menyelundupkan isi pesan ditolak, sama seperti TS.
pub fn urai_wake_raft(v: &Value, profile: &str) -> Hasil<PesanMasuk> {
    if !v.is_object() {
        return Err("Payload wake Raft harus objek JSON.".into());
    }
    if mengandung_isi_pesan(v) {
        return Err(
            "Payload wake Raft mengandung isi pesan; wake hanya petunjuk, isi dibaca lewat Raft CLI."
                .into(),
        );
    }
    let id = ["eventId", "attemptId", "messageId", "delivery_id", "wake_id", "id"]
        .iter()
        .find_map(|kunci| v.get(kunci))
        .and_then(|nilai| match nilai {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default();
    Ok(PesanMasuk {
        kanal: "raft".into(),
        pengirim: "Raft".into(),
        chat_id: profile.to_string(),
        teks: format!(
            "{TEKS_WAKE_RAFT}\n\nUse `raft --profile {profile} message check` to read pending messages and `raft --profile {profile} message send` to respond."
        ),
        id,

        lampiran: Vec::new(),
    })
}

/// Tangani POST /wake dari Raft CLI bridge (loopback). Token bridge
/// diverifikasi bila terisi; balasan penangan tidak dikirim ke Raft
/// (agen membalas lewat CLI), hanya diakui 200.
pub fn tangani_wake_raft(
    permintaan: &PermintaanHttp,
    raft: &Raft,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" || permintaan.jalur != "/wake" {
        return ResponsHttp::teks(404, "POST /wake saja");
    }
    if let Some(token) = raft.bridge_token.as_deref() {
        let cocok = permintaan
            .header("x-raft-bridge-token")
            .map(|diberikan| banding_konstan(diberikan.as_bytes(), token.as_bytes()))
            .unwrap_or(false);
        if !cocok {
            return ResponsHttp::teks(401, "Token bridge Raft tidak cocok.");
        }
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("JSON wake Raft tidak valid: {e}")),
    };
    match urai_wake_raft(&v, &raft.profile) {
        Ok(pesan) => match penangan.tangani(&pesan) {
            Ok(_) => ResponsHttp::json(200, "{\"ok\":true}"),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Err(e) => ResponsHttp::teks(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wake_raft_tanpa_isi_dan_kirim_jujur() {
        let pesan = urai_wake_raft(&json!({"wake_id":"w1","profile":"monclaw"}), "monclaw").unwrap();
        assert_eq!(pesan.id, "w1");
        assert!(pesan.teks.contains("message check"));
        assert!(urai_wake_raft(&json!({"text":"isi rahasia"}), "monclaw").is_err());
        assert!(urai_wake_raft(&json!({"nested":{"body":"x"}}), "monclaw").is_err());

        let raft = Raft::baru("monclaw").unwrap().dengan_bridge_token("token-bridge");
        let galat = raft.kirim("monclaw", "halo").unwrap_err();
        assert!(galat.contains("message send"), "{galat}");
        assert!(!format!("{raft:?}").contains("token-bridge"));

        let buat_permintaan = |token: Option<&str>| PermintaanHttp {
            metode: "POST".into(),
            jalur: "/wake".into(),
            kueri: String::new(),
            header: token
                .map(|t| vec![("x-raft-bridge-token".into(), t.into())])
                .unwrap_or_default(),
            badan: br#"{"wake_id":"w2"}"#.to_vec(),
        };
        let mut terlihat = Vec::new();
        let mut penangan = |p: &PesanMasuk| {
            terlihat.push(p.teks.clone());
            Ok(None)
        };
        assert_eq!(tangani_wake_raft(&buat_permintaan(Some("salah")), &raft, &mut penangan).status, 401);
        assert_eq!(
            tangani_wake_raft(&buat_permintaan(Some("token-bridge")), &raft, &mut penangan).status,
            200
        );
        assert_eq!(terlihat.len(), 1);
    }
}
