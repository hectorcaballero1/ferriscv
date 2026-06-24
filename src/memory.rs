//! Memoria plana del simulador.
//!
//! Modelo von Neumann (como CPUlator): código y datos comparten el mismo
//! espacio de direcciones de 32 bits. Aquí lo implementamos como un `Vec<u8>`
//! contiguo de tamaño fijo, indexado directamente por la dirección.
//!
//! Todos los accesos multi-byte son **little-endian**, como exige RISC-V.

use std::fmt;

/// Tamaño de la memoria física que reservamos en el host (16 MiB).
///
/// El espacio de direcciones del invitado es de 32 bits (4 GiB), pero los
/// programas de la tarea solo usan direcciones bajas (código en 0x0, datos en
/// 0x1000), así que con esto sobra. Si en el futuro se necesitan direcciones
/// altas (un stack tipo CPUlator), se migraría a páginas dispersas.
pub const MEMORY_SIZE: usize = 16 * 1024 * 1024;

/// Error de acceso a memoria fuera del rango físico reservado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfBounds {
    pub addr: u32,
}

impl fmt::Display for OutOfBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "acceso a memoria fuera de rango: 0x{:08X}", self.addr)
    }
}

impl std::error::Error for OutOfBounds {}

/// Resultado de un acceso a memoria.
pub type MemResult<T> = Result<T, OutOfBounds>;

/// Memoria plana direccionable por byte.
pub struct Memory {
    data: Vec<u8>,
}

impl Memory {
    /// Crea una memoria nueva inicializada a cero.
    pub fn new() -> Self {
        Self {
            data: vec![0; MEMORY_SIZE],
        }
    }

    /// Tamaño en bytes de la memoria física reservada.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Comprueba que `[addr, addr + size)` cae dentro del rango físico.
    fn check(&self, addr: u32, size: u32) -> MemResult<usize> {
        let end = addr as u64 + size as u64;
        if end > self.data.len() as u64 {
            return Err(OutOfBounds { addr });
        }
        Ok(addr as usize)
    }

    /// Lee un byte.
    pub fn read_u8(&self, addr: u32) -> MemResult<u8> {
        let i = self.check(addr, 1)?;
        Ok(self.data[i])
    }

    /// Lee media palabra (16 bits) en little-endian.
    pub fn read_u16(&self, addr: u32) -> MemResult<u16> {
        let i = self.check(addr, 2)?;
        Ok(u16::from_le_bytes([self.data[i], self.data[i + 1]]))
    }

    /// Lee una palabra (32 bits) en little-endian.
    pub fn read_u32(&self, addr: u32) -> MemResult<u32> {
        let i = self.check(addr, 4)?;
        Ok(u32::from_le_bytes([
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]))
    }

    /// Lee la palabra de instrucción apuntada por `addr` (alias de `read_u32`).
    pub fn read_instr(&self, addr: u32) -> MemResult<u32> {
        self.read_u32(addr)
    }

    /// Escribe un byte.
    pub fn write_u8(&mut self, addr: u32, value: u8) -> MemResult<()> {
        let i = self.check(addr, 1)?;
        self.data[i] = value;
        Ok(())
    }

    /// Escribe media palabra (16 bits) en little-endian.
    pub fn write_u16(&mut self, addr: u32, value: u16) -> MemResult<()> {
        let i = self.check(addr, 2)?;
        self.data[i..i + 2].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// Escribe una palabra (32 bits) en little-endian.
    pub fn write_u32(&mut self, addr: u32, value: u32) -> MemResult<()> {
        let i = self.check(addr, 4)?;
        self.data[i..i + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// Copia un bloque de bytes crudos a partir de `addr`. Lo usa el loader
    /// para volcar un programa en memoria.
    pub fn load_bytes(&mut self, addr: u32, bytes: &[u8]) -> MemResult<()> {
        let i = self.check(addr, bytes.len() as u32)?;
        self.data[i..i + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// Devuelve una vista de solo lectura del rango `[start, end]` (inclusivo),
    /// para inspección de memoria en el REPL/TUI.
    pub fn slice(&self, start: u32, end: u32) -> MemResult<&[u8]> {
        let lo = self.check(start, 1)?;
        let hi = self.check(end, 1)?;
        Ok(&self.data[lo..=hi])
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lectura_escritura_byte() {
        let mut mem = Memory::new();
        mem.write_u8(0x100, 0xAB).unwrap();
        assert_eq!(mem.read_u8(0x100).unwrap(), 0xAB);
    }

    #[test]
    fn word_es_little_endian() {
        let mut mem = Memory::new();
        mem.write_u32(0x10, 0xDEAD_BEEF).unwrap();
        // En little-endian, el byte menos significativo va primero.
        assert_eq!(mem.read_u8(0x10).unwrap(), 0xEF);
        assert_eq!(mem.read_u8(0x11).unwrap(), 0xBE);
        assert_eq!(mem.read_u8(0x12).unwrap(), 0xAD);
        assert_eq!(mem.read_u8(0x13).unwrap(), 0xDE);
        assert_eq!(mem.read_u32(0x10).unwrap(), 0xDEAD_BEEF);
    }

    #[test]
    fn halfword_es_little_endian() {
        let mut mem = Memory::new();
        mem.write_u16(0x20, 0x1234).unwrap();
        assert_eq!(mem.read_u8(0x20).unwrap(), 0x34);
        assert_eq!(mem.read_u8(0x21).unwrap(), 0x12);
        assert_eq!(mem.read_u16(0x20).unwrap(), 0x1234);
    }

    #[test]
    fn fuera_de_rango_da_error() {
        let mem = Memory::new();
        let ultima = MEMORY_SIZE as u32;
        assert!(mem.read_u32(ultima - 2).is_err());
        assert!(mem.read_u8(ultima).is_err());
    }

    #[test]
    fn load_bytes_y_slice() {
        let mut mem = Memory::new();
        mem.load_bytes(0x1000, &[1, 2, 3, 4]).unwrap();
        assert_eq!(mem.slice(0x1000, 0x1003).unwrap(), &[1, 2, 3, 4]);
    }
}
