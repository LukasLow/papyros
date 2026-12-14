//! Bettet alles unter `static/` ein (Skill-Texte, Init-Vorlagen): erzeugt
//! `$OUT_DIR/static_files.rs` mit einer sortierten Tabelle `(Pfad, Bytes)`.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.join("static");
    println!("cargo:rerun-if-changed=static");
    let mut files = vec![];
    collect(&root, &root, &mut files);
    files.sort();
    let mut out = String::from("/// Eingebettete Dateien aus `static/`: (Pfad relativ zu `static/`, Inhalt).\npub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in files {
        out.push_str(&format!("    ({rel:?}, include_bytes!({:?})),\n", abs.display().to_string()));
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("static_files.rs");
    std::fs::write(dest, out).expect("static_files.rs schreiben");
}

/// Alle Dateien unter `dir` (ohne versteckte wie `.DS_Store` oder `.out/`).
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).expect("unter static/").components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.push((rel, path));
        }
    }
}
