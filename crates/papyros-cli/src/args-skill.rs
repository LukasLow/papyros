//! `papyros skill`: KI-Agenten-Leitfaden aus `static/skill/` ausgeben oder installieren.
//!
//! - `papyros skill` gibt `static/skill/index.md` aus,
//! - `papyros skill <thema>` gibt `static/skill/<thema>.md` aus,
//! - `papyros skill --install DIR` schreibt `DIR/papyros/SKILL.md` und alle Themen daneben.

use std::path::{Path, PathBuf};

use akku::cli::{Arg, Command, Matches};
use papyros::Diagnostic;

use crate::{static_files, term};

const DIR: &str = "skill/";
const INDEX: &str = "index";

pub fn command() -> Command {
    Command::new("skill")
        .about("Print the AI agent guide (`papyros skill <topic>` for details) or install it as SKILL.md")
        .arg(Arg::positional("topic").help("Topic, e.g. syntax, codes, einvoice, typst-escape (default: overview)"))
        .arg(
            Arg::option("install")
                .long("install")
                .value_name("DIR")
                .help("Install SKILL.md and all topics into <DIR>/papyros/ (e.g. .agents/skills)"),
        )
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    if let Some(dir) = m.get_str("install") {
        let path = install(Path::new(dir))?;
        term::ok(format!("installed skill to {}", path.display()));
        return Ok(());
    }
    print!("{}", text(m.get_str("topic").unwrap_or(INDEX))?);
    Ok(())
}

/// Alle Themen außer dem Index, sortiert.
pub fn topics() -> Vec<&'static str> {
    static_files::under(DIR).filter_map(|(rel, _)| rel.strip_suffix(".md")).filter(|t| *t != INDEX).collect()
}

/// Text eines Themas. Groß-/Kleinschreibung, `-`, `_` und `.md` sind egal
/// (`typst-escape` = `typstescape` = `Typst_Escape.md`).
pub fn text(topic: &str) -> Result<&'static str, Vec<Diagnostic>> {
    let key = |s: &str| s.strip_suffix(".md").unwrap_or(s).chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let wanted = key(topic);
    let found = std::iter::once(INDEX).chain(topics()).find(|t| key(t) == wanted);
    found.and_then(|t| static_files::text(&format!("{DIR}{t}.md"))).ok_or_else(|| {
        vec![Diagnostic::error(format!("unknown skill topic `{topic}`")).hint(format!("available topics: {}", topics().join(", ")))]
    })
}

/// Schreibt `SKILL.md` (Index) und alle Themen als `<thema>.md` nach `<target_dir>/papyros/`.
pub fn install(target_dir: &Path) -> Result<PathBuf, Vec<Diagnostic>> {
    let dest_dir = target_dir.join("papyros");
    std::fs::create_dir_all(&dest_dir).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dest_dir.display()))])?;
    let write = |name: String, content: &str| {
        let dest = dest_dir.join(name);
        std::fs::write(&dest, content).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dest.display()))]).map(|()| dest)
    };
    let skill = write("SKILL.md".into(), text(INDEX)?)?;
    for topic in topics() {
        write(format!("{topic}.md"), text(topic)?)?;
    }
    Ok(skill)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_hat_frontmatter_und_nennt_jedes_thema() {
        let index = text(INDEX).unwrap();
        assert!(index.starts_with("---\nname: papyros\n"), "SKILL.md braucht Frontmatter");
        for topic in topics() {
            assert!(index.contains(&format!("`{topic}`")), "Index nennt Thema `{topic}` nicht");
        }
    }

    #[test]
    fn themen_sind_tolerant_gegen_schreibweise() {
        assert_eq!(text("typst-escape").unwrap(), text("TypstEscape.md").unwrap());
        assert!(text("gibtsnicht").unwrap_err()[0].hints[0].contains("einvoice"));
    }
}
