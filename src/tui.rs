//! Interfaz de texto (TUI) con ratatui.
//!
//! Muestra en paralelo el estado de la CPU (registros y PC), el desensamblado
//! alrededor del PC, un volcado de memoria y la salida del programa. El control
//! es por teclado: paso a paso, ejecución continua, reinicio y scroll.

use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::cpu::{Cpu, StepResult};
use crate::disasm::disasm;
use crate::instruction::decode;
use crate::memory::Memory;
use crate::syscall::{SyscallResult, handle_ecall};

/// Estado de la aplicación TUI.
pub struct Tui {
    cpu: Cpu,
    mem: Memory,
    entry: u32,
    /// Salida acumulada de los `ecall` de impresión.
    output: String,
    /// Mensaje de estado en la barra inferior.
    status: String,
    /// Dirección base del panel de memoria.
    mem_base: u32,
    /// El programa terminó (exit, ilegal, fault).
    halted: bool,
    /// Modo de ejecución continua.
    running: bool,
}

impl Tui {
    pub fn new(cpu: Cpu, mem: Memory, entry: u32) -> Self {
        Self {
            cpu,
            mem,
            entry,
            output: String::new(),
            status: "Listo. s/espacio: step · r: run · n: reset · ↑/↓: memoria · q: salir".into(),
            mem_base: 0x1000,
            halted: false,
            running: false,
        }
    }

    /// Inicializa la terminal, corre el bucle y la restaura al salir.
    pub fn run(mut self) -> std::io::Result<()> {
        let mut terminal = ratatui::init();
        let result = self.event_loop(&mut terminal);
        ratatui::restore();
        result
    }

    fn event_loop(&mut self, terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<()> {
        loop {
            terminal.draw(|f| self.draw(f))?;

            // En modo continuo ejecutamos un lote de instrucciones por frame
            // para no redibujar en cada una, manteniendo la respuesta al teclado.
            if self.running {
                for _ in 0..50_000 {
                    if !self.do_step() {
                        break;
                    }
                }
            }

            // Si está corriendo no bloqueamos; si no, esperamos un evento.
            let timeout = if self.running { Duration::ZERO } else { Duration::from_millis(200) };
            if event::poll(timeout)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        match key.code {
                            KeyCode::Char('q') => return Ok(()),
                            KeyCode::Char('s') | KeyCode::Char(' ') => {
                                self.running = false;
                                self.single_step();
                            }
                            KeyCode::Char('r') => {
                                if self.halted {
                                    self.status = "Programa terminado. Pulsa 'n' para reiniciar.".into();
                                } else {
                                    self.running = !self.running;
                                }
                            }
                            KeyCode::Char('n') => self.reset(),
                            KeyCode::Up | KeyCode::Char('k') => {
                                self.mem_base = self.mem_base.saturating_sub(0x10);
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                self.mem_base = self.mem_base.wrapping_add(0x10);
                            }
                            KeyCode::PageUp => self.mem_base = self.mem_base.saturating_sub(0x100),
                            KeyCode::PageDown => self.mem_base = self.mem_base.wrapping_add(0x100),
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// Ejecuta una instrucción y actualiza la barra de estado.
    fn single_step(&mut self) {
        if self.halted {
            self.status = "Programa terminado. Pulsa 'n' para reiniciar.".into();
            return;
        }
        let pc = self.cpu.pc;
        let text = self
            .disasm_at(pc)
            .unwrap_or_else(|| "(no decodificable)".into());
        self.do_step();
        self.status = format!("Ejecutado  0x{pc:08X}:  {text}");
    }

    /// Da un paso de ejecución. Devuelve `false` si el programa debe detenerse.
    fn do_step(&mut self) -> bool {
        match self.cpu.step(&mut self.mem) {
            StepResult::Continue => true,
            StepResult::Ecall => {
                let mut buf: Vec<u8> = Vec::new();
                let r = handle_ecall(&mut self.cpu, &mut self.mem, &mut buf);
                self.output.push_str(&String::from_utf8_lossy(&buf));
                match r {
                    SyscallResult::Continue => true,
                    SyscallResult::Exit(code) => {
                        self.stop(format!("Programa terminado con código {code}."));
                        false
                    }
                    SyscallResult::Unknown(n) => {
                        self.stop(format!("ecall desconocido (a7 = {n})."));
                        false
                    }
                }
            }
            StepResult::Ebreak => {
                self.stop(format!("ebreak en 0x{:08X}.", self.cpu.pc));
                false
            }
            StepResult::IllegalInstruction(w) => {
                self.stop(format!("Instrucción ilegal 0x{w:08X} en 0x{:08X}.", self.cpu.pc));
                false
            }
            StepResult::MemFault(addr) => {
                self.stop(format!("Fallo de memoria en 0x{addr:08X}."));
                false
            }
        }
    }

    fn stop(&mut self, msg: String) {
        self.halted = true;
        self.running = false;
        self.status = msg;
    }

    fn reset(&mut self) {
        self.cpu.reset(self.entry);
        self.halted = false;
        self.running = false;
        self.output.clear();
        self.status = format!("CPU reiniciada. pc = 0x{:08X}", self.entry);
    }

    fn disasm_at(&self, addr: u32) -> Option<String> {
        let word = self.mem.read_instr(addr).ok()?;
        decode(word).ok().map(|i| disasm(i, addr))
    }

    // --- Dibujo ---

    fn draw(&self, f: &mut Frame) {
        // Filas: contenido principal + barra de estado.
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(3)])
            .split(f.area());

        // Columnas: registros | desensamblado | (memoria sobre salida).
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(20),
                Constraint::Percentage(45),
                Constraint::Min(0),
            ])
            .split(rows[0]);

        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(60), Constraint::Min(0)])
            .split(cols[2]);

        self.draw_registers(f, cols[0]);
        self.draw_disasm(f, cols[1]);
        self.draw_memory(f, right[0]);
        self.draw_output(f, right[1]);
        self.draw_status(f, rows[1]);
    }

    fn draw_registers(&self, f: &mut Frame, area: Rect) {
        let mut lines = vec![Line::from(Span::styled(
            format!("pc = 0x{:08X}", self.cpu.pc),
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ))];
        for i in 0..32u8 {
            lines.push(Line::from(format!("x{i:<2} = 0x{:08X}", self.cpu.reg(i))));
        }
        let block = Block::default().borders(Borders::ALL).title(" Registros ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_disasm(&self, f: &mut Frame, area: Rect) {
        let rows = area.height.saturating_sub(2) as u32;
        // Mostramos una ventana que empieza unas instrucciones antes del PC.
        let start = self.cpu.pc.saturating_sub(4 * 2);
        let mut lines = Vec::new();
        for k in 0..rows {
            let addr = start.wrapping_add(k * 4);
            let is_pc = addr == self.cpu.pc;
            let text = match self.mem.read_instr(addr) {
                Ok(word) => match decode(word).ok() {
                    Some(i) => format!("0x{addr:08X}:  {word:08X}   {}", disasm(i, addr)),
                    None => format!("0x{addr:08X}:  {word:08X}   (ilegal)"),
                },
                Err(_) => format!("0x{addr:08X}:  --------"),
            };
            let style = if is_pc {
                Style::default().fg(Color::Black).bg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let marker = if is_pc { "▶ " } else { "  " };
            lines.push(Line::from(Span::styled(format!("{marker}{text}"), style)));
        }
        let block = Block::default().borders(Borders::ALL).title(" Desensamblado ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_memory(&self, f: &mut Frame, area: Rect) {
        let rows = area.height.saturating_sub(2) as u32;
        let mut lines = Vec::new();
        for r in 0..rows {
            let base = self.mem_base.wrapping_add(r * 16);
            let mut hex = String::new();
            for c in 0..16u32 {
                match self.mem.read_u8(base.wrapping_add(c)) {
                    Ok(b) => hex.push_str(&format!("{b:02X} ")),
                    Err(_) => hex.push_str(".. "),
                }
            }
            lines.push(Line::from(format!("0x{base:08X}  {hex}")));
        }
        let block = Block::default().borders(Borders::ALL).title(" Memoria (↑/↓) ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_output(&self, f: &mut Frame, area: Rect) {
        let block = Block::default().borders(Borders::ALL).title(" Salida ");
        f.render_widget(Paragraph::new(self.output.as_str()).block(block), area);
    }

    fn draw_status(&self, f: &mut Frame, area: Rect) {
        let state = if self.running {
            Span::styled(" ▶ RUN ", Style::default().fg(Color::Black).bg(Color::Green))
        } else if self.halted {
            Span::styled(" ■ FIN ", Style::default().fg(Color::Black).bg(Color::Red))
        } else {
            Span::styled(" ⏸ PAUSA ", Style::default().fg(Color::Black).bg(Color::Gray))
        };
        let line = Line::from(vec![state, Span::raw("  "), Span::raw(self.status.as_str())]);
        let block = Block::default().borders(Borders::ALL).title(" Estado ");
        f.render_widget(Paragraph::new(line).block(block), area);
    }
}
