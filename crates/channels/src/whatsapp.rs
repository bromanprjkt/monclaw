//! Kanal WhatsApp lewat Cloud API Meta (graph.facebook.com/v21.0).
//! Token dari WHATSAPP_TOKEN, nomor pengirim dari
//! WHATSAPP_PHONE_NUMBER_ID. Pesan masuk datang lewat webhook:
//! verifikasi GET memakai [`urai_verifikasi_webhook_whatsapp`],
//! isi POST diurai [`urai_webhook_whatsapp`].
//! Catatan jujur: teks bebas hanya bisa dikirim dalam jendela 24 jam
//! setelah pengguna terakhir membalas; di luar itu Meta mewajibkan
//! template message ([`WhatsApp::kirim_template`]).

use crate::{
    agen, baca_berkas_media, boundary_multipart, buat_multipart, env_wajib, id_ke_string,
    pastikan_id_numerik, pastikan_teks, pastikan_token, persen_decode, tangani_respons, Kanal,
    Lampiran, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "WhatsApp";
const BATAS_TEKS: usize = 4096;
/// Batas caption media Cloud API.
const BATAS_CAPTION: usize = 1024;

#[derive(Clone)]
pub struct WhatsApp {
    token: String,
    phone_number_id: String,
    base_url: String,
}

impl fmt::Debug for WhatsApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhatsApp")
            .field("token", &"***")
            .field("phone_number_id", &self.phone_number_id)
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl WhatsApp {
    pub fn baru(token: impl Into<String>, phone_number_id: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            phone_number_id: pastikan_id_numerik(
                LAYANAN,
                "Phone number id",
                &phone_number_id.into(),
            )?,
            base_url: "https://graph.facebook.com/v21.0".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            env_wajib("WHATSAPP_TOKEN")?,
            env_wajib("WHATSAPP_PHONE_NUMBER_ID")?,
        )
    }

    /// Ganti base URL (mis. versi Graph API lain). Tanpa garis miring akhir.
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn phone_number_id(&self) -> &str {
        &self.phone_number_id
    }

    fn permintaan(&self, metode: &str, jalur: &str) -> ureq::Request {
        let url = format!("{}{}", self.base_url, jalur);
        let req = match metode {
            "POST" => agen(&url).post(&url),
            _ => agen(&url).get(&url),
        };
        req.set("Authorization", &format!("Bearer {}", self.token))
    }
    /// Tandai pesan masuk sebagai terbaca sekaligus tampilkan status
    /// "sedang mengetik" ke pengirimnya (typing indicator Cloud API:
    /// status=read + typing_indicator). Meta menampilkannya sampai
    /// ~25 detik atau sampai balasan terkirim; panggil ulang berkala
    /// selama agen masih memproses (lihat `mulai_mengetik`).
    /// `message_id` adalah id pesan masuk (wamid...) dari webhook.
    pub fn tandai_mengetik(&self, message_id: &str) -> Hasil<()> {
        let payload = buat_payload_mengetik_whatsapp(message_id)?;
        let req = self.permintaan("POST", &format!("/{}/messages", self.phone_number_id));
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        periksa_galat_whatsapp(&v)
    }

}

impl Kanal for WhatsApp {
    fn nama(&self) -> &str {
        "whatsapp"
    }

    /// `tujuan` adalah nomor penerima format internasional,
    /// mis. "6281234567890" (tanda +, spasi, dan strip dibuang).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_whatsapp(tujuan, teks)?;
        let req = self.permintaan("POST", &format!("/{}/messages", self.phone_number_id));
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        urai_kirim_whatsapp(&v)
    }

    fn uji(&self) -> Hasil<String> {
        let req = self
            .permintaan("GET", &format!("/{}", self.phone_number_id))
            .query("fields", "verified_name,display_phone_number,quality_rating");
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        urai_info_whatsapp(&v)
    }

    /// Kirim berkas lokal dua langkah Cloud API: unggah ke
    /// `/{phone_number_id}/media` (multipart) untuk media id, lalu
    /// kirim pesan image/video/audio/document yang merujuk id itu.
    /// MIME yang tidak didukung sebagai media native (mis. gif/webp/
    /// wav/mov) dikirim sebagai document supaya tetap sampai.
    /// Caption audio tidak didukung Meta: galat jujur sebelum unggah.
    fn kirim_media(
        &self,
        tujuan: &str,
        path: &std::path::Path,
        caption: Option<&str>,
    ) -> Hasil<String> {
        let (nama, isi, mime) = baca_berkas_media(LAYANAN, path)?;
        // Validasi payload dulu (nomor, caption) sebelum mengunggah,
        // supaya tidak ada media yatim di server Meta.
        let _ = buat_payload_media_whatsapp(tujuan, "media-id-uji", &nama, mime, caption)?;
        let (content_type, badan) =
            buat_multipart_unggah_whatsapp(&nama, mime, &isi, &boundary_multipart());
        let req = self
            .permintaan("POST", &format!("/{}/media", self.phone_number_id))
            .set("Content-Type", &content_type);
        let v = tangani_respons(LAYANAN, req.send_bytes(&badan), Some(&self.token))?;
        let media_id = urai_unggah_media_whatsapp(&v)?;
        let payload = buat_payload_media_whatsapp(tujuan, &media_id, &nama, mime, caption)?;
        let req = self.permintaan("POST", &format!("/{}/messages", self.phone_number_id));
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        urai_kirim_whatsapp(&v)
    }

    /// Reaksi emoji Cloud API (type=reaction); emoji kosong mencabut
    /// reaksi. `tujuan` nomor penerima, `id_pesan` wamid pesan asal.
    fn reaksi(&self, tujuan: &str, id_pesan: &str, emoji: &str) -> Hasil<()> {
        let payload = buat_payload_reaksi_whatsapp(tujuan, id_pesan, emoji)?;
        let req = self.permintaan("POST", &format!("/{}/messages", self.phone_number_id));
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        periksa_galat_whatsapp(&v)
    }

    /// Cloud API tidak menyediakan edit pesan terkirim.
    fn sunting(&self, _tujuan: &str, _id_pesan: &str, _teks_baru: &str) -> Hasil<()> {
        Err(
            "WhatsApp Cloud API tidak mendukung menyunting pesan terkirim; kirim pesan koreksi baru."
                .into(),
        )
    }

    /// Cloud API tidak menyediakan hapus pesan terkirim.
    fn hapus(&self, _tujuan: &str, _id_pesan: &str) -> Hasil<()> {
        Err(
            "WhatsApp Cloud API tidak mendukung menghapus pesan terkirim dari sisi pengirim bisnis."
                .into(),
        )
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

/// Normalisasi nomor ke format internasional digit saja: buang awalan +,
/// spasi, strip, dan kurung. Nomor lokal berawalan 0 ditolak dengan
/// petunjuk, karena Cloud API mewajibkan kode negara.
pub fn normalisasi_nomor_whatsapp(nomor: &str) -> Hasil<String> {
    let bersih: String = nomor
        .trim()
        .trim_start_matches('+')
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '.'))
        .collect();
    if bersih.is_empty() || !bersih.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!(
            "Nomor WhatsApp tidak valid: {nomor:?} (harus digit format internasional, mis. 6281234567890)."
        ));
    }
    if bersih.starts_with('0') {
        return Err(format!(
            "Nomor WhatsApp {nomor:?} berawalan 0; pakai kode negara, mis. 62 untuk Indonesia."
        ));
    }
    if !(7..=15).contains(&bersih.len()) {
        return Err(format!(
            "Nomor WhatsApp {nomor:?} panjangnya {} digit; nomor internasional 7-15 digit.",
            bersih.len()
        ));
    }
    Ok(bersih)
}

pub fn buat_payload_kirim_whatsapp(tujuan: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "to": normalisasi_nomor_whatsapp(tujuan)?,
        "type": "text",
        "text": { "body": teks }
    }))
}

/// Payload typing indicator WhatsApp: menandai pesan masuk terbaca
/// (centang biru) dan menampilkan "sedang mengetik" ke pengirimnya.
pub fn buat_payload_mengetik_whatsapp(message_id: &str) -> Hasil<Value> {
    let message_id = message_id.trim();
    if message_id.is_empty() {
        return Err("message_id WhatsApp kosong; indikator mengetik butuh id pesan masuk.".into());
    }
    Ok(json!({
        "messaging_product": "whatsapp",
        "status": "read",
        "message_id": message_id,
        "typing_indicator": { "type": "text" }
    }))
}

/// Jenis pesan media Cloud API untuk satu MIME. Hanya format yang
/// Meta terima sebagai media native yang dipetakan native; sisanya
/// "document" (tetap terkirim sebagai berkas).
pub fn jenis_pesan_media_whatsapp(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" | "image/png" => "image",
        "video/mp4" | "video/3gpp" => "video",
        "audio/aac" | "audio/mp4" | "audio/mpeg" | "audio/amr" | "audio/ogg" => "audio",
        _ => "document",
    }
}

/// Badan multipart unggah media WhatsApp (murni): field
/// messaging_product + type (mime), berkas di field `file`.
pub fn buat_multipart_unggah_whatsapp(
    nama_berkas: &str,
    mime: &str,
    isi: &[u8],
    boundary: &str,
) -> (String, Vec<u8>) {
    buat_multipart(
        boundary,
        &[("messaging_product", "whatsapp"), ("type", mime)],
        "file",
        nama_berkas,
        mime,
        isi,
    )
}

/// Media id dari respons unggah `/{phone_number_id}/media` ({id}).
pub fn urai_unggah_media_whatsapp(v: &Value) -> Hasil<String> {
    periksa_galat_whatsapp(v)?;
    v.get("id").and_then(id_ke_string).ok_or_else(|| {
        "Respons unggah media WhatsApp tanpa id; media mungkin sudah terunggah, periksa sebelum mengunggah ulang."
            .to_string()
    })
}

/// Payload kirim media yang sudah terunggah. Caption hanya untuk
/// image/video/document (maks 1024); audio bercaption ditolak jujur.
/// `filename` hanya dikirim untuk document.
pub fn buat_payload_media_whatsapp(
    tujuan: &str,
    media_id: &str,
    nama_berkas: &str,
    mime: &str,
    caption: Option<&str>,
) -> Hasil<Value> {
    if media_id.trim().is_empty() {
        return Err("Media id WhatsApp kosong; unggah berkasnya dulu.".into());
    }
    let jenis = jenis_pesan_media_whatsapp(mime);
    let caption = caption.filter(|c| !c.is_empty());
    if let Some(c) = caption {
        if jenis == "audio" {
            return Err(
                "Pesan audio WhatsApp tidak mendukung caption; kirim caption sebagai pesan teks terpisah."
                    .into(),
            );
        }
        if c.chars().count() > BATAS_CAPTION {
            return Err(format!(
                "Caption media WhatsApp terlalu panjang: {} karakter, batasnya {BATAS_CAPTION}.",
                c.chars().count()
            ));
        }
    }
    let mut media = json!({ "id": media_id.trim() });
    if let Some(c) = caption {
        media["caption"] = json!(c);
    }
    if jenis == "document" {
        media["filename"] = json!(nama_berkas);
    }
    let mut payload = json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "to": normalisasi_nomor_whatsapp(tujuan)?,
        "type": jenis,
    });
    payload[jenis] = media;
    Ok(payload)
}

/// Payload reaksi emoji WhatsApp. Emoji kosong mencabut reaksi
/// (sesuai Cloud API), `id_pesan` adalah wamid pesan yang direaksi.
pub fn buat_payload_reaksi_whatsapp(
    tujuan: &str,
    id_pesan: &str,
    emoji: &str,
) -> Hasil<Value> {
    if id_pesan.trim().is_empty() {
        return Err("message_id WhatsApp kosong; reaksi butuh wamid pesan asal.".into());
    }
    Ok(json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "to": normalisasi_nomor_whatsapp(tujuan)?,
        "type": "reaction",
        "reaction": { "message_id": id_pesan.trim(), "emoji": emoji.trim() }
    }))
}

/// Galat Graph API berbentuk {error: {message, code, error_subcode}}.
fn periksa_galat_whatsapp(v: &Value) -> Hasil<()> {
    if let Some(e) = v.get("error") {
        let pesan = e
            .get("message")
            .and_then(|x| x.as_str())
            .unwrap_or("tanpa keterangan");
        let kode = e.get("code").and_then(|x| x.as_i64());
        let sub = e.get("error_subcode").and_then(|x| x.as_i64());
        return Err(match (kode, sub) {
            (Some(k), Some(s)) => {
                format!("WhatsApp menolak permintaan: {pesan} (kode {k}, subkode {s})")
            }
            (Some(k), None) => format!("WhatsApp menolak permintaan: {pesan} (kode {k})"),
            _ => format!("WhatsApp menolak permintaan: {pesan}"),
        });
    }
    Ok(())
}

pub fn urai_kirim_whatsapp(v: &Value) -> Hasil<String> {
    periksa_galat_whatsapp(v)?;
    v.get("messages")
        .and_then(|m| m.get(0))
        .and_then(|m| m.get("id"))
        .and_then(id_ke_string)
        .ok_or_else(|| {
            "Respons WhatsApp tanpa id pesan; pesan mungkin sudah terkirim, periksa penerima sebelum mengirim ulang."
                .to_string()
        })
}

/// Deskripsi nomor bisnis dari GET /{phone_number_id}.
pub fn urai_info_whatsapp(v: &Value) -> Hasil<String> {
    periksa_galat_whatsapp(v)?;
    let nama = v.get("verified_name").and_then(|x| x.as_str());
    let nomor = v.get("display_phone_number").and_then(|x| x.as_str());
    let id = v.get("id").and_then(id_ke_string);
    match (nama, nomor, id) {
        (Some(n), Some(no), _) => Ok(format!("{n} ({no})")),
        (Some(n), None, Some(id)) => Ok(format!("{n} (phone number id {id})")),
        (Some(n), None, None) => Ok(n.to_string()),
        (None, Some(no), _) => Ok(no.to_string()),
        (None, None, Some(id)) => Ok(format!("phone number id {id}")),
        (None, None, None) => {
            Err("Respons WhatsApp tidak memuat verified_name/display_phone_number/id.".into())
        }
    }
}

/// Verifikasi webhook (GET dari Meta): mode harus "subscribe" dan
/// hub.verify_token harus sama dengan token yang kita tentukan.
/// Hasilnya hub.challenge yang harus dikembalikan apa adanya sebagai
/// badan respons 200.
pub fn verifikasi_webhook_whatsapp(
    mode: Option<&str>,
    token: Option<&str>,
    tantangan: Option<&str>,
    token_diharapkan: &str,
) -> Hasil<String> {
    if token_diharapkan.is_empty() {
        return Err("Token verifikasi webhook WhatsApp belum ditentukan.".into());
    }
    if mode != Some("subscribe") {
        return Err(format!(
            "Verifikasi webhook WhatsApp ditolak: hub.mode {:?}, harus \"subscribe\".",
            mode.unwrap_or("(kosong)")
        ));
    }
    // Bandingkan tanpa berhenti di beda pertama (hindari bocor lewat waktu).
    let cocok = match token {
        Some(t) => {
            let (a, b) = (t.as_bytes(), token_diharapkan.as_bytes());
            a.len() == b.len()
                && a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
        }
        None => false,
    };
    if !cocok {
        return Err("Verifikasi webhook WhatsApp ditolak: hub.verify_token tidak cocok.".into());
    }
    tantangan
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .ok_or_else(|| "Verifikasi webhook WhatsApp tanpa hub.challenge.".to_string())
}

/// Sama seperti [`verifikasi_webhook_whatsapp`], tapi menerima query
/// string mentah, mis. "hub.mode=subscribe&hub.verify_token=...&hub.challenge=...".
pub fn urai_verifikasi_webhook_whatsapp(kueri: &str, token_diharapkan: &str) -> Hasil<String> {
    let mut mode = None;
    let mut token = None;
    let mut tantangan = None;
    for pasangan in kueri.trim_start_matches('?').split('&') {
        if pasangan.is_empty() {
            continue;
        }
        let (kunci, nilai) = match pasangan.split_once('=') {
            Some((k, n)) => (persen_decode(k), persen_decode(n)),
            None => (persen_decode(pasangan), String::new()),
        };
        match kunci.as_str() {
            "hub.mode" => mode = Some(nilai),
            "hub.verify_token" => token = Some(nilai),
            "hub.challenge" => tantangan = Some(nilai),
            _ => {}
        }
    }
    verifikasi_webhook_whatsapp(
        mode.as_deref(),
        token.as_deref(),
        tantangan.as_deref(),
        token_diharapkan,
    )
}


/// Urai payload webhook POST WhatsApp menjadi pesan masuk: teks dan
/// media (image/audio/document/video, caption jadi `teks`, media id
/// di `lampiran`). Status terkirim/terbaca dan jenis lain (stiker,
/// reaksi, lokasi, dll.) dilewati. `pengirim` memakai nama profil
/// kontak bila ada, `chat_id` selalu nomor pengirim (wa_id).
pub fn urai_webhook_whatsapp(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    periksa_galat_whatsapp(v)?;
    let entri = v
        .get("entry")
        .and_then(|e| e.as_array())
        .ok_or_else(|| "Payload webhook WhatsApp tanpa daftar entry.".to_string())?;
    let mut hasil = Vec::new();
    for e in entri {
        let perubahan = match e.get("changes").and_then(|c| c.as_array()) {
            Some(c) => c,
            None => continue,
        };
        for ubah in perubahan {
            let nilai = match ubah.get("value") {
                Some(n) => n,
                None => continue,
            };
            // Nama profil per wa_id, untuk label pengirim.
            let mut nama_kontak: Vec<(String, String)> = Vec::new();
            if let Some(kontak) = nilai.get("contacts").and_then(|c| c.as_array()) {
                for k in kontak {
                    if let (Some(wa_id), Some(nama)) = (
                        k.get("wa_id").and_then(|x| x.as_str()),
                        k.get("profile")
                            .and_then(|p| p.get("name"))
                            .and_then(|x| x.as_str()),
                    ) {
                        nama_kontak.push((wa_id.to_string(), nama.to_string()));
                    }
                }
            }
            let pesan_daftar = match nilai.get("messages").and_then(|m| m.as_array()) {
                Some(m) => m,
                None => continue, // mis. hanya statuses
            };
            for pesan in pesan_daftar {
                let jenis = pesan.get("type").and_then(|x| x.as_str()).unwrap_or("");
                let (teks, lampiran) = if jenis == "text" {
                    match pesan
                        .get("text")
                        .and_then(|t| t.get("body"))
                        .and_then(|x| x.as_str())
                    {
                        Some(t) if !t.is_empty() => (t.to_string(), Vec::new()),
                        _ => continue,
                    }
                } else if matches!(jenis, "image" | "audio" | "document" | "video") {
                    let media = match pesan.get(jenis) {
                        Some(m) if m.is_object() => m,
                        _ => continue,
                    };
                    let caption = media
                        .get("caption")
                        .and_then(|x| x.as_str())
                        .filter(|c| !c.is_empty())
                        .map(|c| c.to_string());
                    // Pesan suara datang sebagai audio + voice:true.
                    let jenis_lampiran = if jenis == "audio"
                        && media.get("voice").and_then(|x| x.as_bool()) == Some(true)
                    {
                        "voice"
                    } else {
                        jenis
                    };
                    let lampiran = vec![Lampiran {
                        jenis: jenis_lampiran.to_string(),
                        id: media.get("id").and_then(id_ke_string),
                        url: None,
                        nama_berkas: media
                            .get("filename")
                            .and_then(|x| x.as_str())
                            .map(|n| n.to_string()),
                        mime: media
                            .get("mime_type")
                            .and_then(|x| x.as_str())
                            .map(|m| m.to_string()),
                        ukuran: None,
                        caption: caption.clone(),
                    }];
                    (caption.unwrap_or_default(), lampiran)
                } else {
                    continue;
                };
                let dari = match pesan.get("from").and_then(|x| x.as_str()) {
                    Some(d) if !d.is_empty() => d,
                    _ => continue,
                };
                let pengirim = nama_kontak
                    .iter()
                    .find(|(wa_id, _)| wa_id == dari)
                    .map(|(_, nama)| nama.clone())
                    .unwrap_or_else(|| dari.to_string());
                hasil.push(PesanMasuk {
                    kanal: "whatsapp".into(),
                    pengirim,
                    chat_id: dari.to_string(),
                    teks,
                    id: pesan.get("id").and_then(id_ke_string).unwrap_or_default(),
                    lampiran,
                });
            }
        }
    }
    Ok(hasil)
}

// ---------- Template message (di luar jendela 24 jam) ----------

/// Satu parameter komponen template WhatsApp.
#[derive(Debug, Clone, PartialEq)]
pub enum ParameterTemplate {
    Teks(String),
    MataUang {
        kode: String,
        /// Jumlah dalam seperseribu satuan (amount_1000 Meta): Rp50.000 = 50_000_000.
        jumlah_milli: i64,
        teks_fallback: String,
    },
    TanggalWaktu {
        teks_fallback: String,
    },
    Gambar {
        tautan: String,
    },
    Video {
        tautan: String,
    },
    Dokumen {
        tautan: String,
        nama_berkas: Option<String>,
    },
    /// Untuk tombol quick-reply / URL dinamis.
    Payload(String),
}

impl ParameterTemplate {
    fn ke_json(&self) -> Hasil<Value> {
        Ok(match self {
            ParameterTemplate::Teks(teks) => {
                if teks.trim().is_empty() {
                    return Err("Parameter teks template WhatsApp kosong.".into());
                }
                json!({ "type": "text", "text": teks })
            }
            ParameterTemplate::MataUang {
                kode,
                jumlah_milli,
                teks_fallback,
            } => {
                if kode.trim().len() != 3 {
                    return Err(format!(
                        "Kode mata uang template WhatsApp harus 3 huruf ISO: {kode:?}."
                    ));
                }
                json!({
                    "type": "currency",
                    "currency": {
                        "fallback_value": teks_fallback,
                        "code": kode.to_ascii_uppercase(),
                        "amount_1000": jumlah_milli
                    }
                })
            }
            ParameterTemplate::TanggalWaktu { teks_fallback } => json!({
                "type": "date_time",
                "date_time": { "fallback_value": teks_fallback }
            }),
            ParameterTemplate::Gambar { tautan } => {
                json!({ "type": "image", "image": { "link": tautan } })
            }
            ParameterTemplate::Video { tautan } => {
                json!({ "type": "video", "video": { "link": tautan } })
            }
            ParameterTemplate::Dokumen {
                tautan,
                nama_berkas,
            } => {
                let mut dokumen = json!({ "link": tautan });
                if let Some(nama) = nama_berkas {
                    dokumen["filename"] = json!(nama);
                }
                json!({ "type": "document", "document": dokumen })
            }
            ParameterTemplate::Payload(payload) => {
                json!({ "type": "payload", "payload": payload })
            }
        })
    }
}

/// Satu komponen template: header/body/button.
#[derive(Debug, Clone, PartialEq)]
pub struct KomponenTemplate {
    /// "header", "body", atau "button".
    pub jenis: String,
    /// Khusus button: "quick_reply" atau "url".
    pub sub_jenis: Option<String>,
    /// Khusus button: indeks tombol (0-based) sebagai string di payload.
    pub indeks: Option<u32>,
    pub parameter: Vec<ParameterTemplate>,
}

impl KomponenTemplate {
    pub fn body(parameter: Vec<ParameterTemplate>) -> Self {
        Self {
            jenis: "body".into(),
            sub_jenis: None,
            indeks: None,
            parameter,
        }
    }

    pub fn header(parameter: Vec<ParameterTemplate>) -> Self {
        Self {
            jenis: "header".into(),
            sub_jenis: None,
            indeks: None,
            parameter,
        }
    }

    pub fn tombol(sub_jenis: &str, indeks: u32, parameter: Vec<ParameterTemplate>) -> Self {
        Self {
            jenis: "button".into(),
            sub_jenis: Some(sub_jenis.to_string()),
            indeks: Some(indeks),
            parameter,
        }
    }

    fn ke_json(&self) -> Hasil<Value> {
        if !matches!(self.jenis.as_str(), "header" | "body" | "button") {
            return Err(format!(
                "Jenis komponen template WhatsApp tidak dikenal: {:?} (pilihan: header, body, button).",
                self.jenis
            ));
        }
        let mut komponen = json!({ "type": self.jenis });
        if self.jenis == "button" {
            let sub = self.sub_jenis.as_deref().unwrap_or_default();
            if !matches!(sub, "quick_reply" | "url") {
                return Err(format!(
                    "Sub-jenis tombol template WhatsApp tidak valid: {sub:?} (pilihan: quick_reply, url)."
                ));
            }
            komponen["sub_type"] = json!(sub);
            komponen["index"] = json!(self.indeks.unwrap_or(0).to_string());
        }
        if !self.parameter.is_empty() {
            let parameter: Hasil<Vec<Value>> =
                self.parameter.iter().map(|p| p.ke_json()).collect();
            komponen["parameters"] = json!(parameter?);
        }
        Ok(komponen)
    }
}

/// Payload template message. `nama_template` harus template yang sudah
/// disetujui Meta (huruf kecil, angka, garis bawah), `kode_bahasa`
/// mis. "id" atau "en_US". Komponen boleh kosong untuk template tanpa
/// parameter.
pub fn buat_payload_template_whatsapp(
    tujuan: &str,
    nama_template: &str,
    kode_bahasa: &str,
    komponen: &[KomponenTemplate],
) -> Hasil<Value> {
    let nama = nama_template.trim();
    if nama.is_empty()
        || !nama
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!(
            "Nama template WhatsApp tidak valid: {nama_template:?} (huruf kecil, angka, garis bawah; harus template yang disetujui Meta)."
        ));
    }
    if kode_bahasa.trim().is_empty() {
        return Err("Kode bahasa template WhatsApp kosong, mis. \"id\".".into());
    }
    let mut template = json!({
        "name": nama,
        "language": { "code": kode_bahasa.trim() }
    });
    if !komponen.is_empty() {
        let daftar: Hasil<Vec<Value>> = komponen.iter().map(|k| k.ke_json()).collect();
        template["components"] = json!(daftar?);
    }
    Ok(json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "to": normalisasi_nomor_whatsapp(tujuan)?,
        "type": "template",
        "template": template
    }))
}

impl WhatsApp {
    /// Kirim template message (satu-satunya cara memulai percakapan di
    /// luar jendela 24 jam). Mengembalikan id pesan (wamid).
    pub fn kirim_template(
        &self,
        tujuan: &str,
        nama_template: &str,
        kode_bahasa: &str,
        komponen: &[KomponenTemplate],
    ) -> Hasil<String> {
        let payload = buat_payload_template_whatsapp(tujuan, nama_template, kode_bahasa, komponen)?;
        let req = self.permintaan("POST", &format!("/{}/messages", self.phone_number_id));
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        urai_kirim_whatsapp(&v)
    }
}

// ---------- Server webhook (daemon balas-otomatis) ----------

use crate::server_http::{
    jalankan_server_http, jalankan_server_http_pada, PermintaanHttp, ResponsHttp,
};
use crate::PenanganPesan;
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;

/// Verifikasi header X-Hub-Signature-256 Meta: "sha256=" + HMAC-SHA256
/// app secret atas badan mentah permintaan.
pub fn verifikasi_tanda_tangan_whatsapp(
    app_secret: &str,
    badan: &[u8],
    header_tanda_tangan: Option<&str>,
) -> Hasil<()> {
    if app_secret.is_empty() {
        return Err("App secret WhatsApp kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let header = header_tanda_tangan
        .ok_or_else(|| "Webhook WhatsApp tanpa header X-Hub-Signature-256.".to_string())?;
    let heks = header.strip_prefix("sha256=").ok_or_else(|| {
        "Header X-Hub-Signature-256 WhatsApp harus berawalan \"sha256=\".".to_string()
    })?;
    let diharapkan = crate::hmac_sha256_hex(app_secret.as_bytes(), badan);
    if crate::banding_konstan(heks.trim().to_ascii_lowercase().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan webhook WhatsApp tidak cocok; permintaan ditolak.".into())
    }
}

/// Konfigurasi server webhook WhatsApp. Token verifikasi dari
/// WHATSAPP_VERIFY_TOKEN, app secret (opsional tapi sangat dianjurkan)
/// dari WHATSAPP_APP_SECRET.
#[derive(Clone)]
pub struct KonfigWebhookWhatsApp {
    pub token_verifikasi: String,
    pub app_secret: Option<String>,
    /// Jalur yang dilayani, mis. "/webhook". Jalur lain dijawab 404.
    pub jalur: String,
}

impl fmt::Debug for KonfigWebhookWhatsApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KonfigWebhookWhatsApp")
            .field("token_verifikasi", &"***")
            .field(
                "app_secret",
                &self.app_secret.as_ref().map(|_| "***"),
            )
            .field("jalur", &self.jalur)
            .finish()
    }
}

impl KonfigWebhookWhatsApp {
    pub fn dari_env() -> Hasil<Self> {
        Ok(Self {
            token_verifikasi: env_wajib("WHATSAPP_VERIFY_TOKEN")?,
            app_secret: std::env::var("WHATSAPP_APP_SECRET")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            jalur: "/webhook".into(),
        })
    }
}

/// Tangani satu permintaan webhook WhatsApp (murni selain penangan dan
/// pengiriman balasan): GET verifikasi mengembalikan hub.challenge,
/// POST memverifikasi tanda tangan (bila app secret diatur), mengurai
/// pesan, menyerahkannya ke penangan, dan mengirim balasan lewat Cloud
/// API bila `pengirim_balasan` diberikan. Tanpa app secret, POST diterima
/// tanpa verifikasi tanda tangan — hanya aman di jaringan tepercaya.
pub fn tangani_permintaan_webhook_whatsapp(
    konfig: &KonfigWebhookWhatsApp,
    pengirim_balasan: Option<&WhatsApp>,
    permintaan: &PermintaanHttp,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.jalur != konfig.jalur {
        return ResponsHttp::teks(404, "jalur tidak dikenal");
    }
    match permintaan.metode.as_str() {
        "GET" => match urai_verifikasi_webhook_whatsapp(&permintaan.kueri, &konfig.token_verifikasi)
        {
            Ok(tantangan) => ResponsHttp::teks(200, tantangan),
            Err(pesan) => ResponsHttp::teks(403, pesan),
        },
        "POST" => {
            if let Some(secret) = &konfig.app_secret {
                if let Err(pesan) = verifikasi_tanda_tangan_whatsapp(
                    secret,
                    &permintaan.badan,
                    permintaan.header("x-hub-signature-256"),
                ) {
                    return ResponsHttp::teks(403, pesan);
                }
            }
            let v: Value = match serde_json::from_slice(&permintaan.badan) {
                Ok(v) => v,
                Err(e) => {
                    return ResponsHttp::teks(400, format!("Badan webhook WhatsApp bukan JSON: {e}"));
                }
            };
            let pesan_daftar = match urai_webhook_whatsapp(&v) {
                Ok(p) => p,
                Err(pesan) => return ResponsHttp::teks(400, pesan),
            };
            for pesan in &pesan_daftar {
                // Status mengetik selama agen memproses (butuh id pesan
                // masuk + kredensial pengirim); berhenti (drop) sebelum
                // balasan dikirim.
                let hasil_tangani = match pengirim_balasan {
                    Some(wa) if !pesan.id.is_empty() => {
                        let wa = wa.clone();
                        let message_id = pesan.id.clone();
                        let _mengetik = crate::mulai_mengetik(
                            "whatsapp",
                            std::time::Duration::from_secs(20),
                            move || wa.tandai_mengetik(&message_id),
                        );
                        penangan.tangani(pesan)
                    }
                    _ => penangan.tangani(pesan),
                };
                match hasil_tangani {
                    Ok(Some(balasan)) => {
                        if let Some(wa) = pengirim_balasan {
                            if let Err(e) = wa.kirim(&pesan.chat_id, &balasan) {
                                return ResponsHttp::teks(500, e);
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => return ResponsHttp::teks(500, e),
                }
            }
            // Meta mengharapkan 200 cepat; isi bebas.
            ResponsHttp::teks(200, "EVENT_RECEIVED")
        }
        lain => ResponsHttp::teks(405, format!("metode {lain} tidak didukung webhook WhatsApp")),
    }
}

/// Jalankan server webhook WhatsApp pada `alamat` (HTTP polos; Meta
/// mewajibkan HTTPS, jadi taruh di belakang reverse proxy/tunnel TLS).
pub fn jalankan_server_webhook_whatsapp(
    alamat: &str,
    konfig: KonfigWebhookWhatsApp,
    pengirim_balasan: Option<WhatsApp>,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    penangan: &mut dyn PenanganPesan,
) -> Hasil<usize> {
    let penangan = penangan;
    jalankan_server_http(alamat, berhenti, maks_permintaan, move |permintaan| {
        tangani_permintaan_webhook_whatsapp(
            &konfig,
            pengirim_balasan.as_ref(),
            permintaan,
            &mut *penangan,
        )
    })
}

/// Sama, tapi memakai listener yang sudah terikat (port 0 untuk pengujian).
pub fn jalankan_server_webhook_whatsapp_pada(
    pendengar: TcpListener,
    konfig: KonfigWebhookWhatsApp,
    pengirim_balasan: Option<WhatsApp>,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    penangan: &mut dyn PenanganPesan,
) -> Hasil<usize> {
    let penangan = penangan;
    jalankan_server_http_pada(pendengar, berhenti, maks_permintaan, move |permintaan| {
        tangani_permintaan_webhook_whatsapp(
            &konfig,
            pengirim_balasan.as_ref(),
            permintaan,
            &mut *penangan,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisasi_nomor() {
        assert_eq!(
            normalisasi_nomor_whatsapp("+62 812-3456-7890").unwrap(),
            "6281234567890"
        );
        assert_eq!(
            normalisasi_nomor_whatsapp("6281234567890").unwrap(),
            "6281234567890"
        );
        assert!(normalisasi_nomor_whatsapp("081234567890").is_err());
        assert!(normalisasi_nomor_whatsapp("halo").is_err());
        assert!(normalisasi_nomor_whatsapp("123").is_err());
    }

    #[test]
    fn payload_kirim() {
        let p = buat_payload_kirim_whatsapp("+62 812-3456-7890", "halo").unwrap();
        assert_eq!(
            p,
            json!({
                "messaging_product": "whatsapp",
                "recipient_type": "individual",
                "to": "6281234567890",
                "type": "text",
                "text": { "body": "halo" }
            })
        );
        assert!(buat_payload_kirim_whatsapp("6281234567890", " ").is_err());
        assert!(buat_payload_kirim_whatsapp("6281234567890", &"a".repeat(4097)).is_err());
    }

    #[test]
    fn urai_kirim_info_dan_galat() {
        let v = json!({"messaging_product": "whatsapp",
            "contacts": [{"input": "6281234567890", "wa_id": "6281234567890"}],
            "messages": [{"id": "wamid.ABC"}]});
        assert_eq!(urai_kirim_whatsapp(&v).unwrap(), "wamid.ABC");
        let v = json!({"verified_name": "MonClaw", "display_phone_number": "+62 812-0000",
            "quality_rating": "GREEN", "id": "123456"});
        assert_eq!(urai_info_whatsapp(&v).unwrap(), "MonClaw (+62 812-0000)");
        let galat = json!({"error": {"message": "Invalid OAuth access token",
            "type": "OAuthException", "code": 190, "error_subcode": 463}});
        let e = urai_kirim_whatsapp(&galat).unwrap_err();
        assert!(e.contains("Invalid OAuth") && e.contains("190"), "{e}");
        assert!(urai_kirim_whatsapp(&json!({"messages": []})).is_err());
    }

    #[test]
    fn verifikasi_webhook() {
        let kueri = "hub.mode=subscribe&hub.verify_token=tokenku&hub.challenge=1158201444";
        assert_eq!(urai_verifikasi_webhook_whatsapp(kueri, "tokenku").unwrap(), "1158201444");
        // Nilai ter-encode persen dan tanda tanya awalan ikut ditangani.
        let kueri = "?hub.mode=subscribe&hub.verify_token=token%20ku&hub.challenge=abc%2B123";
        assert_eq!(urai_verifikasi_webhook_whatsapp(kueri, "token ku").unwrap(), "abc+123");
        assert!(urai_verifikasi_webhook_whatsapp(kueri, "salah").is_err());
        assert!(urai_verifikasi_webhook_whatsapp(
            "hub.mode=unsubscribe&hub.verify_token=tokenku&hub.challenge=1",
            "tokenku"
        )
        .is_err());
        assert!(urai_verifikasi_webhook_whatsapp("hub.mode=subscribe", "tokenku").is_err());
        assert!(verifikasi_webhook_whatsapp(
            Some("subscribe"),
            Some("tokenku"),
            Some("42"),
            ""
        )
        .is_err());
    }

    #[test]
    fn urai_webhook_pesan_masuk() {
        let v = json!({
            "object": "whatsapp_business_account",
            "entry": [{
                "id": "WABA_ID",
                "changes": [{
                    "field": "messages",
                    "value": {
                        "messaging_product": "whatsapp",
                        "metadata": {"display_phone_number": "628120000",
                                     "phone_number_id": "123456"},
                        "contacts": [{"profile": {"name": "Emman"},
                                      "wa_id": "6281234567890"}],
                        "messages": [
                            {"from": "6281234567890", "id": "wamid.1",
                             "timestamp": "1700000000", "type": "text",
                             "text": {"body": "halo mon"}},
                            {"from": "6281234567890", "id": "wamid.2",
                             "type": "image", "image": {"id": "media1"}}
                        ]
                    }
                }, {
                    "field": "messages",
                    "value": {
                        "messaging_product": "whatsapp",
                        "statuses": [{"id": "wamid.0", "status": "delivered",
                                      "recipient_id": "6281234567890"}]
                    }
                }]
            }]
        });
        let pesan = urai_webhook_whatsapp(&v).unwrap();
        assert_eq!(pesan.len(), 2);
        assert_eq!(
            pesan[0],
            PesanMasuk {
                kanal: "whatsapp".into(),
                pengirim: "Emman".into(),
                chat_id: "6281234567890".into(),
                teks: "halo mon".into(),
                id: "wamid.1".into(),
                lampiran: Vec::new(),
            }
        );
        assert_eq!(pesan[1].teks, "");
        assert_eq!(pesan[1].lampiran.len(), 1);
        assert_eq!(pesan[1].lampiran[0].jenis, "image");
        assert_eq!(pesan[1].lampiran[0].id.as_deref(), Some("media1"));
        assert!(urai_webhook_whatsapp(&json!({"object": "lain"})).is_err());
        assert!(urai_webhook_whatsapp(&json!({"entry": []})).unwrap().is_empty());
    }

    #[test]
    fn urai_webhook_media_caption_dan_voice() {
        let buat = |pesan: Value| {
            json!({"entry": [{"changes": [{"value": {
                "contacts": [{"profile": {"name": "Emman"}, "wa_id": "6281234567890"}],
                "messages": [pesan]
            }}]}]})
        };
        let v = buat(json!({"from": "6281234567890", "id": "wamid.2", "type": "image",
            "image": {"id": "media-img", "mime_type": "image/jpeg", "caption": "foto ku", "sha256": "abc"}}));
        let pesan = urai_webhook_whatsapp(&v).unwrap();
        assert_eq!(pesan[0].teks, "foto ku");
        assert_eq!(pesan[0].lampiran[0].jenis, "image");
        assert_eq!(pesan[0].lampiran[0].id.as_deref(), Some("media-img"));
        assert_eq!(pesan[0].lampiran[0].mime.as_deref(), Some("image/jpeg"));
        assert_eq!(pesan[0].lampiran[0].caption.as_deref(), Some("foto ku"));

        let v = buat(json!({"from": "6281234567890", "id": "wamid.3", "type": "audio",
            "audio": {"id": "media-vn", "mime_type": "audio/ogg; codecs=opus", "voice": true}}));
        let pesan = urai_webhook_whatsapp(&v).unwrap();
        assert_eq!(pesan[0].lampiran[0].jenis, "voice");

        let v = buat(json!({"from": "6281234567890", "id": "wamid.4", "type": "document",
            "document": {"id": "media-dok", "mime_type": "application/pdf",
                         "filename": "laporan.pdf", "caption": "laporannya"}}));
        let pesan = urai_webhook_whatsapp(&v).unwrap();
        assert_eq!(pesan[0].lampiran[0].jenis, "document");
        assert_eq!(pesan[0].lampiran[0].nama_berkas.as_deref(), Some("laporan.pdf"));
        assert_eq!(pesan[0].teks, "laporannya");

        let v = buat(json!({"from": "6281234567890", "id": "wamid.5", "type": "video",
            "video": {"id": "media-vid", "mime_type": "video/mp4", "caption": "klip"}}));
        let pesan = urai_webhook_whatsapp(&v).unwrap();
        assert_eq!(pesan[0].lampiran[0].jenis, "video");

        // Stiker/reaksi masuk tetap dilewati.
        let v = buat(json!({"from": "6281234567890", "id": "wamid.6", "type": "sticker",
            "sticker": {"id": "media-stiker", "mime_type": "image/webp"}}));
        assert!(urai_webhook_whatsapp(&v).unwrap().is_empty());
    }

    #[test]
    fn payload_media_unggah_dan_reaksi() {
        assert_eq!(jenis_pesan_media_whatsapp("image/png"), "image");
        assert_eq!(jenis_pesan_media_whatsapp("image/gif"), "document");
        assert_eq!(jenis_pesan_media_whatsapp("audio/ogg"), "audio");
        assert_eq!(jenis_pesan_media_whatsapp("audio/wav"), "document");
        assert_eq!(jenis_pesan_media_whatsapp("video/mp4"), "video");
        assert_eq!(jenis_pesan_media_whatsapp("application/pdf"), "document");

        let (ct, badan) = buat_multipart_unggah_whatsapp("foto.png", "image/png", b"PNGDATA", "BATAS");
        assert!(ct.contains("boundary=BATAS"));
        let teks = String::from_utf8(badan).unwrap();
        assert!(teks.contains("name=\"messaging_product\"\r\n\r\nwhatsapp\r\n"), "{teks}");
        assert!(teks.contains("name=\"type\"\r\n\r\nimage/png\r\n"), "{teks}");
        assert!(teks.contains("name=\"file\"; filename=\"foto.png\""), "{teks}");
        assert!(teks.contains("PNGDATA"), "{teks}");
        assert_eq!(urai_unggah_media_whatsapp(&json!({"id": "media-9"})).unwrap(), "media-9");
        assert!(urai_unggah_media_whatsapp(&json!({})).is_err());

        let p = buat_payload_media_whatsapp(
            "+62 812-3456-7890", "media-9", "foto.png", "image/png", Some("halo"),
        )
        .unwrap();
        assert_eq!(p["type"], "image");
        assert_eq!(p["to"], "6281234567890");
        assert_eq!(p["image"], json!({"id": "media-9", "caption": "halo"}));
        let p = buat_payload_media_whatsapp(
            "6281234567890", "media-9", "laporan.pdf", "application/pdf", None,
        )
        .unwrap();
        assert_eq!(p["type"], "document");
        assert_eq!(p["document"], json!({"id": "media-9", "filename": "laporan.pdf"}));
        // Audio bercaption + caption kepanjangan ditolak jujur.
        assert!(buat_payload_media_whatsapp(
            "6281234567890", "m", "suara.ogg", "audio/ogg", Some("cap")
        )
        .is_err());
        assert!(buat_payload_media_whatsapp(
            "6281234567890", "m", "f.png", "image/png", Some(&"a".repeat(1025))
        )
        .is_err());

        let p = buat_payload_reaksi_whatsapp("6281234567890", "wamid.1", "👍").unwrap();
        assert_eq!(p["type"], "reaction");
        assert_eq!(p["reaction"], json!({"message_id": "wamid.1", "emoji": "👍"}));
        assert_eq!(
            buat_payload_reaksi_whatsapp("6281234567890", "wamid.1", "").unwrap()["reaction"]["emoji"],
            "",
            "emoji kosong mencabut reaksi"
        );
        assert!(buat_payload_reaksi_whatsapp("6281234567890", " ", "👍").is_err());
    }

    #[test]
    fn kirim_media_unggah_lalu_kirim_dan_reaksi_lewat_mock() {
        let (base, pegangan) = crate::server_mock(3, |permintaan| {
            if permintaan.contains("/123456/media") {
                (200, r#"{"id":"media-77"}"#.to_string())
            } else if permintaan.contains("/123456/messages") {
                (200, r#"{"messages":[{"id":"wamid.M1"}]}"#.to_string())
            } else {
                (404, r#"{"error":{"message":"tidak dikenal","code":100}}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-wa-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let berkas = dir.join("foto.png");
        std::fs::write(&berkas, b"PNGDATA").unwrap();
        let wa = WhatsApp::baru("token-uji", "123456").unwrap().dengan_base_url(base);
        assert_eq!(
            wa.kirim_media("6281234567890", &berkas, Some("caption ku")).unwrap(),
            "wamid.M1"
        );
        wa.reaksi("6281234567890", "wamid.M1", "🔥").unwrap();
        // Sunting/hapus: Cloud API tidak mendukung, galat jujur tanpa jaringan.
        assert!(wa.sunting("6281234567890", "wamid.M1", "baru").unwrap_err().contains("tidak mendukung"));
        assert!(wa.hapus("6281234567890", "wamid.M1").unwrap_err().contains("tidak mendukung"));
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 3);
        // 1) Unggah multipart dulu.
        assert!(permintaan[0].contains("POST /123456/media"), "{}", permintaan[0]);
        assert!(permintaan[0].contains("multipart/form-data; boundary="), "{}", permintaan[0]);
        assert!(permintaan[0].contains("PNGDATA"), "{}", permintaan[0]);
        // 2) Lalu kirim pesan image merujuk media id hasil unggah.
        assert!(permintaan[1].contains("POST /123456/messages"), "{}", permintaan[1]);
        assert!(permintaan[1].contains(r#""type":"image""#), "{}", permintaan[1]);
        assert!(permintaan[1].contains(r#""id":"media-77""#), "{}", permintaan[1]);
        assert!(permintaan[1].contains("caption ku"), "{}", permintaan[1]);
        // 3) Reaksi.
        assert!(permintaan[2].contains(r#""type":"reaction""#), "{}", permintaan[2]);
        assert!(permintaan[2].contains("🔥"), "{}", permintaan[2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn konstruksi_dan_debug_tersamar() {
        assert!(WhatsApp::baru("", "123456").is_err());
        assert!(WhatsApp::baru("token", "bukan-angka").is_err());
        let w = WhatsApp::baru("rahasia123", "123456").unwrap();
        assert!(!format!("{w:?}").contains("rahasia123"));
        assert_eq!(w.nama(), "whatsapp");
        assert_eq!(w.phone_number_id(), "123456");
        // Nomor tujuan tidak valid ditolak sebelum jaringan disentuh.
        assert!(w.kirim("081234567890", "halo").is_err());
    }
    #[test]
    fn payload_template_dengan_komponen() {
        let p = buat_payload_template_whatsapp(
            "+62 812-3456-7890",
            "pengingat_jadwal",
            "id",
            &[
                KomponenTemplate::header(vec![ParameterTemplate::Gambar {
                    tautan: "https://contoh.id/gambar.jpg".into(),
                }]),
                KomponenTemplate::body(vec![
                    ParameterTemplate::Teks("Emman".into()),
                    ParameterTemplate::MataUang {
                        kode: "idr".into(),
                        jumlah_milli: 50_000_000,
                        teks_fallback: "Rp50.000".into(),
                    },
                    ParameterTemplate::TanggalWaktu {
                        teks_fallback: "23 Desember 2026".into(),
                    },
                ]),
                KomponenTemplate::tombol(
                    "quick_reply",
                    0,
                    vec![ParameterTemplate::Payload("setuju".into())],
                ),
            ],
        )
        .unwrap();
        assert_eq!(p["type"], "template");
        assert_eq!(p["to"], "6281234567890");
        assert_eq!(p["template"]["name"], "pengingat_jadwal");
        assert_eq!(p["template"]["language"]["code"], "id");
        let komponen = p["template"]["components"].as_array().unwrap();
        assert_eq!(komponen[0]["type"], "header");
        assert_eq!(komponen[0]["parameters"][0]["image"]["link"], "https://contoh.id/gambar.jpg");
        assert_eq!(komponen[1]["parameters"][0], json!({"type": "text", "text": "Emman"}));
        assert_eq!(komponen[1]["parameters"][1]["currency"]["code"], "IDR");
        assert_eq!(komponen[1]["parameters"][1]["currency"]["amount_1000"], 50_000_000);
        assert_eq!(komponen[2]["sub_type"], "quick_reply");
        assert_eq!(komponen[2]["index"], "0");
        assert_eq!(komponen[2]["parameters"][0]["payload"], "setuju");
        // Tanpa komponen: kunci components tidak dikirim.
        let p = buat_payload_template_whatsapp("6281234567890", "halo_dunia", "en_US", &[]).unwrap();
        assert!(p["template"].get("components").is_none());
        // Validasi.
        assert!(buat_payload_template_whatsapp("6281234567890", "Nama Salah", "id", &[]).is_err());
        assert!(buat_payload_template_whatsapp("6281234567890", "ok", " ", &[]).is_err());
        assert!(buat_payload_template_whatsapp(
            "6281234567890",
            "ok",
            "id",
            &[KomponenTemplate::body(vec![ParameterTemplate::Teks(" ".into())])]
        )
        .is_err());
        assert!(buat_payload_template_whatsapp(
            "6281234567890",
            "ok",
            "id",
            &[KomponenTemplate::tombol("aneh", 0, vec![])]
        )
        .is_err());
    }

    #[test]
    fn kirim_template_lewat_mock() {
        let (base, pegangan) = crate::server_mock(1, |_| {
            (200, r#"{"messages":[{"id":"wamid.T1"}]}"#.to_string())
        });
        let wa = WhatsApp::baru("token-uji", "123456").unwrap().dengan_base_url(base);
        let id = wa
            .kirim_template(
                "6281234567890",
                "pengingat",
                "id",
                &[KomponenTemplate::body(vec![ParameterTemplate::Teks("Emman".into())])],
            )
            .unwrap();
        assert_eq!(id, "wamid.T1");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/123456/messages"), "{}", permintaan[0]);
        assert!(permintaan[0].contains(r#""type":"template""#), "{}", permintaan[0]);
        assert!(permintaan[0].contains("Bearer token-uji"), "{}", permintaan[0]);
    }

    #[test]
    fn tanda_tangan_webhook_hmac() {
        let badan = br#"{"entry":[]}"#;
        let tanda = format!("sha256={}", crate::hmac_sha256_hex(b"app-secret", badan));
        assert!(verifikasi_tanda_tangan_whatsapp("app-secret", badan, Some(&tanda)).is_ok());
        assert!(verifikasi_tanda_tangan_whatsapp("salah", badan, Some(&tanda)).is_err());
        assert!(verifikasi_tanda_tangan_whatsapp("app-secret", b"diubah", Some(&tanda)).is_err());
        assert!(verifikasi_tanda_tangan_whatsapp("app-secret", badan, None).is_err());
        assert!(verifikasi_tanda_tangan_whatsapp("app-secret", badan, Some("abc")).is_err());
    }

#[test]
    fn payload_mengetik_dan_webhook_mengetik_sebelum_balas() {
        let p = buat_payload_mengetik_whatsapp("wamid.1").unwrap();
        assert_eq!(
            p,
            json!({
                "messaging_product": "whatsapp",
                "status": "read",
                "message_id": "wamid.1",
                "typing_indicator": { "type": "text" }
            })
        );
        assert!(buat_payload_mengetik_whatsapp("  ").is_err());

        // Webhook POST dengan pengirim balasan: typing indicator dulu,
        // baru balasan teks.
        let (base, pegangan) = crate::server_mock(2, |_| {
            (200, r#"{"messages":[{"id":"wamid.2"}]}"#.to_string())
        });
        let wa = WhatsApp::baru("token-uji", "123456").unwrap().dengan_base_url(base);
        let konfig = KonfigWebhookWhatsApp {
            token_verifikasi: "tokenku".into(),
            app_secret: None,
            jalur: "/webhook".into(),
        };
        let badan = r#"{"entry":[{"changes":[{"value":{"messages":[{"from":"6281234567890","id":"wamid.1","type":"text","text":{"body":"halo mon"}}]}}]}]}"#;
        let permintaan = crate::server_http::PermintaanHttp {
            metode: "POST".into(),
            jalur: "/webhook".into(),
            kueri: String::new(),
            header: vec![],
            badan: badan.as_bytes().to_vec(),
        };
        let mut penangan = |_: &PesanMasuk| Ok(Some("halo juga".to_string()));
        let respons = tangani_permintaan_webhook_whatsapp(
            &konfig,
            Some(&wa),
            &permintaan,
            &mut penangan,
        );
        assert_eq!(respons.status, 200);
        let terkirim = pegangan.join().unwrap();
        assert!(terkirim[0].contains(r#""typing_indicator""#), "{}", terkirim[0]);
        assert!(terkirim[0].contains(r#""message_id":"wamid.1""#), "{}", terkirim[0]);
        assert!(terkirim[1].contains("halo juga"), "{}", terkirim[1]);
    }

    #[test]
    fn server_webhook_get_post_dan_tanda_tangan_salah() {
        use crate::server_http::kirim_http_polos;
        use std::sync::atomic::AtomicBool;
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap().to_string();
        let konfig = KonfigWebhookWhatsApp {
            token_verifikasi: "tokenku".into(),
            app_secret: Some("app-secret".into()),
            jalur: "/webhook".into(),
        };
        let berhenti = AtomicBool::new(false);
        let utas = std::thread::spawn(move || {
            let mut diterima: Vec<String> = Vec::new();
            let hasil = {
                let mut penangan = |p: &PesanMasuk| {
                    diterima.push(p.teks.clone());
                    Ok(None)
                };
                jalankan_server_webhook_whatsapp_pada(
                    pendengar,
                    konfig,
                    None,
                    &berhenti,
                    Some(3),
                    &mut penangan,
                )
            };
            (hasil, diterima)
        });
        // GET verifikasi Meta.
        let r = kirim_http_polos(
            &alamat,
            &format!("GET /webhook?hub.mode=subscribe&hub.verify_token={}&hub.challenge=tantangan-42 HTTP/1.1\r\nHost: x\r\n\r\n", "tokenku"),
        )
        .unwrap();
        assert!(r.contains("200 OK") && r.ends_with("tantangan-42"), "{r}");
        // POST bertanda tangan benar.
        let badan = r#"{"entry":[{"changes":[{"value":{"contacts":[{"profile":{"name":"Emman"},"wa_id":"6281234567890"}],"messages":[{"from":"6281234567890","id":"wamid.1","type":"text","text":{"body":"halo mon"}}]}}]}]}"#;
        let tanda = crate::hmac_sha256_hex(b"app-secret", badan.as_bytes());
        let r = kirim_http_polos(
            &alamat,
            &format!(
                "POST /webhook HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nX-Hub-Signature-256: sha256={tanda}\r\nContent-Length: {}\r\n\r\n{badan}",
                badan.len()
            ),
        )
        .unwrap();
        assert!(r.contains("200 OK") && r.ends_with("EVENT_RECEIVED"), "{r}");
        // POST tanda tangan salah ditolak 403 dan tidak sampai penangan.
        let r = kirim_http_polos(
            &alamat,
            &format!(
                "POST /webhook HTTP/1.1\r\nHost: x\r\nX-Hub-Signature-256: sha256=0000\r\nContent-Length: {}\r\n\r\n{badan}",
                badan.len()
            ),
        )
        .unwrap();
        assert!(r.contains("403"), "{r}");
        let (hasil, diterima) = utas.join().unwrap();
        assert_eq!(hasil.unwrap(), 3);
        assert_eq!(diterima, ["halo mon"]);
    }

}
