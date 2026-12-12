//! `papyros new <vorlage> <ziel>`

use std::path::Path;

use papyros::Diagnostic;

const LEER: &[(&str, &str)] = &[
    (
        "+document.prs",
        r#"---
title: Mein Dokument
use:
  - std/paper/a4
  - layout.css
---
<A4 margin="25mm">
  # Mein Dokument

  Hier beginnt der Text. **Fett**, *kursiv*, Listen, Tabellen – alles Markdown.

  <cmp class="hinweis">Gestaltung geht mit `<cmp>` und CSS.</cmp>
</A4>
"#,
    ),
    (
        "layout.css",
        r#"body { font-size: 11pt; text-align: justify; }
.hinweis { background: #eef4ff; padding: 3mm 4mm; border-radius: 2mm; }
"#,
    ),
];

const BRIEF: &[(&str, &str)] = &[(
    "+document.prs",
    r#"---
title: Brief
use: std/norm/din5008-b
---
<din5008-b sender="Max Muster · Musterweg 1 · 12345 Berlin" subject="Kündigung meines Vertrags" date="6. Dezember 2026" name="Max Muster" recipient="Beispiel GmbH
Kundenservice
Hauptstraße 1
10115 Berlin">
  <cmp slot="header" style="text-align: right; padding: 12mm 0 0 0">
    **Max Muster**\
    Musterweg 1 · 12345 Berlin\
    max@example.com
  </cmp>

  Sehr geehrte Damen und Herren,

  hiermit kündige ich meinen Vertrag fristgerecht zum nächstmöglichen Zeitpunkt.
  Bitte bestätigen Sie mir die Kündigung schriftlich.
</din5008-b>
"#,
)];

const RECHNUNG: &[(&str, &str)] = &[
    (
        "+document.prs",
        r#"---
title: Rechnung
use: std/norm/din5008-invoice
data: beispiel.json
output: "Rechnung-{number}"
props:
  number: string
  date: date
  customer: object
  items: list
---
<din5008-invoice
  number={number}
  date={date}
  customer={customer}
  items={items}
  sender={{"name": "Max Muster Design", "street": "Musterweg 1", "city": "12345 Berlin", "email": "hallo@example.com", "iban": "DE00 0000 0000 0000 0000 00", "bank": "Musterbank", "tax_id": "12/345/67890"}}
/>
"#,
    ),
    (
        "beispiel.json",
        r#"{
  "number": "2026-042",
  "date": "2026-12-06",
  "customer": { "name": "Beispiel GmbH", "street": "Hauptstraße 1", "city": "10115 Berlin", "number": "K-1001" },
  "items": [
    { "text": "Logo-Entwicklung", "qty": 1, "price": 1200 },
    { "text": "Beratung", "qty": 3.5, "unit": "h", "price": 95 }
  ]
}
"#,
    ),
];

const HAUSARBEIT: &[(&str, &str)] = &[
    (
        "+document.prs",
        r#"---
title: Der Einfluss von X auf Y
author: Max Muster
citation-style: apa
use:
  - std/norm/thesis
  - std/comp/title-page
  - std/comp/toc
  - std/comp/bibliography
  - literatur.bib
---
<Thesis title="Der Einfluss von X auf Y">
  <title-page title="Der Einfluss von X auf Y" subtitle="Hausarbeit im Seminar Z" author="Max Muster" date="Wintersemester 2026/27"/>

  <toc/>

  <Include src="kapitel/*.prs"/>

  <bibliography/>
</Thesis>
"#,
    ),
    ("kapitel/01-einleitung.prs", "# Einleitung {#kap-einleitung}\n\nWie Müller zeigt [@mueller2020, S. 12], ist das Thema relevant.^[Eine Fußnote.]\n"),
    ("kapitel/02-hauptteil.prs", "# Hauptteil\n\nIn @kap-einleitung wurde gezeigt …\n\n$$ E = m c^2 $$\n"),
    (
        "literatur.bib",
        "@book{mueller2020,\n  author = {Müller, Anna},\n  title = {Ein Buch über X},\n  publisher = {Verlag},\n  year = {2020},\n  address = {Berlin}\n}\n",
    ),
];

const REPORT: &[(&str, &str)] = &[
    (
        "+document.prs",
        r#"---
title: Konzept
author: Team
use:
  - std/norm/report
  - std/comp/title-page
  - std/comp/toc
---
<Report title="Konzept">
  <title-page title="Konzept" subtitle="Version 1.0" date="Dezember 2026"/>

  <toc/>

  <Include src="kapitel/*.prs"/>
</Report>
"#,
    ),
    ("kapitel/01-vision.prs", "# Vision\n\n## Kernidee\n\nText …\n"),
];

const FLYER: &[(&str, &str)] = &[
    (
        "+document.prs",
        r#"---
title: Flyer
use:
  - std/paper/flyer-third
  - flyer.css
---
<flyer-third>
  <cmp class="seite">
    <cmp class="kopf">
      # Großes Event
      Samstag, 12. Juni · Stadtpark
    </cmp>

    <cmp class="raster">
      <cmp class="kachel">**Musik**\
      Live ab 18 Uhr</cmp>
      <cmp class="kachel">**Essen**\
      Regional & lecker</cmp>
      <cmp class="kachel">**Eintritt**\
      frei</cmp>
    </cmp>

    <cmp class="stoerer">Gratis!</cmp>
  </cmp>
</flyer-third>
"#,
    ),
    (
        "flyer.css",
        r#"body { font-size: 10pt; }
.seite { height: 210mm; background: #fdf6e3; }
.kopf { background: #264653; color: white; padding: 14mm 8mm; }
.kopf h1 { font-size: 22pt; }
.raster { display: flex; flex-direction: column; gap: 4mm; padding: 8mm; }
.kachel { background: white; padding: 4mm; border-radius: 3mm; text-align: center; }
.stoerer { position: absolute; top: 10mm; right: 6mm; background: #e76f51; color: white; padding: 3mm 5mm; border-radius: 30mm; transform: rotate(-10deg); font-weight: bold; font-size: 9pt; }
"#,
    ),
];

pub fn new(template: &str, target: &Path) -> Result<(), Vec<Diagnostic>> {
    let files = match template.to_lowercase().as_str() {
        "leer" | "empty" => LEER,
        "brief" | "letter" => BRIEF,
        "rechnung" | "invoice" => RECHNUNG,
        "hausarbeit" | "thesis" => HAUSARBEIT,
        "report" | "bericht" => REPORT,
        "flyer" => FLYER,
        other => {
            return Err(vec![
                Diagnostic::error(format!("unbekannte Vorlage `{other}`")).hint("verfügbar: leer, brief, rechnung, hausarbeit, report, flyer"),
            ]);
        }
    };
    if target.exists() {
        return Err(vec![Diagnostic::error(format!("{} existiert schon", target.display()))]);
    }
    for (path, content) in files {
        let full = target.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
        }
        std::fs::write(&full, content).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", full.display()))])?;
    }
    println!("\x1b[1;32m✓\x1b[0m {} angelegt – bauen mit: papyros build {}", target.display(), target.display());
    Ok(())
}
