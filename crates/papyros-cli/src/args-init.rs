//! `papyros init`: Projektvorlagen aus `static/init/<name>/` auflisten und anlegen.
//!
//! Eine neue Vorlage ist nur ein neuer Ordner unter `static/init/` – `build.rs`
//! bettet ihn ein, hier muss nichts angepasst werden.

use std::path::{Path, PathBuf};

use akku::cli::{Arg, Command, Matches};
use papyros::Diagnostic;

use crate::{static_files, term};

const DIR: &str = "init/";

pub fn command() -> Command {
    Command::new("init")
        .about("Create a new project from a template (without arguments: list templates)")
        .arg(Arg::positional("template").help("Template name, see `papyros init`"))
        .arg(Arg::positional("target").help("Project directory (default: <template>.papyros)"))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let Some(template) = m.get_str("template") else {
        list();
        return Ok(());
    };
    let target = m.get_str("target").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{}.papyros", template.to_lowercase())));
    create(template, &target)
}

/// Namen aller Vorlagen (Ordner unter `static/init/`), sortiert.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<&str> = static_files::under(DIR).filter_map(|(rel, _)| rel.split_once('/').map(|(name, _)| name)).collect();
    names.dedup();
    names
}

/// Dateien einer Vorlage als `(Pfad im Projekt, Inhalt)`.
fn files(name: &str) -> Vec<(&'static str, &'static [u8])> {
    static_files::under(DIR).filter_map(|(rel, bytes)| rel.strip_prefix(name)?.strip_prefix('/').map(|p| (p, bytes))).collect()
}

/// `title:` aus dem Frontmatter von `+document.ppr` – die Beschreibung in der Liste.
fn title(name: &str) -> &'static str {
    static_files::text(&format!("{DIR}{name}/+document.ppr"))
        .and_then(|src| src.lines().skip(1).take_while(|l| *l != "---").find_map(|l| l.strip_prefix("title:")))
        .map(str::trim)
        .unwrap_or("")
}

fn list() {
    println!("Templates – create one with `papyros init <name> [target]`\n");
    for name in names() {
        println!("  {name:<20} {}", title(name));
    }
}

pub fn create(template: &str, target: &Path) -> Result<(), Vec<Diagnostic>> {
    let name = match template.to_lowercase().as_str() {
        "blank" => "empty".to_string(),
        other => other.to_string(),
    };
    let files = files(&name);
    if files.is_empty() {
        return Err(vec![
            Diagnostic::error(format!("unknown template `{template}`")).hint(format!("available templates: {}", names().join(", "))),
        ]);
    }
    if target.exists() {
        return Err(vec![Diagnostic::error(format!("{} already exists", target.display()))]);
    }
    for (path, content) in files {
        let full = target.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
        }
        std::fs::write(&full, content).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", full.display()))])?;
    }
    term::ok(format!("created {} – build with: papyros build {}", target.display(), target.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jede_vorlage_hat_ein_dokument_mit_titel() {
        let names = names();
        assert!(names.contains(&"behoerdenantwort") && names.contains(&"invoice"), "{names:?}");
        for name in names {
            assert!(files(name).iter().any(|(p, _)| *p == "+document.ppr"), "{name}: +document.ppr fehlt");
            assert!(!title(name).is_empty(), "{name}: `title:` fehlt");
        }
    }
}
