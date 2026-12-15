//! `papyros std`: die Standardbibliothek mit allen Props auflisten.

use akku::cli::{Command, Matches};
use papyros::Diagnostic;

pub fn command() -> Command {
    Command::new("std").about("List standard library components and their props")
}

pub fn run(_: &Matches) -> Result<(), Vec<Diagnostic>> {
    print_std();
    Ok(())
}

/// List standard library components and their props.
pub fn print_std() {
    println!("Standard library – import via `use:` just like local files (case-insensitive)\n");
    let mut current = "";
    for (path, src) in papyros::stdlib::FILES {
        let mut parts = path.split('/');
        let _ = parts.next();
        let group = parts.next().unwrap_or("");
        if group != current {
            current = group;
            let label = match group {
                "paper" => "std/paper/   – Paper sizes, multi-up sheets & folded brochures",
                "norm" => "std/norm/    – Standards & document layouts",
                "comp" => "std/comp/    – Reusable components",
                "qr" => "std/qr/      – Styled QR codes & structured payloads (GiroCode, Wi-Fi, vCard, …)",
                "barcode" => "std/barcode/ – 1D barcodes (EAN-13, EAN-8, Code 128, Code 39, ITF, ISBN, ISSN)",
                "matrix" => "std/matrix/  – 2D matrix codes (DataMatrix, GS1-DataMatrix, Aztec, PDF417)",
                other => other,
            };
            println!("\n{label}");
        }
        let short = path.strip_suffix(".ppr").unwrap_or(path);
        let tag = papyros::compiler::component_name(path);
        let props = papyros::compiler::parse_ppr(path, src)
            .map(|f| {
                f.front
                    .props
                    .iter()
                    .map(|p| {
                        let opt = if p.required { "" } else { "?" };
                        let ty = p.ty.name();
                        if ty.starts_with('[') || ty == "object" {
                            format!("{}{opt}: {ty}", p.name)
                        } else {
                            format!("{}{opt}", p.name)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!("  {short:<32} <{tag}>  {props}");
    }
}
