//! Alur kerja aplikasi. Dunia luar hanya dikenal lewat `ports`.
pub mod hub;
pub mod ports;
pub mod runner;
#[cfg(test)]
mod tests;
