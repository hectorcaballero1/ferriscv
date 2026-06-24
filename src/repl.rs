//! REPL interactivo de línea de comandos.
//!
//! Permite ejecutar el programa paso a paso e inspeccionar PC, registros y
//! memoria, siguiendo el estilo del ejemplo de la tarea.

use std::io::{self, BufRead, Write};

use crate::cpu::{Cpu, StepResult};
use crate::memory::Memory;

/// Estado del REPL: la CPU, la memoria y si el programa terminó.
pub struct Repl {
    cpu: Cpu,
    mem: Memory,
    entry: u32,
    halted: bool,
}

impl Repl {
    pub fn new(cpu: Cpu, mem: Memory, entry: u32) -> Self {
        Self {
            cpu,
            mem,
            entry,
            halted: false,
        }
    }

    /// Bucle principal: lee comandos hasta `exit` o EOF.
    pub fn run(&mut self) {
        let stdin = io::stdin();
        let mut lines = stdin.lock().lines();

        loop {
            print!("> ");
            io::stdout().flush().ok();

            let line = match lines.next() {
                Some(Ok(l)) => l,
                _ => break, // EOF (Ctrl-D)
            };

            let mut parts = line.split_whitespace();
            let Some(cmd) = parts.next() else {
                continue;
            };
            let args: Vec<&str> = parts.collect();

            match cmd {
                "exit" | "quit" | "q" => {
                    println!("See you next time...");
                    break;
                }
                "help" | "h" => self.cmd_help(),
                "pc" => println!("pc = 0x{:08X}", self.cpu.pc),
                "step" | "s" => self.cmd_step(&args),
                "run" | "r" => self.cmd_run(),
                "regs" => self.cmd_regs(&args),
                "mem" | "m" => self.cmd_mem(&args),
                "reset" => self.cmd_reset(),
                other => println!("Comando desconocido: '{other}'. Usa 'help'."),
            }
        }
    }

    fn cmd_help(&self) {
        println!(
            "Comandos:\n\
             \x20 pc                muestra el contador de programa\n\
             \x20 step [n]          ejecuta n instrucciones (1 por defecto)\n\
             \x20 run               ejecuta hasta terminar o fallar\n\
             \x20 regs [xN ...]     muestra registros (todos si no se indican)\n\
             \x20 mem A B           muestra memoria en el rango [A, B]\n\
             \x20 reset             reinicia la CPU al entry point\n\
             \x20 exit              sale del simulador"
        );
    }

    fn cmd_step(&mut self, args: &[&str]) {
        let n = args.first().and_then(|s| parse_u32(s)).unwrap_or(1);
        for _ in 0..n {
            if self.halted {
                println!("El programa ya terminó. Usa 'reset' para reiniciar.");
                return;
            }
            println!("Ejecutando instrucción.");
            if !self.do_step() {
                return;
            }
        }
    }

    fn cmd_run(&mut self) {
        let mut count = 0u64;
        while !self.halted {
            if !self.do_step() {
                break;
            }
            count += 1;
            if count > 100_000_000 {
                println!("Límite de instrucciones alcanzado; posible bucle infinito.");
                break;
            }
        }
        println!("Ejecutadas {count} instrucciones.");
    }

    /// Ejecuta una instrucción. Devuelve `false` si el programa debe detenerse.
    fn do_step(&mut self) -> bool {
        match self.cpu.step(&mut self.mem) {
            StepResult::Continue => true,
            StepResult::Ecall => {
                // El manejo de syscalls se añade en un paso posterior.
                println!("ecall (a7 = {}) — syscalls aún no implementadas.", self.cpu.reg(17));
                true
            }
            StepResult::Ebreak => {
                println!("ebreak en 0x{:08X}.", self.cpu.pc);
                self.halted = true;
                false
            }
            StepResult::IllegalInstruction(w) => {
                println!("Instrucción ilegal 0x{w:08X} en 0x{:08X}.", self.cpu.pc);
                self.halted = true;
                false
            }
            StepResult::MemFault(addr) => {
                println!("Fallo de memoria en 0x{addr:08X}.");
                self.halted = true;
                false
            }
        }
    }

    fn cmd_regs(&self, args: &[&str]) {
        if args.is_empty() {
            // Todos los registros, 4 por línea.
            for i in 0..32 {
                print!("x{i:<2} = 0x{:08X}   ", self.cpu.reg(i));
                if i % 4 == 3 {
                    println!();
                }
            }
        } else {
            for name in args {
                match parse_reg(name) {
                    Some(i) => println!("x{i} = 0x{:08X}", self.cpu.reg(i)),
                    None => println!("Registro inválido: '{name}'"),
                }
            }
        }
    }

    fn cmd_mem(&self, args: &[&str]) {
        let (Some(start), Some(end)) =
            (args.first().and_then(|s| parse_u32(s)), args.get(1).and_then(|s| parse_u32(s)))
        else {
            println!("Uso: mem <inicio> <fin>");
            return;
        };
        if end < start {
            println!("El fin debe ser >= al inicio.");
            return;
        }
        match self.mem.slice(start, end) {
            Ok(bytes) => {
                let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
                println!("Memoria (0x{start:08X}-0x{end:08X}): {}", hex.join(" "));
            }
            Err(e) => println!("{e}"),
        }
    }

    fn cmd_reset(&mut self) {
        self.cpu.reset(self.entry);
        self.halted = false;
        println!("CPU reiniciada. pc = 0x{:08X}", self.entry);
    }
}

/// Parsea un `u32` en decimal o hexadecimal (`0x...`).
fn parse_u32(s: &str) -> Option<u32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        s.parse().ok()
    }
}

/// Parsea un nombre de registro `xN` (0..=31) y devuelve su índice.
fn parse_reg(s: &str) -> Option<u8> {
    let n = s.strip_prefix('x').or_else(|| s.strip_prefix('X'))?;
    let i: u8 = n.parse().ok()?;
    (i < 32).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_numeros() {
        assert_eq!(parse_u32("16"), Some(16));
        assert_eq!(parse_u32("0x10"), Some(16));
        assert_eq!(parse_u32("0xDEAD"), Some(0xDEAD));
        assert_eq!(parse_u32("xyz"), None);
    }

    #[test]
    fn parse_registros() {
        assert_eq!(parse_reg("x5"), Some(5));
        assert_eq!(parse_reg("x31"), Some(31));
        assert_eq!(parse_reg("x32"), None);
        assert_eq!(parse_reg("5"), None);
    }
}
