//! Kanal IRC lewat TCP polos (port 6667). Host dari IRC_HOST, nick dari
//! IRC_NICK, port IRC_PORT (bawaan 6667), kanal bawaan IRC_CHANNEL,
//! kata sandi server/NickServ IRC_PASSWORD (opsional, dikirim sebagai
//! PASS saat registrasi).
//!
//! Catatan jujur: TLS (port 6697) belum didukung — pakai jaringan
//! tepercaya, bouncer lokal, atau server yang menerima koneksi polos.
//! SASL juga belum; hanya PASS + NICK/USER.

use crate::{env_wajib, pastikan_teks, Kanal, PenanganPesan, PesanMasuk};
use monclaw_core::Hasil;
use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const LAYANAN: &str = "IRC";
/// Batas baris IRC 512 byte termasuk CRLF; teks dibatasi lebih longgar di
/// sini dan dipecah per baris saat mengirim.
const BATAS_TEKS: usize = 4000;
const BATAS_PER_BARIS: usize = 400;

#[derive(Clone)]
pub struct Irc {
    host: String,
    port: u16,
    nick: String,
    kanal_bawaan: Option<String>,
    kata_sandi: Option<String>,
}

impl fmt::Debug for Irc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Irc")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("nick", &self.nick)
            .field("kanal_bawaan", &self.kanal_bawaan)
            .field("kata_sandi", &self.kata_sandi.as_ref().map(|_| "***"))
            .finish()
    }
}

fn pastikan_nick(nick: &str) -> Hasil<String> {
    let nick = nick.trim();
    if nick.is_empty()
        || nick.chars().any(|c| c.is_whitespace() || matches!(c, ':' | '!' | '@' | '#' | '\r' | '\n'))
    {
        return Err(format!("Nick IRC tidak valid: {nick:?}"));
    }
    Ok(nick.to_string())
}

impl Irc {
    pub fn baru(host: impl Into<String>, port: u16, nick: impl Into<String>) -> Hasil<Self> {
        let host = host.into();
        let host = host.trim().to_string();
        if host.is_empty() || host.chars().any(|c| c.is_whitespace()) {
            return Err(format!("Host IRC tidak valid: {host:?}"));
        }
        if port == 0 {
            return Err("Port IRC tidak valid: 0.".into());
        }
        Ok(Self {
            host,
            port,
            nick: pastikan_nick(&nick.into())?,
            kanal_bawaan: None,
            kata_sandi: None,
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let port = match std::env::var("IRC_PORT") {
            Ok(v) if !v.trim().is_empty() => v
                .trim()
                .parse::<u16>()
                .map_err(|_| format!("IRC_PORT tidak valid: {v:?} (harus angka 1-65535)."))?,
            _ => 6667,
        };
        let mut irc = Self::baru(env_wajib("IRC_HOST")?, port, env_wajib("IRC_NICK")?)?;
        irc.kanal_bawaan = std::env::var("IRC_CHANNEL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        irc.kata_sandi = std::env::var("IRC_PASSWORD")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Ok(irc)
    }

    pub fn dengan_kanal(mut self, kanal: impl Into<String>) -> Self {
        self.kanal_bawaan = Some(kanal.into());
        self
    }

    pub fn dengan_kata_sandi(mut self, kata_sandi: impl Into<String>) -> Self {
        self.kata_sandi = Some(kata_sandi.into());
        self
    }

    /// Sambung dan registrasi (PASS/NICK/USER), lalu JOIN kanal bawaan
    /// bila diatur. Mengembalikan sesi hidup untuk daemon.
    pub fn sambung(&self) -> Hasil<SesiIrc> {
        let alamat = format!("{}:{}", self.host, self.port);
        let aliran = monclaw_core::sambung_tcp_untuk_url(
            &format!("irc://{alamat}"), &self.host, self.port)
            .map_err(|e| format!("Gagal menyambung ke IRC {alamat}: {e}"))?;
        let _ = aliran.set_read_timeout(Some(Duration::from_millis(500)));
        let pembaca = BufReader::new(
            aliran
                .try_clone()
                .map_err(|e| format!("Gagal menggandakan soket IRC: {e}"))?,
        );
        let mut sesi = SesiIrc {
            nick: self.nick.clone(),
            aliran,
            pembaca,
        };
        if let Some(sandi) = &self.kata_sandi {
            sesi.kirim_baris(&format!("PASS {}", bersihkan_baris(sandi)))?;
        }
        sesi.kirim_baris(&format!("NICK {}", self.nick))?;
        sesi.kirim_baris(&format!("USER {} 0 * :MonClaw", self.nick))?;
        if let Some(kanal) = &self.kanal_bawaan {
            sesi.gabung(kanal)?;
        }
        Ok(sesi)
    }
}

impl Kanal for Irc {
    fn nama(&self) -> &str {
        "irc"
    }

    /// Kirim sekali-jalan: sambung, JOIN bila tujuan kanal, PRIVMSG,
    /// QUIT. Untuk daemon pakai [`Irc::sambung`] + [`SesiIrc::jalankan`]
    /// supaya tidak registrasi ulang tiap pesan. Id hasil adalah
    /// "irc:<tujuan>" karena IRC tidak memberi id pesan.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        let tujuan = pastikan_tujuan_irc(tujuan)?;
        let mut sesi = self.sambung()?;
        if tujuan.starts_with('#') || tujuan.starts_with('&') {
            sesi.gabung(&tujuan)?;
        }
        sesi.kirim_privmsg(&tujuan, teks)?;
        let _ = sesi.kirim_baris("QUIT :MonClaw selesai");
        Ok(format!("irc:{tujuan}"))
    }

    /// Uji = berhasil menyambung dan registrasi terkirim (server IRC
    /// tidak punya endpoint uji kredensial; nick bentrok baru ketahuan
    /// dari balasan 433 saat sesi berjalan).
    fn uji(&self) -> Hasil<String> {
        let mut sesi = self.sambung()?;
        let _ = sesi.kirim_baris("QUIT :MonClaw uji");
        Ok(format!(
            "{}@{}:{} (registrasi terkirim)",
            self.nick, self.host, self.port
        ))
    }
}

/// Sesi IRC hidup untuk daemon balas-otomatis.
pub struct SesiIrc {
    nick: String,
    aliran: TcpStream,
    pembaca: BufReader<TcpStream>,
}

impl SesiIrc {
    pub fn nick(&self) -> &str {
        &self.nick
    }

    pub fn kirim_baris(&mut self, baris: &str) -> Hasil<()> {
        let baris = bersihkan_baris(baris);
        self.aliran
            .write_all(format!("{baris}\r\n").as_bytes())
            .and_then(|_| self.aliran.flush())
            .map_err(|e| format!("Gagal mengirim ke IRC: {e}"))
    }

    pub fn gabung(&mut self, kanal: &str) -> Hasil<()> {
        let kanal = pastikan_tujuan_irc(kanal)?;
        self.kirim_baris(&format!("JOIN {kanal}"))
    }

    /// Kirim PRIVMSG; teks banyak baris / terlalu panjang dipecah jadi
    /// beberapa PRIVMSG supaya tidak melewati batas baris IRC.
    pub fn kirim_privmsg(&mut self, tujuan: &str, teks: &str) -> Hasil<()> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        let tujuan = pastikan_tujuan_irc(tujuan)?;
        for potong in pecah_teks_irc(teks) {
            self.kirim_baris(&buat_baris_privmsg(&tujuan, &potong))?;
        }
        Ok(())
    }

    /// Baca satu baris dari server (None saat timeout 500 ms, supaya
    /// loop bisa memeriksa bendera berhenti). PING dijawab PONG di sini.
    pub fn baca_baris(&mut self) -> Hasil<Option<String>> {
        let mut baris = String::new();
        match self.pembaca.read_line(&mut baris) {
            Ok(0) => Err("Koneksi IRC ditutup server.".into()),
            Ok(_) => {
                let baris = baris.trim_end_matches(['\r', '\n']).to_string();
                if let Some(token) = token_ping_irc(&baris) {
                    self.kirim_baris(&format!("PONG :{token}"))?;
                }
                Ok(Some(baris))
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(format!("Gagal membaca dari IRC: {e}")),
        }
    }

    /// Loop daemon: baca baris, jawab PING, serahkan PRIVMSG orang lain
    /// ke penangan, kirim balasannya ke kanal/nick asal. Berhenti rapi
    /// saat `berhenti` true atau `maks_pesan` tercapai.
    pub fn jalankan(
        &mut self,
        berhenti: &AtomicBool,
        maks_pesan: Option<usize>,
        penangan: &mut dyn PenanganPesan,
    ) -> Hasil<usize> {
        let mut tertangani = 0usize;
        loop {
            if berhenti.load(Ordering::Relaxed)
                || maks_pesan.map(|m| tertangani >= m).unwrap_or(false)
            {
                return Ok(tertangani);
            }
            let baris = match self.baca_baris()? {
                Some(b) => b,
                None => continue,
            };
            if let Some(pesan) = urai_privmsg_irc(&baris) {
                if pesan.pengirim.eq_ignore_ascii_case(&self.nick) {
                    continue;
                }
                if let Some(balasan) = penangan.tangani(&pesan)? {
                    self.kirim_privmsg(&pesan.chat_id, &balasan)?;
                }
                tertangani += 1;
            }
        }
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

/// Buang CR/LF supaya teks tidak bisa menyuntikkan perintah IRC lain.
pub fn bersihkan_baris(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\r' | '\n')).collect()
}

pub fn pastikan_tujuan_irc(tujuan: &str) -> Hasil<String> {
    let tujuan = tujuan.trim();
    if tujuan.is_empty()
        || tujuan
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ':' | ',' | '\r' | '\n'))
    {
        return Err(format!(
            "Tujuan IRC tidak valid: {tujuan:?} (kanal #nama atau nick)."
        ));
    }
    Ok(tujuan.to_string())
}

pub fn buat_baris_privmsg(tujuan: &str, teks: &str) -> String {
    format!("PRIVMSG {} :{}", tujuan, bersihkan_baris(teks))
}

/// Pecah teks jadi potongan <= BATAS_PER_BARIS karakter per baris asal.
pub fn pecah_teks_irc(teks: &str) -> Vec<String> {
    let mut hasil = Vec::new();
    for baris in teks.lines() {
        let mut sisa = baris;
        loop {
            if sisa.chars().count() <= BATAS_PER_BARIS {
                if !sisa.is_empty() {
                    hasil.push(sisa.to_string());
                }
                break;
            }
            let potong: String = sisa.chars().take(BATAS_PER_BARIS).collect();
            let byte = potong.len();
            hasil.push(potong);
            sisa = &sisa[byte..];
        }
    }
    hasil
}

/// Token PING server ("PING :abc" / ":server PING abc"), untuk dibalas PONG.
pub fn token_ping_irc(baris: &str) -> Option<String> {
    let perintah = urai_baris_irc(baris)?;
    if perintah.perintah.eq_ignore_ascii_case("PING") {
        perintah
            .trailing
            .or_else(|| perintah.parameter.first().cloned())
    } else {
        None
    }
}

/// Baris IRC terurai: [:prefix] PERINTAH [param ...] [:trailing]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarisIrc {
    pub prefix: Option<String>,
    pub perintah: String,
    pub parameter: Vec<String>,
    pub trailing: Option<String>,
}

pub fn urai_baris_irc(baris: &str) -> Option<BarisIrc> {
    let mut sisa = baris.trim_end_matches(['\r', '\n']).trim_start();
    if sisa.is_empty() {
        return None;
    }
    let prefix = if let Some(tanpa_titik) = sisa.strip_prefix(':') {
        let (prefix, rest) = tanpa_titik.split_once(' ')?;
        sisa = rest.trim_start();
        Some(prefix.to_string())
    } else {
        None
    };
    let (perintah, rest) = match sisa.split_once(' ') {
        Some((p, r)) => (p, r.trim_start()),
        None => (sisa, ""),
    };
    if perintah.is_empty() {
        return None;
    }
    let mut parameter = Vec::new();
    let mut trailing = None;
    let mut rest = rest;
    loop {
        if rest.is_empty() {
            break;
        }
        if let Some(t) = rest.strip_prefix(':') {
            trailing = Some(t.to_string());
            break;
        }
        match rest.split_once(' ') {
            Some((p, r)) => {
                parameter.push(p.to_string());
                rest = r.trim_start();
            }
            None => {
                parameter.push(rest.to_string());
                break;
            }
        }
    }
    Some(BarisIrc {
        prefix,
        perintah: perintah.to_string(),
        parameter,
        trailing,
    })
}

/// Urai PRIVMSG masuk. chat_id adalah kanal bila pesan di kanal, atau
/// nick pengirim bila pesan pribadi — keduanya tujuan balasan yang benar.
pub fn urai_privmsg_irc(baris: &str) -> Option<PesanMasuk> {
    let baris = urai_baris_irc(baris)?;
    if !baris.perintah.eq_ignore_ascii_case("PRIVMSG") {
        return None;
    }
    let target = baris.parameter.first()?;
    let teks = baris.trailing.as_deref().filter(|t| !t.is_empty())?;
    // Abaikan CTCP (\x01ACTION ...\x01) selain teks biasa.
    if teks.starts_with('\u{1}') {
        return None;
    }
    let pengirim = baris
        .prefix
        .as_deref()
        .map(|p| p.split('!').next().unwrap_or(p).to_string())
        .unwrap_or_else(|| "tidak diketahui".to_string());
    let chat_id = if target.starts_with('#') || target.starts_with('&') {
        target.clone()
    } else {
        pengirim.clone()
    };
    Some(PesanMasuk {
        kanal: "irc".into(),
        pengirim,
        chat_id,
        teks: teks.to_string(),
        id: String::new(),

        lampiran: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn urai_baris_dan_privmsg() {
        let b = urai_baris_irc(":emman!user@host PRIVMSG #monclaw :halo mon").unwrap();
        assert_eq!(b.prefix.as_deref(), Some("emman!user@host"));
        assert_eq!(b.perintah, "PRIVMSG");
        assert_eq!(b.parameter, ["#monclaw"]);
        assert_eq!(b.trailing.as_deref(), Some("halo mon"));

        let p = urai_privmsg_irc(":emman!u@h PRIVMSG #monclaw :halo mon").unwrap();
        assert_eq!(p.kanal, "irc");
        assert_eq!(p.pengirim, "emman");
        assert_eq!(p.chat_id, "#monclaw");
        assert_eq!(p.teks, "halo mon");

        // Pesan pribadi: balas ke nick pengirim.
        let p = urai_privmsg_irc(":emman!u@h PRIVMSG monclaw :hai").unwrap();
        assert_eq!(p.chat_id, "emman");

        assert!(urai_privmsg_irc(":server 001 monclaw :Selamat datang").is_none());
        assert!(urai_privmsg_irc(":emman!u@h JOIN #monclaw").is_none());
        assert!(urai_privmsg_irc(":emman!u@h PRIVMSG #x :\u{1}ACTION melambai\u{1}").is_none());
        assert!(urai_baris_irc("").is_none());

        assert_eq!(token_ping_irc("PING :irc.contoh.id").as_deref(), Some("irc.contoh.id"));
        assert_eq!(token_ping_irc(":server PING abc").as_deref(), Some("abc"));
        assert_eq!(token_ping_irc("PRIVMSG #x :PING"), None);
    }

    #[test]
    fn buat_baris_dan_pecah_teks_anti_suntik() {
        assert_eq!(
            buat_baris_privmsg("#x", "halo\r\nQUIT :jahat"),
            "PRIVMSG #x :haloQUIT :jahat"
        );
        assert_eq!(pecah_teks_irc("satu\ndua"), ["satu", "dua"]);
        let panjang = "a".repeat(900);
        let potong = pecah_teks_irc(&panjang);
        assert_eq!(potong.len(), 3);
        assert!(potong.iter().all(|p| p.chars().count() <= BATAS_PER_BARIS));
        assert!(pastikan_tujuan_irc("#monclaw").is_ok());
        assert!(pastikan_tujuan_irc("#a #b").is_err());
        assert!(pastikan_tujuan_irc("").is_err());
        assert!(Irc::baru("irc.contoh.id", 6667, "nick jelek").is_err());
        assert!(Irc::baru("", 6667, "monclaw").is_err());
    }

    #[test]
    fn sesi_mock_registrasi_ping_privmsg_balas() {
        use std::io::BufRead as _;
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (aliran, _) = pendengar.accept().unwrap();
            let mut pembaca = BufReader::new(aliran.try_clone().unwrap());
            let mut penulis = aliran;
            let mut diterima = Vec::new();
            // Baca PASS?/NICK/USER/JOIN (tanpa kata sandi: 3 baris).
            for _ in 0..3 {
                let mut baris = String::new();
                pembaca.read_line(&mut baris).unwrap();
                diterima.push(baris.trim().to_string());
            }
            penulis
                .write_all(b":server 001 monclaw :Selamat datang\r\nPING :token123\r\n:emman!u@h PRIVMSG #monclaw :halo mon\r\n")
                .unwrap();
            penulis.flush().unwrap();
            // Harus datang PONG lalu PRIVMSG balasan.
            for _ in 0..2 {
                let mut baris = String::new();
                pembaca.read_line(&mut baris).unwrap();
                diterima.push(baris.trim().to_string());
            }
            diterima
        });
        let irc = Irc::baru("127.0.0.1", port, "monclaw")
            .unwrap()
            .dengan_kanal("#monclaw");
        let mut sesi = irc.sambung().unwrap();
        let berhenti = AtomicBool::new(false);
        let mut penangan = |p: &PesanMasuk| Ok(Some(format!("halo juga {}", p.pengirim)));
        let jumlah = sesi.jalankan(&berhenti, Some(1), &mut penangan).unwrap();
        assert_eq!(jumlah, 1);
        drop(sesi);
        let diterima = server.join().unwrap();
        assert_eq!(diterima[0], "NICK monclaw");
        assert!(diterima[1].starts_with("USER monclaw"), "{diterima:?}");
        assert_eq!(diterima[2], "JOIN #monclaw");
        assert_eq!(diterima[3], "PONG :token123");
        assert_eq!(diterima[4], "PRIVMSG #monclaw :halo juga emman");
    }

    #[test]
    fn kirim_sekali_jalan_mock() {
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut aliran, _) = pendengar.accept().unwrap();
            let mut data = String::new();
            let mut penyangga = [0u8; 4096];
            loop {
                match aliran.read(&mut penyangga) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        data.push_str(&String::from_utf8_lossy(&penyangga[..n]));
                        if data.contains("QUIT") {
                            break;
                        }
                    }
                }
            }
            data
        });
        let irc = Irc::baru("127.0.0.1", port, "monclaw").unwrap();
        assert_eq!(irc.kirim("#monclaw", "halo").unwrap(), "irc:#monclaw");
        let data = server.join().unwrap();
        assert!(data.contains("JOIN #monclaw"), "{data}");
        assert!(data.contains("PRIVMSG #monclaw :halo"), "{data}");
        assert!(data.contains("QUIT"), "{data}");
        assert!(!format!("{:?}", irc.dengan_kata_sandi("rahasia")).contains("rahasia"));
    }
}
