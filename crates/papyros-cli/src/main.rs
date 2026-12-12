//! `papyros` – Kommandozeile.
//!
//! ```text
//! papyros build <projekt>            → <projekt>/.out/<name>.pdf
//! papyros build <projekt> -o ziel    → ziel.pdf bzw. ziel/ (bei JSONL) oder `-` für stdout
//! papyros build <projekt> --data x.json|x.jsonl|-   (JSON-Array = Serienbrief, `-` = stdin)
//! papyros check <projekt> [--data …] [--strict]     prüfen, Warnungen als Fehler für CI
//! papyros watch <projekt>            Live-Vorschau auf http://localhost:4242
//! papyros new <vorlage> <ziel>       brief, rechnung, hausarbeit, report, flyer, leer
//! papyros pack <ordner>              → <name>.papyros (eine Datei)
//! papyros unpack <datei> [ziel]      .papyros-Datei → Ordner
//! papyros std                        Standardbibliothek anzeigen
//! ```

// Die Logik liegt in `lib.rs`, damit Tests sie nutzen können; die Bin ist nur die Hülle.
use papyros_cli::watch;
use papyros_cli::{build_project, check_all, load_data, open, pack, print_diags, print_std, strict_fail, templates, unpack};

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use akku::cli::{Arg, Command, Matches};
use papyros::Diagnostic;

fn main() -> ExitCode {
    let cmd = Command::new("papyros")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Dokumente wie Svelte-Komponenten bauen: Markdown + Komponenten + CSS → PDF")
        .subcommand_required(true)
        .subcommand(
            Command::new("build")
                .about("Projekt kompilieren; PDFs landen in .out/ oder im `-o`-Ziel")
                .arg(Arg::positional("projekt").required(true).help("Ordner (name.papyros/), .papyros-Datei (auch .zip) oder .prs-Datei"))
                .arg(
                    Arg::option("data")
                        .short('d')
                        .long("data")
                        .value_name("DATEI")
                        .help("Daten als .json (ein PDF, `[{…}, {…}]` = ein PDF pro Objekt), .jsonl (ein PDF pro Zeile) oder `-` (stdin)"),
                )
                .arg(Arg::option("format").short('f').long("format").default_value("pdf").help("Ausgabeformat: pdf (Standard) oder svg"))
                .arg(
                    Arg::option("out")
                        .short('o')
                        .long("out")
                        .value_name("ZIEL")
                        .help("Ausgabeziel statt .out/: Datei (ein Dokument), Ordner (JSONL) oder `-` für stdout"),
                )
                .arg(Arg::flag("typst").long("emit-typst").help("erzeugten Typst-Code zusätzlich neben der Ausgabe ablegen"))
                .arg(Arg::flag("strict").long("strict").help("Warnungen gelten als Fehler (Exit-Code ≠ 0, für CI)")),
        )
        .subcommand(
            Command::new("check")
                .about("Projekt prüfen, ohne PDF zu schreiben")
                .arg(Arg::positional("projekt").required(true))
                .arg(
                    Arg::option("data")
                        .short('d')
                        .long("data")
                        .value_name("DATEI")
                        .help("Daten wie bei `build`: .json, .jsonl oder `-` (stdin) – jeder Datensatz wird geprüft"),
                )
                .arg(Arg::flag("strict").long("strict").help("Warnungen gelten als Fehler (Exit-Code ≠ 0, für CI)")),
        )
        .subcommand(
            Command::new("watch")
                .about("Bei jeder Änderung neu bauen, Live-Vorschau im Browser")
                .arg(Arg::positional("projekt").required(true))
                .arg(Arg::option("data").short('d').long("data").value_name("DATEI"))
                .arg(Arg::option("host").long("host").default_value("127.0.0.1").help("Bind-Adresse (z. B. 0.0.0.0 im Container)"))
                .arg(Arg::option("port").short('p').long("port").default_value("4242")),
        )
        .subcommand(
            Command::new("new")
                .about("Neues Projekt aus einer Vorlage anlegen")
                .arg(Arg::positional("vorlage").required(true).help("brief, rechnung, hausarbeit, report, flyer, leer"))
                .arg(Arg::positional("ziel").required(true).help("z. B. mein-brief.papyros")),
        )
        .subcommand(Command::new("pack").about("Projektordner zu einer .papyros-Datei packen").arg(Arg::positional("ordner").required(true)))
        .subcommand(
            Command::new("unpack")
                .about("Eine .papyros-Datei wieder in einen Ordner entpacken")
                .arg(Arg::positional("datei").required(true).help("z. B. brief.papyros (auch .papyros.zip)"))
                .arg(Arg::positional("ziel").help("Zielordner; ohne Angabe der Dateiname ohne Archiv-Endung")),
        )
        .subcommand(Command::new("std").about("Komponenten der Standardbibliothek anzeigen"));

    let matches = cmd.parse();
    let Some((name, m)) = matches.subcommand() else { return ExitCode::FAILURE };
    let result = match name {
        "build" => build(m),
        "check" => check(m),
        "watch" => watch::run(m),
        "new" => templates::new(m.get_str("vorlage").unwrap_or(""), Path::new(m.get_str("ziel").unwrap_or(""))),
        "pack" => pack(Path::new(m.get_str("ordner").unwrap_or("."))),
        "unpack" => unpack(Path::new(m.get_str("datei").unwrap_or(".")), m.get_str("ziel").map(Path::new)),
        "std" => {
            print_std();
            Ok(())
        }
        _ => Err(vec![Diagnostic::error(format!("unbekannter Befehl {name}"))]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            print_diags(&errors);
            ExitCode::FAILURE
        }
    }
}

fn build(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (path, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    let format = m.get_str("format").unwrap_or("pdf");
    let out = m.get_str("out");
    let start = Instant::now();
    let written = build_project(&path, &project, &data, m.get_flag("typst"), format, out, m.get_flag("strict"))?;
    let ms = start.elapsed().as_millis();
    // Bei `-o -` ist stdout das PDF: die Zusammenfassung darf es nicht kaputt machen.
    let say = |zeile: String| {
        if out == Some("-") {
            eprintln!("{zeile}");
        } else {
            println!("{zeile}");
        }
    };
    for (file, pages) in &written {
        say(format!("\x1b[1;32m✓\x1b[0m {} ({pages} {})", file.display(), if *pages == 1 { "Seite" } else { "Seiten" }));
    }
    let label = format.to_uppercase();
    say(format!("  {} {label} in {ms} ms", written.len()));
    Ok(())
}

fn check(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    // Ein `prepare()` für alle Datensätze; Fehler werden gesammelt, nicht nur der erste.
    let (errors, warnings) = check_all(&project, &data);
    print_diags(&warnings);
    if !errors.is_empty() {
        return Err(errors);
    }
    if m.get_flag("strict") {
        strict_fail(&warnings)?;
    }
    println!("\x1b[1;32m✓\x1b[0m alles in Ordnung");
    Ok(())
}
