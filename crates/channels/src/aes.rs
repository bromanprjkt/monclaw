//! AES-256-CBC murni untuk enkripsi DM Nostr NIP-04 (tidak ada crate
//! aes di Cargo.lock). S-box dibangkitkan dari definisi GF(2^8) supaya
//! tidak ada tabel 256 entri yang bisa salah ketik; kebenaran diuji
//! terhadap vektor FIPS-197. Bukan waktu-konstan; hanya untuk DM kanal.

fn kali_gf(mut a: u8, mut b: u8) -> u8 {
    let mut hasil = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            hasil ^= a;
        }
        let atas = a & 0x80;
        a <<= 1;
        if atas != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    hasil
}

fn sbox(nilai: u8) -> u8 {
    // Tabel dibangkitkan sekali dari definisi GF(2^8) lalu di-cache:
    // AES-GCM Reef mengenkripsi sampai 32 KiB per pesan, pencarian
    // invers per byte terlalu lambat untuk itu.
    static TABEL: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
    let tabel = TABEL.get_or_init(|| {
        let mut tabel = [0u8; 256];
        for (nilai, entri) in tabel.iter_mut().enumerate() {
            let nilai = nilai as u8;
            // Invers multiplikatif GF(2^8) (0 -> 0), lalu affine AES.
            let invers = if nilai == 0 {
                0
            } else {
                (1u16..=255)
                    .map(|k| k as u8)
                    .find(|&k| kali_gf(nilai, k) == 1)
                    .expect("setiap elemen tak-nol GF punya invers")
            };
            let mut s = invers;
            for geser in 1..=4 {
                s ^= invers.rotate_left(geser);
            }
            *entri = s ^ 0x63;
        }
        tabel
    });
    tabel[nilai as usize]
}

fn inv_sbox(nilai: u8) -> u8 {
    static TABEL: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
    let tabel = TABEL.get_or_init(|| {
        let mut tabel = [0u8; 256];
        for k in 0u16..=255 {
            tabel[sbox(k as u8) as usize] = k as u8;
        }
        tabel
    });
    tabel[nilai as usize]
}

/// Ekspansi kunci AES-256: 15 kunci ronde x 16 byte.
fn kunci_ronde(kunci: &[u8; 32]) -> [[u8; 16]; 15] {
    let mut kata = [[0u8; 4]; 60];
    for i in 0..8 {
        kata[i].copy_from_slice(&kunci[i * 4..i * 4 + 4]);
    }
    let mut rcon = 1u8;
    for i in 8..60 {
        let mut temp = kata[i - 1];
        if i % 8 == 0 {
            temp = [sbox(temp[1]) ^ rcon, sbox(temp[2]), sbox(temp[3]), sbox(temp[0])];
            rcon = kali_gf(rcon, 2);
        } else if i % 8 == 4 {
            temp = [sbox(temp[0]), sbox(temp[1]), sbox(temp[2]), sbox(temp[3])];
        }
        for j in 0..4 {
            kata[i][j] = kata[i - 8][j] ^ temp[j];
        }
    }
    let mut hasil = [[0u8; 16]; 15];
    for ronde in 0..15 {
        for kolom in 0..4 {
            hasil[ronde][kolom * 4..kolom * 4 + 4].copy_from_slice(&kata[ronde * 4 + kolom]);
        }
    }
    hasil
}

fn tambah_kunci(state: &mut [u8; 16], kunci: &[u8; 16]) {
    for i in 0..16 {
        state[i] ^= kunci[i];
    }
}

fn geser_baris(state: &mut [u8; 16], balik: bool) {
    let lama = *state;
    for baris in 0..4 {
        for kolom in 0..4 {
            let sumber_kolom = if balik {
                (kolom + 4 - baris) % 4
            } else {
                (kolom + baris) % 4
            };
            state[kolom * 4 + baris] = lama[sumber_kolom * 4 + baris];
        }
    }
}

fn campur_kolom(state: &mut [u8; 16], balik: bool) {
    for kolom in 0..4 {
        let a = [
            state[kolom * 4],
            state[kolom * 4 + 1],
            state[kolom * 4 + 2],
            state[kolom * 4 + 3],
        ];
        let hasil = if balik {
            [
                kali_gf(a[0], 14) ^ kali_gf(a[1], 11) ^ kali_gf(a[2], 13) ^ kali_gf(a[3], 9),
                kali_gf(a[0], 9) ^ kali_gf(a[1], 14) ^ kali_gf(a[2], 11) ^ kali_gf(a[3], 13),
                kali_gf(a[0], 13) ^ kali_gf(a[1], 9) ^ kali_gf(a[2], 14) ^ kali_gf(a[3], 11),
                kali_gf(a[0], 11) ^ kali_gf(a[1], 13) ^ kali_gf(a[2], 9) ^ kali_gf(a[3], 14),
            ]
        } else {
            [
                kali_gf(a[0], 2) ^ kali_gf(a[1], 3) ^ a[2] ^ a[3],
                a[0] ^ kali_gf(a[1], 2) ^ kali_gf(a[2], 3) ^ a[3],
                a[0] ^ a[1] ^ kali_gf(a[2], 2) ^ kali_gf(a[3], 3),
                kali_gf(a[0], 3) ^ a[1] ^ a[2] ^ kali_gf(a[3], 2),
            ]
        };
        state[kolom * 4..kolom * 4 + 4].copy_from_slice(&hasil);
    }
}

pub fn enkripsi_blok(kunci: &[u8; 32], blok: &[u8; 16]) -> [u8; 16] {
    let ronde = kunci_ronde(kunci);
    let mut state = *blok;
    tambah_kunci(&mut state, &ronde[0]);
    for r in 1..14 {
        for b in state.iter_mut() {
            *b = sbox(*b);
        }
        geser_baris(&mut state, false);
        campur_kolom(&mut state, false);
        tambah_kunci(&mut state, &ronde[r]);
    }
    for b in state.iter_mut() {
        *b = sbox(*b);
    }
    geser_baris(&mut state, false);
    tambah_kunci(&mut state, &ronde[14]);
    state
}

pub fn dekripsi_blok(kunci: &[u8; 32], blok: &[u8; 16]) -> [u8; 16] {
    let ronde = kunci_ronde(kunci);
    let mut state = *blok;
    tambah_kunci(&mut state, &ronde[14]);
    for r in (1..14).rev() {
        geser_baris(&mut state, true);
        for b in state.iter_mut() {
            *b = inv_sbox(*b);
        }
        tambah_kunci(&mut state, &ronde[r]);
        campur_kolom(&mut state, true);
    }
    geser_baris(&mut state, true);
    for b in state.iter_mut() {
        *b = inv_sbox(*b);
    }
    tambah_kunci(&mut state, &ronde[0]);
    state
}

/// AES-256-CBC + padding PKCS#7 (bentuk NIP-04).
pub fn enkripsi_cbc(kunci: &[u8; 32], iv: &[u8; 16], teks: &[u8]) -> Vec<u8> {
    let pad = 16 - (teks.len() % 16);
    let mut data = teks.to_vec();
    data.extend(std::iter::repeat(pad as u8).take(pad));
    let mut hasil = Vec::with_capacity(data.len());
    let mut sebelum = *iv;
    for potongan in data.chunks_exact(16) {
        let mut blok = [0u8; 16];
        for i in 0..16 {
            blok[i] = potongan[i] ^ sebelum[i];
        }
        sebelum = enkripsi_blok(kunci, &blok);
        hasil.extend_from_slice(&sebelum);
    }
    hasil
}

pub fn dekripsi_cbc(kunci: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let mut hasil = Vec::with_capacity(data.len());
    let mut sebelum = *iv;
    for potongan in data.chunks_exact(16) {
        let mut blok = [0u8; 16];
        blok.copy_from_slice(potongan);
        let terbuka = dekripsi_blok(kunci, &blok);
        for i in 0..16 {
            hasil.push(terbuka[i] ^ sebelum[i]);
        }
        sebelum = blok;
    }
    let pad = *hasil.last()? as usize;
    if pad == 0 || pad > 16 || pad > hasil.len() {
        return None;
    }
    if hasil[hasil.len() - pad..].iter().any(|&b| b as usize != pad) {
        return None;
    }
    hasil.truncate(hasil.len() - pad);
    Some(hasil)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secp256k1::bytes_ke_heks;

    #[test]
    fn vektor_fips197_aes256() {
        let kunci: [u8; 32] = (0u8..32).collect::<Vec<_>>().try_into().unwrap();
        let blok: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let cipher = enkripsi_blok(&kunci, &blok);
        assert_eq!(bytes_ke_heks(&cipher), "8ea2b7ca516745bfeafc49904b496089");
        assert_eq!(dekripsi_blok(&kunci, &cipher), blok);
    }

    #[test]
    fn cbc_pulang_pergi() {
        let kunci = [9u8; 32];
        let iv = [3u8; 16];
        for teks in [&b""[..], b"halo", b"teks tepat enam belas!", b"lebih panjang dari satu blok AES"] {
            let cipher = enkripsi_cbc(&kunci, &iv, teks);
            assert_eq!(dekripsi_cbc(&kunci, &iv, &cipher).unwrap(), teks);
        }
        assert!(dekripsi_cbc(&kunci, &iv, &[0u8; 15]).is_none());
    }
}
