//! Registry gateway bersama antar-koneksi: perangkat terpairing, node,
//! antrean invoke/pending-work, persetujuan exec, presence, dan keadaan
//! kecil lain (talk/tts/agen tambahan/kanal/grup sesi) yang di TS hidup
//! di subsistem masing-masing (src/infra/device-pairing*, node-registry,
//! exec-approval-manager, presence).
//!
//! Persistensi: satu berkas JSON `<state>/gateway-registry.json`
//! (mode 0600 lewat `tulis_aman`). Token perangkat TIDAK disimpan mentah:
//! hanya hash SHA-256-nya. Presence + daftar koneksi hanya runtime.
//!
//! Dokumen disimpan sebagai `serde_json::Value` per seksi supaya bidang
//! yang tidak dikenal versi ini tidak hilang saat ditulis ulang.

use monclaw_core::{tulis_aman, Config};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn sekarang_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// SHA-256 (FIPS 180-4) minimal untuk hash token perangkat.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
        0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for blok in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([blok[i * 4], blok[i * 4 + 1], blok[i * 4 + 2], blok[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

fn acak_bytes(n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() { return buf; }
    }
    // Cadangan (bukan untuk rahasia jangka panjang bila urandom gagal):
    // campur waktu + pid + alamat stack lewat SHA-256 berantai.
    let mut benih = format!("{}-{}-{:p}", sekarang_ms(), std::process::id(), &buf);
    let mut hasil = Vec::new();
    while hasil.len() < n {
        benih = sha256_hex(benih.as_bytes());
        hasil.extend_from_slice(benih.as_bytes());
    }
    hasil.truncate(n);
    hasil
}

/// Token acak hex 64 karakter (32 byte entropi).
pub fn token_acak() -> String {
    acak_bytes(32).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn base64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for potong in data.chunks(3) {
        let n = potong.len();
        let b = [potong[0], *potong.get(1).unwrap_or(&0), *potong.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        if n > 1 { out.push(T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char); }
        if n > 2 { out.push(T[(b[2] & 63) as usize] as char); }
    }
    out
}

/// Satu koneksi WS yang sudah connect (operator atau node).
pub struct Koneksi {
    pub conn_id: String,
    pub role: String,
    pub device_id: Option<String>,
    pub client_id: String,
    pub mode: String,
    pub scopes: Vec<String>,
    pub terhubung_ms: u64,
    pub aktivitas: Option<Value>,
    pub pengirim: crate::protocol::PengirimFrame,
}

impl Koneksi {
    pub fn entri_presence(&self) -> Value {
        let mut e = json!({
            "connectionId": self.conn_id,
            "clientId": self.client_id,
            "mode": self.mode,
            "ts": sekarang_ms(),
            "connectedAtMs": self.terhubung_ms,
            "roles": [self.role],
            "scopes": self.scopes,
        });
        if let Some(d) = &self.device_id { e["deviceId"] = json!(d); }
        if let Some(a) = &self.aktivitas { e["activity"] = a.clone(); }
        e
    }
}

struct Isi {
    /// Dokumen persisten (seksi-seksi JSON).
    dok: Value,
    koneksi: Vec<Koneksi>,
}

pub struct Registry {
    jalur: PathBuf,
    isi: Mutex<Isi>,
    berubah: Condvar,
    /// Config bersama: config.set/patch/apply mengubah ini + berkas,
    /// koneksi lain melihat nilai baru lewat config.get.
    pub config: Mutex<Config>,
    pub mulai_ms: u64,
}

fn dok_bawaan() -> Value {
    let mut dok = json!({
        "pendingDevices": [],
        "pairedDevices": [],
        "nodes": {},
        "pendingWork": {},
        "invokes": [],
        "approvals": [],
        "grants": [],
        "execApprovals": {"version": 1, "defaults": {}, "agents": {}},
        "execApprovalsNode": {},
        "setupCodes": [],
        "pairCodes": [],
        "talk": {},
        "tts": {"enabled": false, "provider": null, "persona": null},
        "agents": [],
        "channels": {},
        "channelPairing": [],
        "channelAllowlist": {},
        "cronRuns": [],
        "sessionMeta": {},
        "sessionGroups": [],
    });
    // Seksi metode lanjutan (lanjut.rs); dipisah supaya makro json!
    // tidak melewati batas rekursi.
    if let Some(obj) = dok.as_object_mut() {
        for (kunci, nilai) in [
            ("users", json!([])), ("boards", json!({})),
            ("boardTickets", json!({})), ("workBoards", json!([])),
            ("workCards", json!([])), ("wizardSessions", json!([])),
            ("questions", json!([])), ("taskSuggestions", json!([])),
            ("themes", json!({})), ("pluginState", json!({})),
            ("pluginControlUiReports", json!({})),
            ("mcpModelContext", json!({})), ("mcpEvents", json!([])),
            ("auditLog", json!([])), ("authConnect", json!([])),
            ("cronScratch", json!({})), ("voicewake", json!({})),
            ("backup", json!({})), ("heartbeat", json!({})),
            ("systemEvents", json!([])), ("mentions", json!([])),
            ("progressCards", json!({})),
        ] {
            obj.insert(kunci.to_string(), nilai);
        }
    }
    dok
}

impl Registry {
    pub fn baru(state_dir: &PathBuf, config: Config) -> Arc<Self> {
        let jalur = state_dir.join("gateway-registry.json");
        let mut dok = dok_bawaan();
        if let Ok(teks) = std::fs::read_to_string(&jalur) {
            if let Ok(tersimpan) = serde_json::from_str::<Value>(&teks) {
                if let (Some(dst), Some(src)) = (dok.as_object_mut(), tersimpan.as_object()) {
                    for (k, v) in src { dst.insert(k.clone(), v.clone()); }
                }
            }
        }
        Arc::new(Self {
            jalur,
            isi: Mutex::new(Isi { dok, koneksi: Vec::new() }),
            berubah: Condvar::new(),
            config: Mutex::new(config),
            mulai_ms: sekarang_ms(),
        })
    }

    pub fn jalur(&self) -> &PathBuf { &self.jalur }

    fn simpan_dok(&self, dok: &Value) {
        if let Some(induk) = self.jalur.parent() {
            let _ = std::fs::create_dir_all(induk);
        }
        if let Ok(teks) = serde_json::to_string_pretty(dok) {
            let _ = tulis_aman(&self.jalur, &(teks + "\n"));
        }
    }

    /// Baca dokumen (klon) tanpa mengubah.
    pub fn baca<T>(&self, f: impl FnOnce(&Value) -> T) -> T {
        let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        f(&isi.dok)
    }

    /// Ubah dokumen, persist, bangunkan penunggu (invoke/approval).
    pub fn ubah<T>(&self, f: impl FnOnce(&mut Value) -> T) -> T {
        let hasil = {
            let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
            let hasil = f(&mut isi.dok);
            let dok = isi.dok.clone();
            self.simpan_dok(&dok);
            hasil
        };
        self.berubah.notify_all();
        hasil
    }

    /// Tunggu sampai `cek(dok)` menghasilkan Some atau timeout habis.
    pub fn tunggu<T>(&self, timeout: Duration,
                     cek: impl Fn(&Value) -> Option<T>) -> Option<T> {
        let batas = Instant::now() + timeout;
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(h) = cek(&isi.dok) { return Some(h); }
            let sisa = batas.saturating_duration_since(Instant::now());
            if sisa.is_zero() { return None; }
            let (baru, _) = self.berubah
                .wait_timeout(isi, sisa.min(Duration::from_millis(250)))
                .unwrap_or_else(|e| e.into_inner());
            isi = baru;
        }
    }

    // ---- koneksi / presence ----

    pub fn daftar_koneksi(&self, koneksi: Koneksi) {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        isi.koneksi.retain(|k| k.conn_id != koneksi.conn_id);
        isi.koneksi.push(koneksi);
    }

    /// Lepas koneksi; kembalikan entri presence terakhirnya bila ada.
    pub fn lepas_koneksi(&self, conn_id: &str) -> Option<Value> {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        let pos = isi.koneksi.iter().position(|k| k.conn_id == conn_id)?;
        let k = isi.koneksi.remove(pos);
        Some(k.entri_presence())
    }

    pub fn presence(&self) -> Vec<Value> {
        let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        isi.koneksi.iter().map(|k| k.entri_presence()).collect()
    }

    pub fn set_aktivitas(&self, conn_id: &str, aktivitas: Option<Value>) -> bool {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        match isi.koneksi.iter_mut().find(|k| k.conn_id == conn_id) {
            Some(k) => { k.aktivitas = aktivitas; true }
            None => false,
        }
    }

    pub fn node_terhubung(&self, node_id: &str) -> bool {
        let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        isi.koneksi.iter().any(|k| k.role == "node"
            && k.device_id.as_deref() == Some(node_id))
    }

    pub fn node_terhubung_ids(&self) -> Vec<String> {
        let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        isi.koneksi.iter().filter(|k| k.role == "node")
            .filter_map(|k| k.device_id.clone()).collect()
    }

    /// Kirim frame ke semua koneksi operator (event broadcast).
    pub fn siarkan_operator(&self, frame: Value) {
        self.siarkan_operator_kecuali(frame, None);
    }

    pub fn siarkan_operator_kecuali(&self, frame: Value,
                                    kecuali_conn: Option<&str>) {
        let pengirim: Vec<_> = {
            let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
            isi.koneksi.iter().filter(|k| k.role == "operator"
                && Some(k.conn_id.as_str()) != kecuali_conn)
                .map(|k| Arc::clone(&k.pengirim)).collect()
        };
        for p in pengirim { p(frame.clone()); }
    }

    /// Kirim frame ke koneksi node tertentu. false bila node offline.
    pub fn kirim_ke_node(&self, node_id: &str, frame: Value) -> bool {
        let pengirim = {
            let isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
            isi.koneksi.iter().rev().find(|k| k.role == "node"
                && k.device_id.as_deref() == Some(node_id))
                .map(|k| Arc::clone(&k.pengirim))
        };
        match pengirim {
            Some(p) => { p(frame); true }
            None => false,
        }
    }
}

/// Akses seksi larik dokumen; buat bila bentuknya rusak/hilang.
pub fn seksi_larik<'a>(dok: &'a mut Value, nama: &str) -> &'a mut Vec<Value> {
    let obj = dok.as_object_mut().expect("dokumen registry objek");
    let entri = obj.entry(nama.to_string()).or_insert_with(|| json!([]));
    if !entri.is_array() { *entri = json!([]); }
    entri.as_array_mut().expect("larik")
}

pub fn seksi_objek<'a>(dok: &'a mut Value, nama: &str) -> &'a mut Map<String, Value> {
    let obj = dok.as_object_mut().expect("dokumen registry objek");
    let entri = obj.entry(nama.to_string()).or_insert_with(|| json!({}));
    if !entri.is_object() { *entri = json!({}); }
    entri.as_object_mut().expect("objek")
}

pub fn larik<'a>(dok: &'a Value, nama: &str) -> &'a [Value] {
    dok.get(nama).and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_vektor_dikenal() {
        // Vektor FIPS 180-4.
        assert_eq!(sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn token_dan_base64url() {
        let t = token_acak();
        assert_eq!(t.len(), 64);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(token_acak(), t);
        assert_eq!(base64url(b"halo?"), "aGFsbz8");
    }

    #[test]
    fn registry_persisten_dan_tunggu() {
        let state = std::env::temp_dir()
            .join(format!("monclaw-registry-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let reg = Registry::baru(&state, Config::default());
        reg.ubah(|dok| seksi_larik(dok, "pairedDevices")
            .push(json!({"deviceId": "dev-1"})));
        // Muat ulang dari berkas yang sama.
        let reg2 = Registry::baru(&state, Config::default());
        assert_eq!(reg2.baca(|dok| larik(dok, "pairedDevices").len()), 1);
        // tunggu: belum ada -> timeout pendek None; setelah ubah -> Some.
        assert!(reg2.tunggu(Duration::from_millis(30),
            |dok| larik(dok, "invokes").first().cloned()).is_none());
        let reg3 = Arc::clone(&reg2);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            reg3.ubah(|dok| seksi_larik(dok, "invokes").push(json!({"id": "i1"})));
        });
        let dapat = reg2.tunggu(Duration::from_secs(5),
            |dok| larik(dok, "invokes").first().cloned());
        assert_eq!(dapat.unwrap()["id"], "i1");
        let _ = std::fs::remove_dir_all(&state);
    }
}
