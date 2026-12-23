//! Kanal Telegram lewat Bot API (https://api.telegram.org).
//! Token dari variabel TELEGRAM_BOT_TOKEN (dari @BotFather).

use crate::{
    agen, baca_berkas_media, boundary_multipart, buat_multipart, env_opsional, env_wajib,
    id_ke_string, jenis_media_dari_mime, pastikan_teks, pastikan_token, samarkan, tangani_respons,
    JenisMedia, Kanal, Lampiran, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Telegram";
const BATAS_TEKS: usize = 4096;
/// Batas caption media Bot API.
const BATAS_CAPTION: usize = 1024;

#[derive(Clone)]
pub struct Telegram {
    token: String,
    base_url: String,
}

impl fmt::Debug for Telegram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Telegram")
            .field("token", &"***")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Telegram {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            base_url: "https://api.telegram.org".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let tg = Self::baru(env_wajib("TELEGRAM_BOT_TOKEN")?)?;
        // Override untuk server Bot API lokal / mock pengujian.
        Ok(match env_opsional("TELEGRAM_API_BASE_URL") {
            Some(base) => tg.dengan_base_url(base),
            None => tg,
        })
    }

    /// Ganti base URL (mis. server Bot API lokal). Tanpa garis miring akhir.
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn url(&self, metode: &str) -> String {
        format!("{}/bot{}/{}", self.base_url, self.token, metode)
    }

    /// Ambil pesan masuk (teks + media) lewat getUpdates (polling, tanpa long-poll).
    /// Kembalikan pesan teks beserta offset berikutnya untuk panggilan
    /// selanjutnya, supaya update yang sama tidak dibaca dua kali.
    /// Catatan: getUpdates tidak jalan bila webhook bot sedang aktif.
    pub fn ambil_pesan_masuk(
        &self,
        offset: Option<i64>,
    ) -> Hasil<(Vec<PesanMasuk>, Option<i64>)> {
        let mut req = agen(&self.url("getUpdates")).get(&self.url("getUpdates")).query("timeout", "0");
        if let Some(o) = offset {
            req = req.query("offset", &o.to_string());
        }
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        Ok((urai_pembaruan_telegram(&v)?, offset_berikutnya_telegram(&v)))
    }
    /// POST JSON ke satu metode Bot API, kembalikan amplop mentahnya.
    fn panggil_json(&self, metode: &str, payload: Value) -> Hasil<Value> {
        tangani_respons(
            LAYANAN,
            agen(&self.url(metode)).post(&self.url(metode)).send_json(payload),
            Some(&self.token),
        )
    }

    /// Tampilkan status "sedang mengetik" di chat (sendChatAction
    /// action=typing). Telegram menampilkannya ~5 detik atau sampai
    /// pesan berikutnya terkirim; panggil ulang berkala selama agen
    /// masih memproses (lihat `mulai_mengetik`).
    pub fn kirim_aksi_mengetik(&self, chat_id: &str) -> Hasil<()> {
        let payload = buat_payload_mengetik_telegram(chat_id)?;
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("sendChatAction"))
                .post(&self.url("sendChatAction"))
                .send_json(payload),
            Some(&self.token),
        )?;
        hasil_telegram(&v).map(|_| ())
    }

    /// Daftarkan menu perintah bot (setMyCommands) supaya pengguna
    /// melihat daftar `/start`, `/help`, dst. saat mengetik `/` di
    /// Telegram. Dipanggil sekali saat polling daemon mulai; kegagalan
    /// hanya dicatat pemanggil, bot tetap membalas pesan biasa.
    pub fn daftar_perintah(&self) -> Hasil<()> {
        let payload = buat_payload_perintah_telegram();
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("setMyCommands"))
                .post(&self.url("setMyCommands"))
                .send_json(payload),
            Some(&self.token),
        )?;
        hasil_telegram(&v).map(|_| ())
    }

    /// Kirim satu pesan HTML (satu potongan, tanpa pemecahan) dan
    /// kembalikan message_id-nya. Untuk kartu aktivitas yang nanti
    /// diedit di tempat lewat [`Telegram::sunting_html`].
    pub fn kirim_html(&self, chat_id: &str, html: &str) -> Hasil<String> {
        let payload = buat_payload_html_telegram(chat_id, html)?;
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("sendMessage"))
                .post(&self.url("sendMessage"))
                .send_json(payload),
            Some(&self.token),
        )?;
        urai_kirim_telegram(&v)
    }

    /// Edit teks pesan yang sudah terkirim (editMessageText) — kartu
    /// aktivitas diperbarui di pesan yang sama, bukan mengirim pesan
    /// baru tiap tool jalan. "message is not modified" dianggap sukses.
    pub fn sunting_html(&self, chat_id: &str, message_id: &str, html: &str) -> Hasil<()> {
        let payload = buat_payload_sunting_telegram(chat_id, message_id, html)?;
        match tangani_respons(
            LAYANAN,
            agen(&self.url("editMessageText"))
                .post(&self.url("editMessageText"))
                .send_json(payload),
            Some(&self.token),
        ) {
            Ok(v) => hasil_telegram(&v).map(|_| ()),
            Err(e) if e.contains("message is not modified") => Ok(()),
            Err(e) => Err(e),
        }
    }

}

impl Kanal for Telegram {
    fn nama(&self) -> &str {
        "telegram"
    }

    /// `tujuan` adalah chat_id (angka, bisa negatif untuk grup)
    /// atau @username kanal publik.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        if teks.trim().is_empty() {
            return Err("Teks untuk Telegram kosong, tidak ada yang dikirim.".into());
        }
        // Markdown agen diubah ke HTML Telegram (**tebal** jadi
        // <b>tebal</b>, bukan tampil mentah) dan dipecah per potongan
        // HTML ≤4096 karakter, bukan gagal total.
        let potongan = crate::format::potong_markdown_telegram(teks, BATAS_TEKS);
        let mut id_terakhir = String::new();
        for (i, bagian) in potongan.iter().enumerate() {
            let payload = buat_payload_html_telegram(tujuan, bagian)?;
            let hasil = tangani_respons(
                LAYANAN,
                agen(&self.url("sendMessage")).post(&self.url("sendMessage")).send_json(payload),
                Some(&self.token),
            );
            let v = match hasil {
                Ok(v) => v,
                // Jaring pengaman: bila Telegram tetap menolak parse
                // HTML, kirim potongan yang sama sebagai teks polos
                // daripada pesan hilang.
                Err(e) if e.contains("can't parse entities") => {
                    let polos = teks_polos_dari_html(bagian);
                    let payload = buat_payload_polos_telegram(tujuan, &polos)?;
                    tangani_respons(
                        LAYANAN,
                        agen(&self.url("sendMessage"))
                            .post(&self.url("sendMessage"))
                            .send_json(payload),
                        Some(&self.token),
                    )
                    .map_err(|e| {
                        if potongan.len() > 1 {
                            format!("{e} (gagal di potongan {}/{})", i + 1, potongan.len())
                        } else {
                            e
                        }
                    })?
                }
                Err(e) => {
                    return Err(if potongan.len() > 1 {
                        format!("{e} (gagal di potongan {}/{})", i + 1, potongan.len())
                    } else {
                        e
                    });
                }
            };
            id_terakhir = urai_kirim_telegram(&v)?;
        }
        Ok(id_terakhir)
    }

    fn uji(&self) -> Hasil<String> {
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("getMe")).get(&self.url("getMe")).call(),
            Some(&self.token),
        )?;
        urai_get_me_telegram(&v)
    }

    /// Kirim berkas lokal: gambar→sendPhoto, ogg/opus→sendVoice,
    /// audio→sendAudio, video→sendVideo, sisanya→sendDocument.
    /// Caption maks 1024 karakter (batas Bot API).
    fn kirim_media(
        &self,
        tujuan: &str,
        path: &std::path::Path,
        caption: Option<&str>,
    ) -> Hasil<String> {
        let (nama, isi, mime) = baca_berkas_media(LAYANAN, path)?;
        let (metode, content_type, badan) = buat_multipart_media_telegram(
            tujuan,
            &nama,
            mime,
            &isi,
            caption,
            &boundary_multipart(),
        )?;
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url(metode))
                .post(&self.url(metode))
                .set("Content-Type", &content_type)
                .send_bytes(&badan),
            Some(&self.token),
        )?;
        urai_kirim_telegram(&v)
    }

    /// setMessageReaction; emoji kosong mencabut reaksi bot.
    fn reaksi(&self, tujuan: &str, id_pesan: &str, emoji: &str) -> Hasil<()> {
        let payload = buat_payload_reaksi_telegram(tujuan, id_pesan, emoji)?;
        let v = self.panggil_json("setMessageReaction", payload)?;
        hasil_telegram(&v).map(|_| ())
    }

    /// editMessageText (markdown→HTML seperti `kirim`); bila pesan
    /// asalnya media bercaption, jatuh ke editMessageCaption.
    fn sunting(&self, tujuan: &str, id_pesan: &str, teks_baru: &str) -> Hasil<()> {
        let html = crate::format::markdown_ke_html_telegram(teks_baru);
        let payload = buat_payload_sunting_telegram(tujuan, id_pesan, &html)?;
        match self.panggil_json("editMessageText", payload) {
            Ok(v) => hasil_telegram(&v).map(|_| ()),
            Err(e) if e.contains("message is not modified") => Ok(()),
            Err(e) if e.contains("no text in the message to edit") => {
                let payload = buat_payload_sunting_caption_telegram(tujuan, id_pesan, &html)?;
                match self.panggil_json("editMessageCaption", payload) {
                    Ok(v) => hasil_telegram(&v).map(|_| ()),
                    Err(e2) if e2.contains("message is not modified") => Ok(()),
                    Err(e2) => Err(e2),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// deleteMessage (bot hanya bisa menghapus pesan sendiri / di
    /// grup tempat ia admin; penolakan Telegram diteruskan jujur).
    fn hapus(&self, tujuan: &str, id_pesan: &str) -> Hasil<()> {
        let payload = buat_payload_hapus_telegram(tujuan, id_pesan)?;
        let v = self.panggil_json("deleteMessage", payload)?;
        hasil_telegram(&v).map(|_| ())
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

fn nilai_chat_id_telegram(chat_id: &str) -> Hasil<Value> {
    let tujuan = chat_id.trim();
    if let Ok(n) = tujuan.parse::<i64>() {
        Ok(json!(n))
    } else if tujuan.len() > 1
        && tujuan.starts_with('@')
        && tujuan[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Ok(json!(tujuan))
    } else {
        Err(format!(
            "chat_id Telegram tidak valid: {chat_id:?} (harus angka atau @username)."
        ))
    }
}

/// Payload dari markdown agen: diubah ke HTML + `parse_mode: "HTML"`
/// supaya `**tebal**` tampil tebal, bukan mentah.
pub fn buat_payload_kirim_telegram(chat_id: &str, teks: &str) -> Hasil<Value> {
    let html = crate::format::markdown_ke_html_telegram(teks);
    buat_payload_html_telegram(chat_id, &html)
}

/// Payload dari HTML hasil `format::markdown_ke_html_telegram`
/// (sudah ter-escape; jangan beri HTML mentah dari luar).
pub fn buat_payload_html_telegram(chat_id: &str, html: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, html, BATAS_TEKS)?;
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "text": html,
        "parse_mode": "HTML",
    }))
}

/// Payload sendChatAction typing untuk indikator mengetik.
pub fn buat_payload_mengetik_telegram(chat_id: &str) -> Hasil<Value> {
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "action": "typing",
    }))
}

/// Payload setMyCommands dari registry perintah bersama.
pub fn buat_payload_perintah_telegram() -> Value {
    json!({
        "commands": crate::DAFTAR_PERINTAH_BOT
            .iter()
            .map(|(nama, deskripsi)| json!({
                "command": nama,
                "description": deskripsi,
            }))
            .collect::<Vec<_>>(),
    })
}

/// Payload editMessageText untuk memperbarui kartu aktivitas.
pub fn buat_payload_sunting_telegram(
    chat_id: &str,
    message_id: &str,
    html: &str,
) -> Hasil<Value> {
    pastikan_teks(LAYANAN, html, BATAS_TEKS)?;
    let message_id: i64 = message_id
        .trim()
        .parse()
        .map_err(|_| format!("message_id Telegram tidak valid: {message_id:?}."))?;
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "message_id": message_id,
        "text": html,
        "parse_mode": "HTML",
    }))
}

fn nilai_message_id_telegram(message_id: &str) -> Hasil<i64> {
    message_id
        .trim()
        .parse()
        .map_err(|_| format!("message_id Telegram tidak valid: {message_id:?}."))
}

/// Metode Bot API + nama field berkas untuk satu jenis media.
pub fn metode_media_telegram(jenis: JenisMedia) -> (&'static str, &'static str) {
    match jenis {
        JenisMedia::Gambar => ("sendPhoto", "photo"),
        JenisMedia::Suara => ("sendVoice", "voice"),
        JenisMedia::Audio => ("sendAudio", "audio"),
        JenisMedia::Video => ("sendVideo", "video"),
        JenisMedia::Dokumen => ("sendDocument", "document"),
    }
}

/// Badan multipart kirim media Telegram (murni): field chat_id,
/// caption opsional, lalu berkasnya. Kembalikan (metode, content_type,
/// badan). Caption >1024 karakter ditolak sebelum jaringan disentuh.
pub fn buat_multipart_media_telegram(
    chat_id: &str,
    nama_berkas: &str,
    mime: &str,
    isi: &[u8],
    caption: Option<&str>,
    boundary: &str,
) -> Hasil<(&'static str, String, Vec<u8>)> {
    // Validasi bentuk chat_id; di multipart ia dikirim sebagai teks.
    let _ = nilai_chat_id_telegram(chat_id)?;
    if let Some(c) = caption {
        if c.chars().count() > BATAS_CAPTION {
            return Err(format!(
                "Caption media Telegram terlalu panjang: {} karakter, batasnya {BATAS_CAPTION}.",
                c.chars().count()
            ));
        }
    }
    let (metode, field) = metode_media_telegram(jenis_media_dari_mime(mime));
    let mut field_teks: Vec<(&str, &str)> = vec![("chat_id", chat_id.trim())];
    if let Some(c) = caption.filter(|c| !c.is_empty()) {
        field_teks.push(("caption", c));
    }
    let (content_type, badan) =
        buat_multipart(boundary, &field_teks, field, nama_berkas, mime, isi);
    Ok((metode, content_type, badan))
}

/// Payload setMessageReaction. Emoji kosong = cabut reaksi bot
/// (reaction: []), sesuai Bot API.
pub fn buat_payload_reaksi_telegram(
    chat_id: &str,
    message_id: &str,
    emoji: &str,
) -> Hasil<Value> {
    let reaksi = if emoji.trim().is_empty() {
        json!([])
    } else {
        json!([{ "type": "emoji", "emoji": emoji.trim() }])
    };
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "message_id": nilai_message_id_telegram(message_id)?,
        "reaction": reaksi,
    }))
}

/// Payload deleteMessage.
pub fn buat_payload_hapus_telegram(chat_id: &str, message_id: &str) -> Hasil<Value> {
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "message_id": nilai_message_id_telegram(message_id)?,
    }))
}

/// Payload editMessageCaption untuk menyunting caption media.
pub fn buat_payload_sunting_caption_telegram(
    chat_id: &str,
    message_id: &str,
    html: &str,
) -> Hasil<Value> {
    pastikan_teks(LAYANAN, html, BATAS_CAPTION)?;
    Ok(json!({
        "chat_id": nilai_chat_id_telegram(chat_id)?,
        "message_id": nilai_message_id_telegram(message_id)?,
        "caption": html,
        "parse_mode": "HTML",
    }))
}

/// Format durasi tool untuk kartu aktivitas: "850 ms", "3,2 dtk".
pub fn format_durasi_tool(durasi_ms: u64) -> String {
    if durasi_ms < 1000 {
        format!("{durasi_ms} ms")
    } else {
        format!("{:.1} dtk", durasi_ms as f64 / 1000.0).replace('.', ",")
    }
}

/// Payload teks polos tanpa parse_mode (fallback parse HTML gagal).
pub fn buat_payload_polos_telegram(chat_id: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!({ "chat_id": nilai_chat_id_telegram(chat_id)?, "text": teks }))
}

/// Lepas tag HTML hasil konverter dan buka escape-nya, untuk
/// fallback teks polos.
pub fn teks_polos_dari_html(html: &str) -> String {
    let mut hasil = String::new();
    let mut di_tag = false;
    for c in html.chars() {
        match c {
            '<' => di_tag = true,
            '>' => di_tag = false,
            _ if !di_tag => hasil.push(c),
            _ => {}
        }
    }
    hasil
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// Pecah teks jadi potongan <= `batas` karakter (aman Unicode),
/// diutamakan putus di baris baru / spasi terdekat sebelum batas.
pub fn pecah_teks_telegram(teks: &str, batas: usize) -> Vec<String> {
    let batas = batas.max(1);
    let mut hasil = Vec::new();
    let mut sisa = teks;
    while sisa.chars().count() > batas {
        let ujung = sisa.char_indices().nth(batas).map(|(i, _)| i).unwrap_or(sisa.len());
        let jendela = &sisa[..ujung];
        // Titik putus terbaik: baris baru terakhir, else spasi terakhir,
        // asal tidak terlalu awal (hindari potongan mungil).
        let putus = jendela
            .rfind('\n')
            .filter(|&i| i > ujung / 2)
            .map(|i| i + 1)
            .or_else(|| jendela.rfind(' ').filter(|&i| i > ujung / 2).map(|i| i + 1))
            .unwrap_or(ujung);
        hasil.push(sisa[..putus].trim_end().to_string());
        sisa = sisa[putus..].trim_start_matches(['\n', ' ']);
        if sisa.is_empty() {
            break;
        }
    }
    if !sisa.is_empty() {
        hasil.push(sisa.to_string());
    }
    if hasil.is_empty() {
        hasil.push(String::new());
    }
    hasil
}

/// Petunjuk perbaikan untuk kode galat Bot API yang paling sering
/// membuat bot "diam saja". Kosong untuk kode lain.
pub fn petunjuk_galat_telegram(kode: i64) -> &'static str {
    match kode {
        401 => " Petunjuk: token bot salah atau sudah direset/dicabut di @BotFather. Ambil token baru dari @BotFather lalu jalankan `monclaw setup` lagi (atau perbarui TELEGRAM_BOT_TOKEN).",
        409 => " Petunjuk: webhook bot sedang aktif ATAU bot yang sama sedang jalan (polling) di tempat lain. Matikan webhook (deleteWebhook) / hentikan instance lain, lalu jalankan daemon lagi.",
        403 => " Petunjuk: bot diblokir pengguna atau dikeluarkan dari grup/kanal tujuan; minta pengguna membuka bot dan menekan /start lagi.",
        400 => " Petunjuk: permintaan ditolak Telegram; periksa chat_id tujuan (pengguna harus pernah mengirim /start ke bot dulu).",
        _ => "",
    }
}

/// Periksa amplop {ok, result} Bot API; kembalikan isi `result`.
fn hasil_telegram(v: &Value) -> Hasil<&Value> {
    if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
        return v
            .get("result")
            .ok_or_else(|| "Respons Telegram ok tapi tanpa result.".to_string());
    }
    let deskripsi = v
        .get("description")
        .and_then(|x| x.as_str())
        .unwrap_or("tanpa keterangan");
    Err(match v.get("error_code").and_then(|x| x.as_i64()) {
        Some(kode) => format!(
            "Telegram menolak permintaan: {deskripsi} (kode {kode}){}",
            petunjuk_galat_telegram(kode)
        ),
        None => format!("Telegram menolak permintaan: {deskripsi}"),
    })
}

pub fn urai_get_me_telegram(v: &Value) -> Hasil<String> {
    let r = hasil_telegram(v)?;
    let id = r.get("id").and_then(id_ke_string).unwrap_or_default();
    if let Some(u) = r.get("username").and_then(|x| x.as_str()) {
        return Ok(format!("@{u} (id {id})"));
    }
    let nama = r
        .get("first_name")
        .and_then(|x| x.as_str())
        .unwrap_or("bot Telegram");
    Ok(format!("{nama} (id {id})"))
}

pub fn urai_kirim_telegram(v: &Value) -> Hasil<String> {
    let r = hasil_telegram(v)?;
    r.get("message_id")
        .and_then(id_ke_string)
        .ok_or_else(|| {
            "Respons Telegram tanpa message_id; pesan mungkin sudah terkirim, periksa chat tujuan sebelum mengirim ulang."
                .to_string()
        })
}

/// Lampiran media dari satu pesan Telegram: photo (ukuran terbesar),
/// voice, audio, document, video, animation. `id` = file_id untuk
/// getFile; caption pesan ditempelkan ke tiap lampiran.
pub fn lampiran_telegram(pesan: &Value) -> Vec<Lampiran> {
    let caption = pesan
        .get("caption")
        .and_then(|x| x.as_str())
        .filter(|c| !c.is_empty())
        .map(|c| c.to_string());
    let buat = |jenis: &str, objek: &Value| Lampiran {
        jenis: jenis.to_string(),
        id: objek.get("file_id").and_then(id_ke_string),
        url: None,
        nama_berkas: objek
            .get("file_name")
            .and_then(|x| x.as_str())
            .map(|n| n.to_string()),
        mime: objek
            .get("mime_type")
            .and_then(|x| x.as_str())
            .map(|m| m.to_string()),
        ukuran: objek.get("file_size").and_then(|x| x.as_u64()),
        caption: caption.clone(),
    };
    let mut hasil = Vec::new();
    if let Some(foto) = pesan.get("photo").and_then(|x| x.as_array()) {
        // Telegram mengirim beberapa ukuran; ambil yang terbesar.
        if let Some(terbesar) = foto
            .iter()
            .max_by_key(|f| f.get("file_size").and_then(|x| x.as_u64()).unwrap_or(0))
        {
            hasil.push(buat("photo", terbesar));
        }
    }
    for jenis in ["voice", "audio", "document", "video", "animation"] {
        if let Some(objek) = pesan.get(jenis) {
            if objek.is_object() {
                hasil.push(buat(jenis, objek));
            }
        }
    }
    hasil
}

/// Urai respons getUpdates menjadi pesan masuk: teks, atau media
/// (photo/voice/audio/document/video) dengan caption sebagai `teks`
/// dan file_id di `lampiran`. Update tanpa teks/media (stiker,
/// callback, dll.) dan tanpa chat dilewati.
pub fn urai_pembaruan_telegram(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    let daftar = hasil_telegram(v)?
        .as_array()
        .ok_or_else(|| "Respons getUpdates Telegram bukan daftar update.".to_string())?;
    let mut hasil = Vec::new();
    for update in daftar {
        let pesan = match update.get("message").or_else(|| update.get("channel_post")) {
            Some(p) => p,
            None => continue,
        };
        let lampiran = lampiran_telegram(pesan);
        let teks = pesan
            .get("text")
            .and_then(|x| x.as_str())
            .filter(|t| !t.is_empty())
            .or_else(|| {
                pesan
                    .get("caption")
                    .and_then(|x| x.as_str())
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or("");
        if teks.is_empty() && lampiran.is_empty() {
            continue;
        }
        let chat_id = match pesan.get("chat").and_then(|c| c.get("id")).and_then(id_ke_string) {
            Some(id) => id,
            None => continue,
        };
        let pengirim = nama_pengirim_telegram(pesan);
        hasil.push(PesanMasuk {
            kanal: "telegram".into(),
            pengirim,
            chat_id,
            teks: teks.to_string(),
            id: pesan
                .get("message_id")
                .and_then(id_ke_string)
                .unwrap_or_default(),
            lampiran,
        });
    }
    Ok(hasil)
}

fn nama_pengirim_telegram(pesan: &Value) -> String {
    if let Some(dari) = pesan.get("from") {
        if let Some(u) = dari.get("username").and_then(|x| x.as_str()) {
            return u.to_string();
        }
        if let Some(n) = dari.get("first_name").and_then(|x| x.as_str()) {
            return n.to_string();
        }
        if let Some(id) = dari.get("id").and_then(id_ke_string) {
            return id;
        }
    }
    // channel_post tidak punya `from`; pakai judul chat bila ada.
    pesan
        .get("chat")
        .and_then(|c| c.get("title"))
        .and_then(|x| x.as_str())
        .unwrap_or("tidak diketahui")
        .to_string()
}

/// Offset untuk getUpdates berikutnya: update_id terbesar + 1.
/// None bila tidak ada update atau responsnya galat.
pub fn offset_berikutnya_telegram(v: &Value) -> Option<i64> {
    let daftar = hasil_telegram(v).ok()?.as_array()?;
    daftar
        .iter()
        .filter_map(|u| u.get("update_id").and_then(|x| x.as_i64()))
        .max()
        .map(|terbesar| terbesar + 1)
}

// ---------- Long-polling untuk daemon balas-otomatis ----------

use crate::PenanganPesan;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Penyimpanan offset getUpdates di berkas teks (satu angka), ditulis
/// atomik lewat berkas sementara + rename supaya daemon yang mati di
/// tengah penulisan tidak meninggalkan offset rusak.
#[derive(Debug, Clone)]
pub struct OffsetBerkas {
    jalur: PathBuf,
}

impl OffsetBerkas {
    pub fn baru(jalur: impl Into<PathBuf>) -> Self {
        Self {
            jalur: jalur.into(),
        }
    }

    pub fn jalur(&self) -> &Path {
        &self.jalur
    }

    /// Offset tersimpan, atau None bila berkas belum ada. Berkas berisi
    /// bukan angka adalah galat jujur (jangan diam-diam mulai dari awal
    /// dan membalas ulang pesan lama).
    pub fn muat(&self) -> Hasil<Option<i64>> {
        match std::fs::read_to_string(&self.jalur) {
            Ok(isi) => {
                let isi = isi.trim();
                if isi.is_empty() {
                    return Ok(None);
                }
                isi.parse::<i64>().map(Some).map_err(|_| {
                    format!(
                        "Berkas offset Telegram {} berisi bukan angka: {isi:?}. Hapus berkas itu untuk mulai dari awal.",
                        self.jalur.display()
                    )
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!(
                "Gagal membaca berkas offset Telegram {}: {e}",
                self.jalur.display()
            )),
        }
    }

    pub fn simpan(&self, offset: i64) -> Hasil<()> {
        if let Some(induk) = self.jalur.parent() {
            if !induk.as_os_str().is_empty() {
                std::fs::create_dir_all(induk).map_err(|e| {
                    format!("Gagal membuat direktori offset Telegram {}: {e}", induk.display())
                })?;
            }
        }
        let sementara = self.jalur.with_extension("tmp");
        std::fs::write(&sementara, format!("{offset}\n")).map_err(|e| {
            format!("Gagal menulis offset Telegram {}: {e}", sementara.display())
        })?;
        std::fs::rename(&sementara, &self.jalur).map_err(|e| {
            format!("Gagal menyimpan offset Telegram {}: {e}", self.jalur.display())
        })
    }
}

/// Pengaturan loop long-polling Telegram.
#[derive(Debug, Clone)]
pub struct OpsiPollingTelegram {
    /// Berapa lama server menahan getUpdates menunggu update (detik).
    /// Telegram menerima 0..=50; di luar itu dijepit.
    pub timeout_detik: u64,
    /// Jeda sebelum mencoba lagi setelah galat jaringan/API.
    pub jeda_galat: Duration,
    /// Batas jumlah putaran getUpdates (None = jalan terus untuk daemon;
    /// diisi pada pengujian dan mode sekali-jalan).
    pub maks_putaran: Option<usize>,
}

impl Default for OpsiPollingTelegram {
    fn default() -> Self {
        Self {
            timeout_detik: 25,
            jeda_galat: Duration::from_secs(5),
            maks_putaran: None,
        }
    }
}

impl Telegram {
    /// Satu putaran long-polling getUpdates: server menahan permintaan
    /// sampai ada update atau `timeout_detik` lewat.
    pub fn ambil_pesan_long_poll(
        &self,
        offset: Option<i64>,
        timeout_detik: u64,
    ) -> Hasil<(Vec<PesanMasuk>, Option<i64>)> {
        let timeout_detik = timeout_detik.min(50);
        let agen = monclaw_core::agen_http(
            &self.base_url, Some(Duration::from_secs(timeout_detik + 15)));
        let mut req = agen
            .get(&self.url("getUpdates"))
            .query("timeout", &timeout_detik.to_string())
            .query("allowed_updates", "[\"message\",\"channel_post\"]");
        if let Some(o) = offset {
            req = req.query("offset", &o.to_string());
        }
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        Ok((urai_pembaruan_telegram(&v)?, offset_berikutnya_telegram(&v)))
    }

    /// Loop daemon: long-poll getUpdates, serahkan tiap pesan teks ke
    /// penangan, kirim balasannya (bila ada) ke chat asal, lalu simpan
    /// offset berikutnya ke berkas. Offset hanya maju setelah satu batch
    /// selesai ditangani, jadi pesan yang belum tertangani akan datang
    /// lagi setelah daemon restart (balasan bisa terkirim dua kali bila
    /// daemon mati tepat setelah mengirim tapi sebelum menyimpan offset —
    /// sifat at-least-once, bukan exactly-once).
    ///
    /// Galat jaringan/API tidak menghentikan loop: dicatat ke stderr
    /// (token tersamar), tunggu `jeda_galat`, lalu coba lagi, kecuali
    /// `maks_putaran` sudah tercapai. Galat penangan/kirim per pesan
    /// juga TIDAK menghentikan loop: dicatat, dicoba kirim pemberitahuan
    /// kegagalan ke chat asal, pesan dilewati, offset tetap dimajukan
    /// (kalau tidak, satu pesan racun memblokir bot selamanya).
    /// Berhenti rapi bila `berhenti` menjadi true —
    /// diperiksa di antara putaran, jadi paling lama menunggu satu
    /// long-poll selesai. Mengembalikan jumlah pesan yang ditangani.
    pub fn jalankan_polling(
        &self,
        offset_berkas: &OffsetBerkas,
        opsi: &OpsiPollingTelegram,
        berhenti: &AtomicBool,
        penangan: &mut dyn PenanganPesan,
    ) -> Hasil<usize> {
        // Menu perintah bot; gagal daftar tidak boleh mematikan polling.
        if let Err(e) = self.daftar_perintah() {
            eprintln!(
                "[telegram] gagal mendaftarkan menu perintah: {} — polling tetap jalan, perintah tetap bisa diketik manual.",
                samarkan(&e, Some(&self.token))
            );
        }
        let mut offset = offset_berkas.muat()?;
        let mut tertangani = 0usize;
        let mut putaran = 0usize;
        loop {
            if berhenti.load(Ordering::Relaxed) {
                return Ok(tertangani);
            }
            if opsi.maks_putaran.map(|m| putaran >= m).unwrap_or(false) {
                return Ok(tertangani);
            }
            putaran += 1;
            match self.ambil_pesan_long_poll(offset, opsi.timeout_detik) {
                Ok((pesan_daftar, offset_baru)) => {
                    for pesan in &pesan_daftar {
                        // Status mengetik selama agen memproses; berhenti
                        // (drop) sebelum balasan dikirim.
                        let hasil_tangani = {
                            let tg = self.clone();
                            let chat_id = pesan.chat_id.clone();
                            let _mengetik = crate::mulai_mengetik(
                                "telegram",
                                Duration::from_secs(4),
                                move || tg.kirim_aksi_mengetik(&chat_id),
                            );
                            // Kartu aktivitas: satu pesan diedit selama
                            // tool jalan, ditutup sebelum balasan final.
                            let mut kartu = KartuProgresTelegram::baru(
                                self.clone(),
                                pesan.chat_id.clone(),
                            );
                            let hasil = penangan.tangani_dengan_progres(
                                pesan,
                                &mut |peristiwa| kartu.terima(peristiwa),
                            );
                            kartu.selesai(hasil.is_err());
                            hasil
                        };
                        match hasil_tangani {
                            Ok(Some(balasan)) => {
                                if let Err(e) = self.kirim(&pesan.chat_id, &balasan) {
                                    eprintln!(
                                        "[telegram] gagal mengirim balasan ke chat {}: {} — pesan dilewati, polling lanjut.",
                                        pesan.chat_id,
                                        samarkan(&e, Some(&self.token))
                                    );
                                }
                            }
                            Ok(None) => {}
                            Err(e) => {
                                eprintln!(
                                    "[telegram] gagal menangani pesan dari {} (chat {}): {} — mencoba memberi tahu chat, polling lanjut.",
                                    pesan.pengirim,
                                    pesan.chat_id,
                                    samarkan(&e, Some(&self.token))
                                );
                                if let Err(e2) = self.kirim(
                                    &pesan.chat_id,
                                    "Maaf, saya gagal memproses pesan itu. Coba lagi sebentar lagi ya.",
                                ) {
                                    eprintln!(
                                        "[telegram] pemberitahuan kegagalan ke chat {} juga gagal: {}",
                                        pesan.chat_id,
                                        samarkan(&e2, Some(&self.token))
                                    );
                                }
                            }
                        }
                        tertangani += 1;
                    }
                    if let Some(o) = offset_baru {
                        offset = Some(o);
                        if let Err(e) = offset_berkas.simpan(o) {
                            eprintln!("[telegram] gagal menyimpan offset {o}: {e} — polling lanjut, pesan lama mungkin terulang setelah restart.");
                        }
                    }
                }
                Err(galat) => {
                    let galat = samarkan(&galat, Some(&self.token));
                    if opsi.maks_putaran.map(|m| putaran >= m).unwrap_or(false) {
                        eprintln!("[telegram] polling gagal: {galat}");
                        return Err(galat);
                    }
                    eprintln!(
                        "[telegram] polling gagal: {galat} — mencoba lagi dalam {:?} (bot hanya membalas selama daemon ini jalan).",
                        opsi.jeda_galat
                    );
                    // Tidur sepotong-sepotong supaya berhenti cepat terasa.
                    let mut sisa = opsi.jeda_galat;
                    while !sisa.is_zero() && !berhenti.load(Ordering::Relaxed) {
                        let potong = sisa.min(Duration::from_millis(100));
                        std::thread::sleep(potong);
                        sisa -= potong;
                    }
                }
            }
        }
    }
}

/// Kartu aktivitas Telegram: SATU pesan yang diedit di tempat selama
/// agen menjalankan tool (gaya OpenClaw), bukan pesan baru tiap tool.
/// Baris per tool: ⏳ saat jalan, ✅/❌ + durasi saat selesai. Edit
/// dibatasi ~1x/detik (batas Telegram); peristiwa yang datang lebih
/// cepat digabung ke edit berikutnya/final. Matikan dengan
/// MONCLAW_TELEGRAM_PROGRESS=0.
pub struct KartuProgresTelegram {
    tg: Telegram,
    chat_id: String,
    message_id: Option<String>,
    baris: Vec<String>,
    sunting_terakhir: Option<std::time::Instant>,
    aktif: bool,
}

impl KartuProgresTelegram {
    pub fn baru(tg: Telegram, chat_id: String) -> Self {
        let aktif = !matches!(
            crate::env_opsional("MONCLAW_TELEGRAM_PROGRESS").as_deref(),
            Some("0") | Some("false") | Some("off")
        );
        Self {
            tg,
            chat_id,
            message_id: None,
            baris: Vec::new(),
            sunting_terakhir: None,
            aktif,
        }
    }

    fn teks_kartu(&self, kepala: &str) -> String {
        let mut teks = format!("<b>{kepala}</b>");
        // Tampilkan 12 baris terakhir; sisanya diringkas.
        let lewati = self.baris.len().saturating_sub(12);
        if lewati > 0 {
            teks.push_str(&format!("\n<i>… {lewati} tool sebelumnya</i>"));
        }
        for baris in &self.baris[lewati..] {
            teks.push('\n');
            teks.push_str(baris);
        }
        teks
    }

    fn tampilkan(&mut self, kepala: &str, paksa: bool) {
        if !self.aktif || self.baris.is_empty() {
            return;
        }
        let teks = self.teks_kartu(kepala);
        match &self.message_id {
            None => match self.tg.kirim_html(&self.chat_id, &teks) {
                Ok(id) => {
                    self.message_id = Some(id);
                    self.sunting_terakhir = Some(std::time::Instant::now());
                }
                Err(e) => {
                    eprintln!(
                        "[telegram] kartu aktivitas gagal dikirim: {} — balasan tetap diproses.",
                        samarkan(&e, Some(&self.tg.token))
                    );
                    self.aktif = false;
                }
            },
            Some(id) => {
                let boleh = paksa
                    || self
                        .sunting_terakhir
                        .map(|t| t.elapsed() >= Duration::from_millis(900))
                        .unwrap_or(true);
                if !boleh {
                    return;
                }
                if let Err(e) = self.tg.sunting_html(&self.chat_id, id, &teks) {
                    eprintln!(
                        "[telegram] kartu aktivitas gagal diedit: {} — berhenti memperbarui kartu.",
                        samarkan(&e, Some(&self.tg.token))
                    );
                    self.aktif = false;
                } else {
                    self.sunting_terakhir = Some(std::time::Instant::now());
                }
            }
        }
    }

    /// Terima satu peristiwa tool dari agen.
    pub fn terima(&mut self, peristiwa: &monclaw_core::PeristiwaTool) {
        let nama = crate::format::escape_html_telegram(&peristiwa.nama);
        let ringkasan = crate::format::escape_html_telegram(&peristiwa.ringkasan);
        let isi = if ringkasan.is_empty() {
            format!("<code>{nama}</code>")
        } else {
            format!("<code>{nama}</code> <code>{ringkasan}</code>")
        };
        if peristiwa.selesai {
            let ikon = if peristiwa.galat { "❌" } else { "✅" };
            let baris = format!(
                "{ikon} {isi} · {}",
                format_durasi_tool(peristiwa.durasi_ms)
            );
            // Ganti baris ⏳ tool yang sama (terakhir yang cocok).
            if let Some(posisi) = self
                .baris
                .iter()
                .rposition(|b| b.starts_with('⏳') && b.contains(&format!("<code>{nama}</code>")))
            {
                self.baris[posisi] = baris;
            } else {
                self.baris.push(baris);
            }
        } else {
            self.baris.push(format!("⏳ {isi}"));
        }
        self.tampilkan("🛠️ MonClaw bekerja…", false);
    }

    /// Tutup kartu setelah penangan selesai: edit final ke ✅ Selesai
    /// atau ❌ Gagal. Tanpa tool sama sekali, tidak ada kartu terkirim.
    pub fn selesai(&mut self, galat: bool) {
        let kepala = if galat {
            "❌ MonClaw gagal"
        } else {
            "✅ Selesai"
        };
        self.tampilkan(kepala, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_kirim_angka_dan_username() {
        let p = buat_payload_kirim_telegram("-100123", "halo **dunia** <x>").unwrap();
        assert_eq!(p, json!({ "chat_id": -100123,
            "text": "halo <b>dunia</b> &lt;x&gt;", "parse_mode": "HTML" }));
        assert_eq!(teks_polos_dari_html("halo <b>dunia</b> &lt;x&gt; &amp; y"),
            "halo dunia <x> & y");
        let p = buat_payload_kirim_telegram("@kanalku", "halo").unwrap();
        assert_eq!(p["chat_id"], "@kanalku");
        assert!(buat_payload_kirim_telegram("bukan id", "halo").is_err());
        assert!(buat_payload_kirim_telegram("123", "  ").is_err());
        assert!(buat_payload_kirim_telegram("123", &"a".repeat(4097)).is_err());
    }

    #[test]
    fn payload_mengetik_typing() {
        let p = buat_payload_mengetik_telegram("99").unwrap();
        assert_eq!(p, json!({ "chat_id": 99, "action": "typing" }));
        assert!(buat_payload_mengetik_telegram("bukan id").is_err());
    }

    #[test]
    fn payload_menu_perintah_dari_registry() {
        let p = buat_payload_perintah_telegram();
        let perintah = p["commands"].as_array().unwrap();
        assert_eq!(perintah.len(), crate::DAFTAR_PERINTAH_BOT.len());
        assert_eq!(perintah[0]["command"], "start");
        assert!(perintah.iter().any(|c| c["command"] == "reset"));
        assert!(perintah.iter().all(|c| !c["description"].as_str().unwrap().is_empty()));
    }

    #[test]
    fn urai_get_me_dan_kirim() {
        let v = json!({"ok": true, "result": {"id": 42, "is_bot": true,
            "first_name": "MonClaw", "username": "monclaw_bot"}});
        assert_eq!(urai_get_me_telegram(&v).unwrap(), "@monclaw_bot (id 42)");
        let v = json!({"ok": true, "result": {"message_id": 7, "chat": {"id": 99}, "text": "halo"}});
        assert_eq!(urai_kirim_telegram(&v).unwrap(), "7");
        let galat = json!({"ok": false, "error_code": 401, "description": "Unauthorized"});
        let e = urai_get_me_telegram(&galat).unwrap_err();
        assert!(e.contains("Unauthorized") && e.contains("401"), "{e}");
        assert!(urai_kirim_telegram(&json!({"ok": true, "result": {}})).is_err());
    }

    #[test]
    fn urai_pembaruan_teks_dan_foto_lewati_callback() {
        let v = json!({"ok": true, "result": [
            {"update_id": 10, "message": {"message_id": 1, "text": "halo mon",
                "from": {"id": 99, "first_name": "Emman", "username": "emman"},
                "chat": {"id": 99, "type": "private"}}},
            {"update_id": 11, "message": {"message_id": 2,
                "photo": [{"file_id": "x"}],
                "from": {"id": 99}, "chat": {"id": 99, "type": "private"}}},
            {"update_id": 12, "channel_post": {"message_id": 3, "text": "pengumuman",
                "chat": {"id": -1001, "type": "channel", "title": "Kanal Saya"}}},
            {"update_id": 13, "callback_query": {"id": "abc"}}
        ]});
        let pesan = urai_pembaruan_telegram(&v).unwrap();
        assert_eq!(pesan.len(), 3);
        assert_eq!(
            pesan[0],
            PesanMasuk {
                kanal: "telegram".into(),
                pengirim: "emman".into(),
                chat_id: "99".into(),
                teks: "halo mon".into(),
                id: "1".into(),
                lampiran: Vec::new(),
            }
        );
        // Foto tanpa caption tetap masuk sebagai lampiran.
        assert_eq!(pesan[1].teks, "");
        assert_eq!(pesan[1].lampiran.len(), 1);
        assert_eq!(pesan[1].lampiran[0].jenis, "photo");
        assert_eq!(pesan[1].lampiran[0].id.as_deref(), Some("x"));
        assert_eq!(pesan[2].pengirim, "Kanal Saya");
        assert_eq!(pesan[2].chat_id, "-1001");
        assert_eq!(offset_berikutnya_telegram(&v), Some(14));
        assert_eq!(offset_berikutnya_telegram(&json!({"ok": true, "result": []})), None);
        assert!(urai_pembaruan_telegram(&json!({"ok": false, "description": "Conflict"})).is_err());
    }

    #[test]
    fn token_kosong_ditolak_dan_debug_tersamar() {
        assert!(Telegram::baru("  ").is_err());
        let t = Telegram::baru("rahasia123").unwrap();
        assert!(!format!("{t:?}").contains("rahasia123"));
        assert_eq!(t.nama(), "telegram");
    }
    #[test]
    fn offset_berkas_simpan_muat_dan_rusak() {
        let dir = std::env::temp_dir().join(format!("monclaw-tg-offset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("sub/offset.txt"));
        assert_eq!(berkas.muat().unwrap(), None);
        berkas.simpan(12345).unwrap();
        assert_eq!(berkas.muat().unwrap(), Some(12345));
        berkas.simpan(12346).unwrap();
        assert_eq!(berkas.muat().unwrap(), Some(12346));
        std::fs::write(berkas.jalur(), "bukan angka").unwrap();
        let e = berkas.muat().unwrap_err();
        assert!(e.contains("bukan angka"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn polling_loop_mock_balas_dan_simpan_offset() {
        use std::sync::atomic::AtomicBool;
        // Putaran 1: getUpdates berisi satu pesan; sendChatAction typing;
        // lalu sendMessage balasan. Putaran 2: getUpdates kosong.
        // Total 4 permintaan HTTP.
        let (base, pegangan) = crate::server_mock(5, |permintaan| {
            if permintaan.contains("/setMyCommands") {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else if permintaan.contains("/getUpdates") && permintaan.contains("offset=14") {
                (200, r#"{"ok":true,"result":[]}"#.to_string())
            } else if permintaan.contains("/getUpdates") {
                (
                    200,
                    r#"{"ok":true,"result":[{"update_id":13,"message":{"message_id":5,"text":"halo mon","from":{"id":99,"username":"emman"},"chat":{"id":99,"type":"private"}}}]}"#
                        .to_string(),
                )
            } else if permintaan.contains("/sendChatAction") {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else if permintaan.contains("/sendMessage") {
                (200, r#"{"ok":true,"result":{"message_id":6}}"#.to_string())
            } else {
                (404, r#"{"ok":false,"description":"tidak dikenal"}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-poll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("offset.txt"));
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let opsi = OpsiPollingTelegram {
            timeout_detik: 1,
            jeda_galat: Duration::from_millis(10),
            maks_putaran: Some(2),
        };
        let berhenti = AtomicBool::new(false);
        let mut diterima: Vec<String> = Vec::new();
        let jumlah = {
            let mut penangan = |p: &PesanMasuk| {
                diterima.push(p.teks.clone());
                Ok(Some(format!("halo juga, {}", p.pengirim)))
            };
            tg.jalankan_polling(&berkas, &opsi, &berhenti, &mut penangan)
                .unwrap()
        };
        assert_eq!(jumlah, 1);
        assert_eq!(diterima, ["halo mon"]);
        assert_eq!(berkas.muat().unwrap(), Some(14));
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 5);
        // Menu perintah didaftarkan sekali saat polling mulai.
        assert!(permintaan[0].contains("/setMyCommands"), "{}", permintaan[0]);
        assert!(permintaan[0].contains(r#""command":"start""#), "{}", permintaan[0]);
        assert!(permintaan[1].contains("timeout=1"), "{}", permintaan[1]);
        // Indikator mengetik dikirim sebelum penangan/balasan.
        assert!(permintaan[2].contains("/sendChatAction"), "{}", permintaan[2]);
        assert!(permintaan[2].contains(r#""action":"typing""#), "{}", permintaan[2]);
        assert!(permintaan[3].contains("/sendMessage"), "{}", permintaan[3]);
        assert!(permintaan[3].contains("halo juga, emman"), "{}", permintaan[3]);
        // Putaran kedua memakai offset tersimpan.
        assert!(permintaan[4].contains("offset=14"), "{}", permintaan[4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn polling_galat_penangan_tidak_membunuh_loop_offset_maju() {
        use std::sync::atomic::AtomicBool;
        // getUpdates 1 pesan -> sendChatAction -> penangan gagal ->
        // pemberitahuan sendMessage -> putaran 2 getUpdates kosong.
        // Loop harus tetap hidup.
        let (base, pegangan) = crate::server_mock(5, |permintaan| {
            if permintaan.contains("/setMyCommands") {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else if permintaan.contains("/sendChatAction") {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else if permintaan.contains("/sendMessage") {
                (200, r#"{"ok":true,"result":{"message_id":9}}"#.to_string())
            } else if permintaan.contains("offset=2") {
                (200, r#"{"ok":true,"result":[]}"#.to_string())
            } else {
                (
                    200,
                    r#"{"ok":true,"result":[{"update_id":1,"message":{"message_id":1,"text":"x","chat":{"id":1}}}]}"#
                        .to_string(),
                )
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-galat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("offset.txt"));
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let opsi = OpsiPollingTelegram {
            timeout_detik: 0,
            jeda_galat: Duration::from_millis(1),
            maks_putaran: Some(2),
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |_: &PesanMasuk| Err("penangan gagal".to_string());
        let jumlah = tg
            .jalankan_polling(&berkas, &opsi, &berhenti, &mut penangan)
            .unwrap();
        assert_eq!(jumlah, 1);
        assert_eq!(berkas.muat().unwrap(), Some(2));
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[2].contains("/sendChatAction"), "{}", permintaan[2]);
        assert!(permintaan[3].contains("/sendMessage"), "{}", permintaan[3]);
        assert!(permintaan[3].contains("gagal memproses"), "{}", permintaan[3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

#[test]
    fn kartu_aktivitas_satu_pesan_diedit() {
        use std::sync::atomic::AtomicBool;
        // setMyCommands, getUpdates(1 pesan), sendChatAction,
        // sendMessage kartu, editMessageText final, sendMessage balasan,
        // getUpdates kosong. Kartu TIDAK dikirim ulang per tool.
        let (base, pegangan) = crate::server_mock(7, |permintaan| {
            if permintaan.contains("/setMyCommands") || permintaan.contains("/sendChatAction") {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else if permintaan.contains("/editMessageText") {
                (200, r#"{"ok":true,"result":{"message_id":50}}"#.to_string())
            } else if permintaan.contains("/sendMessage") {
                (200, r#"{"ok":true,"result":{"message_id":50}}"#.to_string())
            } else if permintaan.contains("offset=2") {
                (200, r#"{"ok":true,"result":[]}"#.to_string())
            } else {
                (200, r#"{"ok":true,"result":[{"update_id":1,"message":{"message_id":1,"text":"jalankan tes","chat":{"id":99}}}]}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-kartu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("offset.txt"));
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let opsi = OpsiPollingTelegram {
            timeout_detik: 0,
            jeda_galat: Duration::from_millis(1),
            maks_putaran: Some(2),
        };
        struct PenanganTool;
        impl crate::PenanganPesan for PenanganTool {
            fn tangani(&mut self, _: &PesanMasuk) -> Hasil<Option<String>> {
                Ok(Some("beres".into()))
            }
            fn tangani_dengan_progres(
                &mut self,
                _: &PesanMasuk,
                progres: &mut dyn FnMut(&monclaw_core::PeristiwaTool),
            ) -> Hasil<Option<String>> {
                progres(&monclaw_core::PeristiwaTool {
                    nama: "exec".into(),
                    ringkasan: "cargo test".into(),
                    selesai: false,
                    galat: false,
                    durasi_ms: 0,
                });
                progres(&monclaw_core::PeristiwaTool {
                    nama: "exec".into(),
                    ringkasan: "cargo test".into(),
                    selesai: true,
                    galat: false,
                    durasi_ms: 3200,
                });
                Ok(Some("beres".into()))
            }
        }
        let berhenti = AtomicBool::new(false);
        let jumlah = tg
            .jalankan_polling(&berkas, &opsi, &berhenti, &mut PenanganTool)
            .unwrap();
        assert_eq!(jumlah, 1);
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 7, "{permintaan:?}");
        // Kartu dikirim sekali dengan baris ⏳ exec cargo test.
        assert!(permintaan[3].contains("/sendMessage"), "{}", permintaan[3]);
        assert!(permintaan[3].contains("MonClaw bekerja"), "{}", permintaan[3]);
        assert!(permintaan[3].contains("cargo test"), "{}", permintaan[3]);
        // Lalu pesan yang SAMA (message_id 50) diedit jadi ✅ Selesai
        // dengan baris ✅ exec · 3,2 dtk — bukan pesan baru.
        assert!(permintaan[4].contains("/editMessageText"), "{}", permintaan[4]);
        assert!(permintaan[4].contains(r#""message_id":50"#), "{}", permintaan[4]);
        assert!(permintaan[4].contains("Selesai"), "{}", permintaan[4]);
        assert!(permintaan[4].contains("3,2 dtk"), "{}", permintaan[4]);
        // Balasan final terpisah sesudah kartu ditutup.
        assert!(permintaan[5].contains("/sendMessage"), "{}", permintaan[5]);
        assert!(permintaan[5].contains("beres"), "{}", permintaan[5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn payload_sunting_dan_format_durasi() {
        let p = buat_payload_sunting_telegram("99", "50", "<b>halo</b>").unwrap();
        assert_eq!(p["message_id"], 50);
        assert_eq!(p["parse_mode"], "HTML");
        assert!(buat_payload_sunting_telegram("99", "bukan", "x").is_err());
        assert_eq!(format_durasi_tool(850), "850 ms");
        assert_eq!(format_durasi_tool(3200), "3,2 dtk");
    }

    #[test]
    fn pecah_teks_panjang_dan_petunjuk_galat() {
        let panjang = "a".repeat(9000);
        let potongan = pecah_teks_telegram(&panjang, 4096);
        assert_eq!(potongan.len(), 3);
        assert!(potongan.iter().all(|p| p.chars().count() <= 4096));
        assert_eq!(potongan.concat(), panjang);
        let kata = format!("{} {}", "kata ".repeat(1000), "akhir");
        let potongan = pecah_teks_telegram(&kata, 4096);
        assert!(potongan.iter().all(|p| p.chars().count() <= 4096));
        assert!(petunjuk_galat_telegram(401).contains("@BotFather"));
        assert!(petunjuk_galat_telegram(409).contains("webhook"));
        let galat = json!({"ok": false, "error_code": 409, "description": "Conflict: terminated by other getUpdates request"});
        assert!(urai_get_me_telegram(&galat).unwrap_err().contains("instance lain"));
    }

    #[test]
    fn urai_media_masuk_caption_dan_file_id() {
        let v = json!({"ok": true, "result": [
            {"update_id": 1, "message": {"message_id": 10, "caption": "lihat ini",
                "photo": [
                    {"file_id": "kecil", "file_size": 100, "width": 90, "height": 90},
                    {"file_id": "besar", "file_size": 5000, "width": 800, "height": 600}],
                "from": {"id": 99, "username": "emman"}, "chat": {"id": 99}}},
            {"update_id": 2, "message": {"message_id": 11,
                "voice": {"file_id": "suara1", "mime_type": "audio/ogg", "file_size": 1234, "duration": 3},
                "from": {"id": 99}, "chat": {"id": 99}}},
            {"update_id": 3, "message": {"message_id": 12, "caption": "lagu",
                "audio": {"file_id": "audio1", "mime_type": "audio/mpeg", "file_name": "lagu.mp3"},
                "from": {"id": 99}, "chat": {"id": 99}}},
            {"update_id": 4, "message": {"message_id": 13,
                "document": {"file_id": "dok1", "mime_type": "application/pdf", "file_name": "laporan.pdf", "file_size": 999},
                "from": {"id": 99}, "chat": {"id": 99}}},
            {"update_id": 5, "message": {"message_id": 14, "caption": "klip",
                "video": {"file_id": "vid1", "mime_type": "video/mp4", "file_name": "klip.mp4"},
                "from": {"id": 99}, "chat": {"id": 99}}},
            {"update_id": 6, "message": {"message_id": 15,
                "sticker": {"file_id": "stiker1"},
                "from": {"id": 99}, "chat": {"id": 99}}}
        ]});
        let pesan = urai_pembaruan_telegram(&v).unwrap();
        assert_eq!(pesan.len(), 5, "stiker dilewati: {pesan:?}");
        assert_eq!(pesan[0].teks, "lihat ini", "caption jadi teks");
        assert_eq!(pesan[0].lampiran[0].jenis, "photo");
        assert_eq!(pesan[0].lampiran[0].id.as_deref(), Some("besar"), "ukuran terbesar");
        assert_eq!(pesan[0].lampiran[0].ukuran, Some(5000));
        assert_eq!(pesan[0].lampiran[0].caption.as_deref(), Some("lihat ini"));
        assert_eq!(pesan[1].lampiran[0].jenis, "voice");
        assert_eq!(pesan[1].lampiran[0].mime.as_deref(), Some("audio/ogg"));
        assert_eq!(pesan[2].lampiran[0].jenis, "audio");
        assert_eq!(pesan[2].lampiran[0].nama_berkas.as_deref(), Some("lagu.mp3"));
        assert_eq!(pesan[3].lampiran[0].jenis, "document");
        assert_eq!(pesan[3].lampiran[0].nama_berkas.as_deref(), Some("laporan.pdf"));
        assert_eq!(pesan[4].lampiran[0].jenis, "video");
        assert_eq!(pesan[4].teks, "klip");
    }

    #[test]
    fn multipart_media_dan_payload_reaksi_hapus() {
        let (metode, ct, badan) = buat_multipart_media_telegram(
            "99", "foto.png", "image/png", b"PNGDATA", Some("halo"), "BATAS",
        )
        .unwrap();
        assert_eq!(metode, "sendPhoto");
        assert!(ct.contains("boundary=BATAS"));
        let teks = String::from_utf8(badan).unwrap();
        assert!(teks.contains("name=\"chat_id\"\r\n\r\n99\r\n"), "{teks}");
        assert!(teks.contains("name=\"caption\"\r\n\r\nhalo\r\n"), "{teks}");
        assert!(teks.contains("name=\"photo\"; filename=\"foto.png\""), "{teks}");
        assert!(teks.contains("PNGDATA"), "{teks}");
        // Pemetaan metode per jenis.
        for (mime, metode, field) in [
            ("audio/ogg", "sendVoice", "voice"),
            ("audio/mpeg", "sendAudio", "audio"),
            ("video/mp4", "sendVideo", "video"),
            ("application/pdf", "sendDocument", "document"),
        ] {
            let (m, _, b) =
                buat_multipart_media_telegram("@kanal", "x.bin", mime, b"isi", None, "B").unwrap();
            assert_eq!(m, metode);
            assert!(String::from_utf8(b).unwrap().contains(&format!("name=\"{field}\"")));
        }
        assert!(buat_multipart_media_telegram(
            "99", "f.png", "image/png", b"x", Some(&"a".repeat(1025)), "B"
        )
        .is_err());
        assert!(buat_multipart_media_telegram("bukan id", "f.png", "image/png", b"x", None, "B").is_err());

        assert_eq!(
            buat_payload_reaksi_telegram("99", "10", "👍").unwrap(),
            json!({"chat_id": 99, "message_id": 10,
                   "reaction": [{"type": "emoji", "emoji": "👍"}]})
        );
        assert_eq!(
            buat_payload_reaksi_telegram("99", "10", "").unwrap()["reaction"],
            json!([]),
            "emoji kosong mencabut reaksi"
        );
        assert_eq!(
            buat_payload_hapus_telegram("-1001", "10").unwrap(),
            json!({"chat_id": -1001, "message_id": 10})
        );
        assert!(buat_payload_hapus_telegram("99", "bukan").is_err());
    }

    #[test]
    fn kirim_media_reaksi_sunting_hapus_lewat_mock() {
        let (base, pegangan) = crate::server_mock(4, |permintaan| {
            if permintaan.contains("/sendPhoto") {
                (200, r#"{"ok":true,"result":{"message_id":20}}"#.to_string())
            } else if permintaan.contains("/setMessageReaction")
                || permintaan.contains("/editMessageText")
                || permintaan.contains("/deleteMessage")
            {
                (200, r#"{"ok":true,"result":true}"#.to_string())
            } else {
                (404, r#"{"ok":false,"description":"tidak dikenal"}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let berkas = dir.join("foto.png");
        std::fs::write(&berkas, b"PNGDATA").unwrap();
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        assert_eq!(tg.kirim_media("99", &berkas, Some("caption ku")).unwrap(), "20");
        tg.reaksi("99", "20", "🔥").unwrap();
        tg.sunting("99", "20", "teks **baru**").unwrap();
        tg.hapus("99", "20").unwrap();
        // Berkas tidak ada: galat sebelum jaringan.
        assert!(tg.kirim_media("99", &dir.join("tidak-ada.png"), None).is_err());
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 4);
        assert!(permintaan[0].contains("/sendPhoto"), "{}", permintaan[0]);
        assert!(permintaan[0].contains("multipart/form-data; boundary="), "{}", permintaan[0]);
        assert!(permintaan[0].contains("caption ku") && permintaan[0].contains("PNGDATA"), "{}", permintaan[0]);
        assert!(permintaan[1].contains("/setMessageReaction"), "{}", permintaan[1]);
        assert!(permintaan[1].contains("🔥"), "{}", permintaan[1]);
        assert!(permintaan[2].contains("/editMessageText"), "{}", permintaan[2]);
        assert!(permintaan[2].contains("<b>baru</b>"), "{}", permintaan[2]);
        assert!(permintaan[3].contains("/deleteMessage"), "{}", permintaan[3]);
        assert!(permintaan[3].contains(r#""message_id":20"#), "{}", permintaan[3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kirim_panjang_dipecah_ke_mock() {
        let (base, pegangan) = crate::server_mock(2, |_| {
            (200, r#"{"ok":true,"result":{"message_id":7}}"#.to_string())
        });
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let id = tg.kirim("99", &"b".repeat(5000)).unwrap();
        assert_eq!(id, "7");
        assert_eq!(pegangan.join().unwrap().len(), 2);
    }

}
