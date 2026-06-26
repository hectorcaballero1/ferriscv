//! Interfaz de texto (TUI) con ratatui.
//!
//! Muestra en paralelo el estado de la CPU (registros y PC), el desensamblado
//! alrededor del PC, un volcado de memoria y la salida del programa. El control
//! es por teclado: paso a paso, ejecución continua, reinicio y scroll.

use std::path::Path;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

use crate::cpu::{Cpu, StepResult};
use crate::disasm::disasm;
use crate::instruction::decode;
use crate::loader;
use crate::memory::Memory;
use crate::syscall::{SyscallResult, handle_ecall};

/// Capa interactiva activa sobre el panel principal.
enum Overlay {
    /// Sin overlay: navegación normal.
    None,
    /// Pidiendo una dirección de memoria a la que saltar (texto tecleado).
    Goto(String),
    /// Selector de programa: lista de `programs/` + campo de ruta manual.
    Open(OpenState),
    /// El programa pidió entrada por `ecall`; capturamos lo tecleado.
    /// `resume` recuerda si veníamos en ejecución continua para reanudarla.
    Input { kind: InputKind, buf: String, resume: bool },
    /// Ventana de ayuda con los atajos de teclado.
    Help,
}

/// Tipo de lectura que un `ecall` solicitó (read_int / read_char).
#[derive(Clone, Copy)]
enum InputKind {
    Int,
    Char,
}

/// Estado del selector de programa a cargar.
struct OpenState {
    /// Rutas de los archivos encontrados en `programs/`.
    files: Vec<String>,
    /// Índice del archivo resaltado en la lista.
    selected: usize,
    /// Ruta tecleada a mano; si no está vacía, tiene prioridad sobre la lista.
    input: String,
}

impl OpenState {
    fn new() -> Self {
        Self {
            files: list_programs(),
            selected: 0,
            input: String::new(),
        }
    }
}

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
    /// Capa interactiva activa (ir a, abrir, ayuda) sobre la vista principal.
    overlay: Overlay,
}

impl Tui {
    pub fn new(cpu: Cpu, mem: Memory, entry: u32) -> Self {
        Self {
            cpu,
            mem,
            entry,
            output: String::new(),
            status: "Pulsa h para ver los controles.".into(),
            // Arranca el panel de memoria en el código (entry point): 0x0 para
            // binarios crudos, e_entry para ELF.
            mem_base: entry,
            halted: false,
            running: false,
            overlay: Overlay::None,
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
                    if key.kind == KeyEventKind::Press && self.handle_key(key) {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Procesa una tecla. Devuelve `true` si hay que salir del simulador.
    fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> bool {
        // Si hay un overlay activo, atiende su entrada y consume la tecla.
        match &mut self.overlay {
            Overlay::Goto(_) => return self.handle_goto(key),
            Overlay::Open(_) => return self.handle_open(key),
            Overlay::Input { .. } => return self.handle_input(key),
            // La ayuda se cierra con cualquier tecla.
            Overlay::Help => {
                self.overlay = Overlay::None;
                return false;
            }
            Overlay::None => {}
        }

        // Salir solo con Ctrl-C o Ctrl-Z (en raw mode no generan señal).
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('z'))
        {
            return true;
        }

        // Scroll: rápido con Shift (8 filas), normal sin él (1 fila).
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let step = if shift { 0x80 } else { 0x10 };

        match key.code {
            KeyCode::Char(' ') => {
                self.running = false;
                self.single_step();
            }
            KeyCode::Char('r') => {
                if self.halted {
                    self.status = "Programa terminado. Pulsa 'n' para reiniciar.".into();
                } else {
                    self.running = true;
                }
            }
            KeyCode::Char('n') => self.reset(),
            KeyCode::Char('g') => {
                self.overlay = Overlay::Goto(String::new());
                self.running = false;
            }
            KeyCode::Char('o') => {
                self.overlay = Overlay::Open(OpenState::new());
                self.running = false;
            }
            KeyCode::Char('h') => {
                self.overlay = Overlay::Help;
                self.running = false;
            }
            KeyCode::Up => self.mem_base = self.mem_base.saturating_sub(step),
            KeyCode::Down => self.mem_base = self.mem_base.wrapping_add(step),
            _ => {}
        }
        false
    }

    /// Entrada del overlay "ir a dirección".
    fn handle_goto(&mut self, key: crossterm::event::KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter => {
                let text = match std::mem::replace(&mut self.overlay, Overlay::None) {
                    Overlay::Goto(t) => t,
                    _ => String::new(),
                };
                match parse_hex(&text) {
                    Some(addr) => {
                        self.mem_base = addr;
                        self.status = format!("Memoria en 0x{addr:08X}");
                    }
                    None => self.status = format!("Dirección inválida: '{text}'"),
                }
            }
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Backspace => {
                if let Overlay::Goto(buf) = &mut self.overlay {
                    buf.pop();
                }
            }
            KeyCode::Char(c) if c.is_ascii_hexdigit() || c == 'x' || c == 'X' => {
                if let Overlay::Goto(buf) = &mut self.overlay {
                    buf.push(c);
                }
            }
            _ => {}
        }
        false
    }

    /// Entrada del selector "abrir programa": lista navegable + ruta manual.
    fn handle_open(&mut self, key: crossterm::event::KeyEvent) -> bool {
        let Overlay::Open(st) = &mut self.overlay else {
            return false;
        };
        match key.code {
            KeyCode::Up => st.selected = st.selected.saturating_sub(1),
            KeyCode::Down => {
                if st.selected + 1 < st.files.len() {
                    st.selected += 1;
                }
            }
            KeyCode::Enter => {
                // La ruta tecleada tiene prioridad; si está vacía, el archivo resaltado.
                let target = if !st.input.trim().is_empty() {
                    st.input.trim().to_string()
                } else {
                    st.files.get(st.selected).cloned().unwrap_or_default()
                };
                self.overlay = Overlay::None;
                self.load_file(&target);
            }
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Backspace => {
                st.input.pop();
            }
            KeyCode::Char(c) => st.input.push(c),
            _ => {}
        }
        false
    }

    /// Entrada del overlay de lectura (`ecall` read_int/read_char).
    fn handle_input(&mut self, key: crossterm::event::KeyEvent) -> bool {
        let Overlay::Input { kind, buf, resume } = &mut self.overlay else {
            return false;
        };
        let (kind, resume) = (*kind, *resume);
        match key.code {
            KeyCode::Enter => {
                let text = std::mem::take(buf);
                self.submit_input(kind, &text, resume);
            }
            // Cancelar deja a0 = 0 y continúa.
            KeyCode::Esc => self.submit_input(kind, "", resume),
            KeyCode::Backspace => {
                buf.pop();
            }
            KeyCode::Char(c) => match kind {
                // read_int acepta dígitos y un signo inicial.
                InputKind::Int if c.is_ascii_digit() || (c == '-' && buf.is_empty()) => buf.push(c),
                InputKind::Char => buf.push(c),
                _ => {}
            },
            _ => {}
        }
        false
    }

    /// Carga un programa nuevo (binario crudo o ELF) en memoria limpia y reinicia.
    fn load_file(&mut self, path: &str) {
        if path.is_empty() {
            self.status = "No se indicó ningún archivo.".into();
            return;
        }
        match loader::load_program(Path::new(path)) {
            Ok((mem, entry)) => {
                self.mem = mem;
                self.entry = entry;
                self.cpu.reset(entry);
                self.halted = false;
                self.running = false;
                self.output.clear();
                self.mem_base = entry;
                self.status = format!("Cargado '{path}'. pc = 0x{entry:08X}");
            }
            Err(e) => self.status = format!("Error al cargar: {e}"),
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
                // Las lecturas se atienden con un overlay en la barra de estado,
                // nunca con stdin: en raw mode bloquearía el bucle (y Ctrl-C).
                match self.cpu.reg(17) {
                    5 => {
                        self.begin_input(InputKind::Int);
                        return false;
                    }
                    12 => {
                        self.begin_input(InputKind::Char);
                        return false;
                    }
                    _ => {}
                }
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
            StepResult::InfiniteLoop => {
                self.stop(format!("Programa terminado (bucle infinito en 0x{:08X}).", self.cpu.pc));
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

    /// Entra en modo entrada: el programa pidió un valor por `ecall`.
    fn begin_input(&mut self, kind: InputKind) {
        let resume = self.running;
        self.running = false;
        self.overlay = Overlay::Input { kind, buf: String::new(), resume };
    }

    /// Escribe el valor tecleado en `a0` y cierra el modo entrada. El PC ya
    /// avanzó tras el `ecall`, así que la ejecución sigue en la próxima instr.
    fn submit_input(&mut self, kind: InputKind, text: &str, resume: bool) {
        let value = match kind {
            InputKind::Int => text.trim().parse::<i32>().unwrap_or(0) as u32,
            InputKind::Char => text.chars().next().map_or(0, |c| c as u32),
        };
        self.cpu.set_reg(10, value); // a0
        self.overlay = Overlay::None;
        self.running = resume; // reanuda si veníamos corriendo
        self.status = format!("Entrada: a0 = {value} (0x{value:08X})");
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
                Constraint::Length(24),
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

        // Los overlays con ventana flotante se dibujan por encima de todo.
        match &self.overlay {
            Overlay::Help => self.draw_help(f),
            Overlay::Open(st) => self.draw_open(f, st),
            Overlay::Input { kind, buf, .. } => self.draw_input(f, *kind, buf),
            _ => {}
        }
    }

    /// Ventana flotante donde se teclea la entrada que pidió un `ecall`.
    fn draw_input(&self, f: &mut Frame, kind: InputKind, buf: &str) {
        let titulo = match kind {
            InputKind::Int => "El programa pide un entero:",
            InputKind::Char => "El programa pide un carácter:",
        };
        let lines = vec![
            Line::from(Span::styled(titulo, Style::default().fg(Color::White))),
            Line::from(""),
            Line::from(vec![
                Span::raw("  > "),
                Span::styled(
                    format!("{buf}_"),
                    Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "Enter: aceptar · Esc: cancelar (a0 = 0)",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        let area = centered_rect(f.area(), 46, lines.len() as u16 + 2);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Entrada ")
            .style(Style::default().bg(Color::Black));
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    /// Ventana flotante para elegir el programa a cargar.
    fn draw_open(&self, f: &mut Frame, st: &OpenState) {
        let mut lines = Vec::new();
        if st.files.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (no hay archivos en programs/)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            for (i, file) in st.files.iter().enumerate() {
                let selected = i == st.selected && st.input.trim().is_empty();
                let style = if selected {
                    Style::default().fg(Color::Black).bg(Color::Cyan)
                } else {
                    Style::default()
                };
                let marker = if selected { "▶ " } else { "  " };
                lines.push(Line::from(Span::styled(format!("{marker}{file}"), style)));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("  ruta: ", Style::default().fg(Color::Yellow)),
            Span::raw(format!("{}_", st.input)),
        ]));
        lines.push(Line::from(Span::styled(
            "  ↑/↓ elegir · Enter abrir · escribe una ruta · Esc cancelar",
            Style::default().fg(Color::DarkGray),
        )));

        let area = centered_rect(f.area(), 60, lines.len() as u16 + 2);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Abrir programa ")
            .style(Style::default().bg(Color::Black));
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_registers(&self, f: &mut Frame, area: Rect) {
        let mut lines = vec![Line::from(Span::styled(
            format!("pc = 0x{:08X}", self.cpu.pc),
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ))];
        for i in 0..32u8 {
            lines.push(Line::from(format!(
                "{:<4} x{i:<2} 0x{:08X}",
                abi_name(i),
                self.cpu.reg(i)
            )));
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
                    // Palabra no decodificable: solo dirección + bytes crudos.
                    None => format!("0x{addr:08X}:  {word:08X}"),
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
        let block = Block::default().borders(Borders::ALL).title(" Memoria ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    /// Ventana flotante con los atajos de teclado.
    fn draw_help(&self, f: &mut Frame) {
        let lines = vec![
            help_line("Espacio", "ejecutar una instrucción (step)"),
            help_line("r", "ejecutar el programa hasta terminar"),
            help_line("n", "reiniciar la CPU al entry point"),
            help_line("o", "abrir / cargar otro programa"),
            help_line("g", "ir a una dirección de memoria"),
            help_line("↑ / ↓", "desplazar la memoria (Shift: rápido)"),
            help_line("h", "mostrar u ocultar esta ayuda"),
            help_line("Ctrl-C", "salir del simulador"),
            Line::from(""),
            Line::from(Span::styled(
                "Pulsa cualquier tecla para cerrar.",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        let area = centered_rect(f.area(), 52, lines.len() as u16 + 2);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Ayuda ")
            .style(Style::default().bg(Color::Black));
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_output(&self, f: &mut Frame, area: Rect) {
        let block = Block::default().borders(Borders::ALL).title(" Salida ");
        // Mientras no haya salida, dejamos el panel vacío; cuando el programa
        // imprime algo (vía ecall), Ferris lo dice dentro de su bocadillo.
        let text = if self.output.is_empty() {
            String::new()
        } else {
            crate::ferris::say(&self.output)
        };
        f.render_widget(Paragraph::new(text).block(block), area);
    }

    fn draw_status(&self, f: &mut Frame, area: Rect) {
        // El overlay "ir a" muestra su prompt en la barra de estado.
        if let Overlay::Goto(buf) = &self.overlay {
            let line = Line::from(vec![
                Span::styled(" IR A ", Style::default().fg(Color::Black).bg(Color::Cyan)),
                Span::raw(format!("  dirección: 0x{buf}_   (Enter: ir · Esc: cancelar)")),
            ]);
            let block = Block::default().borders(Borders::ALL).title(" Estado ");
            f.render_widget(Paragraph::new(line).block(block), area);
            return;
        }

        let state = if self.running {
            Span::styled(" ▶ RUN ", Style::default().fg(Color::Black).bg(Color::Green))
        } else if self.halted {
            Span::styled(" ■ FIN ", Style::default().fg(Color::Black).bg(Color::Red))
        } else {
            Span::styled(" ● LISTO ", Style::default().fg(Color::Black).bg(Color::Gray))
        };
        let line = Line::from(vec![state, Span::raw("  "), Span::raw(self.status.as_str())]);
        let block = Block::default().borders(Borders::ALL).title(" Estado ");
        f.render_widget(Paragraph::new(line).block(block), area);
    }
}

/// Nombre ABI de un registro (zero, ra, sp, ..., t6).
fn abi_name(i: u8) -> &'static str {
    const NAMES: [&str; 32] = [
        "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3", "a4",
        "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4",
        "t5", "t6",
    ];
    NAMES[i as usize]
}

/// Lista los archivos cargables de la carpeta `programs/`, ordenados.
/// Devuelve rutas relativas (p.ej. `programs/quicksort.bin`). Si la carpeta no
/// existe, devuelve una lista vacía.
fn list_programs() -> Vec<String> {
    let mut files: Vec<String> = match std::fs::read_dir("programs") {
        Ok(entries) => entries
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                // Saltamos archivos ocultos (p.ej. .gitkeep).
                (!name.starts_with('.')).then(|| format!("programs/{name}"))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    files
}

/// Una fila de la ventana de ayuda: tecla resaltada + descripción.
fn help_line(key: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("  {key:<8}"),
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("  {desc}")),
    ])
}

/// Calcula un rectángulo centrado de `w`×`h` dentro de `area` (recortado a su tamaño).
fn centered_rect(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

/// Parsea una dirección hexadecimal, con o sin prefijo `0x`.
fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let body = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if body.is_empty() {
        return None;
    }
    u32::from_str_radix(body, 16).ok()
}
