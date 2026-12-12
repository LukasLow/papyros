//! `papyros watch`: bei Änderungen neu bauen, scroll-stabile SVG-Live-Vorschau (+ PDF-Download) über akku::http.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use akku::cli::Matches;
use akku::http::{App, Response, ResponseBuilder, StatusCode};
use papyros::{Diagnostic, Options, Project};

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
        return format!("{n} Fehler");
    }
    // Noch kein Ergebnis: weder Seiten noch Dauer noch Meldungen.
    if s.version == 0 && s.ms == 0 && s.svgs.is_empty() && s.warnings.is_empty() {
        return "lade …".to_string();
    }
    let pages = s.svgs.len();
    let mut info = format!(
        "{pages} Seite{} · {} ms",
        if pages == 1 { "" } else { "n" },
        s.ms
    );
    let n = s.warnings.lines().count();
    if !s.warnings.is_empty() {
        info.push_str(&format!(" · {n} Warnung{}", if n == 1 { "" } else { "en" }));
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
<html lang="de"><head><meta charset="utf-8"><title>papyros – Vorschau</title>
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
  .sheet { background: #fff; box-shadow: 0 8px 28px rgba(0,0,0,.45); max-width: min(92vw, 900px); line-height: 0; }
  .sheet svg { width: 100%; height: auto; display: block; }
</style></head>
<body>
  <header>
    <div><strong>papyros</strong> · <span id="info">lade …</span></div>
    <a id="pdf-link" href="/pdf" target="_blank">PDF öffnen ↗</a>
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
      zeige('warn', hatFehler ? s.warnings : '');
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
fn snapshot() -> State {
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
    pages_response(&snapshot())
}

async fn status() -> Response {
    status_response(&snapshot())
}

fn newest_mtime(path: &Path) -> SystemTime {
    if path.is_file() {
        return std::fs::metadata(path)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
    }
    akku::fs::WalkBuilder::new(path)
        .include_hidden(false)
        .skip_errors(true)
        .build()
        .flatten()
        .filter(|e| e.is_file() && !e.path.components().any(|c| c.as_os_str() == ".out"))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn rebuild(path: &Path, data: Option<&str>) {
    let start = Instant::now();
    let result = (|| -> Result<(Vec<u8>, Vec<String>, Vec<Diagnostic>), (Vec<Diagnostic>, Vec<Diagnostic>)> {
        let project = Project::open(path).map_err(|e| (vec![e], vec![]))?;
        let data = crate::load_data(data).map_err(|e| (e, vec![]))?;
        let prepared = project.prepare().map_err(|e| (e, vec![]))?;
        // Vorschau = erster Lauf: Beispieldaten oder der erste Datensatz.
        let opts = Options { data: data.runs().first().and_then(|(d, _)| *d), today: crate::today() };
        // Warnungen aus Quelltext und Typst-Lauf sammeln; bei Fehlern bleiben sie erhalten.
        let svg_out = prepared.render_svg(&opts).map_err(|e| (e, vec![]))?;
        let pdf_out = prepared.render(&opts).map_err(|e| (e, vec![]))?;
        let mut warnings = svg_out.warnings;
        warnings.extend(pdf_out.warnings);
        let out_dir = crate::out_dir(path);
        let _ = std::fs::create_dir_all(&out_dir);
        let name_data = opts.data.or(prepared.default_data());
        let file = out_dir.join(project.output_name(name_data, None));
        let _ = std::fs::write(&file, &pdf_out.pdf);
        Ok((pdf_out.pdf, svg_out.pages, warnings))
    })();
    let ms = start.elapsed().as_millis();
    let mut s = state().lock().expect("Lock");
    match result {
        Ok((pdf, svgs, warnings)) => {
            let pages = svgs.len();
            apply_success(&mut s, pdf, svgs, ms, &warnings);
            crate::print_diags(&warnings);
            println!("\x1b[1;32m✓\x1b[0m neu gebaut: {pages} Seiten in {ms} ms");
        }
        Err((errors, warnings)) => {
            apply_warnings(&mut s, &warnings);
            crate::print_diags(&errors);
            apply_failure(&mut s, &errors);
        }
    }
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let path = PathBuf::from(m.get_str("projekt").unwrap_or("."));
    let data = m.get_str("data").map(str::to_string);
    // stdin lässt sich beim nächsten Rebuild nicht erneut lesen.
    if data.as_deref() == Some(crate::STDIN) {
        return Err(vec![
            Diagnostic::error("`--data -` (stdin) geht nicht mit `watch`").hint("gib eine Datendatei an – jede Änderung löst einen neuen Build aus"),
        ]);
    }
    let host = m.get_str("host").unwrap_or("127.0.0.1").to_string();
    let port = m.get_str("port").unwrap_or("4242").to_string();
    rebuild(&path, data.as_deref());

    let watch_path = path.clone();
    std::thread::spawn(move || {
        let mut last = newest_mtime(&watch_path);
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = newest_mtime(&watch_path);
            if now != last {
                last = now;
                rebuild(&watch_path, data.as_deref());
            }
        }
    });

    let addr = format!("{host}:{port}");
    println!("Vorschau: http://{host}:{port}  (Strg+C zum Beenden)");
    let app = App::new()
        .get("/", index)
        .get("/pdf", pdf)
        .get("/pages", pages)
        .get("/status", status);
    // akku::http::main ist als Attribut für `main` gedacht; hier läuft der Server als Unterbefehl.
    akku::http::__private::run(app.serve(&addr))
        .map_err(|e| vec![Diagnostic::error(format!("Server: {e}"))])
}
