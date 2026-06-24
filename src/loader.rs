//! Carga de programas a memoria.
//!
//! Por ahora soporta **binarios crudos** (raw): el archivo se vuelca tal cual
//! a partir de la dirección 0x0, que es donde la tarea pide cargar el programa.
//! (El soporte de ELF se añade en un paso posterior.)

use std::path::Path;

use crate::memory::Memory;

/// Error al cargar un programa.
#[derive(Debug)]
pub enum LoadError {
    /// No se pudo leer el archivo.
    Io(std::io::Error),
    /// El programa no cabe en la memoria física.
    TooLarge,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "no se pudo leer el archivo: {e}"),
            LoadError::TooLarge => write!(f, "el programa no cabe en memoria"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(e: std::io::Error) -> Self {
        LoadError::Io(e)
    }
}

/// Carga un binario crudo a partir de `0x0`. Devuelve el *entry point* (siempre
/// 0x0 para binarios crudos).
pub fn load_raw(path: &Path, mem: &mut Memory) -> Result<u32, LoadError> {
    let bytes = std::fs::read(path)?;
    mem.load_bytes(0x0, &bytes).map_err(|_| LoadError::TooLarge)?;
    Ok(0x0)
}
