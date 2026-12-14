//! Gemeinsame Compile-Flags von `build` und `check`: `--data`, `--strict`, Sandbox-Limits,
//! Zeitlimit und PDF-Standards – Definition und Auswertung an einer Stelle.

use akku::cli::{Arg, Command, Matches};
use papyros::{Diagnostic, PdfStandard, SecurityPolicy};

use crate::term;

/// Hängt alle gemeinsamen Compile-Flags an `cmd`.
pub fn args(cmd: Command) -> Command {
    cmd.arg(Arg::positional("project").required(true).help("Directory (name.papyros/), .papyros archive (or .zip), or .ppr file"))
        .arg(
            Arg::option("data")
                .short('d')
                .long("data")
                .value_name("FILE")
                .help("Input data as .json (single document, or `[{...}, {...}]` = one per object), .jsonl (one per line), or `-` (stdin)"),
        )
        .arg(Arg::flag("strict").long("strict").help("Treat warnings as errors (non-zero exit code, for CI)"))
        .arg(Arg::flag("safe").long("safe").help("Sandbox mode for untrusted templates (blocks user <typst>, math code, source reads; sets limits)"))
        .arg(Arg::option("max-pages").long("max-pages").value_name("N").help("Maximum allowed rendered pages"))
        .arg(Arg::option("max-loop-iterations").long("max-loop-iterations").value_name("N").help("Maximum items per loop / comprehension / range()"))
        .arg(Arg::option("max-total-iterations").long("max-total-iterations").value_name("N").help("Total iteration budget across nested loops and maximum repetition size"))
        .arg(Arg::option("timeout").long("timeout").value_name("SECS").help("Abort after SECS seconds with exit code 124 (default with --safe: 60, 0 = off)"))
        .arg(Arg::option("pdf-standard").long("pdf-standard").value_name("STD").help("PDF conformance standard(s), comma-separated (e.g. a-2b, a-3b, ua-1, a-3b,ua-1)"))
        .arg(Arg::flag("tagged").long("tagged").help("Explicitly enable Tagged PDF accessibility tree"))
        .arg(Arg::flag("no-tagged").long("no-tagged").help("Disable Tagged PDF accessibility tree"))
}

/// `--safe` und die Limits; startet bei `--timeout` (bzw. `--safe`) den Watchdog.
pub fn security(m: &Matches) -> Result<SecurityPolicy, Vec<Diagnostic>> {
    let safe = m.get_flag("safe");
    let mut policy = if safe { SecurityPolicy::sandbox() } else { SecurityPolicy::permissive() };
    let num = |flag: &str| -> Result<Option<usize>, Vec<Diagnostic>> {
        m.get_str(flag)
            .map(|raw| {
                raw.parse::<usize>()
                    .map_err(|_| vec![Diagnostic::error(format!("--{flag}: expected non-negative integer, found `{raw}`"))])
            })
            .transpose()
    };
    if let Some(n) = num("max-pages")? {
        policy.max_pages = Some(n);
    }
    if let Some(n) = num("max-loop-iterations")? {
        policy.max_loop_iterations = Some(n);
    }
    if let Some(n) = num("max-total-iterations")? {
        policy.max_total_iterations = Some(n);
    }
    // Watchdog: Typst kann einen laufenden Compile nicht unterbrechen, die CLI beendet
    // daher den ganzen Prozess, wenn das Zeitlimit überschritten wird.
    let timeout = match num("timeout")? {
        Some(0) => None,
        Some(secs) => Some(secs as u64),
        None if safe => Some(60),
        None => None,
    };
    if let Some(secs) = timeout {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            term::print_diags(&[Diagnostic::error(format!("compilation timed out after {secs} s (--timeout)"))]);
            std::process::exit(124);
        });
    }
    Ok(policy)
}

/// `--pdf-standard` und `--tagged` / `--no-tagged`.
pub fn pdf(m: &Matches) -> Result<(Vec<PdfStandard>, Option<bool>), Vec<Diagnostic>> {
    let mut standards = vec![];
    if let Some(raw) = m.get_str("pdf-standard") {
        for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let s = PdfStandard::parse(part).map_err(|e| vec![Diagnostic::error(format!("--pdf-standard: {e}"))])?;
            standards.push(s);
        }
    }
    let tagged = match (m.get_flag("tagged"), m.get_flag("no-tagged")) {
        (true, true) => return Err(vec![Diagnostic::error("cannot pass both `--tagged` and `--no-tagged`")]),
        (true, false) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    };
    Ok((standards, tagged))
}

/// `--strict`: Warnungen beenden den Lauf mit Exit-Code ≠ 0 (für CI).
///
/// Die Warnungen bleiben Warnungen; die Zusammenfassung sagt, warum der Lauf
/// trotzdem scheitert.
pub fn strict_fail(warnings: &[Diagnostic]) -> Result<(), Vec<Diagnostic>> {
    match warnings.len() {
        0 => Ok(()),
        n => Err(vec![
            Diagnostic::error(format!("`--strict`: warnings treated as errors ({n} found)"))
                .hint("run without `--strict` to exit with status 0"),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_ohne_warnungen_ist_ok() {
        assert!(strict_fail(&[]).is_ok(), "ohne Warnungen bleibt --strict grün");
    }

    #[test]
    fn strict_macht_aus_warnungen_einen_fehler() {
        let fehler = strict_fail(&[Diagnostic::warning("nur eine Warnung")]).expect_err("--strict muss scheitern");
        assert!(fehler[0].is_error(), "harter Fehler für den Exit-Code");
        assert!(fehler[0].message.contains("--strict"), "erklärt den Exit-Code: {}", fehler[0]);
    }
}

