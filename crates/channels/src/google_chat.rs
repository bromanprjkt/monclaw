//! Kanal Google Chat: kirim lewat incoming webhook space
//! (GOOGLE_CHAT_WEBHOOK_URL) atau Chat API dengan access token OAuth
//! (GOOGLE_CHAT_ACCESS_TOKEN, tujuan = `spaces/XXXX`), dan urai event
//! webhook aplikasi Chat.
//!
//! Catatan jujur: jalur webhook tidak butuh OAuth tetapi hanya bisa
//! menulis ke satu space dan tidak bisa membalas thread tertentu;
//! jalur API butuh access token yang masih berlaku (refresh OAuth
//! tidak diurus di sini). Menerima event butuh endpoint HTTPS publik
//! yang didaftarkan sebagai HTTP endpoint aplikasi Chat; verifikasi
//! JWT Google (RS256) tersedia di `verifikasi_jwt_google_chat` —
//! pemanggil endpoint wajib memakainya sebelum percaya pengirim.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, base64_decode, base64url_decode, env_opsional, env_wajib, pastikan_teks,
    persen_encode, tangani_respons, Kanal, PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Google Chat";
const BATAS_TEKS: usize = 32000;

pub struct GoogleChat {
    webhook_url: Option<String>,
    access_token: Option<String>,
    base_url: String,
}

impl fmt::Debug for GoogleChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleChat")
            .field("webhook_url", &self.webhook_url.as_ref().map(|_| "***"))
            .field("access_token", &self.access_token.as_ref().map(|_| "***"))
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl GoogleChat {
    pub fn dari_webhook(webhook_url: impl Into<String>) -> Hasil<Self> {
        let url = webhook_url.into();
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(format!("GOOGLE_CHAT_WEBHOOK_URL tidak valid: {url:?}"));
        }
        Ok(Self {
            webhook_url: Some(url),
            access_token: None,
            base_url: "https://chat.googleapis.com".into(),
        })
    }

    pub fn dari_access_token(access_token: impl Into<String>) -> Hasil<Self> {
        let token = access_token.into();
        if token.trim().is_empty() {
            return Err("Access token Google Chat kosong.".into());
        }
        Ok(Self {
            webhook_url: None,
            access_token: Some(token),
            base_url: "https://chat.googleapis.com".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        if let Some(url) = env_opsional("GOOGLE_CHAT_WEBHOOK_URL") {
            return Self::dari_webhook(url);
        }
        Self::dari_access_token(env_wajib("GOOGLE_CHAT_ACCESS_TOKEN").map_err(|_| {
            "Isi GOOGLE_CHAT_WEBHOOK_URL (incoming webhook space) atau \
             GOOGLE_CHAT_ACCESS_TOKEN (Chat API) untuk kanal Google Chat."
                .to_string()
        })?)
    }

    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }
}

impl Kanal for GoogleChat {
    fn nama(&self) -> &str {
        "googlechat"
    }

    /// Jalur webhook: `tujuan` diabaikan (space ditentukan URL).
    /// Jalur API: `tujuan` adalah nama space, mis. "spaces/AAAA".
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_google_chat(teks)?;
        if let Some(url) = &self.webhook_url {
            let hasil = agen(url)
                .post(url)
                .set("Content-Type", "application/json")
                .send_json(payload);
            let v = tangani_respons(LAYANAN, hasil, None)?;
            return Ok(urai_kirim_google_chat(&v));
        }
        let token = self.access_token.as_deref().ok_or_else(|| {
            "Google Chat tanpa webhook URL maupun access token.".to_string()
        })?;
        let space = tujuan.trim().trim_matches('/');
        if !space.starts_with("spaces/") || space.len() <= "spaces/".len() {
            return Err(format!(
                "Tujuan Google Chat API tidak valid: {tujuan:?} (pakai nama space, mis. spaces/AAAA)."
            ));
        }
        let hasil = agen(&self.base_url)
            .post(&format!(
                "{}/v1/{}/messages",
                self.base_url,
                space
                    .split('/')
                    .map(persen_encode)
                    .collect::<Vec<_>>()
                    .join("/")
            ))
            .set("Authorization", &format!("Bearer {token}"))
            .set("Content-Type", "application/json")
            .send_json(payload);
        let v = tangani_respons(LAYANAN, hasil, Some(token))?;
        Ok(urai_kirim_google_chat(&v))
    }

    /// Uji konfigurasi saja: memanggil Chat API tanpa space tujuan
    /// tidak bermakna, dan POST webhook uji akan mengotori space.
    fn uji(&self) -> Hasil<String> {
        if self.webhook_url.is_some() {
            Ok("Google Chat siap kirim lewat incoming webhook space".into())
        } else if self.access_token.is_some() {
            Ok("Google Chat siap kirim lewat Chat API (access token terisi)".into())
        } else {
            Err("Google Chat belum dikonfigurasi.".into())
        }
    }
}

// ---------- Fungsi murni ----------

pub fn buat_payload_kirim_google_chat(teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!({ "text": teks }))
}

pub fn urai_kirim_google_chat(v: &Value) -> String {
    v.get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "googlechat:terkirim".to_string())
}

/// Urai event aplikasi Google Chat. Dua bentuk diterima:
/// klasik `{type:"MESSAGE", space:{name}, message:{text, sender, name}}`
/// dan baru `{chat:{messagePayload:{space, message}}}`.
/// Event selain pesan teks menghasilkan None.
pub fn urai_event_google_chat(v: &Value) -> Hasil<Option<PesanMasuk>> {
    let (space, message) = if let Some(payload) = v
        .get("chat")
        .and_then(|c| c.get("messagePayload"))
    {
        (payload.get("space"), payload.get("message"))
    } else {
        if v.get("type").and_then(Value::as_str) != Some("MESSAGE") {
            return Ok(None);
        }
        (v.get("space"), v.get("message"))
    };
    let message = match message {
        Some(m) => m,
        None => return Ok(None),
    };
    // argumentText = teks tanpa @mention bot; lebih bersih untuk agen.
    let teks = message
        .get("argumentText")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .or_else(|| message.get("text").and_then(Value::as_str))
        .unwrap_or_default();
    if teks.trim().is_empty() {
        return Ok(None);
    }
    let pengirim = message
        .get("sender")
        .and_then(|s| s.get("displayName").or_else(|| s.get("name")))
        .and_then(Value::as_str)
        .unwrap_or("tidak diketahui")
        .to_string();
    Ok(Some(PesanMasuk {
        kanal: "googlechat".into(),
        pengirim,
        chat_id: space
            .and_then(|s| s.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teks: teks.trim().to_string(),
        id: message
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),

        lampiran: Vec::new(),
    }))
}

/// Tangani event masuk; balasan penangan dikembalikan sebagai
/// `{"text": ...}` sinkron (cara Google Chat membalas event HTTP).
pub fn tangani_permintaan_google_chat(
    permintaan: &PermintaanHttp,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "POST saja");
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("JSON Google Chat tidak valid: {e}")),
    };
    match urai_event_google_chat(&v) {
        Ok(Some(pesan)) => match penangan.tangani(&pesan) {
            Ok(Some(balasan)) => ResponsHttp::json(200, json!({ "text": balasan }).to_string()),
            Ok(None) => ResponsHttp::json(200, "{}"),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Ok(None) => ResponsHttp::json(200, "{}"),
        Err(e) => ResponsHttp::teks(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn urai_event_klasik_dan_baru() {
        let klasik = json!({"type":"MESSAGE","space":{"name":"spaces/AAA"},
            "message":{"name":"spaces/AAA/messages/1","text":"@bot halo",
                       "argumentText":"halo","sender":{"displayName":"Emman"}}});
        let pesan = urai_event_google_chat(&klasik).unwrap().unwrap();
        assert_eq!(pesan.chat_id, "spaces/AAA");
        assert_eq!(pesan.teks, "halo");
        assert_eq!(pesan.pengirim, "Emman");

        let baru = json!({"chat":{"messagePayload":{"space":{"name":"spaces/BBB"},
            "message":{"name":"spaces/BBB/messages/2","text":"hai",
                       "sender":{"displayName":"Saro"}}}}});
        assert_eq!(
            urai_event_google_chat(&baru).unwrap().unwrap().chat_id,
            "spaces/BBB"
        );
        assert!(urai_event_google_chat(&json!({"type":"ADDED_TO_SPACE"}))
            .unwrap()
            .is_none());
    }

    #[test]
    fn kirim_webhook_dan_api_lewat_mock() {
        let (base, pegangan) = server_mock(1, |_| {
            (200, r#"{"name":"spaces/AAA/messages/9"}"#.to_string())
        });
        let gc = GoogleChat::dari_webhook(format!("{base}/webhook?key=x")).unwrap();
        assert_eq!(gc.kirim("", "halo").unwrap(), "spaces/AAA/messages/9");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains(r#""text":"halo""#));

        let (base, pegangan) = server_mock(1, |_| {
            (200, r#"{"name":"spaces/AAA/messages/10"}"#.to_string())
        });
        let gc = GoogleChat::dari_access_token("token-uji")
            .unwrap()
            .dengan_base_url(base);
        assert_eq!(
            gc.kirim("spaces/AAA", "halo").unwrap(),
            "spaces/AAA/messages/10"
        );
        assert!(gc.kirim("bukan-space", "halo").is_err());
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/v1/spaces/AAA/messages"));
    }
}

// ---------- Verifikasi JWT Google (RS256) ----------

pub const ISSUER_GOOGLE_CHAT: &str = "chat@system.gserviceaccount.com";
pub const URL_SERTIFIKAT_GOOGLE_CHAT: &str =
    "https://www.googleapis.com/service_accounts/v1/metadata/x509/chat@system.gserviceaccount.com";
pub const URL_SERTIFIKAT_GOOGLE_OAUTH2: &str = "https://www.googleapis.com/oauth2/v1/certs";

/// Ambil peta kid -> sertifikat PEM dari endpoint sertifikat Google.
pub fn ambil_sertifikat_google(url: &str) -> Hasil<std::collections::HashMap<String, String>> {
    let hasil = agen(url).get(url).call();
    let v = tangani_respons(LAYANAN, hasil, None)?;
    let mut peta = std::collections::HashMap::new();
    if let Some(objek) = v.as_object() {
        for (kid, pem) in objek {
            if let Some(pem) = pem.as_str() {
                peta.insert(kid.clone(), pem.to_string());
            }
        }
    }
    if peta.is_empty() {
        return Err("Endpoint sertifikat Google tidak memberi sertifikat.".into());
    }
    Ok(peta)
}

/// Baca satu TLV DER; kembalikan (tag, isi, sisa).
fn baca_tlv(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, sisa) = data.split_first()?;
    let (&byte_panjang, sisa) = sisa.split_first()?;
    let (panjang, sisa) = if byte_panjang & 0x80 == 0 {
        (byte_panjang as usize, sisa)
    } else {
        let jumlah = (byte_panjang & 0x7f) as usize;
        if jumlah == 0 || jumlah > 4 || sisa.len() < jumlah {
            return None;
        }
        let mut panjang = 0usize;
        for b in &sisa[..jumlah] {
            panjang = (panjang << 8) | (*b as usize);
        }
        (panjang, &sisa[jumlah..])
    };
    if sisa.len() < panjang {
        return None;
    }
    Some((tag, &sisa[..panjang], &sisa[panjang..]))
}

/// Ekstrak RSAPublicKey (DER) dari sertifikat X.509 PEM: isi BIT
/// STRING di SubjectPublicKeyInfo, bentuk yang diterima ring untuk
/// verifikasi RSA (ring tidak menerima SPKI utuh).
pub fn kunci_rsa_dari_sertifikat_pem(pem: &str) -> Option<Vec<u8>> {
    let b64: String = pem
        .lines()
        .filter(|baris| !baris.starts_with("-----"))
        .collect::<Vec<_>>()
        .join("");
    let der = base64_decode(&b64)?;
    // Certificate ::= SEQUENCE { tbsCertificate, ... }
    let (tag, isi, _) = baca_tlv(&der)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, tbs, _) = baca_tlv(isi)?;
    if tag != 0x30 {
        return None;
    }
    // tbs: [0] version opsional, serial, signature, issuer, validity,
    // subject, subjectPublicKeyInfo.
    let mut sisa = tbs;
    let (tag, _, sesudah) = baca_tlv(sisa)?;
    if tag == 0xa0 {
        sisa = sesudah;
    }
    for _ in 0..5 {
        let (_, _, sesudah) = baca_tlv(sisa)?;
        sisa = sesudah;
    }
    // SPKI ::= SEQUENCE { algorithm, BIT STRING RSAPublicKey }
    let (tag, spki, _) = baca_tlv(sisa)?;
    if tag != 0x30 {
        return None;
    }
    let (_, _, sesudah_alg) = baca_tlv(spki)?;
    let (tag, bit_string, _) = baca_tlv(sesudah_alg)?;
    if tag != 0x03 || bit_string.first() != Some(&0) {
        return None;
    }
    Some(bit_string[1..].to_vec())
}

/// Verifikasi JWT RS256 terhadap peta sertifikat kid->PEM dan klaim
/// aud/iss/exp. Kembalikan klaim bila sah.
pub fn verifikasi_jwt_rs256(
    token: &str,
    sertifikat: &std::collections::HashMap<String, String>,
    audience: &str,
    issuer_diterima: &[&str],
    sekarang_unix: u64,
) -> Hasil<Value> {
    let bagian: Vec<&str> = token.trim().split('.').collect();
    if bagian.len() != 3 {
        return Err("JWT Google bukan tiga bagian.".into());
    }
    let header: Value = serde_json::from_slice(
        &base64url_decode(bagian[0]).ok_or_else(|| "Header JWT bukan base64url.".to_string())?,
    )
    .map_err(|e| format!("Header JWT bukan JSON: {e}"))?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err("Algoritme JWT bukan RS256; ditolak.".into());
    }
    let kid = header
        .get("kid")
        .and_then(Value::as_str)
        .ok_or_else(|| "JWT tanpa kid.".to_string())?;
    let pem = sertifikat
        .get(kid)
        .ok_or_else(|| format!("Sertifikat Google untuk kid {kid} tidak dikenal."))?;
    let spki = kunci_rsa_dari_sertifikat_pem(pem)
        .ok_or_else(|| "Sertifikat Google tidak bisa diurai.".to_string())?;
    let tanda = base64url_decode(bagian[2])
        .ok_or_else(|| "Tanda tangan JWT bukan base64url.".to_string())?;
    let kunci = ring::signature::UnparsedPublicKey::new(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        &spki,
    );
    kunci
        .verify(format!("{}.{}", bagian[0], bagian[1]).as_bytes(), &tanda)
        .map_err(|_| "Tanda tangan JWT Google tidak sah.".to_string())?;
    let klaim: Value = serde_json::from_slice(
        &base64url_decode(bagian[1]).ok_or_else(|| "Klaim JWT bukan base64url.".to_string())?,
    )
    .map_err(|e| format!("Klaim JWT bukan JSON: {e}"))?;
    let aud = klaim.get("aud").and_then(Value::as_str).unwrap_or_default();
    if aud != audience {
        return Err("Audience JWT Google tidak cocok.".into());
    }
    let iss = klaim.get("iss").and_then(Value::as_str).unwrap_or_default();
    if !issuer_diterima.is_empty() && !issuer_diterima.contains(&iss) {
        return Err(format!("Issuer JWT Google tidak diterima: {iss}"));
    }
    let exp = klaim.get("exp").and_then(Value::as_u64).unwrap_or(0);
    if exp <= sekarang_unix {
        return Err("JWT Google sudah kedaluwarsa.".into());
    }
    Ok(klaim)
}

/// Verifikasi permintaan masuk Google Chat, dua bentuk seperti TS:
/// - `project-number`: JWT ditandatangani chat@system..., audience =
///   nomor proyek, sertifikat dari URL_SERTIFIKAT_GOOGLE_CHAT.
/// - `app-url`: ID token Google, audience = URL aplikasi, email
///   terverifikasi harus chat@system... atau principal add-on
///   service-<nomor>@gcp-sa-gsuiteaddons... yang cocok dengan
///   `principal_addon_diharapkan` (sub token).
pub fn verifikasi_jwt_google_chat(
    token: &str,
    jenis_audience: &str,
    audience: &str,
    principal_addon_diharapkan: Option<&str>,
    sertifikat: &std::collections::HashMap<String, String>,
    sekarang_unix: u64,
) -> Hasil<Value> {
    if audience.trim().is_empty() {
        return Err("Audience Google Chat kosong.".into());
    }
    match jenis_audience {
        "project-number" => verifikasi_jwt_rs256(
            token,
            sertifikat,
            audience,
            &[ISSUER_GOOGLE_CHAT],
            sekarang_unix,
        ),
        "app-url" => {
            let klaim = verifikasi_jwt_rs256(
                token,
                sertifikat,
                audience,
                &["https://accounts.google.com", "accounts.google.com"],
                sekarang_unix,
            )?;
            if klaim.get("email_verified").and_then(Value::as_bool) != Some(true) {
                return Err("Email JWT Google Chat tidak terverifikasi.".into());
            }
            let email = klaim
                .get("email")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if email == ISSUER_GOOGLE_CHAT {
                return Ok(klaim);
            }
            let pola_addon = email.starts_with("service-")
                && email.ends_with("@gcp-sa-gsuiteaddons.iam.gserviceaccount.com")
                && email["service-".len()..email.len() - "@gcp-sa-gsuiteaddons.iam.gserviceaccount.com".len()]
                    .chars()
                    .all(|c| c.is_ascii_digit());
            if !pola_addon {
                return Err(format!("Issuer email JWT Google Chat tidak diterima: {email}"));
            }
            let diharapkan = principal_addon_diharapkan.unwrap_or_default();
            if diharapkan.is_empty() {
                return Err("Principal add-on Google Chat belum diikat.".into());
            }
            if klaim.get("sub").and_then(Value::as_str) != Some(diharapkan) {
                return Err("Principal add-on JWT Google Chat tidak cocok.".into());
            }
            Ok(klaim)
        }
        lain => Err(format!("Jenis audience Google Chat tidak didukung: {lain}")),
    }
}

#[cfg(test)]
mod tests_jwt {
    use super::*;

    // Sertifikat + token uji dibuat lokal dengan openssl (bukan Google);
    // exp jauh di masa depan supaya fixture tidak kedaluwarsa.
    const SERTIFIKAT_UJI: &str = "-----BEGIN CERTIFICATE-----\nMIIDCTCCAfGgAwIBAgIUbqyYJKW1vKzEgtkhx53VrzZJWu0wDQYJKoZIhvcNAQEL\nBQAwFDESMBAGA1UEAwwJY2hhdC10ZXN0MB4XDTI2MTIyMzE1NTY0NFoXDTM2MTIy\nMDE1NTY0NFowFDESMBAGA1UEAwwJY2hhdC10ZXN0MIIBIjANBgkqhkiG9w0BAQEF\nAAOCAQ8AMIIBCgKCAQEAujbssy8xCkGKrGI6woPRwTEfU2YK5vfXG45hbIM6G09F\nn8eb+9TCjxYh5cKXHSW7CJNxTf0ch6GFgqraBxI9KSYUqgcK0oWQ8Gq7qqMLyB8c\n8D33YbVPA5C5UXwmb2Pt9U0b7gqLdRoHjnAhph+3DnsOFr2F1hEabpziov89UaO6\njcQZQJbfb1/kpUq7E0ccOEGhZWRQkcy42VdFr/xEEqrrQIPMjfaGR9K0TMvhoPHQ\n23RxDdtjjq7lMwi3oJ0lIb+gShX5rbotx2Sj2yyTACaz4aRLNtgN7VbJx9CP2Ipi\nQjNai4Tp4PneI1Np95JnLMFqEyhDHrvpcFzeGR8mLwIDAQABo1MwUTAdBgNVHQ4E\nFgQUpU+yXcb2R0riMVicypMK5yt+GyUwHwYDVR0jBBgwFoAUpU+yXcb2R0riMVic\nypMK5yt+GyUwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0BAQsFAAOCAQEAqyj+\njEDpqm4Tr3dwMr4HhbI2dOrVijvYf2kQwYcy8oh4SR8A7Q6yLSzgkihxyOGIkmSW\nMBtD8mf4PRgdbbA4vqYAkUk6dDppjMka+sQCJDdirvTqs8t6VaBLCVEwcPSYbjZ6\n6aZuieVxP0L41Tydszcr1Z3NcWZrh3dlUMbhVY34WlUFnVjSNBtdWa+k0pH7Xpm4\nP7YRHOga5+au3aFP1w3UtkcBOhzMsY2Q6jYVnRHev3s7ksjEwNJ7pRn2tqpBHwjR\nWYW/UMLyWi0V+hS1BAcYqNgNNvsbNsZ+9fL5i6/91XefvRFy5TAXcS5j2ELtEOe4\nyIBaytsIf0O7RTE0Ng==\n-----END CERTIFICATE-----\n";
    const TOKEN_UJI: &str = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3Qta2lkLTEifQ.eyJpc3MiOiJjaGF0QHN5c3RlbS5nc2VydmljZWFjY291bnQuY29tIiwiYXVkIjoiMTIzNDU2Nzg5IiwiZXhwIjo0MTAyNDQ0ODAwLCJpYXQiOjE3MDAwMDAwMDAsImVtYWlsIjoiY2hhdEBzeXN0ZW0uZ3NlcnZpY2VhY2NvdW50LmNvbSIsImVtYWlsX3ZlcmlmaWVkIjp0cnVlfQ.OCvTHML89D5vhmjNYkilW3ZMbgOcVgnITOFsbHNfcvOXC30qX6zMCxWDqIC0-aufSKSpR7fjcZ-6_ywJXtsdohOI9Nwg6tOjS_tk9Js_b2EKlcnDtyVNdl0rdUTXDYHU3KPEMDm4rSocPkUrWFYo5DqFMJZwaD35gB4_A4ioeFPpkipXGUasqwJA3G4e9-1-ScKpFEJiCB98ahiungnX8nZbHk3Bf9KOsku694ou2lyO3zqMNtxQyx7RxpJ22x8XaJTLyBiNPECBrQJ0Zf94novWB8XVs2bYBMzcnByccpESfvhzawnUIvl9wJhhRDhtndvok0lM5gURoI9D-V2xvw";

    #[test]
    fn jwt_rs256_project_number() {
        let mut sertifikat = std::collections::HashMap::new();
        sertifikat.insert("test-kid-1".to_string(), SERTIFIKAT_UJI.to_string());
        assert!(kunci_rsa_dari_sertifikat_pem(SERTIFIKAT_UJI).is_some());
        let klaim = verifikasi_jwt_google_chat(
            TOKEN_UJI,
            "project-number",
            "123456789",
            None,
            &sertifikat,
            1_700_000_100,
        )
        .unwrap();
        assert_eq!(klaim["iss"], ISSUER_GOOGLE_CHAT);
        // Audience salah & token diubah ditolak.
        assert!(verifikasi_jwt_google_chat(
            TOKEN_UJI, "project-number", "999", None, &sertifikat, 1_700_000_100
        )
        .is_err());
        let rusak = format!("{}x", &TOKEN_UJI[..TOKEN_UJI.len() - 2]);
        assert!(verifikasi_jwt_google_chat(
            &rusak, "project-number", "123456789", None, &sertifikat, 1_700_000_100
        )
        .is_err());
        // Kedaluwarsa ditolak.
        assert!(verifikasi_jwt_google_chat(
            TOKEN_UJI, "project-number", "123456789", None, &sertifikat, 4_200_000_000
        )
        .is_err());
    }
}
