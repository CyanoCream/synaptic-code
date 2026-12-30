//! Pasangan komputer disimpan di folder pribadi aplikasi, yang tidak bisa dibaca aplikasi lain di Android.
use crate::application::Memory;
use crate::domain::Pc;
use std::path::PathBuf;

pub struct File(pub PathBuf);

impl Memory for File {
    fn load(&self) -> Option<Pc> {
        serde_json::from_slice(&std::fs::read(&self.0).ok()?).ok()
    }

    fn save(&self, pc: Option<&Pc>) -> Result<(), String> {
        let r = match pc {
            Some(p) => serde_json::to_vec(p).map_err(std::io::Error::other).and_then(|b| std::fs::write(&self.0, b)),
            None if self.0.exists() => std::fs::remove_file(&self.0),
            None => Ok(()),
        };
        r.map_err(|e| format!("Tidak bisa menyimpan: {e}"))
    }
}
