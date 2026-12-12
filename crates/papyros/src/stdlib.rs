//! Eingebettete Standardbibliothek (`std/paper/…`, `std/norm/…`, `std/comp/…`).
//!
//! Alle Dateien unter `crates/papyros/std/` werden per `build.rs` automatisch eingebunden.

include!(concat!(env!("OUT_DIR"), "/stdlib_files.rs"));

/// Exakten Pfad nachschlagen (case-insensitiv, `.prs` optional).
pub fn get(path: &str) -> Option<&'static str> {
    let wanted = normalize_std_path(path);
    FILES
        .iter()
        .find(|(p, _)| normalize_std_path(p) == wanted)
        .map(|(_, c)| *c)
}

/// Passende Einträge für ein `use:`-Muster finden (case-insensitiv, `.prs` optional, Globs erlaubt).
/// Beispiele: `std/paper/a4`, `std/paper/A4.prs`, `std/comp/*`, `std/norm/din5008-b`.
pub fn resolve(pattern: &str) -> Result<Vec<&'static str>, String> {
    let lower = pattern.trim().replace('\\', "/").to_lowercase();
    let lower = lower.strip_prefix('/').unwrap_or(&lower);
    if lower.contains('*') || lower.contains('?') || lower.contains('[') {
        let matcher = akku::fs::GlobMatcher::new(lower).map_err(|e| e.to_string())?;
        let mut hits: Vec<&'static str> = FILES
            .iter()
            .filter(|(p, _)| {
                let pl = p.to_lowercase();
                let no_ext = pl.strip_suffix(".prs").unwrap_or(&pl);
                matcher.is_match(&pl) || matcher.is_match(no_ext)
            })
            .map(|(p, _)| *p)
            .collect();
        hits.sort();
        hits.dedup();
        return Ok(hits);
    }
    let wanted = normalize_std_path(lower);
    let exact: Vec<&'static str> = FILES
        .iter()
        .filter(|(p, _)| normalize_std_path(p) == wanted)
        .map(|(p, _)| *p)
        .collect();
    if !exact.is_empty() {
        return Ok(exact);
    }
    // Ordnername ohne `/*`, z. B. `std/comp` → alle Dateien im Ordner
    let dir_prefix = format!("{}/", lower.trim_end_matches('/'));
    let in_dir: Vec<&'static str> = FILES
        .iter()
        .filter(|(p, _)| p.to_lowercase().starts_with(&dir_prefix))
        .map(|(p, _)| *p)
        .collect();
    Ok(in_dir)
}

/// Alle verfügbaren kurzen Pfade ohne `.prs` (z. B. `std/paper/a4`).
pub fn all_paths() -> Vec<String> {
    FILES.iter().map(|(p, _)| p.strip_suffix(".prs").unwrap_or(p).to_string()).collect()
}

fn normalize_std_path(path: &str) -> String {
    let p = path.trim().replace('\\', "/").to_lowercase();
    let p = p.strip_prefix('/').unwrap_or(&p);
    let p = p.strip_suffix(".prs").unwrap_or(p);
    let mut parts: Vec<String> = p.split('/').map(str::to_string).collect();
    if let Some(last) = parts.last_mut() {
        *last = crate::compiler::norm_key(last);
    }
    parts.join("/")
}
