//! `papyros fmt`: `.ppr`-Dateien formatieren oder (`--check`) nur prüfen.

use std::path::Path;

use akku::cli::{Arg, Command, Matches};
use papyros::Diagnostic;

use crate::term;

pub fn command() -> Command {
    Command::new("fmt")
        .about("Format .ppr files")
        .arg(Arg::positional("path").required(true).help("A .ppr file or project directory"))
        .arg(Arg::flag("check").long("check").help("Check formatting without writing files (non-zero exit if changes needed)"))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let path = Path::new(m.get_str("path").unwrap_or("."));
    let check = m.get_flag("check");
    let (total, changed) = format_path(path, check)?;
    let files = if total == 1 { "file" } else { "files" };
    if check {
        term::ok(format!("{total} {files} formatted properly"));
    } else if changed == 0 {
        term::ok(format!("{total} {files} already formatted"));
    } else {
        term::ok(format!("formatted {changed} of {total} {files}"));
    }
    Ok(())
}

/// Format a `.ppr` file or all `.ppr` files in a project directory.
/// When `check` is true, reports unformatted files without modifying them.
pub fn format_path(path: &Path, check: bool) -> Result<(usize, usize), Vec<Diagnostic>> {
    let meta = std::fs::metadata(path).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", path.display()))])?;
    let mut files = Vec::new();
    if meta.is_file() {
        files.push(path.to_path_buf());
    } else {
        let walker = akku::fs::WalkBuilder::new(path)
            .include_hidden(false)
            .skip_errors(true)
            .sort_by_name(true);
        for entry in walker.build().flatten() {
            if entry.is_file()
                && entry.path.extension().and_then(|e| e.to_str()) == Some("ppr")
                && !entry.path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".out" | "target" | "node_modules")))
            {
                files.push(entry.path);
            }
        }
    }
    let mut changed = 0usize;
    let mut needs_fmt = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
        let formatted = papyros::fmt::format_source(&src);
        if formatted != src {
            changed += 1;
            if check {
                needs_fmt.push(Diagnostic::error(format!("{}: not formatted", file.display())));
            } else {
                std::fs::write(file, formatted).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", file.display()))])?;
            }
        }
    }
    if check && !needs_fmt.is_empty() {
        return Err(needs_fmt);
    }
    Ok((files.len(), changed))
}
