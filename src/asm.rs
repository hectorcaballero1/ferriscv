//! Mini-ensamblador: parsea una línea de texto RISC-V a una `Instruction`.
//!
//! Soporta las formas básicas del anexo A (registros `xN`, inmediatos decimales
//! o hexadecimales, y la sintaxis `imm(rs1)` para loads/stores). No resuelve
//! etiquetas: los saltos se escriben con offset numérico.

use crate::instruction::{AluOp, BranchOp, Instruction, LoadOp, StoreOp};

/// Ensambla una línea. Devuelve `Ok(None)` para líneas vacías o de comentario.
pub fn assemble_line(line: &str) -> Result<Option<Instruction>, String> {
    // Quita comentarios (`#` o `;`) y normaliza comas a espacios.
    let line = line
        .split(['#', ';'])
        .next()
        .unwrap_or("")
        .replace(',', " ");
    let mut toks = line.split_whitespace();

    let Some(mnem) = toks.next() else {
        return Ok(None);
    };
    let ops: Vec<&str> = toks.collect();

    let instr = match mnem {
        // R-type: op rd, rs1, rs2
        "add" | "sub" | "sll" | "slt" | "sltu" | "xor" | "srl" | "sra" | "or" | "and" => {
            let (rd, rs1, rs2) = three_regs(&ops)?;
            Instruction::Op {
                op: alu_op(mnem)?,
                rd,
                rs1,
                rs2,
            }
        }
        // I-type ALU: opi rd, rs1, imm  (incluye shifts con shamt)
        "addi" | "slti" | "sltiu" | "xori" | "ori" | "andi" | "slli" | "srli" | "srai" => {
            let (rd, rs1) = two_regs(&ops)?;
            let imm = parse_imm(get(&ops, 2)?)?;
            Instruction::OpImm {
                op: alu_imm_op(mnem)?,
                rd,
                rs1,
                imm,
            }
        }
        // Loads: op rd, imm(rs1)
        "lb" | "lh" | "lw" | "lbu" | "lhu" => {
            let rd = reg(get(&ops, 0)?)?;
            let (imm, rs1) = mem_operand(get(&ops, 1)?)?;
            Instruction::Load {
                op: load_op(mnem)?,
                rd,
                rs1,
                imm,
            }
        }
        // Stores: op rs2, imm(rs1)
        "sb" | "sh" | "sw" => {
            let rs2 = reg(get(&ops, 0)?)?;
            let (imm, rs1) = mem_operand(get(&ops, 1)?)?;
            Instruction::Store {
                op: store_op(mnem)?,
                rs1,
                rs2,
                imm,
            }
        }
        // Branches: op rs1, rs2, offset
        "beq" | "bne" | "blt" | "bge" | "bltu" | "bgeu" => {
            let (rs1, rs2) = two_regs(&ops)?;
            let imm = parse_imm(get(&ops, 2)?)?;
            Instruction::Branch {
                op: branch_op(mnem)?,
                rs1,
                rs2,
                imm,
            }
        }
        // U-type: op rd, imm
        "lui" => Instruction::Lui {
            rd: reg(get(&ops, 0)?)?,
            imm: parse_imm(get(&ops, 1)?)? << 12,
        },
        "auipc" => Instruction::Auipc {
            rd: reg(get(&ops, 0)?)?,
            imm: parse_imm(get(&ops, 1)?)? << 12,
        },
        // Jumps
        "jal" => Instruction::Jal {
            rd: reg(get(&ops, 0)?)?,
            imm: parse_imm(get(&ops, 1)?)?,
        },
        "jalr" => {
            let rd = reg(get(&ops, 0)?)?;
            let (imm, rs1) = mem_operand(get(&ops, 1)?)?;
            Instruction::Jalr { rd, rs1, imm }
        }
        // Pseudo-instrucción común: li rd, imm  ->  addi rd, x0, imm
        "li" => Instruction::OpImm {
            op: AluOp::Add,
            rd: reg(get(&ops, 0)?)?,
            rs1: 0,
            imm: parse_imm(get(&ops, 1)?)?,
        },
        "ecall" => Instruction::Ecall,
        "ebreak" => Instruction::Ebreak,
        other => return Err(format!("mnemónico desconocido: '{other}'")),
    };

    Ok(Some(instr))
}

// --- Helpers de parseo ---

fn get<'a>(ops: &[&'a str], i: usize) -> Result<&'a str, String> {
    ops.get(i).copied().ok_or_else(|| "faltan operandos".to_string())
}

/// Parsea un registro `xN` (0..=31).
fn reg(s: &str) -> Result<u8, String> {
    let n = s
        .strip_prefix('x')
        .or_else(|| s.strip_prefix('X'))
        .ok_or_else(|| format!("registro inválido: '{s}'"))?;
    let i: u8 = n.parse().map_err(|_| format!("registro inválido: '{s}'"))?;
    if i < 32 {
        Ok(i)
    } else {
        Err(format!("registro fuera de rango: '{s}'"))
    }
}

fn two_regs(ops: &[&str]) -> Result<(u8, u8), String> {
    Ok((reg(get(ops, 0)?)?, reg(get(ops, 1)?)?))
}

fn three_regs(ops: &[&str]) -> Result<(u8, u8, u8), String> {
    Ok((reg(get(ops, 0)?)?, reg(get(ops, 1)?)?, reg(get(ops, 2)?)?))
}

/// Parsea un inmediato con signo, en decimal o hexadecimal (`0x...`).
fn parse_imm(s: &str) -> Result<i32, String> {
    let err = || format!("inmediato inválido: '{s}'");
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let val: i64 = if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).map_err(|_| err())?
    } else {
        body.parse().map_err(|_| err())?
    };
    Ok((if neg { -val } else { val }) as i32)
}

/// Parsea la sintaxis `imm(rsN)` y devuelve `(imm, rs)`.
fn mem_operand(s: &str) -> Result<(i32, u8), String> {
    let open = s.find('(').ok_or_else(|| format!("se esperaba imm(rs): '{s}'"))?;
    let close = s.find(')').ok_or_else(|| format!("falta ')': '{s}'"))?;
    let imm = parse_imm(&s[..open])?;
    let rs = reg(&s[open + 1..close])?;
    Ok((imm, rs))
}

fn alu_op(m: &str) -> Result<AluOp, String> {
    Ok(match m {
        "add" => AluOp::Add,
        "sub" => AluOp::Sub,
        "sll" => AluOp::Sll,
        "slt" => AluOp::Slt,
        "sltu" => AluOp::Sltu,
        "xor" => AluOp::Xor,
        "srl" => AluOp::Srl,
        "sra" => AluOp::Sra,
        "or" => AluOp::Or,
        "and" => AluOp::And,
        _ => return Err(format!("op desconocida: '{m}'")),
    })
}

fn alu_imm_op(m: &str) -> Result<AluOp, String> {
    Ok(match m {
        "addi" => AluOp::Add,
        "slti" => AluOp::Slt,
        "sltiu" => AluOp::Sltu,
        "xori" => AluOp::Xor,
        "ori" => AluOp::Or,
        "andi" => AluOp::And,
        "slli" => AluOp::Sll,
        "srli" => AluOp::Srl,
        "srai" => AluOp::Sra,
        _ => return Err(format!("op desconocida: '{m}'")),
    })
}

fn load_op(m: &str) -> Result<LoadOp, String> {
    Ok(match m {
        "lb" => LoadOp::Lb,
        "lh" => LoadOp::Lh,
        "lw" => LoadOp::Lw,
        "lbu" => LoadOp::Lbu,
        "lhu" => LoadOp::Lhu,
        _ => return Err(format!("load desconocido: '{m}'")),
    })
}

fn store_op(m: &str) -> Result<StoreOp, String> {
    Ok(match m {
        "sb" => StoreOp::Sb,
        "sh" => StoreOp::Sh,
        "sw" => StoreOp::Sw,
        _ => return Err(format!("store desconocido: '{m}'")),
    })
}

fn branch_op(m: &str) -> Result<BranchOp, String> {
    Ok(match m {
        "beq" => BranchOp::Beq,
        "bne" => BranchOp::Bne,
        "blt" => BranchOp::Blt,
        "bge" => BranchOp::Bge,
        "bltu" => BranchOp::Bltu,
        "bgeu" => BranchOp::Bgeu,
        _ => return Err(format!("branch desconocido: '{m}'")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::encode;

    fn asm(line: &str) -> u32 {
        encode(assemble_line(line).unwrap().unwrap())
    }

    #[test]
    fn ensambla_aritmeticas() {
        assert_eq!(asm("addi x5, x0, 10"), 0x00A0_0293);
        assert_eq!(asm("add x1, x2, x3"), 0x0031_00B3);
        assert_eq!(asm("sub x1, x2, x3"), 0x4031_00B3);
    }

    #[test]
    fn ensambla_memoria() {
        // lw x2, 96(x0) y sw x7, 84(x3) del riscvtest
        assert_eq!(asm("lw x2, 96(x0)"), 0x0600_2103);
        assert_eq!(asm("sw x7, 84(x3)"), 0x0471_AA23);
    }

    #[test]
    fn ensambla_pseudo_y_sistema() {
        assert_eq!(asm("li x17, 1"), 0x0010_0893);
        assert_eq!(asm("ecall"), 0x0000_0073);
    }

    #[test]
    fn comentarios_y_lineas_vacias() {
        assert!(assemble_line("   ").unwrap().is_none());
        assert!(assemble_line("# solo comentario").unwrap().is_none());
        assert_eq!(asm("addi x5, x0, 10  # pon 10"), 0x00A0_0293);
    }
}
