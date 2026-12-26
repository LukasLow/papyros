//! `papyros watch`: bei Änderungen neu bauen, scroll-stabile SVG-Live-Vorschau (+ PDF-Download) über akku::http.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use akku::cli::{Arg, Command, Matches};
use akku::http::{App, Response, ResponseBuilder, StatusCode};
use papyros::{Diagnostic, Options, Prepared, Project};

/// Zustand der Vorschau: zuletzt erfolgreicher Build plus letzte Meldungen.
#[derive(Default)]
pub struct State {
    /// Zähler erfolgreicher Builds (0 = noch kein PDF erzeugt).
    pub version: u64,
    pub pdf: Vec<u8>,
    pub svgs: Vec<String>,
    /// Dauer des letzten erfolgreichen Builds in Millisekunden.
    pub ms: u128,
    /// Fehlermeldungen des letzten Builds, zeilenweise.
    pub errors: String,
    /// Warnungen des letzten Builds, zeilenweise.
    pub warnings: String,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

/// String als JSON-String-Literal (RFC 8259): Anführungszeichen, Backslash,
/// Kurzformen für `\n \r \t \b \f` und `\uXXXX` für alle übrigen Steuerzeichen.
/// Gültiges UTF-8 bleibt gültiges JSON, deshalb bleiben Nicht-Steuerzeichen stehen.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Zeilen einer Meldungsliste (leer, wenn keine da sind).
fn join_diags(list: &[Diagnostic]) -> String {
    list.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Statuszeile im Kopf der Vorschau.
///
/// Solange noch gar nichts gelaufen ist, steht dort „lade …“ – scheitert schon
/// der erste Build (`version == 0`), zeigen wir den Fehlerstand statt ewig
/// „lade …“ weiterzudrehen.
pub fn build_info(s: &State) -> String {
    if !s.errors.is_empty() {
        let n = s.errors.lines().count();
        return format!("{n} error{}", if n == 1 { "" } else { "s" });
    }
    // Noch kein Ergebnis: weder Seiten noch Dauer noch Meldungen.
    if s.version == 0 && s.ms == 0 && s.svgs.is_empty() && s.warnings.is_empty() {
        return "loading ...".to_string();
    }
    let pages = s.svgs.len();
    let mut info = format!(
        "{pages} page{} · {} ms",
        if pages == 1 { "" } else { "s" },
        s.ms
    );
    let n = s.warnings.lines().count();
    if !s.warnings.is_empty() {
        info.push_str(&format!(" · {n} warning{}", if n == 1 { "" } else { "s" }));
    }
    info
}

/// Body von `/pages`: jede Seite als eigenes Blatt.
pub fn pages_body(s: &State) -> String {
    s.svgs
        .iter()
        .map(|svg| format!("<div class=\"sheet\">{svg}</div>"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Body von `/status` (JSON, korrekt escaped).
pub fn status_body(s: &State) -> String {
    format!(
        "{{\"version\":{},\"pages\":{},\"ms\":{},\"info\":{},\"errors\":{},\"warnings\":{}}}",
        s.version,
        s.svgs.len(),
        s.ms,
        json_escape(&build_info(s)),
        json_escape(&s.errors),
        json_escape(&s.warnings),
    )
}

/// Warnungen nach einem Lauf übernehmen (bei Erfolg und bei Fehler gleich).
pub fn apply_warnings(s: &mut State, warnings: &[Diagnostic]) {
    s.warnings = join_diags(warnings);
}

/// Fehlgeschlagener Build: Fehler merken, letztes gutes PDF/Seiten behalten.
pub fn apply_failure(s: &mut State, errors: &[Diagnostic]) {
    s.errors = join_diags(errors);
}

/// Erfolgreicher Build: Version hochzählen, Fehler löschen, Warnungen übernehmen.
pub fn apply_success(
    s: &mut State,
    pdf: Vec<u8>,
    svgs: Vec<String>,
    ms: u128,
    warnings: &[Diagnostic],
) {
    s.pdf = pdf;
    s.svgs = svgs;
    s.ms = ms;
    s.errors.clear();
    s.warnings = join_diags(warnings);
    s.version += 1;
}

/// Vorschau-Seite: pollt `/status` und lädt bei neuer Version die Seiten neu.
pub const PAGE: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>papyros – Preview</title>
<style>
  * { box-sizing: border-box; }
  html, body { margin: 0; min-height: 100%; font-family: system-ui, sans-serif; background: #1f242c; color: #e5e7eb; }
  header { position: sticky; top: 0; z-index: 3; display: flex; align-items: center; justify-content: space-between;
           padding: 8px 16px; background: #14181f; border-bottom: 1px solid #2d3440; font-size: 13px; }
  header a { color: #7dd3fc; text-decoration: none; font-weight: 600; }
  header a:hover { text-decoration: underline; }
  #err, #warn { display: none; position: sticky; z-index: 2; padding: 12px 16px; white-space: pre-wrap;
                font: 13px/1.5 ui-monospace, monospace; border-bottom: 1px solid; }
  #err { top: 37px; background: #3a1010; color: #ffd7d7; border-color: #7f1d1d; }
  #warn { top: 37px; background: #3a2c10; color: #ffe9b5; border-color: #7f5d1d; }
  #pages { display: flex; flex-direction: column; align-items: center; gap: 18px; padding: 20px 16px 40px; }
  .sheet { background: repeating-conic-gradient(#e5e7eb 0 25%, #ffffff 0 50%) 50% / 16px 16px; box-shadow: 0 8px 28px rgba(0,0,0,.45); max-width: min(92vw, 900px); line-height: 0; }
  .sheet svg { width: 100%; height: auto; display: block; }
</style></head>
<body>
  <header>
    <div><strong>papyros</strong> · <span id="info">loading ...</span></div>
    <a id="pdf-link" href="/pdf" target="_blank">Open PDF ↗</a>
  </header>
  <div id="err"></div>
  <div id="warn"></div>
  <main id="pages"></main>
<script>
  let v = -1;
  function zeige(id, text) {
    const el = document.getElementById(id);
    const leer = !text;
    el.style.display = leer ? 'none' : 'block';
    if (!leer) el.textContent = text;
    return leer;
  }
  async function tick() {
    try {
      const r = await fetch('/status', { cache: 'no-store' });
      const s = await r.json();
      // Statuszeile kommt fertig vom Server: Fehler zählen auch vor dem ersten Build.
      document.getElementById('info').textContent = s.info;
      const hatFehler = !zeige('err', s.errors);
      // Warnungen nur zeigen, wenn kein Fehler steht (Fehler haben Vorrang).
      zeige('warn', !hatFehler ? s.warnings : '');
      if (s.version > v) {
        v = s.version;
        document.getElementById('pdf-link').href = '/pdf?v=' + v;
        const resp = await fetch('/pages?v=' + v, { cache: 'no-store' });
        const html = await resp.text();
        const y = window.scrollY;
        document.getElementById('pages').innerHTML = html;
        window.scrollTo(0, y);
      }
    } catch (e) {}
    setTimeout(tick, 350);
  }
  tick();
</script></body></html>"#;

async fn index() -> Response {
    ResponseBuilder::new(StatusCode::OK)
        .header("cache-control", "no-store")
        .html(PAGE)
}

async fn pdf() -> Response {
    let bytes = state().lock().map(|s| s.pdf.clone()).unwrap_or_default();
    ResponseBuilder::new(StatusCode::OK)
        .content_type("application/pdf")
        .header("cache-control", "no-store")
        .body(bytes)
}

/// Antwort für `/pages` (aus dem aktuellen Zustand, ohne globalen Zustand).
pub fn pages_response(s: &State) -> Response {
    ResponseBuilder::new(StatusCode::OK)
        .header("cache-control", "no-store")
        .html(pages_body(s))
}

/// Antwort für `/status` (aus dem aktuellen Zustand, ohne globalen Zustand).
pub fn status_response(s: &State) -> Response {
    ResponseBuilder::new(StatusCode::OK)
        .header("cache-control", "no-store")
        .json_raw(status_body(s))
}

/// Kopie des Zustands für die Handler (Lock nicht über `await`/Antwortbau halten).
fn state_copy() -> State {
    state()
        .lock()
        .map(|s| State {
            version: s.version,
            pdf: s.pdf.clone(),
            svgs: s.svgs.clone(),
            ms: s.ms,
            errors: s.errors.clone(),
            warnings: s.warnings.clone(),
        })
        .unwrap_or_default()
}

async fn pages() -> Response {
    pages_response(&state_copy())
}

async fn status() -> Response {
    status_response(&state_copy())
}

// ---------------------------------------------------------------- Dateien beobachten

/// Stempel einer Datei: Änderungszeit (ns seit der Epoche) **und** Größe.
///
/// Nur die jüngste `mtime` zu vergleichen reicht nicht: eine gelöschte Datei
/// hinterlässt keine neuere Zeit, und eine neue Datei mit älterer Zeit fällt
/// ebenfalls durch. Pfad + Stempel macht aus dem Vergleich eine echte
/// Momentaufnahme (Änderung, Anlegen, Löschen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// `mtime` in Nanosekunden seit der Epoche.
    pub mtime: u128,
    pub size: u64,
}

/// Momentaufnahme aller beobachteten Dateien (`Pfad → Stempel`).
///
/// Verglichen wird die ganze Map: ein fehlender Pfad heißt „gelöscht“.
pub type Snapshot = BTreeMap<PathBuf, Stamp>;

/// Neben einer einzelnen `.ppr`-Datei liest der Build auch CSS, SVG, Bilder,
/// Schriften und Daten aus demselben Ordner – diese Endungen werden mitbeobachtet.
const NACHBAR_ENDUNGEN: &[&str] = &[
    "ppr", "typ", "css", "svg", "json", "jsonl", "ndjson", "ttf", "otf", "png", "jpg", "jpeg", "gif", "webp", "tif", "tiff",
];

/// So tief wird neben einer einzelnen `.ppr` höchstens geschaut (wie beim Laden).
const NACHBAR_TIEFE: usize = 3;

/// Obergrenze je Momentaufnahme – ein `watch` auf `~` darf die Schleife nicht ausbremsen.
const MAX_DATEIEN: usize = 4000;

/// Wurzelpfade, die beobachtet werden: das Projekt und eine externe `--data`-Datei.
pub fn watch_roots(project: &Path, data: Option<&str>) -> Vec<PathBuf> {
    let mut roots = vec![project.to_path_buf()];
    // `--data -` (stdin) lässt sich beim nächsten Rebuild nicht erneut lesen.
    if let Some(path) = data.filter(|d| *d != crate::input::STDIN) {
        let path = PathBuf::from(path);
        if !roots.contains(&path) {
            roots.push(path);
        }
    }
    roots
}

/// Stempel einer Datei; `None`, wenn sie nicht (mehr) lesbar ist.
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Some(Stamp { mtime, size: meta.len() })
}

/// Momentaufnahme aller Dateien unter den Wurzeln.
///
/// Wurzeln dürfen Dateien oder Ordner sein (auch gelöscht/fehlend). Ordner werden
/// rekursiv gelesen, bei einer einzelnen `.ppr` zusätzlich die Nachbardateien.
pub fn snapshot(roots: &[PathBuf]) -> Snapshot {
    let mut out = Snapshot::new();
    for root in roots {
        if root.is_dir() {
            sammle_ordner(root, None, &mut out);
        } else if root.is_file() {
            sammle_datei(root, &mut out);
            // Einzelne `.ppr`: der Build nimmt CSS/Bilder/Daten aus demselben Ordner mit.
            if root.extension().is_some_and(|e| e == "ppr")
                && let Some(dir) = root.parent()
            {
                let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
                sammle_ordner(dir, Some(NACHBAR_ENDUNGEN), &mut out);
            }
        }
        // Fehlt die Wurzel (gelöscht), bleibt sie einfach ohne Eintrag – genau das
        // ist die Änderung, die der Vergleich sieht.
    }
    out
}

fn sammle_datei(path: &Path, out: &mut Snapshot) {
    if out.len() < MAX_DATEIEN
        && let Some(s) = stamp(path)
    {
        out.insert(path.to_path_buf(), s);
    }
}

/// Ordner rekursiv einsammeln, optional nur Dateien mit bestimmten Endungen.
fn sammle_ordner(dir: &Path, endungen: Option<&[&str]>, out: &mut Snapshot) {
    let mut walk = akku::fs::WalkBuilder::new(dir);
    if endungen.is_some() {
        walk = walk.max_depth(NACHBAR_TIEFE);
    }
    // Sortiert, damit die Obergrenze `MAX_DATEIEN` bei jedem Durchlauf dieselben
    // Dateien abschneidet (sonst gälte abgeschnittenes als Änderung).
    for entry in walk.include_hidden(false).skip_errors(true).sort_by_name(true).build().flatten() {
        if out.len() >= MAX_DATEIEN {
            return;
        }
        if !entry.is_file() || ist_rauschen(&entry.path) {
            continue;
        }
        let endung_passt = match endungen {
            None => true,
            Some(liste) => entry.path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                let e = e.to_ascii_lowercase();
                liste.contains(&e.as_str())
            }),
        };
        if !endung_passt {
            continue;
        }
        sammle_datei(&entry.path, out);
    }
}

/// Ausgabe (`.out/`), versteckte Pfade und fremde Build-Ordner lösen keinen Build
/// aus – sonst baut `watch` nach dem Schreiben seiner eigenen PDF endlos weiter.
fn ist_rauschen(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name.starts_with('.') || name == "target" || name == "node_modules"
        }
        _ => false,
    })
}

/// Was sich seit der letzten Momentaufnahme geändert hat (leer = nichts).
///
/// Enthält geänderte/angelegte **und** gelöschte Pfade, damit ein Rebuild auch
/// nach dem Verschwinden einer Datei ausgelöst wird.
pub fn changes<'a>(old: &'a Snapshot, new: &'a Snapshot) -> Vec<&'a Path> {
    let mut out: Vec<&'a Path> =
        new.iter().filter(|(path, stamp)| old.get(*path) != Some(*stamp)).map(|(path, _)| path.as_path()).collect();
    out.extend(old.keys().filter(|path| !new.contains_key(*path)).map(PathBuf::as_path));
    out
}

/// Ein Lauf für die Vorschau: PDF, SVG-Seiten und Warnungen aus **einer**
/// Kompilierung ([`papyros::CompiledDocument`]).
pub fn build_preview(prepared: &Prepared<'_>, opts: &Options) -> Result<(Vec<u8>, Vec<String>, Vec<Diagnostic>), Vec<Diagnostic>> {
    let doc = prepared.compile(opts)?;
    Ok((doc.to_pdf()?, doc.to_svg(), doc.warnings().to_vec()))
}

fn rebuild(path: &Path, data: Option<&str>) {
    let start = Instant::now();
    let result = (|| -> Result<(Vec<u8>, Vec<String>, Vec<Diagnostic>), (Vec<Diagnostic>, Vec<Diagnostic>)> {
        let project = Project::open(path).map_err(|e| (vec![e], vec![]))?;
        let data = crate::input::load_data(data).map_err(|e| (e, vec![]))?;
        let prepared = project.prepare().map_err(|e| (e, vec![]))?;
        // Vorschau = erster Lauf: Beispieldaten oder der erste Datensatz.
        let opts = Options { data: data.runs().first().and_then(|(d, _)| *d), today: crate::clock::today(), ..Default::default() };
        // PDF und SVG aus **einer** Kompilierung (Warnungen sonst doppelt).
        let (pdf, svgs, warnings) = build_preview(&prepared, &opts).map_err(|e| (e, vec![]))?;
        let out_dir = crate::args_build::out_dir(path);
        let _ = std::fs::create_dir_all(&out_dir);
        let name_data = opts.data.or(prepared.default_data());
        let file = out_dir.join(project.output_name(name_data, None));
        let _ = std::fs::write(&file, &pdf);
        Ok((pdf, svgs, warnings))
    })();
    let ms = start.elapsed().as_millis();
    let mut s = state().lock().expect("Lock");
    match result {
        Ok((pdf, svgs, warnings)) => {
            let pages = svgs.len();
            apply_success(&mut s, pdf, svgs, ms, &warnings);
            crate::term::print_diags(&warnings);
            crate::term::ok(format!("rebuilt: {pages} {} in {ms} ms", if pages == 1 { "page" } else { "pages" }));
        }
        Err((errors, warnings)) => {
            apply_warnings(&mut s, &warnings);
            crate::term::print_diags(&errors);
            apply_failure(&mut s, &errors);
        }
    }
}

pub fn command() -> Command {
    Command::new("watch")
        .about("Rebuild on every change with live browser preview")
        .arg(Arg::positional("project").required(true))
        .arg(Arg::option("data").short('d').long("data").value_name("FILE"))
        .arg(Arg::option("host").long("host").default_value("127.0.0.1").help("Bind address (e.g. 0.0.0.0 in containers)"))
        .arg(Arg::option("port").short('p').long("port").default_value("4242"))
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let path = PathBuf::from(m.get_str("project").unwrap_or("."));
    let data = m.get_str("data").map(str::to_string);
    // stdin lässt sich beim nächsten Rebuild nicht erneut lesen.
    if data.as_deref() == Some(crate::input::STDIN) {
        return Err(vec![
            Diagnostic::error("`--data -` (stdin) cannot be used with `watch`").hint("pass a data file – every change triggers a rebuild"),
        ]);
    }
    let host = m.get_str("host").unwrap_or("127.0.0.1").to_string();
    let port = m.get_str("port").unwrap_or("4242").to_string();
    rebuild(&path, data.as_deref());

    // Projekt **und** externe `--data`-Datei beobachten, nicht nur das Projekt.
    let roots = watch_roots(&path, data.as_deref());
    let watch_path = path.clone();
    let watch_data = data.clone();
    std::thread::spawn(move || {
        let mut last = snapshot(&roots);
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = snapshot(&roots);
            if !changes(&last, &now).is_empty() {
                last = now;
                rebuild(&watch_path, watch_data.as_deref());
            }
        }
    });

    let addr = format!("{host}:{port}");
    println!("Preview: http://{host}:{port}  (Ctrl+C to stop)");
    let app = App::new()
        .get("/", index)
        .get("/pdf", pdf)
        .get("/pages", pages)
        .get("/status", status);
    // akku::http::main ist als Attribut für `main` gedacht; hier läuft der Server als Unterbefehl.
    akku::http::__private::run(app.serve(&addr))
        .map_err(|e| vec![Diagnostic::error(format!("Server: {e}"))])
}

#[cfg(test)]
mod tests {
    use super::PAGE;

    #[test]
    fn watch_html_shows_warnings_when_no_error_and_checkerboard_for_transparency() {
        assert!(
            PAGE.contains("zeige('warn', !hatFehler ? s.warnings : '');"),
            "warnings banner must display when there is no build error"
        );
        assert!(
            PAGE.contains("repeating-conic-gradient"),
            ".sheet should show a checkerboard behind transparent pages"
        );
    }
}
