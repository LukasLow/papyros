use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .expect("std/-Verzeichnis lesen")
        .map(|e| e.expect("Verzeichniseintrag").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out);
        } else if path.extension().is_some_and(|e| e == "ppr" || e == "css") {
            println!("cargo:rerun-if-changed={}", path.display());
            out.push(path.strip_prefix(root).expect("relativer Pfad").to_path_buf());
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let std_dir = manifest_dir.join("std");
    println!("cargo:rerun-if-changed={}", std_dir.display());

    let mut files = vec![];
    if std_dir.is_dir() {
        collect(&manifest_dir, &std_dir, &mut files);
    }
    files.sort();

    let mut code = String::from("pub static FILES: &[(&str, &str)] = &[\n");
    for rel in files {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        code.push_str(&format!(
            "    ({rel_str:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{rel_str}\"))),\n"
        ));
    }
    code.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("stdlib_files.rs"), code).expect("stdlib_files.rs schreiben");
}
