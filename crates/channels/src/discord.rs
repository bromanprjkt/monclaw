//! Kanal Discord lewat REST API v10 (https://discord.com/api/v10).
//! Token dari variabel DISCORD_BOT_TOKEN. Catatan jujur: membaca pesan
//! lewat REST butuh izin Read Message History dan intent Message Content
//! untuk isi pesan di server; tanpa itu `content` bisa kosong.

use crate::{
    agen, baca_berkas_media, boundary_multipart, buat_multipart, env_opsional, env_wajib,
    id_ke_string, pastikan_id_numerik, pastikan_teks, pastikan_token, persen_encode,
    tangani_respons, tangani_respons_kosong, Kanal, Lampiran, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Discord";
const BATAS_TEKS: usize = 2000;

#[derive(Clone)]
pub struct Discord {
    token: String,
    base_url: String,
}

impl fmt::Debug for Discord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Discord")
            .field("token", &"***")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Discord {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            base_url: "https://discord.com/api/v10".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let d = Self::baru(env_wajib("DISCORD_BOT_TOKEN")?)?;
        // Override untuk mock pengujian lokal.
        Ok(match env_opsional("DISCORD_API_BASE_URL") {
            Some(base) => d.dengan_base_url(base),
            None => d,
        })
    }

    /// Ganti base URL (mis. untuk pengujian lokal). Tanpa garis miring akhir.
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn permintaan(&self, metode: &str, jalur: &str) -> ureq::Request {
        let url = format!("{}{}", self.base_url, jalur);
        let req = match metode {
            "POST" => agen(&url).post(&url),
            "PUT" => agen(&url).put(&url),
            "PATCH" => agen(&url).patch(&url),
            "DELETE" => agen(&url).delete(&url),
            _ => agen(&url).get(&url),
        };
        req.set("Authorization", &format!("Bot {}", self.token))
            .set("User-Agent", "DiscordBot (monclaw, 0.1.0)")
    }

    /// Ambil pesan terakhir di satu channel (maks 100), urut lama ke baru.
    /// Pesan dari bot lain dan pesan tanpa teks dilewati.
    pub fn ambil_pesan(&self, channel_id: &str, batas: u32) -> Hasil<Vec<PesanMasuk>> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", channel_id)?;
        let batas = batas.clamp(1, 100);
        let req = self
            .permintaan("GET", &format!("/channels/{channel_id}/messages"))
            .query("limit", &batas.to_string());
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        urai_pesan_discord(&v)
    }
    /// Tampilkan status "sedang mengetik" di channel (POST
    /// /channels/{id}/typing). Discord menampilkannya ~10 detik atau
    /// sampai pesan berikutnya terkirim; panggil ulang berkala selama
    /// agen masih memproses (lihat `mulai_mengetik`). Respons suksesnya
    /// 204 tanpa badan, jadi tidak lewat `tangani_respons` (JSON).
    pub fn kirim_mengetik(&self, channel_id: &str) -> Hasil<()> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", channel_id)?;
        let req = self.permintaan("POST", &format!("/channels/{channel_id}/typing"));
        match req.call() {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(kode, resp)) => Err(crate::galat_status(
                LAYANAN,
                kode,
                &resp.into_string().unwrap_or_default(),
                Some(&self.token),
            )),
            Err(lain) => Err(format!(
                "{LAYANAN} gagal dihubungi: {}",
                crate::samarkan(&lain.to_string(), Some(&self.token))
            )),
        }
    }

    /// Daftarkan slash command global bot (PUT
    /// /applications/{id}/commands, bulk overwrite dari registry
    /// bersama) supaya `/start`, `/help`, dst. muncul di menu `/`
    /// Discord. Id aplikasi = id pengguna bot dari /users/@me.
    /// Catatan: perintah global bisa butuh sampai ~1 jam menyebar ke
    /// semua server. Kegagalan hanya dicatat pemanggil.
    pub fn daftar_perintah_slash(&self) -> Hasil<()> {
        let req = self.permintaan("GET", "/users/@me");
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        periksa_galat_discord(&v)?;
        let app_id = v
            .get("id")
            .and_then(id_ke_string)
            .ok_or_else(|| "Respons Discord /users/@me tanpa id aplikasi.".to_string())?;
        let req = self.permintaan("PUT", &format!("/applications/{app_id}/commands"));
        let v = tangani_respons(
            LAYANAN,
            req.send_json(buat_payload_perintah_discord()),
            Some(&self.token),
        )?;
        periksa_galat_discord(&v)
    }

    /// Balas interaksi slash command (POST
    /// /interactions/{id}/{token}/callback, type 4 = pesan langsung).
    /// Harus terkirim <3 detik sejak interaksi diterima; perintah bot
    /// tidak memanggil LLM jadi cukup cepat. `sembunyi` = ephemeral,
    /// hanya terlihat pemanggil perintah.
    pub fn balas_interaksi(
        &self,
        interaksi_id: &str,
        token_interaksi: &str,
        teks: &str,
        sembunyi: bool,
    ) -> Hasil<()> {
        let payload = buat_payload_callback_interaksi(teks, sembunyi);
        let req = self.permintaan(
            "POST",
            &format!("/interactions/{interaksi_id}/{token_interaksi}/callback"),
        );
        match req.send_json(payload) {
            // Suksesnya 204 tanpa badan.
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(kode, resp)) => Err(crate::galat_status(
                LAYANAN,
                kode,
                &resp.into_string().unwrap_or_default(),
                Some(&self.token),
            )),
            Err(lain) => Err(format!(
                "{LAYANAN} gagal dihubungi: {}",
                crate::samarkan(&lain.to_string(), Some(&self.token))
            )),
        }
    }

}

impl Kanal for Discord {
    fn nama(&self) -> &str {
        "discord"
    }

    /// `tujuan` adalah channel_id (angka snowflake).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", tujuan)?;
        if teks.trim().is_empty() {
            return Err("Teks untuk Discord kosong, tidak ada yang dikirim.".into());
        }
        // Markdown diteruskan apa adanya (Discord merender **tebal**
        // sendiri); balasan >2000 karakter dipecah berurutan tanpa
        // memutus penanda tebal/pagar kode.
        let potongan = crate::format::potong_markdown_discord(
            &crate::format::markdown_discord(teks),
            BATAS_TEKS,
        );
        let mut id_terakhir = String::new();
        for (i, bagian) in potongan.iter().enumerate() {
            let payload = buat_payload_kirim_discord(bagian)?;
            let req = self.permintaan("POST", &format!("/channels/{channel_id}/messages"));
            let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))
                .map_err(|e| {
                    if potongan.len() > 1 {
                        format!("{e} (gagal di potongan {}/{})", i + 1, potongan.len())
                    } else {
                        e
                    }
                })?;
            id_terakhir = urai_kirim_discord(&v)?;
        }
        Ok(id_terakhir)
    }

    fn uji(&self) -> Hasil<String> {
        let req = self.permintaan("GET", "/users/@me");
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        urai_pengguna_discord(&v)
    }

    /// Kirim berkas lokal sebagai attachment (multipart `files[0]` +
    /// `payload_json` berisi content=caption). Batas ukuran Discord
    /// bergantung boost server (bawaan 25 MB); penolakan diteruskan.
    fn kirim_media(
        &self,
        tujuan: &str,
        path: &std::path::Path,
        caption: Option<&str>,
    ) -> Hasil<String> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", tujuan)?;
        let (nama, isi, mime) = baca_berkas_media(LAYANAN, path)?;
        let (content_type, badan) =
            buat_multipart_media_discord(caption, &nama, mime, &isi, &boundary_multipart())?;
        let req = self
            .permintaan("POST", &format!("/channels/{channel_id}/messages"))
            .set("Content-Type", &content_type);
        let v = tangani_respons(LAYANAN, req.send_bytes(&badan), Some(&self.token))?;
        urai_kirim_discord(&v)
    }

    /// PUT reaksi emoji bot; emoji kosong = DELETE reaksi bot sendiri.
    fn reaksi(&self, tujuan: &str, id_pesan: &str, emoji: &str) -> Hasil<()> {
        if emoji.trim().is_empty() {
            // Tanpa emoji tidak tahu reaksi mana yang dicabut; Discord
            // menghapus per-emoji, jadi ini galat jujur, bukan diam.
            return Err(
                "Emoji reaksi Discord kosong; sebutkan emoji yang mau dicabut/diberi.".into(),
            );
        }
        let jalur = jalur_reaksi_discord(tujuan, id_pesan, emoji)?;
        let req = self.permintaan("PUT", &jalur);
        tangani_respons_kosong(LAYANAN, req.call(), Some(&self.token))
    }

    /// PATCH isi pesan sendiri.
    fn sunting(&self, tujuan: &str, id_pesan: &str, teks_baru: &str) -> Hasil<()> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", tujuan)?;
        let message_id = pastikan_id_numerik(LAYANAN, "Message id", id_pesan)?;
        let payload = buat_payload_sunting_discord(teks_baru)?;
        let req = self.permintaan(
            "PATCH",
            &format!("/channels/{channel_id}/messages/{message_id}"),
        );
        let v = tangani_respons(LAYANAN, req.send_json(payload), Some(&self.token))?;
        periksa_galat_discord(&v)
    }

    /// DELETE pesan (sendiri, atau pesan orang lain bila bot punya
    /// izin Manage Messages; penolakan diteruskan jujur).
    fn hapus(&self, tujuan: &str, id_pesan: &str) -> Hasil<()> {
        let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", tujuan)?;
        let message_id = pastikan_id_numerik(LAYANAN, "Message id", id_pesan)?;
        let req = self.permintaan(
            "DELETE",
            &format!("/channels/{channel_id}/messages/{message_id}"),
        );
        tangani_respons_kosong(LAYANAN, req.call(), Some(&self.token))
    }
}

impl Discord {
    /// Cabut reaksi emoji bot sendiri dari satu pesan (DELETE
    /// .../reactions/{emoji}/@me). Terpisah dari `reaksi` trait
    /// karena Discord mencabut per-emoji, bukan semua sekaligus.
    pub fn cabut_reaksi(&self, tujuan: &str, id_pesan: &str, emoji: &str) -> Hasil<()> {
        if emoji.trim().is_empty() {
            return Err("Emoji reaksi Discord kosong; sebutkan emoji yang mau dicabut.".into());
        }
        let jalur = jalur_reaksi_discord(tujuan, id_pesan, emoji)?;
        let req = self.permintaan("DELETE", &jalur);
        tangani_respons_kosong(LAYANAN, req.call(), Some(&self.token))
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

/// Payload Discord: markdown diteruskan apa adanya (passthrough),
/// Discord yang merender `**tebal**` dan kawan-kawannya.
pub fn buat_payload_kirim_discord(teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!({ "content": crate::format::markdown_discord(teks) }))
}

/// Badan multipart kirim berkas Discord (murni): `payload_json`
/// (content=caption + deklarasi attachment id 0) dan `files[0]`.
/// Caption maks 2000 karakter seperti pesan teks Discord.
pub fn buat_multipart_media_discord(
    caption: Option<&str>,
    nama_berkas: &str,
    mime: &str,
    isi: &[u8],
    boundary: &str,
) -> Hasil<(String, Vec<u8>)> {
    if let Some(c) = caption {
        if c.chars().count() > BATAS_TEKS {
            return Err(format!(
                "Caption media Discord terlalu panjang: {} karakter, batasnya {BATAS_TEKS}.",
                c.chars().count()
            ));
        }
    }
    let mut payload = json!({
        "attachments": [{ "id": 0, "filename": nama_berkas }],
    });
    if let Some(c) = caption.filter(|c| !c.is_empty()) {
        payload["content"] = json!(c);
    }
    let payload_json = payload.to_string();
    Ok(buat_multipart(
        boundary,
        &[("payload_json", &payload_json)],
        "files[0]",
        nama_berkas,
        mime,
        isi,
    ))
}

/// Jalur reaksi Discord: emoji di-persen-encode sebagai satu segmen
/// (emoji kustom memakai bentuk "nama:id").
pub fn jalur_reaksi_discord(channel_id: &str, message_id: &str, emoji: &str) -> Hasil<String> {
    let channel_id = pastikan_id_numerik(LAYANAN, "Channel id", channel_id)?;
    let message_id = pastikan_id_numerik(LAYANAN, "Message id", message_id)?;
    let emoji = emoji.trim();
    if emoji.is_empty() {
        return Err("Emoji reaksi Discord kosong.".into());
    }
    Ok(format!(
        "/channels/{channel_id}/messages/{message_id}/reactions/{}/@me",
        persen_encode(emoji)
    ))
}

/// Payload PATCH sunting pesan Discord (markdown passthrough).
pub fn buat_payload_sunting_discord(teks_baru: &str) -> Hasil<Value> {
    buat_payload_kirim_discord(teks_baru)
}

/// Lampiran dari field `attachments` pesan Discord: id, url unduh,
/// filename, content_type, size, description sebagai caption.
pub fn lampiran_discord(pesan: &Value) -> Vec<Lampiran> {
    let Some(daftar) = pesan.get("attachments").and_then(|a| a.as_array()) else {
        return Vec::new();
    };
    daftar
        .iter()
        .map(|a| {
            let mime = a
                .get("content_type")
                .and_then(|x| x.as_str())
                .map(|m| m.to_string());
            let jenis = match mime.as_deref() {
                Some(m) if m.starts_with("image/") => "image",
                Some(m) if m.starts_with("audio/") => "audio",
                Some(m) if m.starts_with("video/") => "video",
                _ => "file",
            };
            Lampiran {
                jenis: jenis.to_string(),
                id: a.get("id").and_then(id_ke_string),
                url: a.get("url").and_then(|x| x.as_str()).map(|u| u.to_string()),
                nama_berkas: a
                    .get("filename")
                    .and_then(|x| x.as_str())
                    .map(|n| n.to_string()),
                mime,
                ukuran: a.get("size").and_then(|x| x.as_u64()),
                caption: a
                    .get("description")
                    .and_then(|x| x.as_str())
                    .filter(|d| !d.is_empty())
                    .map(|d| d.to_string()),
            }
        })
        .collect()
}

/// Galat Discord berbentuk {message, code}; objek pengguna/pesan normal
/// tidak punya pasangan kunci itu.
fn periksa_galat_discord(v: &Value) -> Hasil<()> {
    if let (Some(m), Some(kode)) = (
        v.get("message").and_then(|x| x.as_str()),
        v.get("code").and_then(|x| x.as_i64()),
    ) {
        let petunjuk = match kode {
            0 | 40001 => " Petunjuk: token bot salah/sudah direset; ambil token baru di discord.com/developers -> Bot -> Reset Token lalu `monclaw setup` lagi.",
            50001 | 50013 => " Petunjuk: bot tidak punya akses/izin di channel itu, atau intent Message Content belum aktif untuk daemon (discord.com/developers -> Bot -> Privileged Gateway Intents -> Message Content). Undang ulang bot dengan izin Send Messages + Read Message History.",
            _ => "",
        };
        return Err(format!("Discord menolak permintaan: {m} (kode {kode}){petunjuk}"));
    }
    Ok(())
}

pub fn urai_pengguna_discord(v: &Value) -> Hasil<String> {
    periksa_galat_discord(v)?;
    let id = v
        .get("id")
        .and_then(id_ke_string)
        .ok_or_else(|| "Respons Discord /users/@me tanpa id pengguna.".to_string())?;
    let nama = v
        .get("username")
        .and_then(|x| x.as_str())
        .unwrap_or("bot Discord");
    Ok(format!("{nama} (id {id})"))
}

pub fn urai_kirim_discord(v: &Value) -> Hasil<String> {
    periksa_galat_discord(v)?;
    v.get("id").and_then(id_ke_string).ok_or_else(|| {
        "Respons Discord tanpa id pesan; pesan mungkin sudah terkirim, periksa channel tujuan sebelum mengirim ulang."
            .to_string()
    })
}

/// Urai daftar pesan GET /channels/{id}/messages. Discord mengembalikan
/// yang terbaru dulu; hasilnya dibalik jadi urut lama ke baru.
/// Pesan bot (termasuk bot sendiri, supaya tidak saling membalas)
/// dilewati; pesan attachment tanpa teks tetap masuk (`lampiran`).
pub fn urai_pesan_discord(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    periksa_galat_discord(v)?;
    let daftar = v
        .as_array()
        .ok_or_else(|| "Respons daftar pesan Discord bukan array.".to_string())?;
    let mut hasil = Vec::new();
    for pesan in daftar.iter().rev() {
        if pesan
            .get("author")
            .and_then(|a| a.get("bot"))
            .and_then(|b| b.as_bool())
            == Some(true)
        {
            continue;
        }
        let lampiran = lampiran_discord(pesan);
        let teks = pesan
            .get("content")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if teks.is_empty() && lampiran.is_empty() {
            continue;
        }
        let channel_id = match pesan.get("channel_id").and_then(id_ke_string) {
            Some(id) => id,
            None => continue,
        };
        let pengirim = pesan
            .get("author")
            .and_then(|a| {
                a.get("username")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| a.get("id").and_then(id_ke_string))
            })
            .unwrap_or_else(|| "tidak diketahui".to_string());
        hasil.push(PesanMasuk {
            kanal: "discord".into(),
            pengirim,
            chat_id: channel_id,
            teks: teks.to_string(),
            id: pesan.get("id").and_then(id_ke_string).unwrap_or_default(),
            lampiran,
        });
    }
    Ok(hasil)
}

// ---------- Gateway WebSocket (daemon balas-otomatis) ----------

use crate::PenanganPesan;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Intent Gateway yang dibutuhkan daemon pesan teks.
pub mod intent {
    pub const GUILDS: u64 = 1 << 0;
    pub const GUILD_MESSAGES: u64 = 1 << 9;
    pub const DIRECT_MESSAGES: u64 = 1 << 12;
    /// Privileged: harus diaktifkan juga di Developer Portal, kalau tidak
    /// `content` pesan server datang kosong.
    pub const MESSAGE_CONTENT: u64 = 1 << 15;
}

/// Intent bawaan: pesan server + DM + isi pesan.
pub const INTENT_BAWAAN: u64 =
    intent::GUILDS | intent::GUILD_MESSAGES | intent::DIRECT_MESSAGES | intent::MESSAGE_CONTENT;

/// Sesi Gateway yang bisa dilanjutkan (resume) setelah putus: simpan ini
/// di antara pemanggilan [`KlienGatewayDiscord::jalankan`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SesiGatewayDiscord {
    pub session_id: Option<String>,
    pub resume_gateway_url: Option<String>,
    /// Nomor urut (s) terakhir dari dispatch.
    pub seq: Option<i64>,
}

/// Satu frame Gateway yang sudah diurai.
#[derive(Debug, Clone, PartialEq)]
pub struct PeristiwaGateway {
    pub op: u64,
    pub t: Option<String>,
    pub s: Option<i64>,
    pub d: Value,
}

pub fn urai_frame_gateway(teks: &str) -> Hasil<PeristiwaGateway> {
    let v: Value = serde_json::from_str(teks)
        .map_err(|e| format!("Frame Discord Gateway bukan JSON valid: {e}"))?;
    let op = v
        .get("op")
        .and_then(|x| x.as_u64())
        .ok_or_else(|| "Frame Discord Gateway tanpa op.".to_string())?;
    Ok(PeristiwaGateway {
        op,
        t: v.get("t").and_then(|x| x.as_str()).map(|s| s.to_string()),
        s: v.get("s").and_then(|x| x.as_i64()),
        d: v.get("d").cloned().unwrap_or(Value::Null),
    })
}

pub fn buat_payload_identify(token: &str, intents: u64) -> Value {
    json!({
        "op": 2,
        "d": {
            "token": token,
            "intents": intents,
            "properties": {
                "os": std::env::consts::OS,
                "browser": "monclaw",
                "device": "monclaw"
            }
        }
    })
}

pub fn buat_payload_resume(token: &str, session_id: &str, seq: Option<i64>) -> Value {
    json!({
        "op": 6,
        "d": { "token": token, "session_id": session_id, "seq": seq }
    })
}

pub fn buat_payload_heartbeat(seq: Option<i64>) -> Value {
    json!({ "op": 1, "d": seq })
}

/// Interval heartbeat (ms) dari frame Hello (op 10).
pub fn interval_heartbeat_hello(d: &Value) -> Hasil<u64> {
    d.get("heartbeat_interval")
        .and_then(|x| x.as_u64())
        .filter(|ms| *ms > 0)
        .ok_or_else(|| "Hello Discord Gateway tanpa heartbeat_interval.".to_string())
}

/// Urai dispatch MESSAGE_CREATE menjadi PesanMasuk. None untuk pesan bot
/// (termasuk bot sendiri) dan pesan tanpa teks maupun attachment.
pub fn urai_pesan_gateway(d: &Value) -> Option<PesanMasuk> {
    if d.get("author")
        .and_then(|a| a.get("bot"))
        .and_then(|b| b.as_bool())
        == Some(true)
    {
        return None;
    }
    let lampiran = lampiran_discord(d);
    let teks = d.get("content").and_then(|x| x.as_str()).unwrap_or("");
    if teks.is_empty() && lampiran.is_empty() {
        return None;
    }
    let channel_id = d.get("channel_id").and_then(id_ke_string)?;
    let pengirim = d
        .get("author")
        .and_then(|a| {
            a.get("username")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .or_else(|| a.get("id").and_then(id_ke_string))
        })
        .unwrap_or_else(|| "tidak diketahui".to_string());
    Some(PesanMasuk {
        kanal: "discord".into(),
        pengirim,
        chat_id: channel_id,
        teks: teks.to_string(),
        id: d.get("id").and_then(id_ke_string).unwrap_or_default(),
        lampiran,
    })
}

/// Payload bulk-overwrite slash command dari registry bersama.
/// `/model` membawa opsi teks opsional `nama` (provider/model).
pub fn buat_payload_perintah_discord() -> Value {
    Value::Array(
        crate::DAFTAR_PERINTAH_BOT
            .iter()
            .map(|(nama, deskripsi)| {
                let mut perintah = json!({
                    "name": nama,
                    "description": deskripsi,
                    "type": 1,
                });
                if *nama == "model" {
                    perintah["options"] = json!([{
                        "name": "nama",
                        "description": "Model baru, format provider/model (kosongkan untuk melihat model aktif)",
                        "type": 3,
                        "required": false,
                    }]);
                }
                perintah
            })
            .collect(),
    )
}

/// Payload callback interaksi: type 4 (CHANNEL_MESSAGE_WITH_SOURCE).
/// Teks dipotong ke batas Discord 2000 karakter.
pub fn buat_payload_callback_interaksi(teks: &str, sembunyi: bool) -> Value {
    let mut data = json!({
        "content": teks.chars().take(BATAS_TEKS).collect::<String>(),
    });
    if sembunyi {
        data["flags"] = json!(64);
    }
    json!({ "type": 4, "data": data })
}

/// Interaksi slash command terurai dari dispatch INTERACTION_CREATE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteraksiDiscord {
    pub id: String,
    pub token: String,
    /// Pesan setara teks perintah, mis. "/model openai/gpt-4o",
    /// supaya penangan perintah yang sama bisa memprosesnya.
    pub pesan: PesanMasuk,
}

/// Urai dispatch INTERACTION_CREATE (type 2 = application command).
/// None untuk interaksi lain (ping, komponen, autocomplete).
pub fn urai_interaksi_gateway(d: &Value) -> Option<InteraksiDiscord> {
    if d.get("type").and_then(|x| x.as_i64()) != Some(2) {
        return None;
    }
    let data = d.get("data")?;
    let nama = data.get("name").and_then(|x| x.as_str())?;
    let mut teks = format!("/{nama}");
    if let Some(opsi) = data.get("options").and_then(|o| o.as_array()) {
        for o in opsi {
            if let Some(nilai) = o.get("value").and_then(|v| v.as_str()) {
                if !nilai.trim().is_empty() {
                    teks.push(' ');
                    teks.push_str(nilai.trim());
                }
            }
        }
    }
    let channel_id = d.get("channel_id").and_then(id_ke_string)?;
    let pengguna = d
        .get("member")
        .and_then(|m| m.get("user"))
        .or_else(|| d.get("user"));
    let pengirim = pengguna
        .and_then(|u| {
            u.get("username")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .or_else(|| u.get("id").and_then(id_ke_string))
        })
        .unwrap_or_else(|| "tidak diketahui".to_string());
    Some(InteraksiDiscord {
        id: d.get("id").and_then(id_ke_string)?,
        token: d.get("token").and_then(|x| x.as_str())?.to_string(),
        pesan: PesanMasuk {
            kanal: "discord".into(),
            pengirim,
            chat_id: channel_id,
            teks,
            id: d.get("id").and_then(id_ke_string).unwrap_or_default(),

            lampiran: Vec::new(),
        },
    })
}

/// Pengaturan loop Gateway.
#[derive(Debug, Clone)]
pub struct OpsiGatewayDiscord {
    /// Berhenti setelah sekian pesan MESSAGE_CREATE tertangani
    /// (None = jalan terus untuk daemon).
    pub maks_pesan: Option<usize>,
    /// Batas sambung-ulang setelah putus (None = tanpa batas).
    pub maks_sambung_ulang: Option<usize>,
    pub jeda_sambung_ulang: Duration,
}

impl Default for OpsiGatewayDiscord {
    fn default() -> Self {
        Self {
            maks_pesan: None,
            maks_sambung_ulang: None,
            jeda_sambung_ulang: Duration::from_secs(5),
        }
    }
}

/// Klien Discord Gateway: identify/resume, heartbeat berkala dengan
/// deteksi ACK hilang, reconnect atas op 7/op 9/putus, dan dispatch
/// MESSAGE_CREATE ke penangan. Balasan penangan dikirim lewat REST
/// (channel yang sama). URL bawaan wss://gateway.discord.gg/?v=10&encoding=json
/// (tanpa kompresi zlib — frame teks polos).
pub struct KlienGatewayDiscord {
    token: String,
    url: String,
    intents: u64,
    base_rest_url: String,
}

impl fmt::Debug for KlienGatewayDiscord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KlienGatewayDiscord")
            .field("token", &"***")
            .field("url", &self.url)
            .field("intents", &self.intents)
            .finish()
    }
}

impl KlienGatewayDiscord {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            url: "wss://gateway.discord.gg/?v=10&encoding=json".into(),
            intents: INTENT_BAWAAN,
            base_rest_url: "https://discord.com/api/v10".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let k = Self::baru(env_wajib("DISCORD_BOT_TOKEN")?)?;
        Ok(match env_opsional("DISCORD_API_BASE_URL") {
            Some(base) => k.dengan_base_rest_url(base),
            None => k,
        })
    }

    /// Ganti URL Gateway (mis. resume_gateway_url dari sesi, atau server
    /// mock ws:// lokal untuk pengujian).
    pub fn dengan_url(mut self, url: impl Into<String>) -> Self {
        self.url = url.into();
        self
    }

    pub fn dengan_intents(mut self, intents: u64) -> Self {
        self.intents = intents;
        self
    }

    /// Base URL REST untuk mengirim balasan penangan.
    pub fn dengan_base_rest_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_rest_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    /// Jalankan loop Gateway sampai `berhenti`, `maks_pesan` tercapai,
    /// atau batas sambung-ulang habis. Sesi masuk dipakai untuk resume
    /// bila lengkap; sesi keluar dikembalikan untuk pemanggilan berikut.
    /// Mengembalikan (sesi, jumlah pesan tertangani).
    pub fn jalankan(
        &self,
        mut sesi: SesiGatewayDiscord,
        opsi: &OpsiGatewayDiscord,
        berhenti: &AtomicBool,
        penangan: &mut dyn PenanganPesan,
    ) -> Hasil<(SesiGatewayDiscord, usize)> {
        // Menu slash command; gagal daftar tidak boleh mematikan gateway.
        match Discord::baru(&self.token).map(|d| d.dengan_base_url(&self.base_rest_url)) {
            Ok(rest) => {
                if let Err(e) = rest.daftar_perintah_slash() {
                    eprintln!(
                        "[discord] gagal mendaftarkan slash command: {} — gateway tetap jalan, perintah tetap bisa diketik sebagai pesan.",
                        crate::samarkan(&e, Some(&self.token))
                    );
                }
            }
            Err(e) => eprintln!("[discord] gagal menyiapkan REST untuk slash command: {e}"),
        }
        let mut tertangani = 0usize;
        let mut sambung_ulang = 0usize;
        loop {
            if berhenti.load(Ordering::Relaxed)
                || opsi.maks_pesan.map(|m| tertangani >= m).unwrap_or(false)
            {
                return Ok((sesi, tertangani));
            }
            match self.satu_koneksi(&mut sesi, opsi, berhenti, penangan, &mut tertangani) {
                HasilKoneksi::Selesai => return Ok((sesi, tertangani)),
                HasilKoneksi::Fatal(galat) => return Err(galat),
                HasilKoneksi::Putus(galat) => {
                    if berhenti.load(Ordering::Relaxed)
                        || opsi.maks_pesan.map(|m| tertangani >= m).unwrap_or(false)
                    {
                        return Ok((sesi, tertangani));
                    }
                    sambung_ulang += 1;
                    if opsi
                        .maks_sambung_ulang
                        .map(|m| sambung_ulang > m)
                        .unwrap_or(false)
                    {
                        return Err(format!(
                            "Discord Gateway putus dan batas sambung-ulang tercapai: {galat}"
                        ));
                    }
                    tidur_terputus(opsi.jeda_sambung_ulang, berhenti);
                }
            }
        }
    }

    /// Satu koneksi WebSocket: Selesai = rapi (berhenti/maks pesan),
    /// Putus = boleh menyambung ulang (sesi diperbarui untuk resume),
    /// Fatal = menyambung ulang tidak menolong (token/intent/penangan).
    fn satu_koneksi(
        &self,
        sesi: &mut SesiGatewayDiscord,
        opsi: &OpsiGatewayDiscord,
        berhenti: &AtomicBool,
        penangan: &mut dyn PenanganPesan,
        tertangani: &mut usize,
    ) -> HasilKoneksi {
        // Resume harus ke resume_gateway_url bila ada; identify ke URL awal.
        let bisa_resume = sesi.session_id.is_some() && sesi.seq.is_some();
        let url = if bisa_resume {
            sesi.resume_gateway_url
                .clone()
                .map(|u| format!("{}/?v=10&encoding=json", u.trim_end_matches('/')))
                .unwrap_or_else(|| self.url.clone())
        } else {
            self.url.clone()
        };
        let (mut soket, _respons) = match crate::sambung_websocket(&url) {
            Ok(pasangan) => pasangan,
            Err(e) => {
                return HasilKoneksi::Putus(format!(
                    "Gagal menyambung ke Discord Gateway: {}",
                    crate::samarkan(&e.to_string(), Some(&self.token))
                ));
            }
        };
        atur_timeout_baca(&mut soket, Duration::from_millis(200));

        let mut interval: Option<Duration> = None;
        let mut heartbeat_berikutnya: Option<Instant> = None;
        let mut menunggu_ack = false;
        let mut sudah_identify = false;

        loop {
            if berhenti.load(Ordering::Relaxed)
                || opsi.maks_pesan.map(|m| *tertangani >= m).unwrap_or(false)
            {
                let _ = soket.close(None);
                return HasilKoneksi::Selesai;
            }
            // Heartbeat berkala; ACK yang hilang = koneksi zombie, putuskan
            // supaya loop luar menyambung ulang dengan resume.
            if let (Some(iv), Some(jadwal)) = (interval, heartbeat_berikutnya) {
                if Instant::now() >= jadwal {
                    if menunggu_ack {
                        let _ = soket.close(None);
                        return HasilKoneksi::Putus(
                            "Heartbeat Discord Gateway tidak dibalas ACK; menyambung ulang."
                                .into(),
                        );
                    }
                    if let Err(e) = kirim_frame(&mut soket, &buat_payload_heartbeat(sesi.seq)) {
                        return HasilKoneksi::Putus(e);
                    }
                    menunggu_ack = true;
                    heartbeat_berikutnya = Some(Instant::now() + iv);
                }
            }

            let pesan_ws = match soket.read() {
                Ok(p) => p,
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(tungstenite::Error::ConnectionClosed)
                | Err(tungstenite::Error::AlreadyClosed) => {
                    return HasilKoneksi::Putus("Koneksi Discord Gateway ditutup server.".into());
                }
                Err(e) => {
                    return HasilKoneksi::Putus(format!(
                        "Discord Gateway gagal membaca frame: {}",
                        crate::samarkan(&e.to_string(), Some(&self.token))
                    ));
                }
            };

            let teks = match pesan_ws {
                tungstenite::Message::Text(t) => t,
                tungstenite::Message::Ping(data) => {
                    let _ = soket.send(tungstenite::Message::Pong(data));
                    continue;
                }
                tungstenite::Message::Close(frame) => {
                    let kode = frame.map(|f| u16::from(f.code)).unwrap_or(0);
                    // 4004 token salah, 4013/4014 intent tidak valid/tidak
                    // diizinkan: menyambung ulang tidak akan menolong.
                    if matches!(kode, 4004 | 4013 | 4014) {
                        return HasilKoneksi::Fatal(format!(
                            "Discord Gateway menutup koneksi dengan kode {kode} (token/intent ditolak); periksa DISCORD_BOT_TOKEN dan intent Message Content di Developer Portal."
                        ));
                    }
                    return HasilKoneksi::Putus(format!(
                        "Discord Gateway menutup koneksi (kode {kode}); menyambung ulang."
                    ));
                }
                _ => continue,
            };

            let peristiwa = match urai_frame_gateway(&teks) {
                Ok(p) => p,
                Err(e) => return HasilKoneksi::Putus(e),
            };
            if let Some(s) = peristiwa.s {
                sesi.seq = Some(s);
            }
            match peristiwa.op {
                10 => {
                    // Hello: mulai jadwal heartbeat, lalu identify/resume.
                    let ms = match interval_heartbeat_hello(&peristiwa.d) {
                        Ok(ms) => ms,
                        Err(e) => return HasilKoneksi::Putus(e),
                    };
                    interval = Some(Duration::from_millis(ms));
                    // Discord meminta heartbeat pertama setelah interval*jitter;
                    // pakai setengah interval sebagai jitter tetap.
                    heartbeat_berikutnya =
                        Some(Instant::now() + Duration::from_millis(ms / 2));
                    if !sudah_identify {
                        sudah_identify = true;
                        let payload = if bisa_resume {
                            buat_payload_resume(
                                &self.token,
                                sesi.session_id.as_deref().unwrap_or_default(),
                                sesi.seq,
                            )
                        } else {
                            buat_payload_identify(&self.token, self.intents)
                        };
                        if let Err(e) = kirim_frame(&mut soket, &payload) {
                            return HasilKoneksi::Putus(e);
                        }
                    }
                }
                11 => menunggu_ack = false,
                1 => {
                    // Server meminta heartbeat sekarang juga.
                    if let Err(e) = kirim_frame(&mut soket, &buat_payload_heartbeat(sesi.seq)) {
                        return HasilKoneksi::Putus(e);
                    }
                    menunggu_ack = true;
                    if let Some(iv) = interval {
                        heartbeat_berikutnya = Some(Instant::now() + iv);
                    }
                }
                7 => {
                    let _ = soket.close(None);
                    return HasilKoneksi::Putus("Discord Gateway meminta reconnect (op 7).".into());
                }
                9 => {
                    // Invalid session: d=true boleh resume, d=false sesi dibuang.
                    let bisa = peristiwa.d.as_bool().unwrap_or(false);
                    if !bisa {
                        *sesi = SesiGatewayDiscord::default();
                    }
                    let _ = soket.close(None);
                    return HasilKoneksi::Putus("Sesi Discord Gateway tidak valid (op 9); menyambung ulang.".into());
                }
                0 => match peristiwa.t.as_deref() {
                    Some("READY") => {
                        sesi.session_id = peristiwa
                            .d
                            .get("session_id")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string());
                        sesi.resume_gateway_url = peristiwa
                            .d
                            .get("resume_gateway_url")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string());
                    }
                    Some("MESSAGE_CREATE") => {
                        if let Some(pesan) = urai_pesan_gateway(&peristiwa.d) {
                            // Status mengetik selama agen memproses;
                            // berhenti (drop) sebelum balasan dikirim.
                            let hasil_tangani = {
                                let rest = Discord::baru(&self.token)
                                    .map(|d| d.dengan_base_url(&self.base_rest_url));
                                match rest {
                                    Ok(rest) => {
                                        let channel_id = pesan.chat_id.clone();
                                        let _mengetik = crate::mulai_mengetik(
                                            "discord",
                                            Duration::from_secs(8),
                                            move || rest.kirim_mengetik(&channel_id),
                                        );
                                        penangan.tangani(&pesan)
                                    }
                                    Err(e) => Err(e),
                                }
                            };
                            match hasil_tangani {
                                Ok(Some(balasan)) => {
                                    let rest = match Discord::baru(&self.token) {
                                        Ok(d) => d.dengan_base_url(&self.base_rest_url),
                                        Err(e) => return HasilKoneksi::Fatal(e),
                                    };
                                    if let Err(e) = rest.kirim(&pesan.chat_id, &balasan) {
                                        return HasilKoneksi::Fatal(e);
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => return HasilKoneksi::Fatal(e),
                            }
                            *tertangani += 1;
                        }
                    }
                    Some("INTERACTION_CREATE") => {
                        if let Some(interaksi) = urai_interaksi_gateway(&peristiwa.d) {
                            let rest = match Discord::baru(&self.token) {
                                Ok(d) => d.dengan_base_url(&self.base_rest_url),
                                Err(e) => return HasilKoneksi::Fatal(e),
                            };
                            // Perintah bot tidak memanggil LLM, jadi
                            // callback <3 detik terpenuhi tanpa defer.
                            let (teks, sembunyi) = match penangan.tangani(&interaksi.pesan) {
                                Ok(Some(balasan)) => (balasan, false),
                                Ok(None) => ("Perintah tidak dikenal. Ketik /help ya.".into(), true),
                                Err(e) => (format!("Maaf, perintah gagal: {e}"), true),
                            };
                            if let Err(e) = rest.balas_interaksi(
                                &interaksi.id,
                                &interaksi.token,
                                &teks,
                                sembunyi,
                            ) {
                                eprintln!(
                                    "[discord] gagal membalas interaksi {}: {}",
                                    interaksi.pesan.teks,
                                    crate::samarkan(&e, Some(&self.token))
                                );
                            }
                            *tertangani += 1;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

enum HasilKoneksi {
    Selesai,
    Putus(String),
    Fatal(String),
}

fn kirim_frame(
    soket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    payload: &Value,
) -> Hasil<()> {
    soket
        .send(tungstenite::Message::Text(payload.to_string()))
        .map_err(|e| format!("Gagal mengirim frame Discord Gateway: {e}"))
}

fn atur_timeout_baca(
    soket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    timeout: Duration,
) {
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

fn tidur_terputus(jeda: Duration, berhenti: &AtomicBool) {
    let mut sisa = jeda;
    while !sisa.is_zero() && !berhenti.load(Ordering::Relaxed) {
        let potong = sisa.min(Duration::from_millis(100));
        std::thread::sleep(potong);
        sisa -= potong;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_kirim_dan_batas() {
        assert_eq!(
            buat_payload_kirim_discord("halo **dunia**").unwrap(),
            json!({ "content": "halo **dunia**" }),
            "markdown Discord passthrough, tidak di-escape/dikonversi"
        );
        assert!(buat_payload_kirim_discord("").is_err());
        assert!(buat_payload_kirim_discord(&"a".repeat(2001)).is_err());
    }

    #[test]
    fn urai_pengguna_dan_kirim() {
        let v = json!({"id": "111", "username": "monclaw", "bot": true});
        assert_eq!(urai_pengguna_discord(&v).unwrap(), "monclaw (id 111)");
        let v = json!({"id": "222", "channel_id": "333", "content": "halo"});
        assert_eq!(urai_kirim_discord(&v).unwrap(), "222");
        let galat = json!({"message": "401: Unauthorized", "code": 0});
        let e = urai_pengguna_discord(&galat).unwrap_err();
        assert!(e.contains("Unauthorized"), "{e}");
        assert!(urai_kirim_discord(&json!({"content": "halo"})).is_err());
    }

    #[test]
    fn urai_pesan_urut_lama_ke_baru_lewati_bot() {
        // Discord: terbaru dulu.
        let v = json!([
            {"id": "3", "channel_id": "333", "content": "kedua",
             "author": {"id": "9", "username": "emman"}},
            {"id": "2", "channel_id": "333", "content": "dari bot",
             "author": {"id": "8", "username": "botlain", "bot": true}},
            {"id": "1", "channel_id": "333", "content": "pertama",
             "author": {"id": "9", "username": "emman"}},
            {"id": "0", "channel_id": "333", "content": "",
             "author": {"id": "9", "username": "emman"}}
        ]);
        let pesan = urai_pesan_discord(&v).unwrap();
        assert_eq!(pesan.len(), 2);
        assert_eq!(pesan[0].teks, "pertama");
        assert_eq!(pesan[1].teks, "kedua");
        assert_eq!(pesan[0].kanal, "discord");
        assert_eq!(pesan[0].pengirim, "emman");
        assert_eq!(pesan[0].chat_id, "333");
        assert!(urai_pesan_discord(&json!({"message": "Missing Access", "code": 50001})).is_err());
        assert!(urai_pesan_discord(&json!({"bukan": "array"})).is_err());
    }

    #[test]
    fn token_kosong_ditolak_dan_debug_tersamar() {
        assert!(Discord::baru("").is_err());
        let d = Discord::baru("rahasia123").unwrap();
        assert!(!format!("{d:?}").contains("rahasia123"));
        assert_eq!(d.nama(), "discord");
        // Channel id bukan angka ditolak sebelum jaringan disentuh.
        assert!(d.kirim("bukan-angka", "halo").is_err());
        assert!(d.ambil_pesan("bukan-angka", 10).is_err());
    }
    #[test]
    fn payload_gateway_dan_urai_frame() {
        let p = buat_payload_identify("token-uji", INTENT_BAWAAN);
        assert_eq!(p["op"], 2);
        assert_eq!(p["d"]["intents"], INTENT_BAWAAN);
        assert_eq!(buat_payload_heartbeat(Some(7)), json!({"op": 1, "d": 7}));
        assert_eq!(buat_payload_heartbeat(None), json!({"op": 1, "d": null}));
        let r = buat_payload_resume("token-uji", "sesi-1", Some(9));
        assert_eq!(r["op"], 6);
        assert_eq!(r["d"]["session_id"], "sesi-1");
        assert_eq!(r["d"]["seq"], 9);

        let hello = urai_frame_gateway(r#"{"op":10,"d":{"heartbeat_interval":41250}}"#).unwrap();
        assert_eq!(interval_heartbeat_hello(&hello.d).unwrap(), 41250);
        assert!(urai_frame_gateway("bukan json").is_err());
        assert!(urai_frame_gateway(r#"{"d":{}}"#).is_err());

        let d = json!({"id": "10", "channel_id": "333", "content": "halo",
                       "author": {"id": "9", "username": "emman"}});
        let pesan = urai_pesan_gateway(&d).unwrap();
        assert_eq!(pesan.chat_id, "333");
        assert_eq!(pesan.pengirim, "emman");
        let bot = json!({"id": "11", "channel_id": "333", "content": "halo",
                         "author": {"id": "8", "username": "bot", "bot": true}});
        assert!(urai_pesan_gateway(&bot).is_none());
    }

    #[test]
    fn urai_attachment_masuk_rest_dan_gateway() {
        let lampiran_json = json!([{
            "id": "900", "filename": "foto.png", "size": 4321,
            "url": "https://cdn.discordapp.com/attachments/333/900/foto.png",
            "content_type": "image/png", "description": "foto kucing"
        }, {
            "id": "901", "filename": "laporan.pdf", "size": 999,
            "url": "https://cdn.discordapp.com/attachments/333/901/laporan.pdf",
            "content_type": "application/pdf"
        }]);
        // REST: attachment tanpa teks tetap masuk.
        let v = json!([
            {"id": "5", "channel_id": "333", "content": "",
             "author": {"id": "9", "username": "emman"},
             "attachments": lampiran_json}
        ]);
        let pesan = urai_pesan_discord(&v).unwrap();
        assert_eq!(pesan.len(), 1);
        assert_eq!(pesan[0].teks, "");
        assert_eq!(pesan[0].lampiran.len(), 2);
        assert_eq!(pesan[0].lampiran[0].jenis, "image");
        assert_eq!(pesan[0].lampiran[0].id.as_deref(), Some("900"));
        assert_eq!(pesan[0].lampiran[0].nama_berkas.as_deref(), Some("foto.png"));
        assert_eq!(pesan[0].lampiran[0].mime.as_deref(), Some("image/png"));
        assert_eq!(pesan[0].lampiran[0].ukuran, Some(4321));
        assert!(pesan[0].lampiran[0].url.as_deref().unwrap().contains("cdn.discordapp.com"));
        assert_eq!(pesan[0].lampiran[0].caption.as_deref(), Some("foto kucing"));
        assert_eq!(pesan[0].lampiran[1].jenis, "file");
        // Gateway MESSAGE_CREATE: content jadi caption, attachment ikut.
        let d = json!({"id": "6", "channel_id": "333", "content": "nih berkasnya",
                       "author": {"id": "9", "username": "emman"},
                       "attachments": lampiran_json});
        let pesan = urai_pesan_gateway(&d).unwrap();
        assert_eq!(pesan.teks, "nih berkasnya");
        assert_eq!(pesan.lampiran.len(), 2);
        // Tanpa teks dan tanpa attachment: tetap None.
        let d = json!({"id": "7", "channel_id": "333", "content": "",
                       "author": {"id": "9", "username": "emman"}});
        assert!(urai_pesan_gateway(&d).is_none());
    }

    #[test]
    fn multipart_media_dan_jalur_reaksi() {
        let (ct, badan) = buat_multipart_media_discord(
            Some("caption ku"), "foto.png", "image/png", b"PNGDATA", "BATAS",
        )
        .unwrap();
        assert!(ct.contains("boundary=BATAS"));
        let teks = String::from_utf8(badan).unwrap();
        assert!(teks.contains("name=\"payload_json\""), "{teks}");
        assert!(teks.contains(r#""content":"caption ku""#), "{teks}");
        assert!(teks.contains(r#""attachments":[{"filename":"foto.png","id":0}]"#), "{teks}");
        assert!(teks.contains("name=\"files[0]\"; filename=\"foto.png\""), "{teks}");
        assert!(teks.contains("PNGDATA"), "{teks}");
        assert!(buat_multipart_media_discord(
            Some(&"a".repeat(2001)), "f.png", "image/png", b"x", "B"
        )
        .is_err());
        let jalur = jalur_reaksi_discord("333", "444", "👍").unwrap();
        assert!(jalur.starts_with("/channels/333/messages/444/reactions/%F0%9F%91%8D/@me"), "{jalur}");
        assert!(jalur_reaksi_discord("bukan", "444", "👍").is_err());
        assert!(jalur_reaksi_discord("333", "444", " ").is_err());
    }

    #[test]
    fn kirim_media_reaksi_sunting_hapus_lewat_mock() {
        let (base, pegangan) = crate::server_mock(4, |permintaan| {
            if permintaan.starts_with("POST /channels/333/messages") {
                (200, r#"{"id":"555","channel_id":"333"}"#.to_string())
            } else if permintaan.contains("/reactions/") {
                (204, String::new())
            } else if permintaan.starts_with("PATCH ") {
                (200, r#"{"id":"555","channel_id":"333","content":"baru"}"#.to_string())
            } else if permintaan.starts_with("DELETE ") {
                (204, String::new())
            } else {
                (404, r#"{"message":"tidak dikenal","code":0}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-dc-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let berkas = dir.join("catatan.txt");
        std::fs::write(&berkas, b"isi catatan").unwrap();
        let dc = Discord::baru("token-uji").unwrap().dengan_base_url(base);
        assert_eq!(dc.kirim_media("333", &berkas, Some("nih")).unwrap(), "555");
        dc.reaksi("333", "555", "🔥").unwrap();
        dc.sunting("333", "555", "teks baru").unwrap();
        dc.hapus("333", "555").unwrap();
        // Validasi sebelum jaringan.
        assert!(dc.reaksi("333", "555", "").is_err());
        assert!(dc.kirim_media("bukan", &berkas, None).is_err());
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 4);
        assert!(permintaan[0].contains("multipart/form-data; boundary="), "{}", permintaan[0]);
        assert!(permintaan[0].contains("files[0]") && permintaan[0].contains("isi catatan"), "{}", permintaan[0]);
        assert!(permintaan[1].starts_with("PUT /channels/333/messages/555/reactions/"), "{}", permintaan[1]);
        assert!(permintaan[1].contains("/@me"), "{}", permintaan[1]);
        assert!(permintaan[2].starts_with("PATCH /channels/333/messages/555"), "{}", permintaan[2]);
        assert!(permintaan[2].contains(r#""content":"teks baru""#), "{}", permintaan[2]);
        assert!(permintaan[3].starts_with("DELETE /channels/333/messages/555"), "{}", permintaan[3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Server Gateway mock: Hello -> baca Identify/Resume -> READY/RESUMED
    /// -> MESSAGE_CREATE -> baca heartbeat -> ACK. Mengembalikan frame
    /// pertama dari klien (identify/resume) dan frame heartbeat.
    fn server_gateway_mock(
        resume: bool,
    ) -> (String, std::thread::JoinHandle<Vec<Value>>) {
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let (aliran, _) = pendengar.accept().unwrap();
            let mut soket = tungstenite::accept(aliran).unwrap();
            soket
                .send(tungstenite::Message::Text(
                    json!({"op": 10, "d": {"heartbeat_interval": 100}}).to_string(),
                ))
                .unwrap();
            let mut dari_klien = Vec::new();
            // Frame pertama: identify (op 2) atau resume (op 6).
            let pertama = loop {
                if let tungstenite::Message::Text(t) = soket.read().unwrap() {
                    break serde_json::from_str::<Value>(&t).unwrap();
                }
            };
            dari_klien.push(pertama);
            if resume {
                soket
                    .send(tungstenite::Message::Text(
                        json!({"op": 0, "t": "RESUMED", "s": 5, "d": {}}).to_string(),
                    ))
                    .unwrap();
            } else {
                soket
                    .send(tungstenite::Message::Text(
                        json!({"op": 0, "t": "READY", "s": 1,
                               "d": {"session_id": "sesi-mock",
                                     "resume_gateway_url": "wss://gateway-us-east1-b.discord.gg",
                                     "user": {"id": "1", "username": "monclaw"}}})
                        .to_string(),
                    ))
                    .unwrap();
            }
            // Tunggu heartbeat klien (interval 100 ms, pertama ~50 ms)
            // dan balas ACK sebelum mengirim pesan, supaya heartbeat
            // benar-benar terverifikasi, bukan balapan dengan maks_pesan.
            let _ = soket
                .get_mut()
                .set_read_timeout(Some(Duration::from_secs(5)));
            loop {
                match soket.read() {
                    Ok(tungstenite::Message::Text(t)) => {
                        let v: Value = serde_json::from_str(&t).unwrap();
                        if v["op"] == 1 {
                            dari_klien.push(v);
                            soket
                                .send(tungstenite::Message::Text(
                                    json!({"op": 11, "d": null}).to_string(),
                                ))
                                .unwrap();
                            break;
                        }
                    }
                    Ok(tungstenite::Message::Close(_)) | Err(_) => break,
                    _ => {}
                }
            }
            soket
                .send(tungstenite::Message::Text(
                    json!({"op": 0, "t": "MESSAGE_CREATE", "s": 6,
                           "d": {"id": "10", "channel_id": "333", "content": "halo mon",
                                 "author": {"id": "9", "username": "emman"}}})
                    .to_string(),
                ))
                .unwrap();
            dari_klien
        });
        (format!("ws://{alamat}"), pegangan)
    }

/// Mock REST Discord: GET /users/@me + PUT commands (registrasi
    /// slash) + POST typing, sesuai urutan gateway memanggilnya.
    fn server_rest_mock() -> (String, std::thread::JoinHandle<Vec<String>>) {
        crate::server_mock(3, |permintaan| {
            if permintaan.contains("/users/@me") {
                (200, r#"{"id":"42","username":"monclaw"}"#.to_string())
            } else if permintaan.contains("/applications/42/commands") {
                (200, "[]".to_string())
            } else if permintaan.contains("/typing") {
                (204, String::new())
            } else {
                (404, r#"{"message":"tidak dikenal","code":0}"#.to_string())
            }
        })
    }

    #[test]
    fn gateway_mock_identify_hello_pesan_heartbeat() {
        use std::sync::atomic::AtomicBool;
        let (url, pegangan) = server_gateway_mock(false);
        let (base_rest, pegangan_rest) = server_rest_mock();
        let klien = KlienGatewayDiscord::baru("token-uji")
            .unwrap()
            .dengan_url(url)
            .dengan_base_rest_url(base_rest);
        let opsi = OpsiGatewayDiscord {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(10),
        };
        let berhenti = AtomicBool::new(false);
        let mut diterima = Vec::new();
        let (sesi, jumlah) = {
            let mut penangan = |p: &PesanMasuk| {
                diterima.push(p.teks.clone());
                Ok(None)
            };
            klien
                .jalankan(SesiGatewayDiscord::default(), &opsi, &berhenti, &mut penangan)
                .unwrap()
        };
        assert_eq!(jumlah, 1);
        assert_eq!(diterima, ["halo mon"]);
        assert_eq!(sesi.session_id.as_deref(), Some("sesi-mock"));
        assert_eq!(sesi.seq, Some(6));
        let frame = pegangan.join().unwrap();
        assert_eq!(frame[0]["op"], 2, "frame pertama harus identify: {frame:?}");
        assert_eq!(frame[0]["d"]["intents"], INTENT_BAWAAN);
        assert_eq!(frame.len(), 2, "identify + heartbeat: {frame:?}");
        assert_eq!(frame[1]["op"], 1);
        assert_eq!(frame[1]["d"], 1, "heartbeat membawa seq READY");
        let rest = pegangan_rest.join().unwrap();
        assert!(rest[0].contains("/users/@me"), "{}", rest[0]);
        assert!(rest[1].contains("PUT /applications/42/commands"), "{}", rest[1]);
        assert!(rest[1].contains(r#""name":"start""#), "{}", rest[1]);
        // Indikator mengetik sebelum penangan memproses pesan.
        assert!(rest[2].contains("POST /channels/333/typing"), "{}", rest[2]);
    }

    #[test]
    fn gateway_mock_resume_dengan_sesi_lama() {
        use std::sync::atomic::AtomicBool;
        let (url, pegangan) = server_gateway_mock(true);
        // resume_gateway_url kosong -> tetap memakai URL klien (mock lokal).
        let sesi_lama = SesiGatewayDiscord {
            session_id: Some("sesi-lama".into()),
            resume_gateway_url: None,
            seq: Some(4),
        };
        let (base_rest, pegangan_rest) = server_rest_mock();
        let klien = KlienGatewayDiscord::baru("token-uji")
            .unwrap()
            .dengan_url(url)
            .dengan_base_rest_url(base_rest);
        let opsi = OpsiGatewayDiscord {
            maks_pesan: Some(1),
            maks_sambung_ulang: Some(0),
            jeda_sambung_ulang: Duration::from_millis(10),
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |_: &PesanMasuk| Ok(None);
        let (sesi, jumlah) = klien
            .jalankan(sesi_lama, &opsi, &berhenti, &mut penangan)
            .unwrap();
        assert_eq!(jumlah, 1);
        assert_eq!(sesi.session_id.as_deref(), Some("sesi-lama"));
        assert_eq!(sesi.seq, Some(6));
        let frame = pegangan.join().unwrap();
        assert_eq!(pegangan_rest.join().unwrap().len(), 3);
        assert_eq!(frame[0]["op"], 6, "frame pertama harus resume: {frame:?}");
        assert_eq!(frame[0]["d"]["session_id"], "sesi-lama");
        assert_eq!(frame[0]["d"]["seq"], 4);
    }

}
