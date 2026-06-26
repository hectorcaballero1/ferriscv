//! Pequeño envoltorio sobre `ferris-says`: devuelve el bocadillo de Ferris como
//! texto, para imprimirlo en el REPL o pintarlo en la TUI.

/// Devuelve a Ferris diciendo `msg` (bocadillo + cangrejo) como cadena.
pub fn say(msg: &str) -> String {
    let width = msg.lines().map(str::chars).map(Iterator::count).max().unwrap_or(0).max(12);
    let mut buf = Vec::new();
    // `say` solo falla si el writer falla; un `Vec` en memoria no lo hace.
    ferris_says::say(msg, width, &mut buf).ok();
    String::from_utf8_lossy(&buf).into_owned()
}
