//! `papyros lsp`: den Language Server über stdio starten.

use akku::cli::{Command, Matches};
use papyros::Diagnostic;

pub fn command() -> Command {
    Command::new("lsp").about("Start the Language Server Protocol (LSP) server over stdio")
}

pub fn run(_: &Matches) -> Result<(), Vec<Diagnostic>> {
    papyros_lsp::run_stdio().map_err(|e| vec![Diagnostic::error(format!("lsp: {e}"))])
}
