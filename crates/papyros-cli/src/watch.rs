//! `papyros watch`: bei Änderungen neu bauen, scroll-stabile SVG-Live-Vorschau (+ PDF-Download) über akku::http.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use akku::cli::Matches;
use akku::http::{App, Response, ResponseBuilder, StatusCode};
use papyros::{Diagnostic, Options, Project};

struct State {
    version: u64,
    pdf: Vec<u8>,
    svgs: Vec<String>,
    ms: u128,
    errors: String,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State { version: 0, pdf: vec![], svgs: vec![], ms: 0, errors: String::new() }))
}

const PAGE: &str = r#"<!doctype html>
<html lang="de"><head><meta charset="utf-8"><title>papyros – Vorschau</title>
<style>
  * { box-sizing: border-box; }
  html, body { margin: 0; min-height: 100%; font-family: system-ui, sans-serif; background: #1f242c; color: #e5e7eb; }
  header { position: sticky; top: 0; z-index: 3; display: flex; align-items: center; justify-content: space-between;
           padding: 8px 16px; background: #14181f; border-bottom: 1px solid #2d3440; font-size: 13px; }
  header a { color: #7dd3fc; text-decoration: none; font-weight: 600; }
  header a:hover { text-decoration: underline; }
  #err { display: none; position: sticky; top: 37px; z-index: 2; background: #3a1010; color: #ffd7d7;
         padding: 12px 16px; white-space: pre-wrap; font: 13px/1.5 ui-monospace, monospace; border-bottom: 1px solid #7f1d1d; }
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
  <main id="pages"></main>
<script>
  let v = -1;
  async function tick() {
    try {
      const r = await fetch('/status'); const s = await r.json();
      const err = document.getElementById('err');
      err.style.display = s.errors ? 'block' : 'none'; err.textContent = s.errors;
      if (s.version !== v && !s.errors) {
        v = s.version;
        document.getElementById('info').textContent = `${s.pages} Seite${s.pages === 1 ? '' : 'n'} · ${s.ms} ms`;
        document.getElementById('pdf-link').href = '/pdf?v=' + v;
        const resp = await fetch('/pages?v=' + v);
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
    ResponseBuilder::new(StatusCode::OK).html(PAGE)
}

async fn pdf() -> Response {
    let bytes = state().lock().map(|s| s.pdf.clone()).unwrap_or_default();
    ResponseBuilder::new(StatusCode::OK).content_type("application/pdf").header("cache-control", "no-store").body(bytes)
}

async fn pages() -> Response {
    let html = state()
        .lock()
        .map(|s| s.svgs.iter().map(|svg| format!("<div class=\"sheet\">{svg}</div>")).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    ResponseBuilder::new(StatusCode::OK).header("cache-control", "no-store").html(html)
}

async fn status() -> Response {
    let (v, p, ms, e) = state().lock().map(|s| (s.version, s.svgs.len(), s.ms, s.errors.clone())).unwrap_or_default();
    let json = format!("{{\"version\":{v},\"pages\":{p},\"ms\":{ms},\"errors\":{}}}", papyros::expr::quote(&e));
    ResponseBuilder::new(StatusCode::OK).json_raw(json)
}

fn newest_mtime(path: &Path) -> SystemTime {
    if path.is_file() {
        return std::fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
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
    let result = (|| -> Result<(Vec<u8>, Vec<String>), Vec<Diagnostic>> {
        let project = Project::open(path).map_err(|e| vec![e])?;
        let data = crate::load_data(data)?;
        let prepared = project.prepare()?;
        // Vorschau = erster Lauf: Beispieldaten oder der erste Datensatz.
        let opts = Options { data: data.runs().first().and_then(|(d, _)| *d), today: crate::today() };
        let pdf_out = prepared.render(&opts)?;
        let svg_out = prepared.render_svg(&opts)?;
        let out_dir = crate::out_dir(path);
        let _ = std::fs::create_dir_all(&out_dir);
        let name_data = opts.data.or(prepared.default_data());
        let file = out_dir.join(project.output_name(name_data, None));
        let _ = std::fs::write(&file, &pdf_out.pdf);
        Ok((pdf_out.pdf, svg_out.pages))
    })();
    let ms = start.elapsed().as_millis();
    let mut s = state().lock().expect("Lock");
    match result {
        Ok((pdf, svgs)) => {
            let pages = svgs.len();
            s.pdf = pdf;
            s.svgs = svgs;
            s.ms = ms;
            s.errors.clear();
            s.version += 1;
            println!("\x1b[1;32m✓\x1b[0m neu gebaut: {pages} Seiten in {ms} ms");
        }
        Err(errors) => {
            crate::print_diags(&errors);
            s.errors = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
        }
    }
}

pub fn run(m: &Matches) -> Result<(), Vec<Diagnostic>> {
    let path = PathBuf::from(m.get_str("projekt").unwrap_or("."));
    let data = m.get_str("data").map(str::to_string);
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
    let app = App::new().get("/", index).get("/pdf", pdf).get("/pages", pages).get("/status", status);
    // akku::http::main ist als Attribut für `main` gedacht; hier läuft der Server als Unterbefehl.
    akku::http::__private::run(app.serve(&addr)).map_err(|e| vec![Diagnostic::error(format!("Server: {e}"))])
}
