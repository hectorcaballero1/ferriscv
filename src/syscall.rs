//! Llamadas al entorno (`ecall`), estilo SPIM.
//!
//! El programa pone el número de servicio en `a7` (x17) y los argumentos en
//! `a0`/`a1`, luego ejecuta `ecall`. Como no hay sistema operativo, es el
//! simulador quien presta el servicio (imprimir, leer, terminar).
//!
//! Referencia de números: https://cpulator.01xz.net/doc/#syscall

use std::io::{self, Read, Write};

use crate::cpu::Cpu;
use crate::memory::Memory;

// Registros usados por la convención de llamada.
const A0: u8 = 10; // primer argumento / valor de retorno
const A1: u8 = 11; // segundo argumento
const A7: u8 = 17; // número de servicio

/// Resultado de atender un `ecall`.
#[derive(Debug, PartialEq, Eq)]
pub enum SyscallResult {
    /// El programa continúa.
    Continue,
    /// El programa pidió terminar con el código dado.
    Exit(i32),
    /// Número de servicio no soportado.
    Unknown(u32),
}

/// Atiende el `ecall` actual según el valor de `a7`.
pub fn handle_ecall(cpu: &mut Cpu, mem: &mut Memory) -> SyscallResult {
    let service = cpu.reg(A7);
    let a0 = cpu.reg(A0);

    match service {
        1 => {
            // print integer
            print!("{}", a0 as i32);
            io::stdout().flush().ok();
        }
        4 => {
            // print string (terminada en \0) cuya dirección está en a0
            let mut addr = a0;
            while let Ok(byte) = mem.read_u8(addr) {
                if byte == 0 {
                    break;
                }
                print!("{}", byte as char);
                addr = addr.wrapping_add(1);
            }
            io::stdout().flush().ok();
        }
        5 => {
            // read integer -> a0
            if let Some(n) = read_line_parse::<i32>() {
                cpu.set_reg(A0, n as u32);
            }
        }
        10 | 93 => {
            // exit (10 = SPIM, 93 = exit de la ABI de Linux)
            return SyscallResult::Exit(0);
        }
        11 => {
            // print char
            print!("{}", (a0 as u8) as char);
            io::stdout().flush().ok();
        }
        12 => {
            // read char -> a0
            if let Some(c) = read_char() {
                cpu.set_reg(A0, c as u32);
            }
        }
        17 => {
            // exit2: termina con el código en a0
            return SyscallResult::Exit(a0 as i32);
        }
        34 => {
            // print hex
            print!("0x{a0:08X}");
            io::stdout().flush().ok();
        }
        _ => return SyscallResult::Unknown(service),
    }

    let _ = cpu.reg(A1); // a1 reservado para servicios que lo usen
    SyscallResult::Continue
}

/// Lee una línea de stdin y la parsea al tipo pedido.
fn read_line_parse<T: std::str::FromStr>() -> Option<T> {
    let mut buf = String::new();
    io::stdin().read_line(&mut buf).ok()?;
    buf.trim().parse().ok()
}

/// Lee un único carácter (byte) de stdin.
fn read_char() -> Option<char> {
    let mut byte = [0u8; 1];
    io::stdin().read_exact(&mut byte).ok()?;
    Some(byte[0] as char)
}
