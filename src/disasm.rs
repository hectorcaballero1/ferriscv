//! Desensamblador: convierte una `Instruction` decodificada en texto legible
//! (p. ej. `addi x5, x0, 10`).
//!
//! Para saltos y branches recibe el `pc` actual y muestra la **dirección
//! destino absoluta**, que es más útil al inspeccionar la ejecución.

use crate::instruction::{AluOp, BranchOp, Instruction, LoadOp, StoreOp};

/// Mnemónico de una operación ALU registro-registro.
fn alu_op_name(op: AluOp) -> &'static str {
    match op {
        AluOp::Add => "add",
        AluOp::Sub => "sub",
        AluOp::Sll => "sll",
        AluOp::Slt => "slt",
        AluOp::Sltu => "sltu",
        AluOp::Xor => "xor",
        AluOp::Srl => "srl",
        AluOp::Sra => "sra",
        AluOp::Or => "or",
        AluOp::And => "and",
    }
}

/// Mnemónico de una operación ALU con inmediato (sufijo "i").
fn alu_opimm_name(op: AluOp) -> &'static str {
    match op {
        AluOp::Add => "addi",
        AluOp::Slt => "slti",
        AluOp::Sltu => "sltiu",
        AluOp::Xor => "xori",
        AluOp::Or => "ori",
        AluOp::And => "andi",
        AluOp::Sll => "slli",
        AluOp::Srl => "srli",
        AluOp::Sra => "srai",
        AluOp::Sub => "sub?", // no existe "subi"; no debería ocurrir
    }
}

fn load_op_name(op: LoadOp) -> &'static str {
    match op {
        LoadOp::Lb => "lb",
        LoadOp::Lh => "lh",
        LoadOp::Lw => "lw",
        LoadOp::Lbu => "lbu",
        LoadOp::Lhu => "lhu",
    }
}

fn store_op_name(op: StoreOp) -> &'static str {
    match op {
        StoreOp::Sb => "sb",
        StoreOp::Sh => "sh",
        StoreOp::Sw => "sw",
    }
}

fn branch_op_name(op: BranchOp) -> &'static str {
    match op {
        BranchOp::Beq => "beq",
        BranchOp::Bne => "bne",
        BranchOp::Blt => "blt",
        BranchOp::Bge => "bge",
        BranchOp::Bltu => "bltu",
        BranchOp::Bgeu => "bgeu",
    }
}

/// Desensambla una instrucción. `pc` es la dirección de la propia instrucción,
/// usada para mostrar destinos absolutos en saltos/branches.
pub fn disasm(instr: Instruction, pc: u32) -> String {
    match instr {
        Instruction::Load { op, rd, rs1, imm } => {
            format!("{} x{rd}, {imm}(x{rs1})", load_op_name(op))
        }
        Instruction::OpImm { op, rd, rs1, imm } => {
            // Para los shifts el inmediato es un shamt sin signo.
            let val = match op {
                AluOp::Sll | AluOp::Srl | AluOp::Sra => (imm & 0x1F).to_string(),
                _ => imm.to_string(),
            };
            format!("{} x{rd}, x{rs1}, {val}", alu_opimm_name(op))
        }
        Instruction::Op { op, rd, rs1, rs2 } => {
            format!("{} x{rd}, x{rs1}, x{rs2}", alu_op_name(op))
        }
        Instruction::Store { op, rs1, rs2, imm } => {
            format!("{} x{rs2}, {imm}(x{rs1})", store_op_name(op))
        }
        Instruction::Branch { op, rs1, rs2, imm } => {
            let target = pc.wrapping_add(imm as u32);
            format!("{} x{rs1}, x{rs2}, 0x{target:08X}", branch_op_name(op))
        }
        Instruction::Lui { rd, imm } => {
            // El inmediato U ya viene desplazado; se muestra el valor de 20 bits.
            format!("lui x{rd}, 0x{:X}", (imm as u32) >> 12)
        }
        Instruction::Auipc { rd, imm } => {
            format!("auipc x{rd}, 0x{:X}", (imm as u32) >> 12)
        }
        Instruction::Jal { rd, imm } => {
            let target = pc.wrapping_add(imm as u32);
            format!("jal x{rd}, 0x{target:08X}")
        }
        Instruction::Jalr { rd, rs1, imm } => {
            format!("jalr x{rd}, {imm}(x{rs1})")
        }
        Instruction::Ecall => "ecall".to_string(),
        Instruction::Ebreak => "ebreak".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::decode;

    fn dis_word(w: u32, pc: u32) -> String {
        disasm(decode(w).unwrap(), pc)
    }

    #[test]
    fn desensambla_aritmeticas() {
        assert_eq!(dis_word(0x00A0_0293, 0), "addi x5, x0, 10");
        assert_eq!(dis_word(0x0031_00B3, 0), "add x1, x2, x3");
        assert_eq!(dis_word(0x4031_00B3, 0), "sub x1, x2, x3");
    }

    #[test]
    fn desensambla_salto_absoluto() {
        // jal x0, 8 ejecutado en pc=0x10 -> destino 0x18
        assert_eq!(dis_word(0x0080_006F, 0x10), "jal x0, 0x00000018");
    }

    #[test]
    fn desensambla_sistema() {
        assert_eq!(dis_word(0x0000_0073, 0), "ecall");
        assert_eq!(dis_word(0x0010_0073, 0), "ebreak");
    }
}
