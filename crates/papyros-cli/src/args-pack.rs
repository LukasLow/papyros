//! `papyros pack` / `papyros unpack`: Projektordner und `.papyros`-Archive ineinander überführen.

use std::path::{Path, PathBuf};

use akku::cli::{Arg, Command, Matches};
use papyros::{Diagnostic, Project};

use crate::term;

pub fn pack_command() -> Command {
    Command::new("pack").about("Pack a project directory into a .papyros archive").arg(Arg::positional("dir").required(true))
}

pub fn unpack_command() -> Command {
    Command::new("unpack")
        .about("Unpack a .papyros archive into a directory")
        .arg(Arg::positional("file").required(true).help("e.g. letter.papyros (or .papyros.zip)"))
        .arg(Arg::positional("target").help("Destination directory; defaults to filename without archive extension"))
}

pub fn run_pack(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    pack(Path::new(m.get_str("dir").unwrap_or(".")))
}

pub fn run_unpack(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    unpack(Path::new(m.get_str("file").unwrap_or(".")), m.get_str("target").map(Path::new))
}

/// Projektordner zu einer `.papyros`-Datei packen.
///
/// Gepackt werden nur Ordner: Eine einzelne `.ppr`-Datei und eine bereits
/// gepackte `.papyros`-Datei ergeben kein sinnvolles Paket – beide werden mit
/// klarer Meldung abgelehnt. Der Name kommt vom echten Ordnernamen, damit
/// `papyros pack .` nicht plötzlich `projekt.papyros` heißt; ein Ordner
/// `brief.papyros/` wird zu `brief.papyros.zip` (der `.papyros`-Name ist schon
/// vom Ordner belegt).
pub fn pack(dir: &Path) -> Result<(), Vec<Diagnostic>> {
    let meta = std::fs::metadata(dir).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", dir.display()))])?;
    if !meta.is_dir() {
        let dateiname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let gepackt = dateiname.ends_with(".papyros") || dateiname.ends_with(".papyros.zip");
        let fehler = if gepackt {
            Diagnostic::error(format!("{}: already packed", dir.display()))
                .hint("`papyros build` compiles a `.papyros` archive directly; run `papyros unpack` to edit it")
        } else {
            Diagnostic::error(format!("{}: is a file – `papyros pack` packs directories", dir.display()))
                .hint("pass a project directory, e.g. `my-letter.papyros/`")
        };
        return Err(vec![fehler]);
    }
    // Kanonisch auflösen: `papyros pack .` soll wie sein Ordner heißen und neben
    // ihm landen, nicht im Ordner selbst.
    let ordner = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let project = Project::open(&ordner).map_err(|e| vec![e])?;
    let zip = project.to_zip().map_err(|e| vec![e])?;
    let name = ordner.file_name().and_then(|n| n.to_str()).unwrap_or("project").to_string();
    let datei = if name.ends_with(".papyros") { format!("{name}.zip") } else { format!("{name}.papyros") };
    let target = ordner.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(datei);
    std::fs::write(&target, zip).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", target.display()))])?;
    term::ok(format!("{} ({} files)", target.display(), project.files().len()));
    Ok(())
}

/// `.papyros`-Datei in einen Ordner entpacken – Gegenstück zu [`pack`].
///
/// Ziel ist ohne Angabe der Dateiname ohne Archiv-Endung (`brief.papyros` →
/// `brief/`), damit `pack` und `unpack` einander aufheben. Ein vorhandener, nicht
/// leerer Zielordner wird nicht überschrieben: dort liegen womöglich die
/// Originaldateien.
pub fn unpack(datei: &Path, ziel: Option<&Path>) -> Result<(), Vec<Diagnostic>> {
    let meta = std::fs::metadata(datei).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    if meta.is_dir() {
        return Err(vec![
            Diagnostic::error(format!("{}: is a directory – `papyros unpack` extracts a `.papyros` archive", datei.display()))
                .hint("use `papyros pack` to pack a directory into a `.papyros` archive"),
        ]);
    }
    let bytes = std::fs::read(datei).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    let project = Project::from_zip(&bytes).map_err(|e| vec![e])?;
    let ziel = ziel.map(Path::to_path_buf).unwrap_or_else(|| unpack_ziel(datei));
    if std::fs::read_dir(&ziel).is_ok_and(|e| e.flatten().next().is_some()) {
        return Err(vec![
            Diagnostic::error(format!("{}: destination directory is not empty", ziel.display()))
                .hint("specify a new directory or empty it first"),
        ]);
    }
    for (pfad, inhalt) in project.files() {
        let datei = ziel.join(pfad);
        if let Some(parent) = datei.parent() {
            std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
        }
        std::fs::write(&datei, inhalt).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", datei.display()))])?;
    }
    term::ok(format!("{} ({} files)", ziel.display(), project.files().len()));
    Ok(())
}

/// Zielordner für [`unpack`]: Dateiname ohne `.zip`/`.papyros`, daneben.
pub fn unpack_ziel(datei: &Path) -> PathBuf {
    let name = datei.file_name().and_then(|n| n.to_str()).unwrap_or("project");
    let name = name.strip_suffix(".zip").unwrap_or(name);
    let name = name.strip_suffix(".papyros").unwrap_or(name);
    let name = if name.trim_matches('.').is_empty() { "project" } else { name };
    datei.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join(name)
}


#[cfg(test)]
mod tests {
    use super::*;

    // ------------------------------------------------------------------ unpack

    #[test]
    fn unpack_ziel_kommt_ohne_archiv_endung() {
        assert_eq!(unpack_ziel(Path::new("/tmp/brief.papyros")), PathBuf::from("/tmp/brief"));
        assert_eq!(unpack_ziel(Path::new("/tmp/brief.papyros.zip")), PathBuf::from("/tmp/brief"));
        // Ohne Ordner im Pfad landet es neben der Datei (wie `pack`, mit `./`).
        assert_eq!(unpack_ziel(Path::new("brief.zip")), PathBuf::from("./brief"), "neben der Datei, ohne Archiv-Endung");
    }
}

