//! Terminal-Ausgabe: Farben (nur im Terminal, `NO_COLOR` wird beachtet), Erfolgszeilen,
//! Hinweise und Diagnosen.

use std::fmt::Display;
use std::io::IsTerminal;

use papyros::{Diagnostic, Severity};

#[derive(Clone, Copy)]
pub enum Stream {
    Out,
    Err,
}

/// Farben nur, wenn der Strom ein Terminal ist und `NO_COLOR` nicht gesetzt ist.
pub fn color(stream: Stream) -> bool {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    match stream {
        Stream::Out => std::io::stdout().is_terminal(),
        Stream::Err => std::io::stderr().is_terminal(),
    }
}

/// `text` mit ANSI-Code `code` (z. B. `1;32`), falls Farben an sind.
pub fn paint(stream: Stream, code: &str, text: &str) -> String {
    if color(stream) { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_string() }
}

/// `✓ …` auf stdout.
pub fn ok(msg: impl Display) {
    println!("{} {msg}", paint(Stream::Out, "1;32", "✓"));
}

/// `✓ …` auf stderr – wenn stdout Nutzdaten trägt (`-o -`).
pub fn ok_stderr(msg: impl Display) {
    eprintln!("{} {msg}", paint(Stream::Err, "1;32", "✓"));
}

/// `note: …` auf stderr.
pub fn note(msg: impl Display) {
    eprintln!("{}: {msg}", paint(Stream::Err, "1;33", "note"));
}

/// Fehler und Warnungen auf stderr.
pub fn print_diags(list: &[Diagnostic]) {
    for d in list {
        let prefix = match d.severity {
            Severity::Error => paint(Stream::Err, "1;31", "error"),
            Severity::Warning => paint(Stream::Err, "1;33", "warning"),
        };
        eprintln!("{prefix}: {d}");
    }
}
