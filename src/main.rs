mod asm;
mod cpu;
mod disasm;
mod encode;
mod instruction;
mod loader;
mod memory;
mod repl;
mod syscall;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use cpu::Cpu;
use memory::Memory;
use repl::Repl;

/// Simulador del ISA RISC-V (RV32I).
#[derive(Parser)]
#[command(name = "ristc-v", about = "Simulador de RISC-V (RV32I)")]
struct Args {
    /// Archivo del programa a cargar (binario crudo).
    programa: PathBuf,
}

fn main() -> ExitCode {
    let args = Args::parse();

    let mut mem = Memory::new();
    let entry = match loader::load(&args.programa, &mut mem) {
        Ok(entry) => entry,
        Err(e) => {
            eprintln!("Error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut cpu = Cpu::new();
    cpu.reset(entry);

    println!("\"{}\" cargado a memoria.", args.programa.display());

    let mut repl = Repl::new(cpu, mem, entry);
    repl.run();
    ExitCode::SUCCESS
}
