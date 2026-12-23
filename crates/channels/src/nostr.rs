//! Kanal Nostr: DM terenkripsi NIP-04 (kind 4, sama seperti ekstensi TS)
//! dan catatan publik kind 1, ditandatangani Schnorr BIP-340 murni
//! (lihat `secp256k1.rs`) dan diterbitkan ke relay lewat WebSocket
//! (termasuk tantangan AUTH NIP-42 kind 22242, yang juga dipakai Buzz).
//!
//! Env: NOSTR_PRIVATE_KEY (heks 64 atau nsec1...), NOSTR_RELAYS
//! (daftar ws/wss dipisah koma) atau NOSTR_RELAY_URL (satu relay).
//! Bawaan relay mengikuti ekstensi TS: relay.damus.io + nos.lol.
//!
//! Menerima pesan: daemon langganan relay persisten
//! ([`Nostr::jalankan_langganan`], REQ kind 1/4 bertanda `#p`).
//! Batasan jujur: NIP-17 gift-wrap belum.
//! Kunci rahasia tidak pernah muncul di Debug/pesan galat.

use crate::secp256k1::{
    bech32_encode, bytes_ke_heks, ecdh_x, heks_ke_bytes, kunci_publik_xonly,
    tanda_tangan_bip340, urai_kunci_publik, urai_kunci_rahasia, verifikasi_bip340,
};
use crate::{acak_bytes, agen_waktu_unix, base64_decode, base64_encode, env_opsional, env_wajib, pastikan_teks, Kanal, PesanMasuk};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::Duration;

const LAYANAN: &str = "Nostr";
const BATAS_TEKS: usize = 65536;

pub struct Nostr {
    rahasia: [u8; 32],
    publik: [u8; 32],
    relays: Vec<String>,
}

impl fmt::Debug for Nostr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Nostr")
            .field("rahasia", &"***")
            .field("publik", &bytes_ke_heks(&self.publik))
            .field("relays", &self.relays)
            .finish()
    }
}

impl Nostr {
    pub fn baru(rahasia: &str, relays: Vec<String>) -> Hasil<Self> {
        let rahasia = urai_kunci_rahasia(rahasia)?;
        let publik = kunci_publik_xonly(&rahasia)?;
        let relays: Vec<String> = relays
            .into_iter()
            .map(|r| r.trim().trim_end_matches('/').to_string())
            .filter(|r| !r.is_empty())
            .collect();
        if relays.is_empty() {
            return Err("Nostr butuh minimal satu relay ws:// atau wss://.".into());
        }
        for relay in &relays {
            if !relay.starts_with("ws://") && !relay.starts_with("wss://") {
                return Err(format!("URL relay Nostr tidak valid: {relay:?} (harus ws:// atau wss://)."));
            }
        }
        Ok(Self { rahasia, publik, relays })
    }

    pub fn dari_env() -> Hasil<Self> {
        let relays = match env_opsional("NOSTR_RELAYS").or_else(|| env_opsional("NOSTR_RELAY_URL")) {
            Some(daftar) => daftar.split(',').map(str::to_string).collect(),
            None => vec!["wss://relay.damus.io".into(), "wss://nos.lol".into()],
        };
        Self::baru(&env_wajib("NOSTR_PRIVATE_KEY")?, relays)
    }

    pub fn kunci_publik_heks(&self) -> String {
        bytes_ke_heks(&self.publik)
    }
    pub fn npub(&self) -> String {
        bech32_encode("npub", &self.publik)
    }

    /// Buat + tandatangani event Nostr (NIP-01).
    pub fn buat_event(&self, kind: u64, tags: Vec<Vec<String>>, content: &str) -> Hasil<Value> {
        buat_event_ditandatangani(&self.rahasia, kind, tags, content, agen_waktu_unix())
    }

    /// Terbitkan event ke semua relay; sukses bila minimal satu relay
    /// membalas OK true. Galat menyebut relay yang gagal (tanpa kunci).
    pub fn terbitkan(&self, event: &Value) -> Hasil<String> {
        let id = event.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        let mut galat = Vec::new();
        for relay in &self.relays {
            match terbitkan_ke_relay(relay, event, &self.rahasia) {
                Ok(()) => return Ok(id),
                Err(e) => galat.push(format!("{relay}: {e}")),
            }
        }
        Err(format!("Semua relay Nostr menolak/gagal: {}", galat.join("; ")))
    }

    /// DM NIP-04 ke kunci publik lawan (heks/npub).
    pub fn kirim_dm(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        let lawan = urai_kunci_publik(tujuan)?;
        let content = enkripsi_nip04(&self.rahasia, &lawan, teks)?;
        let event = self.buat_event(
            4,
            vec![vec!["p".into(), bytes_ke_heks(&lawan)]],
            &content,
        )?;
        self.terbitkan(&event)
    }

    /// Catatan publik kind 1.
    pub fn kirim_catatan(&self, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        let event = self.buat_event(1, vec![], teks)?;
        self.terbitkan(&event)
    }
}

impl Kanal for Nostr {
    fn nama(&self) -> &str {
        "nostr"
    }
    /// `tujuan` kosong/"public"/"note" = catatan publik kind 1;
    /// selain itu kunci publik lawan (heks/npub) = DM NIP-04 kind 4.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let tujuan = tujuan.trim();
        if tujuan.is_empty() || matches!(tujuan.to_ascii_lowercase().as_str(), "public" | "note" | "publik") {
            self.kirim_catatan(teks)
        } else {
            self.kirim_dm(tujuan, teks)
        }
    }
    fn uji(&self) -> Hasil<String> {
        Ok(format!(
            "Nostr siap sebagai {} ({} relay; kunci tidak diuji ke relay)",
            self.npub(),
            self.relays.len()
        ))
    }
}

// ---------- Event murni ----------

pub fn id_event(publik_heks: &str, created_at: u64, kind: u64, tags: &Value, content: &str) -> [u8; 32] {
    let serial = json!([0, publik_heks, created_at, kind, tags, content]).to_string();
    Sha256::digest(serial.as_bytes()).into()
}

pub fn buat_event_ditandatangani(
    rahasia: &[u8; 32],
    kind: u64,
    tags: Vec<Vec<String>>,
    content: &str,
    created_at: u64,
) -> Hasil<Value> {
    let publik = kunci_publik_xonly(rahasia)?;
    let publik_heks = bytes_ke_heks(&publik);
    let tags_json = json!(tags);
    let id = id_event(&publik_heks, created_at, kind, &tags_json, content);
    let aux: [u8; 32] = acak_bytes(32).try_into().expect("32 byte acak");
    let tanda = tanda_tangan_bip340(rahasia, &id, &aux)?;
    Ok(json!({
        "id": bytes_ke_heks(&id),
        "pubkey": publik_heks,
        "created_at": created_at,
        "kind": kind,
        "tags": tags_json,
        "content": content,
        "sig": bytes_ke_heks(&tanda),
    }))
}

/// Verifikasi id + tanda tangan event (wajib sebelum percaya isinya).
pub fn verifikasi_event(event: &Value) -> bool {
    let (Some(id_heks), Some(publik_heks), Some(created_at), Some(kind), Some(tags), Some(content), Some(sig_heks)) = (
        event.get("id").and_then(Value::as_str),
        event.get("pubkey").and_then(Value::as_str),
        event.get("created_at").and_then(Value::as_u64),
        event.get("kind").and_then(Value::as_u64),
        event.get("tags"),
        event.get("content").and_then(Value::as_str),
        event.get("sig").and_then(Value::as_str),
    ) else {
        return false;
    };
    let id = id_event(publik_heks, created_at, kind, tags, content);
    if bytes_ke_heks(&id) != id_heks.to_ascii_lowercase() {
        return false;
    }
    let (Some(publik), Some(sig)) = (heks_ke_bytes(publik_heks), heks_ke_bytes(sig_heks)) else {
        return false;
    };
    let (Ok(publik), Ok(sig)) = (<[u8; 32]>::try_from(publik), <[u8; 64]>::try_from(sig)) else {
        return false;
    };
    verifikasi_bip340(&publik, &id, &sig)
}

/// Enkripsi NIP-04: AES-256-CBC kunci ECDH-x, format `base64?iv=base64`.
pub fn enkripsi_nip04(rahasia: &[u8; 32], lawan_publik: &[u8; 32], teks: &str) -> Hasil<String> {
    let kunci = ecdh_x(rahasia, lawan_publik)?;
    let iv: [u8; 16] = acak_bytes(16).try_into().expect("16 byte acak");
    let cipher = crate::aes::enkripsi_cbc(&kunci, &iv, teks.as_bytes());
    Ok(format!("{}?iv={}", base64_encode(&cipher), base64_encode(&iv)))
}

pub fn dekripsi_nip04(rahasia: &[u8; 32], lawan_publik: &[u8; 32], content: &str) -> Hasil<String> {
    let (cipher_b64, iv_b64) = content
        .split_once("?iv=")
        .ok_or_else(|| "Konten NIP-04 tanpa ?iv=.".to_string())?;
    let cipher = base64_decode(cipher_b64).ok_or_else(|| "Ciphertext NIP-04 bukan base64.".to_string())?;
    let iv_vec = base64_decode(iv_b64).ok_or_else(|| "IV NIP-04 bukan base64.".to_string())?;
    let iv: [u8; 16] = iv_vec.try_into().map_err(|_| "IV NIP-04 harus 16 byte.".to_string())?;
    let kunci = ecdh_x(rahasia, lawan_publik)?;
    let terbuka = crate::aes::dekripsi_cbc(&kunci, &iv, &cipher)
        .ok_or_else(|| "Dekripsi NIP-04 gagal (kunci/padding salah).".to_string())?;
    String::from_utf8(terbuka).map_err(|_| "Hasil dekripsi NIP-04 bukan UTF-8.".to_string())
}

/// Urai event masuk jadi PesanMasuk. Kind 1 = teks publik; kind 4 =
/// DM NIP-04 yang ditujukan ke kita (butuh kunci rahasia untuk
/// dekripsi; tanpa itu event DM menghasilkan None, bukan teks cipher).
/// Tanda tangan selalu diverifikasi dulu.
pub fn urai_event_nostr(event: &Value, rahasia_kita: Option<&[u8; 32]>) -> Hasil<Option<PesanMasuk>> {
    if !verifikasi_event(event) {
        return Err("Event Nostr gagal verifikasi id/tanda tangan; ditolak.".into());
    }
    let kind = event.get("kind").and_then(Value::as_u64).unwrap_or(0);
    let pengirim = event.get("pubkey").and_then(Value::as_str).unwrap_or_default().to_string();
    let content = event.get("content").and_then(Value::as_str).unwrap_or_default();
    let teks = match kind {
        1 => content.to_string(),
        4 => {
            let Some(rahasia) = rahasia_kita else { return Ok(None) };
            let lawan = urai_kunci_publik(&pengirim)?;
            dekripsi_nip04(rahasia, &lawan, content)?
        }
        _ => return Ok(None),
    };
    if teks.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(PesanMasuk {
        kanal: "nostr".into(),
        chat_id: pengirim.clone(),
        pengirim,
        teks,
        id: event.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),

        lampiran: Vec::new(),
    }))
}

// ---------- Relay WebSocket ----------

/// Terbitkan satu event ke satu relay, tangani AUTH NIP-42 bila diminta.
pub(crate) fn terbitkan_ke_relay(relay_url: &str, event: &Value, rahasia: &[u8; 32]) -> Hasil<()> {
    let (mut soket, _respons) = crate::sambung_websocket(relay_url)
        .map_err(|e| format!("gagal menyambung relay: {e}"))?;
    {
        use tungstenite::stream::MaybeTlsStream;
        match soket.get_mut() {
            MaybeTlsStream::Plain(aliran) => {
                let _ = aliran.set_read_timeout(Some(Duration::from_secs(15)));
            }
            MaybeTlsStream::NativeTls(aliran) => {
                let _ = aliran.get_ref().set_read_timeout(Some(Duration::from_secs(15)));
            }
            _ => {}
        }
    }
    let id_event = event.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let kirim_event = |soket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>| -> Hasil<()> {
        soket
            .send(tungstenite::Message::Text(json!(["EVENT", event]).to_string()))
            .map_err(|e| format!("gagal mengirim event ke relay: {e}"))
    };
    kirim_event(&mut soket)?;
    let mut sudah_auth = false;
    for _ in 0..32 {
        let pesan = soket
            .read()
            .map_err(|e| format!("relay tidak membalas OK: {e}"))?;
        let teks = match pesan {
            tungstenite::Message::Text(t) => t,
            tungstenite::Message::Ping(data) => {
                let _ = soket.send(tungstenite::Message::Pong(data));
                continue;
            }
            tungstenite::Message::Close(_) => {
                return Err("relay menutup koneksi sebelum OK.".into());
            }
            _ => continue,
        };
        let v: Value = match serde_json::from_str(&teks) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(array) = v.as_array() else { continue };
        match array.first().and_then(Value::as_str) {
            Some("OK") => {
                let id = array.get(1).and_then(Value::as_str).unwrap_or_default();
                let diterima = array.get(2).and_then(Value::as_bool).unwrap_or(false);
                if id == id_event {
                    if diterima {
                        let _ = soket.close(None);
                        return Ok(());
                    }
                    let alasan = array.get(3).and_then(Value::as_str).unwrap_or("tanpa alasan");
                    return Err(format!("relay menolak event: {alasan}"));
                }
                // OK untuk event AUTH: kirim ulang event utama.
                if diterima && sudah_auth {
                    kirim_event(&mut soket)?;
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
                    .send(tungstenite::Message::Text(json!(["AUTH", auth_event]).to_string()))
                    .map_err(|e| format!("gagal mengirim AUTH ke relay: {e}"))?;
                sudah_auth = true;
            }
            Some("NOTICE") => {
                let catatan = array.get(1).and_then(Value::as_str).unwrap_or_default();
                if catatan.to_ascii_lowercase().contains("auth") && !sudah_auth {
                    continue; // tunggu tantangan AUTH
                }
            }
            _ => {}
        }
    }
    Err("relay tidak memberi OK setelah 32 pesan.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kunci(n: u8) -> [u8; 32] {
        let mut k = [0u8; 32];
        k[31] = n;
        k
    }

    #[test]
    fn event_kind1_dan_dm_nip04() {
        let nostr = Nostr::baru(&bytes_ke_heks(&kunci(3)), vec!["ws://127.0.0.1:9".into()]).unwrap();
        let event = nostr.buat_event(1, vec![], "halo nostr").unwrap();
        assert!(verifikasi_event(&event));
        let mut rusak = event.clone();
        rusak["content"] = json!("diubah");
        assert!(!verifikasi_event(&rusak));
        let pesan = urai_event_nostr(&event, None).unwrap().unwrap();
        assert_eq!(pesan.teks, "halo nostr");
        assert_eq!(pesan.kanal, "nostr");

        // DM NIP-04 bolak-balik antara dua kunci.
        let lawan = kunci_publik_xonly(&kunci(11)).unwrap();
        let cipher = enkripsi_nip04(&kunci(3), &lawan, "rahasia dm").unwrap();
        assert!(cipher.contains("?iv="));
        let kita = kunci_publik_xonly(&kunci(3)).unwrap();
        assert_eq!(dekripsi_nip04(&kunci(11), &kita, &cipher).unwrap(), "rahasia dm");

        let dm = buat_event_ditandatangani(
            &kunci(11),
            4,
            vec![vec!["p".into(), bytes_ke_heks(&kita)]],
            &enkripsi_nip04(&kunci(11), &kita, "hai bot").unwrap(),
            1_700_000_000,
        )
        .unwrap();
        assert!(urai_event_nostr(&dm, None).unwrap().is_none());
        let masuk = urai_event_nostr(&dm, Some(&kunci(3))).unwrap().unwrap();
        assert_eq!(masuk.teks, "hai bot");
        // Debug tidak membocorkan kunci rahasia.
        assert!(!format!("{nostr:?}").contains(&bytes_ke_heks(&kunci(3))));
    }

    #[test]
    fn terbitkan_ke_relay_mock_dengan_auth() {
        // Relay mock: minta AUTH dulu, OK-kan AUTH, lalu OK-kan event.
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let (aliran, _) = pendengar.accept().unwrap();
            let mut soket = tungstenite::accept(aliran).unwrap();
            let mut diterima = Vec::new();
            // EVENT pertama -> balas tantangan AUTH.
            let pertama = soket.read().unwrap().into_text().unwrap();
            diterima.push(pertama);
            soket
                .send(tungstenite::Message::Text(json!(["AUTH", "tantangan-1"]).to_string()))
                .unwrap();
            // AUTH -> OK.
            let auth = soket.read().unwrap().into_text().unwrap();
            let v: Value = serde_json::from_str(&auth).unwrap();
            assert_eq!(v[0], "AUTH");
            assert_eq!(v[1]["kind"], 22242);
            diterima.push(auth);
            soket
                .send(tungstenite::Message::Text(
                    json!(["OK", v[1]["id"], true, ""]).to_string(),
                ))
                .unwrap();
            // EVENT ulang -> OK.
            let kedua = soket.read().unwrap().into_text().unwrap();
            let v: Value = serde_json::from_str(&kedua).unwrap();
            diterima.push(kedua);
            soket
                .send(tungstenite::Message::Text(
                    json!(["OK", v[1]["id"], true, ""]).to_string(),
                ))
                .unwrap();
            diterima
        });
        let nostr = Nostr::baru(
            &bytes_ke_heks(&kunci(3)),
            vec![format!("ws://{alamat}")],
        )
        .unwrap();
        let id = nostr.kirim_catatan("halo relay").unwrap();
        assert_eq!(id.len(), 64);
        let diterima = pegangan.join().unwrap();
        assert_eq!(diterima.len(), 3);
        assert!(diterima[0].contains("\"kind\":1"));
    }
}

// ---------- Daemon langganan relay ----------

impl Nostr {
    /// Daemon persisten: berlangganan DM kind 4 + catatan kind 1 yang
    /// menandai kita (`#p`) ke relay (bergiliran saat putus), verifikasi
    /// + dekripsi NIP-04, serahkan ke penangan, balas sebagai DM.
    /// Pesan dari kunci sendiri dilewati. `sejak_unix` None = hanya
    /// pesan sesudah daemon mulai.
    pub fn jalankan_langganan(
        &self,
        opsi: &crate::daemon::OpsiLangganan,
        berhenti: &std::sync::atomic::AtomicBool,
        penangan: &mut dyn crate::PenanganPesan,
    ) -> Hasil<usize> {
        let sejak = opsi.sejak_unix.unwrap_or_else(agen_waktu_unix);
        let publik_heks = self.kunci_publik_heks();
        let mut dedup = crate::daemon::DedupPesan::baru(4096);
        let mut indeks_relay = 0usize;
        crate::daemon::jalankan_dengan_sambung_ulang("Nostr", opsi, berhenti, |sudah| {
            let relay = self.relays[indeks_relay % self.relays.len()].clone();
            indeks_relay += 1;
            let filter = json!({
                "kinds": [1, 4],
                "#p": [publik_heks],
                "since": sejak
            });
            let rahasia = self.rahasia;
            let publik_sendiri = publik_heks.clone();
            crate::daemon::satu_koneksi_relay_nostr(
                &relay,
                &self.rahasia,
                filter,
                opsi,
                berhenti,
                sudah,
                &mut dedup,
                &mut |event| {
                    if event.get("pubkey").and_then(Value::as_str)
                        == Some(publik_sendiri.as_str())
                    {
                        return Ok(None);
                    }
                    urai_event_nostr(event, Some(&rahasia))
                },
                &mut |pesan, balasan| self.kirim_dm(&pesan.chat_id, balasan).map(|_| ()),
                penangan,
            )
        })
    }
}
