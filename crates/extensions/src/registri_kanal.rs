//! Registri channel plugin + siklus hidup pemuat (loader lifecycle).
//!
//! Alur: plugin TS memanggil `api.registerChannel({...})` (atau entry
//! bundled `defineBundledChannelEntry({id, name, ...})`, yang shim
//! terjemahkan menjadi registerChannel) -> metadata channel masuk ke
//! [`RegistriKanalPlugin`] dengan status `Aktif` selama sesi plugin
//! berjalan -> sesi ditutup lewat [`PemuatPlugin::tutup_sesi`] ->
//! metadata dicabut dari registri. Channel dari katalog bundled bisa
//! didaftarkan tanpa dimuat ([`RegistriKanalPlugin::daftarkan_katalog`],
//! status `Terdaftar`): itu metadata saja, BUKAN channel yang berjalan —
//! implementasi kirim/terima native ada di crate `monclaw-channels`
//! untuk channel yang didukung, sisanya tetap gap (docs/GAP-INVENTORY.md).

use crate::katalog::{cari_katalog, JenisEkstensi};
use crate::plugin_ts::{PluginTs, SesiPluginTs};
use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Dari mana metadata channel berasal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SumberKanal {
    /// `registerChannel` dari sesi plugin TS yang berjalan.
    PluginTs,
    /// Katalog bundled tertanam, belum/tidak dimuat.
    Katalog,
    /// Didaftarkan langsung oleh kode pemanggil.
    Manual,
}

/// Status siklus hidup satu channel terdaftar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusKanal {
    /// Metadata dikenal, plugin belum berjalan.
    Terdaftar,
    /// Sesi plugin pemiliknya berjalan.
    Aktif,
    /// Pernah aktif, sesi pemiliknya sudah ditutup.
    Berhenti,
    /// Gagal dimuat/diaktifkan, dengan alasan.
    Gagal(String),
}

/// Metadata satu channel hasil `registerChannel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetadataKanal {
    /// Id channel, mis. "line", "googlechat".
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Id plugin pemilik metadata ini.
    pub plugin_id: String,
    pub sumber: SumberKanal,
    pub status: StatusKanal,
}

impl MetadataKanal {
    pub fn baru(id: impl Into<String>, plugin_id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            label: String::new(),
            description: String::new(),
            plugin_id: plugin_id.into(),
            sumber: SumberKanal::Manual,
            status: StatusKanal::Terdaftar,
        }
    }

    /// Urai satu objek metadata dari handshake shim (`channels: [...]`).
    /// Objek tanpa `id` ditolak: registerChannel tanpa id tidak bisa
    /// dirutekan, jadi lebih baik gagal keras daripada diam-diam hilang.
    pub fn dari_json(nilai: &Value, plugin_id: &str) -> Hasil<Self> {
        let ambil = |kunci: &str| {
            nilai
                .get(kunci)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let id = ambil("id").ok_or_else(|| {
            format!("registerChannel dari plugin \"{plugin_id}\" tanpa id channel")
        })?;
        Ok(Self {
            name: ambil("name").unwrap_or_else(|| id.clone()),
            label: ambil("label").unwrap_or_default(),
            description: ambil("description").unwrap_or_default(),
            id,
            plugin_id: plugin_id.to_string(),
            sumber: SumberKanal::PluginTs,
            status: StatusKanal::Terdaftar,
        })
    }
}

/// Registri channel plugin: satu entri per id channel, urutan pendaftaran
/// dipertahankan supaya daftar deterministik.
#[derive(Debug, Default)]
pub struct RegistriKanalPlugin {
    entri: Vec<MetadataKanal>,
}

impl RegistriKanalPlugin {
    pub fn baru() -> Self {
        Self::default()
    }

    pub fn daftar(&self) -> &[MetadataKanal] {
        &self.entri
    }

    pub fn cari(&self, id: &str) -> Option<&MetadataKanal> {
        self.entri.iter().find(|e| e.id == id)
    }

    pub fn aktif(&self) -> Vec<&MetadataKanal> {
        self.entri
            .iter()
            .filter(|e| e.status == StatusKanal::Aktif)
            .collect()
    }

    /// Daftarkan metadata. Id yang sama dari plugin yang sama mengganti
    /// entri lama (muat ulang); id yang sama dari plugin lain ditolak
    /// supaya dua plugin tidak berebut satu channel diam-diam.
    pub fn daftarkan(&mut self, metadata: MetadataKanal) -> Hasil<()> {
        if metadata.id.trim().is_empty() {
            return Err("Metadata channel tanpa id tidak bisa didaftarkan.".into());
        }
        if let Some(lama) = self.entri.iter_mut().find(|e| e.id == metadata.id) {
            if lama.plugin_id != metadata.plugin_id {
                return Err(format!(
                    "Channel \"{}\" sudah didaftarkan plugin \"{}\", ditolak dari plugin \"{}\".",
                    metadata.id, lama.plugin_id, metadata.plugin_id
                ));
            }
            *lama = metadata;
            return Ok(());
        }
        self.entri.push(metadata);
        Ok(())
    }

    /// Daftarkan semua channel yang dideklarasikan entri katalog bundled
    /// (status `Terdaftar`, sumber `Katalog`). Mengembalikan jumlah
    /// channel yang didaftarkan. Nama bukan channel katalog = galat.
    pub fn daftarkan_katalog(&mut self, nama: &str) -> Hasil<usize> {
        let entri = cari_katalog(nama)
            .ok_or_else(|| format!("Ekstensi \"{nama}\" tidak ada di katalog bundled."))?;
        if entri.kind != JenisEkstensi::Channel {
            return Err(format!(
                "Ekstensi \"{nama}\" berjenis {}, bukan channel.",
                entri.kind.nama()
            ));
        }
        let mut jumlah = 0;
        for channel in entri.channels {
            let mut metadata = MetadataKanal::baru(*channel, entri.name);
            metadata.sumber = SumberKanal::Katalog;
            self.daftarkan(metadata)?;
            jumlah += 1;
        }
        Ok(jumlah)
    }

    /// Daftarkan semua channel katalog bundled sekaligus (28 ekstensi
    /// channel). Untuk tampilan/inventaris; tidak mengaktifkan apa pun.
    pub fn daftarkan_semua_katalog(&mut self) -> Hasil<usize> {
        let mut jumlah = 0;
        for entri in crate::katalog::katalog_per_jenis(JenisEkstensi::Channel) {
            jumlah += self.daftarkan_katalog(entri.name)?;
        }
        Ok(jumlah)
    }

    fn ubah_status(&mut self, id: &str, status: StatusKanal) -> Hasil<()> {
        let entri = self
            .entri
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("Channel \"{id}\" tidak terdaftar."))?;
        entri.status = status;
        Ok(())
    }

    pub fn aktifkan(&mut self, id: &str) -> Hasil<()> {
        self.ubah_status(id, StatusKanal::Aktif)
    }

    pub fn hentikan(&mut self, id: &str) -> Hasil<()> {
        self.ubah_status(id, StatusKanal::Berhenti)
    }

    pub fn tandai_gagal(&mut self, id: &str, alasan: impl Into<String>) -> Hasil<()> {
        self.ubah_status(id, StatusKanal::Gagal(alasan.into()))
    }

    /// Cabut semua channel milik satu plugin; mengembalikan jumlahnya.
    pub fn cabut_plugin(&mut self, plugin_id: &str) -> usize {
        let sebelum = self.entri.len();
        self.entri.retain(|e| e.plugin_id != plugin_id);
        sebelum - self.entri.len()
    }
}

/// Pemuat plugin yang mengikat siklus hidup sesi TS ke registri channel:
/// `muat_ts` mendaftarkan + mengaktifkan metadata registerChannel sesi
/// itu, `tutup_sesi` mencabutnya lalu menutup sesi. Bila pendaftaran
/// gagal (mis. id channel bentrok), sesi yang baru dimulai ditutup lagi
/// supaya tidak ada proses node yatim.
#[derive(Debug, Default)]
pub struct PemuatPlugin {
    pub registri: RegistriKanalPlugin,
}

impl PemuatPlugin {
    pub fn baru() -> Self {
        Self::default()
    }

    pub fn muat_ts(&mut self, plugin: &PluginTs, config: &Value) -> Hasil<SesiPluginTs> {
        let sesi = SesiPluginTs::mulai(plugin, config)?;
        if let Err(e) = self.daftarkan_sesi(&sesi) {
            sesi.tutup();
            return Err(e);
        }
        Ok(sesi)
    }

    /// Daftarkan + aktifkan metadata channel dari sesi yang sudah berjalan
    /// (mis. sesi yang dimulai di luar pemuat ini).
    pub fn daftarkan_sesi(&mut self, sesi: &SesiPluginTs) -> Hasil<usize> {
        let metadata = sesi.metadata_kanal()?;
        let mut jumlah = 0;
        for mut m in metadata {
            m.status = StatusKanal::Aktif;
            self.registri.daftarkan(m)?;
            jumlah += 1;
        }
        Ok(jumlah)
    }

    /// Cabut channel milik plugin sesi ini dari registri, lalu tutup sesi.
    pub fn tutup_sesi(&mut self, sesi: &SesiPluginTs) -> usize {
        let dicabut = self.registri.cabut_plugin(&sesi.plugin().id);
        sesi.tutup();
        dicabut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn registri_daftar_aktif_cabut() {
        let mut r = RegistriKanalPlugin::baru();
        r.daftarkan(MetadataKanal::baru("line", "line")).unwrap();
        assert_eq!(r.cari("line").unwrap().status, StatusKanal::Terdaftar);
        r.aktifkan("line").unwrap();
        assert_eq!(r.aktif().len(), 1);
        r.hentikan("line").unwrap();
        assert_eq!(r.cari("line").unwrap().status, StatusKanal::Berhenti);
        assert!(r.aktifkan("tidak-ada").is_err());
        assert_eq!(r.cabut_plugin("line"), 1);
        assert!(r.daftar().is_empty());
    }

    #[test]
    fn registri_bentrok_antar_plugin_ditolak_muat_ulang_boleh() {
        let mut r = RegistriKanalPlugin::baru();
        r.daftarkan(MetadataKanal::baru("line", "line")).unwrap();
        let err = r
            .daftarkan(MetadataKanal::baru("line", "plugin-lain"))
            .unwrap_err();
        assert!(err.contains("sudah didaftarkan"), "{err}");
        // Plugin yang sama mendaftar ulang: mengganti, bukan menggandakan.
        let mut baru = MetadataKanal::baru("line", "line");
        baru.name = "LINE".into();
        r.daftarkan(baru).unwrap();
        assert_eq!(r.daftar().len(), 1);
        assert_eq!(r.cari("line").unwrap().name, "LINE");
        assert!(r.daftarkan(MetadataKanal::baru(" ", "x")).is_err());
    }

    #[test]
    fn registri_dari_katalog_bundled() {
        let mut r = RegistriKanalPlugin::baru();
        assert_eq!(r.daftarkan_katalog("feishu").unwrap(), 1);
        let m = r.cari("feishu").unwrap();
        assert_eq!(m.sumber, SumberKanal::Katalog);
        assert_eq!(m.status, StatusKanal::Terdaftar);
        assert!(r.daftarkan_katalog("anthropic").is_err());
        assert!(r.daftarkan_katalog("tidak-ada").is_err());

        let mut semua = RegistriKanalPlugin::baru();
        let jumlah = semua.daftarkan_semua_katalog().unwrap();
        assert_eq!(jumlah, semua.daftar().len());
        assert!(jumlah >= 28, "channel katalog: {jumlah}");
        assert!(semua.cari("imessage").is_some());
        assert!(semua.aktif().is_empty(), "katalog tidak mengaktifkan apa pun");
    }

    #[test]
    fn metadata_dari_json_handshake() {
        let m = MetadataKanal::dari_json(
            &json!({"id": "kanal-uji", "name": "Kanal Uji", "label": "Uji"}),
            "plugin-uji",
        )
        .unwrap();
        assert_eq!(m.id, "kanal-uji");
        assert_eq!(m.name, "Kanal Uji");
        assert_eq!(m.sumber, SumberKanal::PluginTs);
        assert!(MetadataKanal::dari_json(&json!({"name": "tanpa id"}), "p").is_err());
    }
}
