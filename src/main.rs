mod asm;
mod cpu;
mod disasm;
mod encode;
mod instruction;
mod loader;
mod memory;
mod repl;
mod syscall;
mod tui;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use cpu::Cpu;
use memory::Memory;
use repl::Repl;
use tui::Tui;

/// Simulador del ISA RISC-V (RV32I).
#[derive(Parser)]
#[command(name = "ristc-v", about = "Simulador de RISC-V (RV32I)")]
struct Args {
    /// Archivo del programa a cargar (binario crudo o ELF).
    programa: PathBuf,
    /// Lanza la interfaz gráfica (TUI) en vez del REPL de texto.
    #[arg(long)]
    tui: bool,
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

    if args.tui {
        if let Err(e) = Tui::new(cpu, mem, entry).run() {
            eprintln!("Error en la TUI: {e}");
            return ExitCode::FAILURE;
        }
    } else {
        println!("\"{}\" cargado a memoria.", args.programa.display());
        Repl::new(cpu, mem, entry).run();
    }
    ExitCode::SUCCESS
}
