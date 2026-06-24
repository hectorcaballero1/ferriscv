//! Representación e *decoding* de instrucciones RV32I.
//!
//! En vez de una variante por mnemónico, agrupamos por **formato** de
//! instrucción (R, I, S, B, U, J). Esto refleja cómo RISC-V codifica los
//! campos y permite que el desensamblador y el (futuro) ensamblador compartan
//! la misma lógica de bits.
//!
//! La extracción de campos e immediates sigue el estándar RISC-V (los layouts
//! I/S/B/U/J son fijos; no hay otra forma de hacerlos).

/// Operación de la ALU, compartida entre instrucciones registro-registro (`Op`)
/// y registro-inmediato (`OpImm`). El sufijo "i" del mnemónico lo aporta el
/// formato, no la operación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AluOp {
    Add,
    Sub,
    Sll,
    Slt,
    Sltu,
    Xor,
    Srl,
    Sra,
    Or,
    And,
}

/// Variantes de carga (load).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOp {
    Lb,
    Lh,
    Lw,
    Lbu,
    Lhu,
}

/// Variantes de almacenamiento (store).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOp {
    Sb,
    Sh,
    Sw,
}

/// Variantes de salto condicional (branch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchOp {
    Beq,
    Bne,
    Blt,
    Bge,
    Bltu,
    Bgeu,
}

/// Una instrucción RV32I decodificada, agrupada por formato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instruction {
    /// Carga: `op rd, imm(rs1)` (formato I).
    Load {
        op: LoadOp,
        rd: u8,
        rs1: u8,
        imm: i32,
    },
    /// ALU con inmediato: `opi rd, rs1, imm` (formato I).
    /// Para los shifts (`slli`/`srli`/`srai`), `imm` contiene el shamt.
    OpImm {
        op: AluOp,
        rd: u8,
        rs1: u8,
        imm: i32,
    },
    /// ALU registro-registro: `op rd, rs1, rs2` (formato R).
    Op {
        op: AluOp,
        rd: u8,
        rs1: u8,
        rs2: u8,
    },
    /// Almacenamiento: `op rs2, imm(rs1)` (formato S).
    Store {
        op: StoreOp,
        rs1: u8,
        rs2: u8,
        imm: i32,
    },
    /// Salto condicional: `op rs1, rs2, offset` (formato B).
    Branch {
        op: BranchOp,
        rs1: u8,
        rs2: u8,
        imm: i32,
    },
    /// `lui rd, imm` (formato U).
    Lui { rd: u8, imm: i32 },
    /// `auipc rd, imm` (formato U).
    Auipc { rd: u8, imm: i32 },
    /// `jal rd, offset` (formato J).
    Jal { rd: u8, imm: i32 },
    /// `jalr rd, rs1, imm` (formato I).
    Jalr { rd: u8, rs1: u8, imm: i32 },
    /// `ecall` (llamada al entorno).
    Ecall,
    /// `ebreak` (punto de ruptura).
    Ebreak,
}

/// Error de decodificación: la palabra no corresponde a ninguna instrucción
/// RV32I válida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError {
    pub word: u32,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "instrucción ilegal: 0x{:08X}", self.word)
    }
}

impl std::error::Error for DecodeError {}

// --- Extracción de campos (igual para todas las instrucciones) ---

fn opcode(w: u32) -> u32 {
    w & 0x7F
}
fn rd(w: u32) -> u8 {
    ((w >> 7) & 0x1F) as u8
}
fn funct3(w: u32) -> u32 {
    (w >> 12) & 0x7
}
fn rs1(w: u32) -> u8 {
    ((w >> 15) & 0x1F) as u8
}
fn rs2(w: u32) -> u8 {
    ((w >> 20) & 0x1F) as u8
}
fn funct7(w: u32) -> u32 {
    (w >> 25) & 0x7F
}

// --- Reconstrucción de immediates (con extensión de signo) ---
// Estos layouts los fija el estándar RISC-V. Públicos para reusarlos en el
// ensamblador (encode).

/// Inmediato formato I: bits [31:20], con signo.
pub fn imm_i(w: u32) -> i32 {
    (w as i32) >> 20
}

/// Inmediato formato S: [31:25]|[11:7], con signo.
pub fn imm_s(w: u32) -> i32 {
    let low5 = ((w >> 7) & 0x1F) as i32;
    let high = ((w as i32) >> 25) << 5;
    high | low5
}

/// Inmediato formato B: salto relativo en múltiplos de 2, con signo.
pub fn imm_b(w: u32) -> i32 {
    let lower = (((w >> 8) & 0xF) << 1) | (((w >> 25) & 0x3F) << 5) | (((w >> 7) & 0x1) << 11);
    let sign = ((w as i32) >> 31) << 12;
    sign | lower as i32
}

/// Inmediato formato U: bits [31:12] en la parte alta.
pub fn imm_u(w: u32) -> i32 {
    (w & 0xFFFF_F000) as i32
}

/// Inmediato formato J: salto relativo en múltiplos de 2, con signo.
pub fn imm_j(w: u32) -> i32 {
    let lower =
        (((w >> 21) & 0x3FF) << 1) | (((w >> 20) & 0x1) << 11) | (((w >> 12) & 0xFF) << 12);
    let sign = ((w as i32) >> 31) << 20;
    sign | lower as i32
}

/// Decodifica una palabra de 32 bits a una `Instruction`.
pub fn decode(w: u32) -> Result<Instruction, DecodeError> {
    let err = || DecodeError { word: w };

    let instr = match opcode(w) {
        // Loads (I)
        0b000_0011 => {
            let op = match funct3(w) {
                0b000 => LoadOp::Lb,
                0b001 => LoadOp::Lh,
                0b010 => LoadOp::Lw,
                0b100 => LoadOp::Lbu,
                0b101 => LoadOp::Lhu,
                _ => return Err(err()),
            };
            Instruction::Load {
                op,
                rd: rd(w),
                rs1: rs1(w),
                imm: imm_i(w),
            }
        }
        // ALU con inmediato (I)
        0b001_0011 => {
            let op = match funct3(w) {
                0b000 => AluOp::Add,
                0b010 => AluOp::Slt,
                0b011 => AluOp::Sltu,
                0b100 => AluOp::Xor,
                0b110 => AluOp::Or,
                0b111 => AluOp::And,
                0b001 if funct7(w) == 0 => AluOp::Sll,
                0b101 => match funct7(w) {
                    0b000_0000 => AluOp::Srl,
                    0b010_0000 => AluOp::Sra,
                    _ => return Err(err()),
                },
                _ => return Err(err()),
            };
            Instruction::OpImm {
                op,
                rd: rd(w),
                rs1: rs1(w),
                imm: imm_i(w),
            }
        }
        // ALU registro-registro (R)
        0b011_0011 => {
            let op = match (funct3(w), funct7(w)) {
                (0b000, 0b000_0000) => AluOp::Add,
                (0b000, 0b010_0000) => AluOp::Sub,
                (0b001, 0b000_0000) => AluOp::Sll,
                (0b010, 0b000_0000) => AluOp::Slt,
                (0b011, 0b000_0000) => AluOp::Sltu,
                (0b100, 0b000_0000) => AluOp::Xor,
                (0b101, 0b000_0000) => AluOp::Srl,
                (0b101, 0b010_0000) => AluOp::Sra,
                (0b110, 0b000_0000) => AluOp::Or,
                (0b111, 0b000_0000) => AluOp::And,
                _ => return Err(err()),
            };
            Instruction::Op {
                op,
                rd: rd(w),
                rs1: rs1(w),
                rs2: rs2(w),
            }
        }
        // Stores (S)
        0b010_0011 => {
            let op = match funct3(w) {
                0b000 => StoreOp::Sb,
                0b001 => StoreOp::Sh,
                0b010 => StoreOp::Sw,
                _ => return Err(err()),
            };
            Instruction::Store {
                op,
                rs1: rs1(w),
                rs2: rs2(w),
                imm: imm_s(w),
            }
        }
        // Branches (B)
        0b110_0011 => {
            let op = match funct3(w) {
                0b000 => BranchOp::Beq,
                0b001 => BranchOp::Bne,
                0b100 => BranchOp::Blt,
                0b101 => BranchOp::Bge,
                0b110 => BranchOp::Bltu,
                0b111 => BranchOp::Bgeu,
                _ => return Err(err()),
            };
            Instruction::Branch {
                op,
                rs1: rs1(w),
                rs2: rs2(w),
                imm: imm_b(w),
            }
        }
        // U-type
        0b011_0111 => Instruction::Lui {
            rd: rd(w),
            imm: imm_u(w),
        },
        0b001_0111 => Instruction::Auipc {
            rd: rd(w),
            imm: imm_u(w),
        },
        // Jumps
        0b110_1111 => Instruction::Jal {
            rd: rd(w),
            imm: imm_j(w),
        },
        0b110_0111 if funct3(w) == 0 => Instruction::Jalr {
            rd: rd(w),
            rs1: rs1(w),
            imm: imm_i(w),
        },
        // SYSTEM: ecall / ebreak
        0b111_0011 if funct3(w) == 0 => match imm_i(w) {
            0 => Instruction::Ecall,
            1 => Instruction::Ebreak,
            _ => return Err(err()),
        },
        _ => return Err(err()),
    };

    Ok(instr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_addi() {
        // addi x5, x0, 10  ->  0x00A00293
        assert_eq!(
            decode(0x00A0_0293).unwrap(),
            Instruction::OpImm {
                op: AluOp::Add,
                rd: 5,
                rs1: 0,
                imm: 10
            }
        );
    }

    #[test]
    fn decode_addi_negativo() {
        // addi x1, x0, -1  ->  0xFFF00093  (imm con signo)
        assert_eq!(
            decode(0xFFF0_0093).unwrap(),
            Instruction::OpImm {
                op: AluOp::Add,
                rd: 1,
                rs1: 0,
                imm: -1
            }
        );
    }

    #[test]
    fn decode_add_y_sub() {
        // add x1, x2, x3  ->  0x003100B3
        assert_eq!(
            decode(0x0031_00B3).unwrap(),
            Instruction::Op {
                op: AluOp::Add,
                rd: 1,
                rs1: 2,
                rs2: 3
            }
        );
        // sub x1, x2, x3  ->  0x403100B3
        assert_eq!(
            decode(0x4031_00B3).unwrap(),
            Instruction::Op {
                op: AluOp::Sub,
                rd: 1,
                rs1: 2,
                rs2: 3
            }
        );
    }

    #[test]
    fn decode_jal_offset() {
        // jal x0, 8  ->  0x0080006F
        assert_eq!(
            decode(0x0080_006F).unwrap(),
            Instruction::Jal { rd: 0, imm: 8 }
        );
    }

    #[test]
    fn decode_ecall_ebreak() {
        assert_eq!(decode(0x0000_0073).unwrap(), Instruction::Ecall);
        assert_eq!(decode(0x0010_0073).unwrap(), Instruction::Ebreak);
    }

    #[test]
    fn palabra_invalida_da_error() {
        assert!(decode(0xFFFF_FFFF).is_err());
        assert!(decode(0x0000_0000).is_err());
    }
}
