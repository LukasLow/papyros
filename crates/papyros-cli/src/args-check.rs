//! `papyros check`: ein Projekt mit allen Datensätzen prüfen, ohne Dateien zu schreiben.

use akku::cli::{Command, Matches};
use papyros::{Diagnostic, Options, Project, SecurityPolicy};

use crate::clock::today;
use crate::input::{DataSource, load_data, mit_datensatz, open};
use crate::{compile_flags, term};

pub fn command() -> Command {
    compile_flags::args(Command::new("check").about("Validate a project without writing output"))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let (_, project) = open(m)?;
    let data = load_data(m.get_str("data"))?;
    let security = compile_flags::security(m)?;
    let (pdf_standards, tagged) = compile_flags::pdf(m)?;
    let (errors, warnings) = check_all_with_options(&project, &data, security, &pdf_standards, tagged);
    term::print_diags(&warnings);
    if !errors.is_empty() {
        return Err(errors);
    }
    if m.get_flag("strict") {
        compile_flags::strict_fail(&warnings)?;
    }
    term::ok("all checks passed");
    Ok(())
}

/// Prüft alle Läufe eines Projekts: `prepare()` genau einmal, Fehler aller
/// Datensätze gesammelt statt Abbruch beim ersten.
///
/// Liefert `(Fehler, Warnungen)`; `errors` ist leer, wenn alles kompiliert.
pub fn check_all(project: &Project, data: &DataSource) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    check_all_with_security(project, data, SecurityPolicy::permissive())
}

pub fn check_all_with_security(project: &Project, data: &DataSource, security: SecurityPolicy) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    check_all_with_options(project, data, security, &[], None)
}

pub fn check_all_with_options(
    project: &Project,
    data: &DataSource,
    security: SecurityPolicy,
    pdf_standards: &[papyros::PdfStandard],
    tagged: Option<bool>,
) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let prepared = match project.prepare() {
        Ok(p) => p,
        Err(e) => return (e, vec![]),
    };
    let mut errors = vec![];
    let mut warnings = vec![];
    let check_pdf_conformance = !pdf_standards.is_empty() || tagged.is_some();
    for (d, idx) in data.runs() {
        let opts = Options {
            data: d,
            today: today(),
            security,
            pdf_standards: pdf_standards.to_vec(),
            tagged,
            ..Default::default()
        };
        match prepared.compile(&opts) {
            Ok(doc) => {
                warnings.extend(doc.warnings().iter().cloned());
                if check_pdf_conformance {
                    if let Err(mut e) = doc.to_pdf() {
                        mit_datensatz(&mut e, idx);
                        errors.append(&mut e);
                    }
                }
            }
            Err(mut e) => {
                mit_datensatz(&mut e, idx);
                errors.append(&mut e);
            }
        }
    }
    (errors, warnings)
}
