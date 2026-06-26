mod cpu;
mod disasm;
mod ferris;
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
#[command(name = "ferriscv", about = "Simulador de RISC-V (RV32I)")]
struct Args {
    /// Archivo del programa a cargar (binario crudo o ELF). Opcional: se puede
    /// arrancar vacío y cargar un programa luego (`load` en el REPL, `o` en la TUI).
    programa: Option<PathBuf>,
    /// Lanza la interfaz gráfica (TUI) en vez del REPL de texto.
    #[arg(long)]
    tui: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    // Si se indicó un programa lo cargamos; si no, arrancamos con memoria vacía
    // (entry = 0x0) para cargar algo después desde la interfaz.
    let (mem, entry) = match &args.programa {
        Some(path) => match loader::load_program(path) {
            Ok(loaded) => loaded,
            Err(e) => {
                eprintln!("Error: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => (Memory::new(), 0),
    };

    let mut cpu = Cpu::new();
    cpu.reset(entry);

    if args.tui {
        if let Err(e) = Tui::new(cpu, mem, entry).run() {
            eprintln!("Error en la TUI: {e}");
            return ExitCode::FAILURE;
        }
    } else {
        match &args.programa {
            Some(path) => println!("\"{}\" cargado a memoria.", path.display()),
            None => println!("Sin programa cargado. Usa 'load <archivo>' para cargar uno."),
        }
        Repl::new(cpu, mem, entry).run();
    }
    ExitCode::SUCCESS
}
