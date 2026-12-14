//! Eingebettete Dateien aus `static/` (Skill-Texte, Init-Vorlagen), eingesammelt von `build.rs`.

include!(concat!(env!("OUT_DIR"), "/static_files.rs"));

/// Inhalt einer Datei, Pfad relativ zu `static/` (z. B. `skill/index.md`).
pub fn get(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, bytes)| *bytes)
}

/// Wie [`get`], als UTF-8-Text.
pub fn text(path: &str) -> Option<&'static str> {
    get(path).and_then(|b| std::str::from_utf8(b).ok())
}

/// Alle Dateien unter `prefix` als `(Restpfad, Inhalt)`, sortiert nach Pfad.
pub fn under(prefix: &str) -> impl Iterator<Item = (&'static str, &'static [u8])> + '_ {
    FILES.iter().filter_map(move |(p, bytes)| p.strip_prefix(prefix).map(|rest| (rest, *bytes)))
}
