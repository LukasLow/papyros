//! `papyros` – command-line interface.
//!
//! ```text
//! papyros build <project>            -> <project>/.out/<name>.pdf
//! papyros build <project> -o target  -> target.pdf, target/ (for JSONL), or `-` for stdout
//! papyros build <project> --data x.json|x.jsonl|-   (JSON array = batch, `-` = stdin)
//! papyros check <project> [--data ...] [--strict]   validate; warnings fail with --strict
//! papyros watch <project>            live browser preview at http://localhost:4242
//! papyros new <template> <target>    letter, invoice, thesis, report, flyer, empty
//! papyros pack <dir>                 -> <name>.papyros archive
//! papyros unpack <file> [target]     extract .papyros archive to directory
//! papyros schema <project>           print JSON Schema for declared props
//! papyros std                        list standard library modules
//! ```

use papyros_cli::watch;
use papyros_cli::{build_project_with_options, check_all_with_options, format_path, install_skill, load_data, open, pack, print_diags, print_skill, print_std, strict_fail, templates, unpack};

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use akku::cli::{Arg, Command, Matches};
use papyros::{Diagnostic, SecurityPolicy};

fn main() -> ExitCode {
    let cmd = Command::new("papyros")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Build documents like Svelte components: Markdown + components + CSS -> PDF")
        .subcommand_required(true)
        .subcommand(
            Command::new("build")
                .about("Compile a project; outputs go to .out/ or the `-o` target")
                .arg(Arg::positional("project").required(true).help("Directory (name.papyros/), .papyros archive (or .zip), or .ppr file"))
                .arg(
                    Arg::option("data")
                        .short('d')
                        .long("data")
                        .value_name("FILE")
                        .help("Input data as .json (single PDF, or `[{...}, {...}]` = one PDF per object), .jsonl (one per line), or `-` (stdin)"),
                )
                .arg(Arg::option("format").short('f').long("format").default_value("pdf").help("Output format: pdf (default) or svg"))
                .arg(
                    Arg::option("out")
                        .short('o')
                        .long("out")
                        .value_name("TARGET")
                        .help("Output target instead of .out/: file (single document), directory (batch), or `-` for stdout"),
                )
                .arg(Arg::flag("typst").long("emit-typst").help("Also write generated Typst source next to the output"))
                .arg(Arg::flag("strict").long("strict").help("Treat warnings as errors (non-zero exit code, for CI)"))
                .arg(Arg::flag("safe").long("safe").help("Enable sandbox safe mode (blocks user <typst>, math code, source reads; sets page/loop limits)"))
                .arg(Arg::option("max-pages").long("max-pages").value_name("N").help("Maximum allowed rendered pages"))
                .arg(
                    Arg::option("pdf-standard")
                        .long("pdf-standard")
                        .value_name("STD")
                        .help("PDF conformance standard(s), comma-separated (e.g. a-2b, a-3b, ua-1, a-3b,ua-1)"),
                )
                .arg(Arg::flag("tagged").long("tagged").help("Explicitly enable Tagged PDF accessibility tree"))
                .arg(Arg::flag("no-tagged").long("no-tagged").help("Disable Tagged PDF accessibility tree"))
                .arg(Arg::option("attach").long("attach").value_name("FILE").help("Attach file(s) to the generated PDF (comma-separated paths)")),
        )
        .subcommand(
            Command::new("check")
                .about("Validate a project without writing a PDF")
                .arg(Arg::positional("project").required(true))
                .arg(
                    Arg::option("data")
                        .short('d')
                        .long("data")
                        .value_name("FILE")
                        .help("Input data like `build`: .json, .jsonl, or `-` (stdin) – validates every record"),
                )
                .arg(Arg::flag("strict").long("strict").help("Treat warnings as errors (non-zero exit code, for CI)"))
                .arg(Arg::flag("safe").long("safe").help("Enable sandbox safe mode (blocks user <typst>, math code, source reads; sets page/loop limits)"))
                .arg(Arg::option("max-pages").long("max-pages").value_name("N").help("Maximum allowed rendered pages"))
                .arg(
                    Arg::option("pdf-standard")
                        .long("pdf-standard")
                        .value_name("STD")
                        .help("PDF conformance standard(s), comma-separated (e.g. a-2b, a-3b, ua-1, a-3b,ua-1)"),
                )
                .arg(Arg::flag("tagged").long("tagged").help("Explicitly enable Tagged PDF accessibility tree"))
                .arg(Arg::flag("no-tagged").long("no-tagged").help("Disable Tagged PDF accessibility tree")),
        )
        .subcommand(
            Command::new("watch")
                .about("Rebuild on every change with live browser preview")
                .arg(Arg::positional("project").required(true))
                .arg(Arg::option("data").short('d').long("data").value_name("FILE"))
                .arg(Arg::option("host").long("host").default_value("127.0.0.1").help("Bind address (e.g. 0.0.0.0 in containers)"))
                .arg(Arg::option("port").short('p').long("port").default_value("4242")),
        )
        .subcommand(
            Command::new("new")
                .about("Create a new project from a template")
                .arg(Arg::positional("template").required(true).help("letter, invoice, thesis, report, flyer, empty"))
                .arg(Arg::positional("target").required(true).help("e.g. my-letter.papyros")),
        )
        .subcommand(Command::new("pack").about("Pack a project directory into a .papyros archive").arg(Arg::positional("dir").required(true)))
        .subcommand(
            Command::new("unpack")
                .about("Unpack a .papyros archive into a directory")
                .arg(Arg::positional("file").required(true).help("e.g. letter.papyros (or .papyros.zip)"))
                .arg(Arg::positional("target").help("Destination directory; defaults to filename without archive extension")),
        )
        .subcommand(
            Command::new("schema")
                .about("Export declared props as JSON Schema")
                .arg(Arg::positional("project").required(true)),
        )
        .subcommand(
            Command::new("fmt")
                .about("Format .ppr files")
                .arg(Arg::positional("path").required(true).help("A .ppr file or project directory"))
                .arg(Arg::flag("check").long("check").help("Check formatting without writing files (non-zero exit if changes needed)")),
        )
        .subcommand(Command::new("lsp").about("Start the Language Server Protocol (LSP) server over stdio"))
        .subcommand(Command::new("std").about("List standard library components"))
        .subcommand(
            Command::new("skill")
                .about("Print or install the embedded Papyros AI agent skill (SKILL.md)")
                .arg(
                    Arg::option("install")
                        .long("install")
                        .value_name("DIR")
                        .help("Install SKILL.md into <DIR>/papyros/SKILL.md (e.g. .agents/skills)"),
                ),
        );

    let matches = cmd.parse();
    let Some((name, m)) = matches.subcommand() else { return ExitCode::FAILURE };
    let result = match name {
        "build" => build(m),
        "check" => check(m),
        "watch" => watch::run(m),
        "new" => templates::new(m.get_str("template").unwrap_or(""), Path::new(m.get_str("target").unwrap_or(""))),
        "pack" => pack(Path::new(m.get_str("dir").unwrap_or("."))),
        "unpack" => unpack(Path::new(m.get_str("file").unwrap_or(".")), m.get_str("target").map(Path::new)),
        "schema" => schema(m),
        "fmt" => fmt_cmd(m),
        "lsp" => papyros_lsp::run_stdio().map_err(|e| vec![Diagnostic::error(format!("lsp: {e}"))]),
        "std" => {
            print_std();
            Ok(())
        }
        "skill" => {
            if let Some(dir) = m.get_str("install") {
                install_skill(Path::new(dir)).map(|path| {
                    println!("\x1b[1;32m✓\x1b[0m installed skill to {}", path.display());
                })
            } else {
                print_skill();
                Ok(())
            }
        }
        _ => Err(vec![Diagnostic::error(format!("unknown command `{name}`"))]),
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
    let security = parse_security(m)?;
    let (pdf_standards, tagged) = parse_pdf_flags(m)?;
    let attachments = parse_attach_flag(m)?;
    let written = build_project_with_options(
        &path,
        &project,
        &data,
        m.get_flag("typst"),
        format,
        out,
        m.get_flag("strict"),
        security,
        &pdf_standards,
        tagged,
        &attachments,
    )?;
    let ms = start.elapsed().as_millis();
    // With `-o -`, stdout carries the PDF: keep summary on stderr.
    let say = |line: String| {
        if out == Some("-") {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    for (file, pages) in &written {
        say(format!("\x1b[1;32m✓\x1b[0m {} ({pages} {})", file.display(), if *pages == 1 { "page" } else { "pages" }));
    }
    let label = format.to_uppercase();
    say(format!("  {} {label} in {ms} ms", written.len()));
    Ok(())
}

fn check(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    let security = parse_security(m)?;
    let (pdf_standards, tagged) = parse_pdf_flags(m)?;
    let (errors, warnings) = check_all_with_options(&project, &data, security, &pdf_standards, tagged);
    print_diags(&warnings);
    if !errors.is_empty() {
        return Err(errors);
    }
    if m.get_flag("strict") {
        strict_fail(&warnings)?;
    }
    println!("\x1b[1;32m✓\x1b[0m all checks passed");
    Ok(())
}

fn parse_pdf_flags(m: &Matches) -> Result<(Vec<papyros::PdfStandard>, Option<bool>), Vec<Diagnostic>> {
    let mut standards = vec![];
    if let Some(raw) = m.get_str("pdf-standard") {
        for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let s = papyros::PdfStandard::parse(part).map_err(|e| vec![Diagnostic::error(format!("--pdf-standard: {e}"))])?;
            standards.push(s);
        }
    }
    let tagged = match (m.get_flag("tagged"), m.get_flag("no-tagged")) {
        (true, true) => {
            return Err(vec![Diagnostic::error("cannot pass both `--tagged` and `--no-tagged`")]);
        }
        (true, false) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    };
    Ok((standards, tagged))
}

fn parse_attach_flag(m: &Matches) -> Result<Vec<papyros::Attachment>, Vec<Diagnostic>> {
    let mut out = vec![];
    let Some(raw) = m.get_str("attach") else {
        return Ok(out);
    };
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let p = Path::new(item);
        let data = std::fs::read(p)
            .map_err(|e| vec![Diagnostic::error(format!("--attach `{item}`: {e}"))])?;
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(item)
            .to_string();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let mime_type = match ext.as_str() {
            "xml" => Some("text/xml".into()),
            "csv" => Some("text/csv".into()),
            "json" => Some("application/json".into()),
            "txt" => Some("text/plain".into()),
            "pdf" => Some("application/pdf".into()),
            "png" => Some("image/png".into()),
            "jpg" | "jpeg" => Some("image/jpeg".into()),
            "svg" => Some("image/svg+xml".into()),
            _ => Some("application/octet-stream".into()),
        };
        let lower_name = name.to_ascii_lowercase();
        let relationship = if lower_name == "factur-x.xml" || lower_name == "xrechnung.xml" || lower_name == "zugferd-invoice.xml" {
            papyros::AttachmentRelationship::Alternative
        } else {
            papyros::AttachmentRelationship::Supplement
        };
        out.push(papyros::Attachment {
            description: Some(name.clone()),
            name,
            data,
            mime_type,
            relationship,
        });
    }
    Ok(out)
}

fn schema(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let json = project.props_json_schema()?;
    println!("{}", akku::json::to_string_pretty(&json));
    Ok(())
}

fn fmt_cmd(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let path = Path::new(m.get_str("path").unwrap_or("."));
    let check = m.get_flag("check");
    let (total, changed) = format_path(path, check)?;
    if check {
        println!("\x1b[1;32m✓\x1b[0m {total} {} formatted properly", if total == 1 { "file" } else { "files" });
    } else if changed == 0 {
        println!("\x1b[1;32m✓\x1b[0m {total} {} already formatted", if total == 1 { "file" } else { "files" });
    } else {
        println!("\x1b[1;32m✓\x1b[0m formatted {changed} of {total} {}", if total == 1 { "file" } else { "files" });
    }
    Ok(())
}

fn parse_security(m: &Matches) -> Result<SecurityPolicy, Vec<Diagnostic>> {
    let mut policy = if m.get_flag("safe") { SecurityPolicy::sandbox() } else { SecurityPolicy::permissive() };
    if let Some(raw) = m.get_str("max-pages") {
        let n = raw
            .parse::<usize>()
            .map_err(|_| vec![Diagnostic::error(format!("--max-pages: expected non-negative integer, found `{raw}`"))])?;
        policy.max_pages = Some(n);
    }
    Ok(policy)
}
