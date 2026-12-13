//! Language Server Protocol (LSP) implementation for papyros (`.prs`).
//!
//! Speaks standard JSON-RPC 2.0 over stdio (`Content-Length` framing) with zero
//! external LSP crate dependencies.

pub mod analysis;
pub mod rpc;
pub mod server;

use std::io::{self, BufReader, BufWriter};

/// Run the papyros LSP server over stdin/stdout until the client exits.
pub fn run_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut server = server::Server::new();
    server.run(BufReader::new(stdin.lock()), BufWriter::new(stdout.lock()))
}
