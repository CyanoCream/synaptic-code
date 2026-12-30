//! Yang dibutuhkan layar HP dari perangkatnya.
/// Kemampuan HP yang dipakai layar.
pub trait Device {
    /// Boleh membaca dan menulis berkas pengguna.
    fn files_allowed(&self) -> bool;
    fn ask_files(&self) -> Result<(), String>;
    fn clipboard(&self) -> Option<String>;
}
