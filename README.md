# ferriscv

Simulador de RISC-V (RV32I) en Rust. Carga código máquina ya compilado (binario
crudo o ELF32) y lo ejecuta paso a paso, inspeccionando PC, registros y memoria.

Tarea 4 — CS3051 Arquitectura de Computadores 2025-II.

## Qué hace

- ISA base RV32I, memoria plana de 32 bits little-endian.
- Carga binarios crudos (a `0x0`) y ELF32 de RISC-V; detecta el formato solo.
- Ejecución paso a paso o continua, con reset al entry point.
- `ecall` estilo SPIM (imprimir, leer, exit) y desensamblador integrado.
- Dos interfaces: REPL de texto y TUI. El programa se puede cambiar en caliente.

Deja los programas compilados (`.bin`/`.elf`, p. ej. exportados de CPUlator) en
`programs/` y aparecerán en el selector de la TUI.

## Uso

```sh
cargo run -- programa.bin          # REPL
cargo run -- --tui                 # TUI (arranca vacío, cargas después)
cargo run -- programa.bin --tui    # TUI con un programa
```

O instálalo para llamarlo desde cualquier sitio:

```sh
cargo install --path .
ferriscv programa.bin --tui
```

## REPL

| Comando | Acción |
|---|---|
| `pc` | muestra el contador de programa |
| `step [n]` | ejecuta `n` instrucciones (1 por defecto) |
| `run` | ejecuta hasta terminar o fallar |
| `regs [xN ...]` | muestra registros (todos si no se indican) |
| `mem A B` | muestra la memoria en el rango `[A, B]` |
| `dis [addr] [n]` | desensambla `n` instrucciones desde `addr` (PC y 8 por defecto) |
| `load <archivo>` | carga otro programa y reinicia |
| `reset` | reinicia la CPU al entry point |
| `help` / `exit` | ayuda / salir |

Las direcciones aceptan decimal o hex (`0x...`).

## TUI

| Tecla | Acción |
|---|---|
| `Espacio` | step |
| `r` | run |
| `n` | reset |
| `o` | abrir otro programa (lista `programs/` o ruta manual) |
| `g` | ir a una dirección de memoria |
| `↑` / `↓` | desplazar memoria (`Shift`: rápido) |
| `h` / `?` | ayuda |
| `Ctrl-C` | salir |
