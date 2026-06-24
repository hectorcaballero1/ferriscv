//! Codificador: convierte una `Instruction` en su palabra de 32 bits.
//!
//! Es el inverso exacto de `decode`: reutiliza los mismos layouts de campos del
//! estándar RISC-V, pero colocando los bits en lugar de extraerlos. Esto es la
//! base del mini-ensamblador.

use crate::instruction::{AluOp, BranchOp, Instruction, LoadOp, StoreOp};

// --- Ensamblado de cada formato a partir de sus campos ---

fn enc_r(opcode: u32, funct3: u32, funct7: u32, rd: u8, rs1: u8, rs2: u8) -> u32 {
    (funct7 << 25)
        | ((rs2 as u32) << 20)
        | ((rs1 as u32) << 15)
        | (funct3 << 12)
        | ((rd as u32) << 7)
        | opcode
}

fn enc_i(opcode: u32, funct3: u32, rd: u8, rs1: u8, imm: i32) -> u32 {
    ((imm as u32 & 0xFFF) << 20)
        | ((rs1 as u32) << 15)
        | (funct3 << 12)
        | ((rd as u32) << 7)
        | opcode
}

fn enc_s(opcode: u32, funct3: u32, rs1: u8, rs2: u8, imm: i32) -> u32 {
    let i = imm as u32;
    (((i >> 5) & 0x7F) << 25)
        | ((rs2 as u32) << 20)
        | ((rs1 as u32) << 15)
        | (funct3 << 12)
        | ((i & 0x1F) << 7)
        | opcode
}

fn enc_b(opcode: u32, funct3: u32, rs1: u8, rs2: u8, imm: i32) -> u32 {
    let i = imm as u32;
    (((i >> 12) & 1) << 31)
        | (((i >> 5) & 0x3F) << 25)
        | ((rs2 as u32) << 20)
        | ((rs1 as u32) << 15)
        | (funct3 << 12)
        | (((i >> 1) & 0xF) << 8)
        | (((i >> 11) & 1) << 7)
        | opcode
}

fn enc_u(opcode: u32, rd: u8, imm: i32) -> u32 {
    (imm as u32 & 0xFFFF_F000) | ((rd as u32) << 7) | opcode
}

fn enc_j(opcode: u32, rd: u8, imm: i32) -> u32 {
    let i = imm as u32;
    (((i >> 20) & 1) << 31)
        | (((i >> 1) & 0x3FF) << 21)
        | (((i >> 11) & 1) << 20)
        | (((i >> 12) & 0xFF) << 12)
        | ((rd as u32) << 7)
        | opcode
}

/// funct3/funct7 de una operación ALU registro-registro.
fn alu_rr_funct(op: AluOp) -> (u32, u32) {
    match op {
        AluOp::Add => (0b000, 0b000_0000),
        AluOp::Sub => (0b000, 0b010_0000),
        AluOp::Sll => (0b001, 0b000_0000),
        AluOp::Slt => (0b010, 0b000_0000),
        AluOp::Sltu => (0b011, 0b000_0000),
        AluOp::Xor => (0b100, 0b000_0000),
        AluOp::Srl => (0b101, 0b000_0000),
        AluOp::Sra => (0b101, 0b010_0000),
        AluOp::Or => (0b110, 0b000_0000),
        AluOp::And => (0b111, 0b000_0000),
    }
}

/// Codifica una instrucción en su palabra de 32 bits.
pub fn encode(instr: Instruction) -> u32 {
    match instr {
        Instruction::Load { op, rd, rs1, imm } => {
            let funct3 = match op {
                LoadOp::Lb => 0b000,
                LoadOp::Lh => 0b001,
                LoadOp::Lw => 0b010,
                LoadOp::Lbu => 0b100,
                LoadOp::Lhu => 0b101,
            };
            enc_i(0b000_0011, funct3, rd, rs1, imm)
        }
        Instruction::OpImm { op, rd, rs1, imm } => {
            let (funct3, funct7) = alu_rr_funct(op);
            match op {
                // Los shifts inmediatos codifican funct7 en los bits altos del
                // inmediato y el shamt (5 bits) en los bajos.
                AluOp::Sll | AluOp::Srl | AluOp::Sra => {
                    let imm_field = ((funct7 << 5) | (imm as u32 & 0x1F)) as i32;
                    enc_i(0b001_0011, funct3, rd, rs1, imm_field)
                }
                _ => enc_i(0b001_0011, funct3, rd, rs1, imm),
            }
        }
        Instruction::Op { op, rd, rs1, rs2 } => {
            let (funct3, funct7) = alu_rr_funct(op);
            enc_r(0b011_0011, funct3, funct7, rd, rs1, rs2)
        }
        Instruction::Store { op, rs1, rs2, imm } => {
            let funct3 = match op {
                StoreOp::Sb => 0b000,
                StoreOp::Sh => 0b001,
                StoreOp::Sw => 0b010,
            };
            enc_s(0b010_0011, funct3, rs1, rs2, imm)
        }
        Instruction::Branch { op, rs1, rs2, imm } => {
            let funct3 = match op {
                BranchOp::Beq => 0b000,
                BranchOp::Bne => 0b001,
                BranchOp::Blt => 0b100,
                BranchOp::Bge => 0b101,
                BranchOp::Bltu => 0b110,
                BranchOp::Bgeu => 0b111,
            };
            enc_b(0b110_0011, funct3, rs1, rs2, imm)
        }
        Instruction::Lui { rd, imm } => enc_u(0b011_0111, rd, imm),
        Instruction::Auipc { rd, imm } => enc_u(0b001_0111, rd, imm),
        Instruction::Jal { rd, imm } => enc_j(0b110_1111, rd, imm),
        Instruction::Jalr { rd, rs1, imm } => enc_i(0b110_0111, 0b000, rd, rs1, imm),
        Instruction::Ecall => 0x0000_0073,
        Instruction::Ebreak => 0x0010_0073,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::decode;

    /// Palabras canónicas del riscvtest; `encode(decode(w)) == w`.
    const RISCVTEST: [u32; 20] = [
        0x00500113, 0x00C00193, 0xFF718393, 0x0023E233, 0x0041F2B3, 0x004282B3, 0x02728863,
        0x0041A233, 0x00020463, 0x00000293, 0x0023A233, 0x005203B3, 0x402383B3, 0x0471AA23,
        0x06002103, 0x005104B3, 0x008001EF, 0x00100113, 0x00910133, 0x0221A023,
    ];

    #[test]
    fn round_trip_word_a_word() {
        for w in RISCVTEST {
            let instr = decode(w).unwrap();
            assert_eq!(encode(instr), w, "fallo en 0x{w:08X}");
        }
    }

    #[test]
    fn round_trip_instr_a_instr() {
        // decode(encode(instr)) == instr para una muestra variada.
        for &w in &[
            0x00A0_0293u32, // addi
            0x4031_00B3,    // sub
            0x0080_006F,    // jal
            0x0000_0073,    // ecall
            0x0010_0073,    // ebreak
        ] {
            let instr = decode(w).unwrap();
            assert_eq!(decode(encode(instr)).unwrap(), instr);
        }
    }
}
