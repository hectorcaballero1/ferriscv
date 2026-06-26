//! Estado arquitectural de la CPU y ciclo de ejecución (fetch/decode/execute).

use crate::instruction::{AluOp, BranchOp, Instruction, LoadOp, StoreOp, decode};
use crate::memory::Memory;

/// Número de registros enteros de RV32I.
pub const NUM_REGS: usize = 32;

/// Resultado de ejecutar una instrucción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepResult {
    /// Ejecución normal, lista para el siguiente paso.
    Continue,
    /// Se ejecutó un `ecall`; el llamador debe atender la llamada al entorno.
    Ecall,
    /// Se ejecutó un `ebreak`.
    Ebreak,
    /// El programa saltó a sí mismo (`j .`): convención bare-metal de "terminó".
    InfiniteLoop,
    /// La palabra en el PC no es una instrucción válida.
    IllegalInstruction(u32),
    /// Acceso a memoria fuera de rango en la dirección dada.
    MemFault(u32),
}

/// Estado de una CPU RISC-V de 32 bits.
pub struct Cpu {
    /// Contador de programa (dirección de la próxima instrucción).
    pub pc: u32,
    /// Banco de 32 registros enteros. `regs[0]` (x0) está cableado a cero.
    regs: [u32; NUM_REGS],
}

impl Cpu {
    /// Crea una CPU con el PC en 0 y todos los registros a cero.
    pub fn new() -> Self {
        Self {
            pc: 0,
            regs: [0; NUM_REGS],
        }
    }

    /// Reinicia el estado: PC en `entry` y registros a cero.
    pub fn reset(&mut self, entry: u32) {
        self.pc = entry;
        self.regs = [0; NUM_REGS];
    }

    /// Lee un registro. `x0` siempre devuelve 0.
    pub fn reg(&self, i: u8) -> u32 {
        self.regs[i as usize]
    }

    /// Escribe un registro. Escribir en `x0` es un no-op (queda cableado a 0).
    pub fn set_reg(&mut self, i: u8, value: u32) {
        if i != 0 {
            self.regs[i as usize] = value;
        }
    }

    /// Ejecuta una instrucción: lee la palabra en el PC, la decodifica, aplica
    /// su comportamiento y actualiza el estado.
    pub fn step(&mut self, mem: &mut Memory) -> StepResult {
        let word = match mem.read_instr(self.pc) {
            Ok(w) => w,
            Err(e) => return StepResult::MemFault(e.addr),
        };
        let instr = match decode(word) {
            Ok(i) => i,
            Err(_) => return StepResult::IllegalInstruction(word),
        };
        let pc_before = self.pc;
        match self.execute(instr, mem) {
            // Si el PC no avanzó, la instrucción saltó a sí misma (`j .`): fin.
            Ok(StepResult::Continue) if self.pc == pc_before => StepResult::InfiniteLoop,
            Ok(result) => result,
            Err(fault_addr) => StepResult::MemFault(fault_addr),
        }
    }

    /// Aplica el comportamiento de una instrucción ya decodificada.
    /// `Err(addr)` indica un fallo de memoria en `addr`.
    fn execute(&mut self, instr: Instruction, mem: &mut Memory) -> Result<StepResult, u32> {
        let mut next_pc = self.pc.wrapping_add(4);
        let mut result = StepResult::Continue;

        match instr {
            Instruction::Load { op, rd, rs1, imm } => {
                let addr = self.reg(rs1).wrapping_add(imm as u32);
                let value = match op {
                    LoadOp::Lb => mem.read_u8(addr).map_err(|e| e.addr)? as i8 as i32 as u32,
                    LoadOp::Lh => mem.read_u16(addr).map_err(|e| e.addr)? as i16 as i32 as u32,
                    LoadOp::Lw => mem.read_u32(addr).map_err(|e| e.addr)?,
                    LoadOp::Lbu => mem.read_u8(addr).map_err(|e| e.addr)? as u32,
                    LoadOp::Lhu => mem.read_u16(addr).map_err(|e| e.addr)? as u32,
                };
                self.set_reg(rd, value);
            }
            Instruction::OpImm { op, rd, rs1, imm } => {
                let value = alu(op, self.reg(rs1), imm as u32);
                self.set_reg(rd, value);
            }
            Instruction::Op { op, rd, rs1, rs2 } => {
                let value = alu(op, self.reg(rs1), self.reg(rs2));
                self.set_reg(rd, value);
            }
            Instruction::Store { op, rs1, rs2, imm } => {
                let addr = self.reg(rs1).wrapping_add(imm as u32);
                let value = self.reg(rs2);
                match op {
                    StoreOp::Sb => mem.write_u8(addr, value as u8).map_err(|e| e.addr)?,
                    StoreOp::Sh => mem.write_u16(addr, value as u16).map_err(|e| e.addr)?,
                    StoreOp::Sw => mem.write_u32(addr, value).map_err(|e| e.addr)?,
                }
            }
            Instruction::Branch { op, rs1, rs2, imm } => {
                let a = self.reg(rs1);
                let b = self.reg(rs2);
                let taken = match op {
                    BranchOp::Beq => a == b,
                    BranchOp::Bne => a != b,
                    BranchOp::Blt => (a as i32) < (b as i32),
                    BranchOp::Bge => (a as i32) >= (b as i32),
                    BranchOp::Bltu => a < b,
                    BranchOp::Bgeu => a >= b,
                };
                if taken {
                    next_pc = self.pc.wrapping_add(imm as u32);
                }
            }
            Instruction::Lui { rd, imm } => self.set_reg(rd, imm as u32),
            Instruction::Auipc { rd, imm } => {
                self.set_reg(rd, self.pc.wrapping_add(imm as u32));
            }
            Instruction::Jal { rd, imm } => {
                self.set_reg(rd, next_pc);
                next_pc = self.pc.wrapping_add(imm as u32);
            }
            Instruction::Jalr { rd, rs1, imm } => {
                let target = self.reg(rs1).wrapping_add(imm as u32) & !1;
                self.set_reg(rd, next_pc);
                next_pc = target;
            }
            Instruction::Ecall => result = StepResult::Ecall,
            Instruction::Ebreak => result = StepResult::Ebreak,
        }

        self.pc = next_pc;
        Ok(result)
    }
}

/// Operación de la ALU. Los shifts toman solo los 5 bits bajos del operando,
/// como el hardware RV32I.
fn alu(op: AluOp, a: u32, b: u32) -> u32 {
    let shamt = b & 0x1F;
    match op {
        AluOp::Add => a.wrapping_add(b),
        AluOp::Sub => a.wrapping_sub(b),
        AluOp::Sll => a << shamt,
        AluOp::Slt => ((a as i32) < (b as i32)) as u32,
        AluOp::Sltu => (a < b) as u32,
        AluOp::Xor => a ^ b,
        AluOp::Srl => a >> shamt,
        AluOp::Sra => ((a as i32) >> shamt) as u32,
        AluOp::Or => a | b,
        AluOp::And => a & b,
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x0_siempre_es_cero() {
        let mut cpu = Cpu::new();
        cpu.set_reg(0, 0xDEAD_BEEF);
        assert_eq!(cpu.reg(0), 0);
    }

    #[test]
    fn lectura_escritura_registros() {
        let mut cpu = Cpu::new();
        cpu.set_reg(5, 0x123);
        cpu.set_reg(14, 0x10200405);
        assert_eq!(cpu.reg(5), 0x123);
        assert_eq!(cpu.reg(14), 0x10200405);
    }

    #[test]
    fn reset_limpia_estado() {
        let mut cpu = Cpu::new();
        cpu.set_reg(3, 99);
        cpu.pc = 0x40;
        cpu.reset(0x1000);
        assert_eq!(cpu.pc, 0x1000);
        assert_eq!(cpu.reg(3), 0);
    }

    /// Código máquina canónico de `riscvtest.s` (Harris & Harris). Ejercita
    /// add/sub/and/or/slt/addi/lw/sw/beq/jal y, si todo va bien, escribe 25
    /// (0x19) en la dirección 100 (0x64).
    const RISCVTEST: [u32; 20] = [
        0x00500113, 0x00C00193, 0xFF718393, 0x0023E233, 0x0041F2B3, 0x004282B3, 0x02728863,
        0x0041A233, 0x00020463, 0x00000293, 0x0023A233, 0x005203B3, 0x402383B3, 0x0471AA23,
        0x06002103, 0x005104B3, 0x008001EF, 0x00100113, 0x00910133, 0x0221A023,
    ];

    #[test]
    fn riscvtest_escribe_25_en_0x64() {
        let mut cpu = Cpu::new();
        let mut mem = Memory::new();
        for (i, &w) in RISCVTEST.iter().enumerate() {
            mem.write_u32(i as u32 * 4, w).unwrap();
        }

        // Ejecuta hasta que se sale del programa (instrucción 0 = ilegal) o un
        // tope de seguridad.
        for _ in 0..100 {
            match cpu.step(&mut mem) {
                StepResult::Continue => {}
                _ => break,
            }
        }

        assert_eq!(mem.read_u32(0x64).unwrap(), 25);
    }
}
