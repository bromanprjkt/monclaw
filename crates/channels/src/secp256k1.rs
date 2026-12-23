//! secp256k1 murni (tanpa crate kripto eksternal): kunci publik x-only,
//! tanda tangan Schnorr BIP-340 (Nostr NIP-01, Buzz), ECDH untuk NIP-04,
//! dan bech32 NIP-19 (nsec/npub).
//!
//! Kenapa murni: tidak ada crate secp256k1/k256 di Cargo.lock workspace
//! dan menambah dependensi baru butuh jaringan. Aritmetika medan di sini
//! sengaja sederhana (reduksi bit-per-bit, invers Fermat) — cukup untuk
//! menandatangani/memverifikasi event kanal, BUKAN untuk pemakaian
//! berfrekuensi tinggi, dan tidak diklaim waktu-konstan terhadap serangan
//! saluran samping lokal. Kunci rahasia tidak pernah masuk pesan galat.

use monclaw_core::Hasil;
use sha2::{Digest, Sha256};

/// Bilangan 256-bit, limb little-endian.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct U256([u64; 4]);

const NOL: U256 = U256([0, 0, 0, 0]);
const SATU: U256 = U256([1, 0, 0, 0]);
/// p = 2^256 - 2^32 - 977
const P: U256 = U256([
    0xFFFFFFFEFFFFFC2F,
    0xFFFFFFFFFFFFFFFF,
    0xFFFFFFFFFFFFFFFF,
    0xFFFFFFFFFFFFFFFF,
]);
/// Orde grup n.
const N: U256 = U256([
    0xBFD25E8CD0364141,
    0xBAAEDCE6AF48A03B,
    0xFFFFFFFFFFFFFFFE,
    0xFFFFFFFFFFFFFFFF,
]);
const GX: U256 = U256([
    0x59F2815B16F81798,
    0x029BFCDB2DCE28D9,
    0x55A06295CE870B07,
    0x79BE667EF9DCBBAC,
]);
const GY: U256 = U256([
    0x9C47D08FFB10D4B8,
    0xFD17B448A6855419,
    0x5DA4FBFC0E1108A8,
    0x483ADA7726A3C465,
]);

impl U256 {
    fn dari_bytes(b: &[u8; 32]) -> Self {
        let mut limb = [0u64; 4];
        for i in 0..4 {
            let mut potongan = [0u8; 8];
            potongan.copy_from_slice(&b[24 - i * 8..32 - i * 8]);
            limb[i] = u64::from_be_bytes(potongan);
        }
        U256(limb)
    }
    fn ke_bytes(&self) -> [u8; 32] {
        let mut hasil = [0u8; 32];
        for i in 0..4 {
            hasil[24 - i * 8..32 - i * 8].copy_from_slice(&self.0[i].to_be_bytes());
        }
        hasil
    }
    fn banding(&self, lain: &U256) -> std::cmp::Ordering {
        for i in (0..4).rev() {
            match self.0[i].cmp(&lain.0[i]) {
                std::cmp::Ordering::Equal => continue,
                o => return o,
            }
        }
        std::cmp::Ordering::Equal
    }
    /// self + lain, abaikan luapan (pemanggil memastikan < modulus hasil).
    fn tambah(&self, lain: &U256) -> U256 {
        let mut hasil = [0u64; 4];
        let mut bawa = 0u128;
        for i in 0..4 {
            let s = self.0[i] as u128 + lain.0[i] as u128 + bawa;
            hasil[i] = s as u64;
            bawa = s >> 64;
        }
        U256(hasil)
    }
    /// self - lain; syarat self >= lain.
    fn kurang(&self, lain: &U256) -> U256 {
        let mut hasil = [0u64; 4];
        let mut pinjam = 0i128;
        for i in 0..4 {
            let s = self.0[i] as i128 - lain.0[i] as i128 - pinjam;
            if s < 0 {
                hasil[i] = (s + (1i128 << 64)) as u64;
                pinjam = 1;
            } else {
                hasil[i] = s as u64;
                pinjam = 0;
            }
        }
        U256(hasil)
    }
    fn bit(&self, i: usize) -> bool {
        (self.0[i / 64] >> (i % 64)) & 1 == 1
    }
    fn ganjil(&self) -> bool {
        self.0[0] & 1 == 1
    }
}

/// Reduksi nilai 512-bit modulo `m` (bit-per-bit; sederhana & teruji).
fn reduksi(nilai: &[u64; 8], m: &U256) -> U256 {
    let mut sisa = NOL;
    for i in (0..512).rev() {
        // sisa = sisa*2 + bit
        let mut bawa = (nilai[i / 64] >> (i % 64)) & 1;
        for limb in sisa.0.iter_mut() {
            let baru = (*limb << 1) | bawa;
            bawa = *limb >> 63;
            *limb = baru;
        }
        // bawa=1 berarti sisa sejati >= 2^256 (257 bit): kurangi m
        // dengan aritmetika terbungkus, hasilnya tetap benar karena
        // sisa_sejati - m < 2^256 untuk m yang dipakai di sini.
        if bawa == 1 || sisa.banding(m) != std::cmp::Ordering::Less {
            sisa = sisa.kurang(m);
        }
    }
    sisa
}

fn tambah_mod(a: &U256, b: &U256, m: &U256) -> U256 {
    let s = a.tambah(b);
    // a,b < m <= 2^256-...; bila luapan, s terbungkus dan s < a.
    if s.banding(a) == std::cmp::Ordering::Less || s.banding(m) != std::cmp::Ordering::Less {
        // (a+b) mod m = a - (m-b) bila a+b >= m.
        if *b == NOL {
            return *a;
        }
        return a.kurang(&m.kurang(b));
    }
    s
}

fn kurang_mod(a: &U256, b: &U256, m: &U256) -> U256 {
    if a.banding(b) == std::cmp::Ordering::Less {
        m.kurang(&b.kurang(a))
    } else {
        a.kurang(b)
    }
}

fn kali_mod(a: &U256, b: &U256, m: &U256) -> U256 {
    let mut hasil = [0u64; 8];
    for i in 0..4 {
        let mut bawa = 0u128;
        for j in 0..4 {
            let s = hasil[i + j] as u128 + a.0[i] as u128 * b.0[j] as u128 + bawa;
            hasil[i + j] = s as u64;
            bawa = s >> 64;
        }
        hasil[i + 4] = bawa as u64;
    }
    reduksi(&hasil, m)
}

fn pangkat_mod(basis: &U256, eksponen: &U256, m: &U256) -> U256 {
    let mut hasil = SATU;
    let mut b = *basis;
    for i in 0..256 {
        if eksponen.bit(i) {
            hasil = kali_mod(&hasil, &b, m);
        }
        b = kali_mod(&b, &b, m);
    }
    hasil
}

/// Invers modulo prima m (Fermat): a^(m-2).
fn invers_mod(a: &U256, m: &U256) -> U256 {
    pangkat_mod(a, &m.kurang(&U256([2, 0, 0, 0])), m)
}

// ---------- Titik kurva (Jacobian) ----------

#[derive(Clone, Copy)]
struct Titik {
    x: U256,
    y: U256,
    z: U256, // 0 = tak hingga
}

const TAK_HINGGA: Titik = Titik { x: NOL, y: SATU, z: NOL };

fn ganda(t: &Titik) -> Titik {
    if t.z == NOL || t.y == NOL {
        return TAK_HINGGA;
    }
    let y2 = kali_mod(&t.y, &t.y, &P);
    let s = kali_mod(&U256([4, 0, 0, 0]), &kali_mod(&t.x, &y2, &P), &P);
    let m = kali_mod(&U256([3, 0, 0, 0]), &kali_mod(&t.x, &t.x, &P), &P);
    let x = kurang_mod(&kali_mod(&m, &m, &P), &tambah_mod(&s, &s, &P), &P);
    let y4 = kali_mod(&y2, &y2, &P);
    let y = kurang_mod(
        &kali_mod(&m, &kurang_mod(&s, &x, &P), &P),
        &kali_mod(&U256([8, 0, 0, 0]), &y4, &P),
        &P,
    );
    let z = kali_mod(&U256([2, 0, 0, 0]), &kali_mod(&t.y, &t.z, &P), &P);
    Titik { x, y, z }
}

fn tambah_titik(a: &Titik, b: &Titik) -> Titik {
    if a.z == NOL {
        return *b;
    }
    if b.z == NOL {
        return *a;
    }
    let z1z1 = kali_mod(&a.z, &a.z, &P);
    let z2z2 = kali_mod(&b.z, &b.z, &P);
    let u1 = kali_mod(&a.x, &z2z2, &P);
    let u2 = kali_mod(&b.x, &z1z1, &P);
    let s1 = kali_mod(&a.y, &kali_mod(&b.z, &z2z2, &P), &P);
    let s2 = kali_mod(&b.y, &kali_mod(&a.z, &z1z1, &P), &P);
    if u1 == u2 {
        if s1 != s2 {
            return TAK_HINGGA;
        }
        return ganda(a);
    }
    let h = kurang_mod(&u2, &u1, &P);
    let r = kurang_mod(&s2, &s1, &P);
    let h2 = kali_mod(&h, &h, &P);
    let h3 = kali_mod(&h, &h2, &P);
    let x = kurang_mod(
        &kurang_mod(&kali_mod(&r, &r, &P), &h3, &P),
        &kali_mod(&U256([2, 0, 0, 0]), &kali_mod(&u1, &h2, &P), &P),
        &P,
    );
    let y = kurang_mod(
        &kali_mod(&r, &kurang_mod(&kali_mod(&u1, &h2, &P), &x, &P), &P),
        &kali_mod(&s1, &h3, &P),
        &P,
    );
    let z = kali_mod(&h, &kali_mod(&a.z, &b.z, &P), &P);
    Titik { x, y, z }
}

fn kali_skalar(skalar: &U256, titik: &Titik) -> Titik {
    let mut hasil = TAK_HINGGA;
    let mut tambah = *titik;
    for i in 0..256 {
        if skalar.bit(i) {
            hasil = tambah_titik(&hasil, &tambah);
        }
        tambah = ganda(&tambah);
    }
    hasil
}

fn ke_affine(t: &Titik) -> Option<(U256, U256)> {
    if t.z == NOL {
        return None;
    }
    let zinv = invers_mod(&t.z, &P);
    let zinv2 = kali_mod(&zinv, &zinv, &P);
    let zinv3 = kali_mod(&zinv2, &zinv, &P);
    Some((kali_mod(&t.x, &zinv2, &P), kali_mod(&t.y, &zinv3, &P)))
}

/// Angkat x menjadi titik dengan y berparitas diminta (BIP-340 lift_x).
fn angkat_x(x: &U256, y_ganjil: bool) -> Option<Titik> {
    if x.banding(&P) != std::cmp::Ordering::Less {
        return None;
    }
    let c = tambah_mod(&kali_mod(&kali_mod(x, x, &P), x, &P), &U256([7, 0, 0, 0]), &P);
    // y = c^((p+1)/4)
    let eksponen = U256([
        0xFFFFFFFFBFFFFF0C,
        0xFFFFFFFFFFFFFFFF,
        0xFFFFFFFFFFFFFFFF,
        0x3FFFFFFFFFFFFFFF,
    ]);
    let y = pangkat_mod(&c, &eksponen, &P);
    if kali_mod(&y, &y, &P) != c {
        return None;
    }
    let y = if y.ganjil() == y_ganjil { y } else { P.kurang(&y) };
    Some(Titik { x: *x, y, z: SATU })
}

fn generator() -> Titik {
    Titik { x: GX, y: GY, z: SATU }
}

fn skalar_valid(b: &[u8; 32]) -> Hasil<U256> {
    let s = U256::dari_bytes(b);
    if s == NOL || s.banding(&N) != std::cmp::Ordering::Less {
        return Err("Kunci rahasia secp256k1 di luar rentang valid.".into());
    }
    Ok(s)
}

/// Kunci publik x-only (32 byte) dari kunci rahasia 32 byte.
pub fn kunci_publik_xonly(rahasia: &[u8; 32]) -> Hasil<[u8; 32]> {
    let d = skalar_valid(rahasia)?;
    let (x, _) = ke_affine(&kali_skalar(&d, &generator()))
        .ok_or_else(|| "Kunci publik secp256k1 tak hingga.".to_string())?;
    Ok(x.ke_bytes())
}

fn hash_bertag(tag: &str, pesan: &[u8]) -> [u8; 32] {
    let tag_hash = Sha256::digest(tag.as_bytes());
    let mut h = Sha256::new();
    h.update(tag_hash);
    h.update(tag_hash);
    h.update(pesan);
    h.finalize().into()
}

/// Tanda tangan Schnorr BIP-340 atas pesan 32 byte (id event Nostr).
/// `aux` = 32 byte keacakan tambahan (boleh nol; BIP-340 tetap sah).
pub fn tanda_tangan_bip340(
    rahasia: &[u8; 32],
    pesan: &[u8; 32],
    aux: &[u8; 32],
) -> Hasil<[u8; 64]> {
    let d0 = skalar_valid(rahasia)?;
    let (px, py) = ke_affine(&kali_skalar(&d0, &generator()))
        .ok_or_else(|| "Kunci publik secp256k1 tak hingga.".to_string())?;
    let d = if py.ganjil() { N.kurang(&d0) } else { d0 };
    let t = {
        let aux_hash = hash_bertag("BIP0340/aux", aux);
        let d_bytes = d.ke_bytes();
        let mut t = [0u8; 32];
        for i in 0..32 {
            t[i] = d_bytes[i] ^ aux_hash[i];
        }
        t
    };
    let mut data_nonce = Vec::with_capacity(96);
    data_nonce.extend_from_slice(&t);
    data_nonce.extend_from_slice(&px.ke_bytes());
    data_nonce.extend_from_slice(pesan);
    let k0 = reduksi(
        &{
            let h = hash_bertag("BIP0340/nonce", &data_nonce);
            let u = U256::dari_bytes(&h);
            [u.0[0], u.0[1], u.0[2], u.0[3], 0, 0, 0, 0]
        },
        &N,
    );
    if k0 == NOL {
        return Err("Nonce BIP-340 nol; coba aux lain.".into());
    }
    let (rx, ry) = ke_affine(&kali_skalar(&k0, &generator()))
        .ok_or_else(|| "Nonce BIP-340 tak hingga.".to_string())?;
    let k = if ry.ganjil() { N.kurang(&k0) } else { k0 };
    let mut data_chal = Vec::with_capacity(96);
    data_chal.extend_from_slice(&rx.ke_bytes());
    data_chal.extend_from_slice(&px.ke_bytes());
    data_chal.extend_from_slice(pesan);
    let e = reduksi(
        &{
            let h = hash_bertag("BIP0340/challenge", &data_chal);
            let u = U256::dari_bytes(&h);
            [u.0[0], u.0[1], u.0[2], u.0[3], 0, 0, 0, 0]
        },
        &N,
    );
    let s = tambah_mod(&k, &kali_mod(&e, &d, &N), &N);
    let mut tanda = [0u8; 64];
    tanda[..32].copy_from_slice(&rx.ke_bytes());
    tanda[32..].copy_from_slice(&s.ke_bytes());
    Ok(tanda)
}

/// Verifikasi tanda tangan BIP-340.
pub fn verifikasi_bip340(publik_xonly: &[u8; 32], pesan: &[u8; 32], tanda: &[u8; 64]) -> bool {
    let px = U256::dari_bytes(publik_xonly);
    let titik_p = match angkat_x(&px, false) {
        Some(t) => t,
        None => return false,
    };
    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&tanda[..32]);
    let r = U256::dari_bytes(&r_bytes);
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&tanda[32..]);
    let s = U256::dari_bytes(&s_bytes);
    if r.banding(&P) != std::cmp::Ordering::Less || s.banding(&N) != std::cmp::Ordering::Less {
        return false;
    }
    let mut data_chal = Vec::with_capacity(96);
    data_chal.extend_from_slice(&r_bytes);
    data_chal.extend_from_slice(publik_xonly);
    data_chal.extend_from_slice(pesan);
    let e = reduksi(
        &{
            let h = hash_bertag("BIP0340/challenge", &data_chal);
            let u = U256::dari_bytes(&h);
            [u.0[0], u.0[1], u.0[2], u.0[3], 0, 0, 0, 0]
        },
        &N,
    );
    // R = s*G - e*P
    let sg = kali_skalar(&s, &generator());
    let ep = kali_skalar(&e, &titik_p);
    let ep_neg = Titik {
        x: ep.x,
        y: if ep.y == NOL { NOL } else { P.kurang(&ep.y) },
        z: ep.z,
    };
    // Negasi Jacobian: (x, -y, z) benar karena y affine = Y/Z^3.
    match ke_affine(&tambah_titik(&sg, &ep_neg)) {
        Some((rx, ry)) => rx == r && !ry.ganjil(),
        None => false,
    }
}

/// Rahasia bersama ECDH (koordinat x saja, cara NIP-04) antara kunci
/// rahasia kita dan kunci publik x-only lawan.
pub fn ecdh_x(rahasia: &[u8; 32], publik_lawan_xonly: &[u8; 32]) -> Hasil<[u8; 32]> {
    let d = skalar_valid(rahasia)?;
    let titik = angkat_x(&U256::dari_bytes(publik_lawan_xonly), false)
        .ok_or_else(|| "Kunci publik lawan bukan titik secp256k1 valid.".to_string())?;
    let (x, _) = ke_affine(&kali_skalar(&d, &titik))
        .ok_or_else(|| "ECDH menghasilkan titik tak hingga.".to_string())?;
    Ok(x.ke_bytes())
}

// ---------- Heks & bech32 (NIP-19) ----------

pub fn heks_ke_bytes(teks: &str) -> Option<Vec<u8>> {
    let teks = teks.trim();
    if teks.len() % 2 != 0 {
        return None;
    }
    (0..teks.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&teks[i..i + 2], 16).ok())
        .collect()
}

pub fn bytes_ke_heks(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

const ABJAD_BECH32: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

fn bech32_polymod(nilai: &[u8]) -> u32 {
    const GEN: [u32; 5] = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
    let mut chk = 1u32;
    for v in nilai {
        let atas = chk >> 25;
        chk = ((chk & 0x1ffffff) << 5) ^ (*v as u32);
        for i in 0..5 {
            if (atas >> i) & 1 == 1 {
                chk ^= GEN[i];
            }
        }
    }
    chk
}

fn konversi_bit(data: &[u8], dari: u32, ke: u32, pad: bool) -> Option<Vec<u8>> {
    let mut acc = 0u32;
    let mut bit = 0u32;
    let mut hasil = Vec::new();
    let maks = (1u32 << ke) - 1;
    for b in data {
        acc = (acc << dari) | (*b as u32);
        bit += dari;
        while bit >= ke {
            bit -= ke;
            hasil.push(((acc >> bit) & maks) as u8);
        }
    }
    if pad {
        if bit > 0 {
            hasil.push(((acc << (ke - bit)) & maks) as u8);
        }
    } else if bit >= dari || ((acc << (ke - bit)) & maks) != 0 {
        return None;
    }
    Some(hasil)
}

/// Encode bech32 (BIP-173, bukan bech32m) untuk npub/nsec.
pub fn bech32_encode(hrp: &str, data: &[u8]) -> String {
    let nilai5 = konversi_bit(data, 8, 5, true).expect("konversi 8->5 selalu bisa");
    let mut gabung: Vec<u8> = hrp.bytes().map(|b| b >> 5).collect();
    gabung.push(0);
    gabung.extend(hrp.bytes().map(|b| b & 31));
    gabung.extend_from_slice(&nilai5);
    gabung.extend_from_slice(&[0; 6]);
    let polymod = bech32_polymod(&gabung) ^ 1;
    let mut hasil = format!("{hrp}1");
    for v in &nilai5 {
        hasil.push(ABJAD_BECH32[*v as usize] as char);
    }
    for i in 0..6 {
        hasil.push(ABJAD_BECH32[((polymod >> (5 * (5 - i))) & 31) as usize] as char);
    }
    hasil
}

/// Decode bech32; kembalikan (hrp, data byte).
pub fn bech32_decode(teks: &str) -> Option<(String, Vec<u8>)> {
    let teks = teks.trim().to_ascii_lowercase();
    let pisah = teks.rfind('1')?;
    if pisah == 0 || pisah + 7 > teks.len() {
        return None;
    }
    let hrp = teks[..pisah].to_string();
    let mut nilai = Vec::new();
    for c in teks[pisah + 1..].bytes() {
        nilai.push(ABJAD_BECH32.iter().position(|&a| a == c)? as u8);
    }
    let mut gabung: Vec<u8> = hrp.bytes().map(|b| b >> 5).collect();
    gabung.push(0);
    gabung.extend(hrp.bytes().map(|b| b & 31));
    gabung.extend_from_slice(&nilai);
    if bech32_polymod(&gabung) != 1 {
        return None;
    }
    let data = konversi_bit(&nilai[..nilai.len() - 6], 5, 8, false)?;
    Some((hrp, data))
}

/// Urai kunci rahasia Nostr dari heks 64 karakter atau nsec1...
pub fn urai_kunci_rahasia(teks: &str) -> Hasil<[u8; 32]> {
    let teks = teks.trim();
    let byte = if teks.to_ascii_lowercase().starts_with("nsec1") {
        let (hrp, data) = bech32_decode(teks)
            .ok_or_else(|| "Kunci nsec tidak valid (bech32 rusak).".to_string())?;
        if hrp != "nsec" {
            return Err("Kunci bech32 bukan nsec.".into());
        }
        data
    } else {
        heks_ke_bytes(teks).ok_or_else(|| {
            "Kunci rahasia harus heks 64 karakter atau nsec1...".to_string()
        })?
    };
    let kunci: [u8; 32] = byte
        .try_into()
        .map_err(|_| "Kunci rahasia harus tepat 32 byte.".to_string())?;
    skalar_valid(&kunci)?;
    Ok(kunci)
}

/// Urai kunci publik x-only dari heks 64 karakter atau npub1...
pub fn urai_kunci_publik(teks: &str) -> Hasil<[u8; 32]> {
    let teks = teks.trim();
    let byte = if teks.to_ascii_lowercase().starts_with("npub1") {
        let (hrp, data) = bech32_decode(teks)
            .ok_or_else(|| "Kunci npub tidak valid (bech32 rusak).".to_string())?;
        if hrp != "npub" {
            return Err("Kunci bech32 bukan npub.".into());
        }
        data
    } else {
        heks_ke_bytes(teks)
            .ok_or_else(|| "Kunci publik harus heks 64 karakter atau npub1...".to_string())?
    };
    let kunci: [u8; 32] = byte
        .try_into()
        .map_err(|_| "Kunci publik harus tepat 32 byte.".to_string())?;
    if angkat_x(&U256::dari_bytes(&kunci), false).is_none() {
        return Err("Kunci publik bukan titik secp256k1 valid.".into());
    }
    Ok(kunci)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kunci_publik_vektor_dikenal() {
        // d=1 -> titik generator.
        let mut satu = [0u8; 32];
        satu[31] = 1;
        assert_eq!(
            bytes_ke_heks(&kunci_publik_xonly(&satu).unwrap()),
            "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
        );
        // Vektor uji BIP-340 nomor 0: d=3.
        let mut tiga = [0u8; 32];
        tiga[31] = 3;
        assert_eq!(
            bytes_ke_heks(&kunci_publik_xonly(&tiga).unwrap()),
            "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
        );
    }

    #[test]
    fn bip340_tanda_dan_verifikasi() {
        // Vektor BIP-340 #0: d=3, aux=0, pesan=0 -> tanda tangan dikenal.
        let mut tiga = [0u8; 32];
        tiga[31] = 3;
        let tanda = tanda_tangan_bip340(&tiga, &[0u8; 32], &[0u8; 32]).unwrap();
        assert_eq!(
            bytes_ke_heks(&tanda),
            "e907831f80848d1069a5371b402410364bdf1c5f8307b0084c55f1ce2dca821525f66a4a85ea8b71e482a74f382d2ce5ebeee8fdb2172f477df4900d310536c0"
        );
        // Deterministik untuk aux yang sama (sifat BIP-340).
        assert_eq!(tanda, tanda_tangan_bip340(&tiga, &[0u8; 32], &[0u8; 32]).unwrap());
        let publik = kunci_publik_xonly(&tiga).unwrap();
        assert!(verifikasi_bip340(&publik, &[0u8; 32], &tanda));
        let mut rusak = tanda;
        rusak[40] ^= 1;
        assert!(!verifikasi_bip340(&publik, &[0u8; 32], &rusak));
        assert!(!verifikasi_bip340(&publik, &[1u8; 32], &tanda));
    }

    #[test]
    fn ecdh_simetris_dan_bech32() {
        let mut a = [0u8; 32];
        a[31] = 7;
        let mut b = [0u8; 32];
        b[31] = 11;
        let pa = kunci_publik_xonly(&a).unwrap();
        let pb = kunci_publik_xonly(&b).unwrap();
        assert_eq!(ecdh_x(&a, &pb).unwrap(), ecdh_x(&b, &pa).unwrap());

        let npub = bech32_encode("npub", &pa);
        assert!(npub.starts_with("npub1"));
        assert_eq!(urai_kunci_publik(&npub).unwrap(), pa);
        let nsec = bech32_encode("nsec", &a);
        assert_eq!(urai_kunci_rahasia(&nsec).unwrap(), a);
        assert!(urai_kunci_rahasia("nsec1rusak").is_err());
        assert!(urai_kunci_rahasia(&"00".repeat(32)).is_err());
    }
}
