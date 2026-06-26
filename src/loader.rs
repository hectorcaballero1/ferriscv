//! Carga de programas a memoria.
//!
//! Soporta dos formatos:
//! - **Binario crudo** (raw): el archivo se vuelca tal cual a partir de 0x0.
//! - **ELF32** little-endian de RISC-V: se parsean los segmentos `PT_LOAD` y se
//!   copian a su dirección virtual; el PC inicial sale de `e_entry`.
//!
//! El formato se detecta automáticamente por el *magic number* del ELF.

use std::path::Path;

use crate::memory::Memory;

/// Magic que identifica un archivo ELF: 0x7F 'E' 'L' 'F'.
const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];

/// Error al cargar un programa.
#[derive(Debug)]
pub enum LoadError {
    /// No se pudo leer el archivo.
    Io(std::io::Error),
    /// El programa no cabe en la memoria física.
    TooLarge,
    /// El ELF está mal formado o no es compatible.
    InvalidElf(&'static str),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "no se pudo leer el archivo: {e}"),
            LoadError::TooLarge => write!(f, "el programa no cabe en memoria"),
            LoadError::InvalidElf(why) => write!(f, "ELF inválido: {why}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(e: std::io::Error) -> Self {
        LoadError::Io(e)
    }
}

/// Carga un programa en una memoria nueva (limpia) y devuelve `(memoria, entry)`.
/// Útil para cambiar de programa en caliente desde el REPL o la TUI.
pub fn load_program(path: &Path) -> Result<(Memory, u32), LoadError> {
    let mut mem = Memory::new();
    let entry = load(path, &mut mem)?;
    Ok((mem, entry))
}

/// Carga un programa detectando el formato (ELF o binario crudo).
/// Devuelve el *entry point* (PC inicial).
pub fn load(path: &Path, mem: &mut Memory) -> Result<u32, LoadError> {
    let bytes = std::fs::read(path)?;
    if bytes.len() >= 4 && bytes[0..4] == ELF_MAGIC {
        load_elf(&bytes, mem)
    } else {
        load_raw(&bytes, mem)
    }
}

/// Vuelca un binario crudo a partir de `0x0`. Entry point = 0x0.
fn load_raw(bytes: &[u8], mem: &mut Memory) -> Result<u32, LoadError> {
    mem.load_bytes(0x0, bytes).map_err(|_| LoadError::TooLarge)?;
    Ok(0x0)
}

// Lee un u16/u32 little-endian del slice en `off`, o `None` si no alcanza.
fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Parsea un ELF32 LE de RISC-V y carga sus segmentos `PT_LOAD`.
fn load_elf(b: &[u8], mem: &mut Memory) -> Result<u32, LoadError> {
    use LoadError::InvalidElf;

    // --- Cabecera ELF (validaciones mínimas) ---
    if b.len() < 52 {
        return Err(InvalidElf("archivo demasiado pequeño"));
    }
    if b[4] != 1 {
        return Err(InvalidElf("no es de 32 bits"));
    }
    if b[5] != 1 {
        return Err(InvalidElf("no es little-endian"));
    }
    // e_machine en 0x12: 243 (0xF3) = RISC-V.
    if read_u16(b, 0x12) != Some(243) {
        return Err(InvalidElf("la máquina no es RISC-V"));
    }

    let entry = read_u32(b, 0x18).ok_or(InvalidElf("cabecera truncada"))?;
    let phoff = read_u32(b, 0x1C).ok_or(InvalidElf("cabecera truncada"))? as usize;
    let phentsize = read_u16(b, 0x2A).ok_or(InvalidElf("cabecera truncada"))? as usize;
    let phnum = read_u16(b, 0x2C).ok_or(InvalidElf("cabecera truncada"))? as usize;

    // --- Tabla de program headers: copiar cada segmento PT_LOAD ---
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        let p_type = read_u32(b, ph).ok_or(InvalidElf("program header truncado"))?;
        if p_type != 1 {
            continue; // solo PT_LOAD (1)
        }
        let p_offset = read_u32(b, ph + 0x04).ok_or(InvalidElf("program header truncado"))? as usize;
        let p_vaddr = read_u32(b, ph + 0x08).ok_or(InvalidElf("program header truncado"))?;
        let p_filesz = read_u32(b, ph + 0x10).ok_or(InvalidElf("program header truncado"))? as usize;

        // Los bytes presentes en el archivo se copian; el resto (bss) ya es 0
        // porque la memoria se inicializa a cero.
        let data = b
            .get(p_offset..p_offset + p_filesz)
            .ok_or(InvalidElf("segmento fuera del archivo"))?;
        mem.load_bytes(p_vaddr, data).map_err(|_| LoadError::TooLarge)?;
    }

    Ok(entry)
}
