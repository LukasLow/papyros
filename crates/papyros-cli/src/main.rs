//! `papyros` – Befehlstabelle; jeder Befehl lebt in seiner `args-<befehl>.rs`.

use std::process::ExitCode;

use akku::cli::{Command, Matches};
use papyros::Diagnostic;
use papyros_cli::*;

type Run = fn(&Matches) -> Result<(), Vec<Diagnostic>>;

/// `(Name, Definition, Ausführung)` – in der Reihenfolge der Hilfe.
fn commands() -> Vec<(&'static str, Command, Run)> {
    vec![
        ("init", args_init::command(), args_init::run),
        ("build", args_build::command(), args_build::run),
        ("check", args_check::command(), args_check::run),
        ("watch", args_watch::command(), args_watch::run),
        ("fmt", args_fmt::command(), args_fmt::run),
        ("schema", args_schema::command(), args_schema::run),
        ("pack", args_pack::pack_command(), args_pack::run_pack),
        ("unpack", args_pack::unpack_command(), args_pack::run_unpack),
        ("std", args_std::command(), args_std::run),
        ("skill", args_skill::command(), args_skill::run),
        ("lsp", args_lsp::command(), args_lsp::run),
    ]
}

fn main() -> ExitCode {
    let mut cli = Command::new("papyros")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Build documents like Svelte components: Markdown + components + CSS -> PDF")
        .subcommand_required(true);
    let mut runs = vec![];
    for (name, cmd, run) in commands() {
        cli = cli.subcommand(cmd);
        runs.push((name, run));
    }
    let matches = cli.parse();
    let Some((name, m)) = matches.subcommand() else { return ExitCode::FAILURE };
    let result = match runs.iter().find(|(n, _)| *n == name) {
        Some((_, run)) => run(m),
        None => Err(vec![Diagnostic::error(format!("unknown command `{name}`"))]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            term::print_diags(&errors);
            ExitCode::FAILURE
        }
    }
}
