//! Project templates for `papyros new`.

use std::path::Path;

use papyros::Diagnostic;

const EMPTY: &[(&str, &str)] = &[(
    "+document.ppr",
    r#"---
title: My Document
use: std/paper/a4
---
<A4>
  # Hello, World!

  Markdown, components, and CSS -> PDF.
</A4>
"#,
)];

const LETTER: &[(&str, &str)] = &[(
    "+document.ppr",
    r#"---
title: Business Letter
use: std/norm/us-letter
---
<us-letter
  sender="Alex Morgan · 123 Main St · New York, NY 10001"
  recipient="Acme Corporation\n456 Market St\nSan Francisco, CA 94105"
  date="December 6, 2026"
  subject="Project Proposal Follow-Up"
  name="Alex Morgan"
  role="Principal Consultant"
>
  Dear Ms. Rivera,

  Thank you for taking the time to discuss the upcoming platform redesign.
  Please find the revised scope and schedule attached for your review.

  We look forward to working with your team.
</us-letter>
"#,
)];

const INVOICE: &[(&str, &str)] = &[
    (
        "+document.ppr",
        r#"---
title: Invoice
use:
  - std/paper/a4
  - std/comp/line-items
  - std/comp/bank-details
data: sample.json
output: "Invoice-{number}"
props:
  number: string
  date: date
  customer: { name: string, address: string }
  items: [{ text: string, qty: number = 1, unit: string?, price: number }]
---
<style>
.header { display: flex; justify-content: space-between; margin-bottom: 10mm; }
.brand { font-size: 16pt; font-weight: bold; }
.muted { color: var(--muted); font-size: 9pt; }
</style>

<A4>
  <comp class="header">
    <comp>
      <comp class="brand">Studio North LLC</comp>
      <comp class="muted">123 Main St · New York, NY 10001</comp>
    </comp>
    <comp>
      **Invoice #{number}**\
      Date: {date | date}
    </comp>
  </comp>

  **Bill to:**\
  {customer.name}\
  {customer.address}

  <line-items items={items} vat={0} currency="USD"/>

  <bank-details
    holder="Studio North LLC"
    bank="First National Bank"
    iban="US00 0000 0000 0000 0000 00"
    reference={f"Invoice {number}"}
    due_days={14}
  />
</A4>
"#,
    ),
    (
        "sample.json",
        r#"{
  "number": "2026-042",
  "date": "2026-12-06",
  "customer": { "name": "Acme Corporation", "address": "456 Market St, San Francisco, CA 94105" },
  "items": [
    { "text": "Brand identity design", "qty": 1, "price": 1200 },
    { "text": "Advisory workshop", "qty": 3.5, "unit": "h", "price": 95 }
  ]
}
"#,
    ),
];

const THESIS: &[(&str, &str)] = &[
    (
        "+document.ppr",
        r#"---
title: The Effect of X on Y
author: Alex Morgan
citation-style: apa
use:
  - std/norm/thesis
  - std/comp/title-page
  - std/comp/toc
  - std/comp/bibliography
  - references.bib
---
<Thesis title="The Effect of X on Y">
  <title-page title="The Effect of X on Y" subtitle="Research Paper" author="Alex Morgan" date="Fall 2026"/>

  <toc/>

  <Include src="chapters/*.ppr"/>

  <bibliography/>
</Thesis>
"#,
    ),
    ("chapters/01-introduction.ppr", "# Introduction {#sec-intro}\n\nAs Miller demonstrates [@miller2020, p. 12], the topic is significant.^[A footnote.]\n"),
    ("chapters/02-main.ppr", "# Analysis\n\nIn @sec-intro we introduced the problem...\n\n$$ E = m c^2 $$\n"),
    (
        "references.bib",
        "@book{miller2020,\n  author = {Miller, Anna},\n  title = {A Study of X},\n  publisher = {Academic Press},\n  year = {2020},\n  address = {London}\n}\n",
    ),
];

const REPORT: &[(&str, &str)] = &[
    (
        "+document.ppr",
        r#"---
title: Technical Proposal
author: Engineering Team
use:
  - std/norm/report
  - std/comp/title-page
  - std/comp/toc
---
<Report title="Technical Proposal">
  <title-page title="Technical Proposal" subtitle="Version 1.0" date="December 2026"/>

  <toc/>

  <Include src="chapters/*.ppr"/>
</Report>
"#,
    ),
    ("chapters/01-vision.ppr", "# Vision\n\n## Core Idea\n\nOverview...\n"),
];

const FLYER: &[(&str, &str)] = &[
    (
        "+document.ppr",
        r#"---
title: Event Flyer
use:
  - std/paper/flyer-third
  - flyer.css
---
<flyer-third>
  <comp class="page">
    <comp class="hero">
      # Summer Festival
      Saturday, June 12 · City Park
    </comp>

    <comp class="grid">
      <comp class="tile">**Music**\
      Live from 6 PM</comp>
      <comp class="tile">**Food**\
      Local street food</comp>
      <comp class="tile">**Entry**\
      Free</comp>
    </comp>

    <comp class="badge">Free!</comp>
  </comp>
</flyer-third>
"#,
    ),
    (
        "flyer.css",
        r#"body { font-size: 10pt; }
.page { height: 210mm; background: #fdf6e3; }
.hero { background: #264653; color: white; padding: 14mm 8mm; }
.hero h1 { font-size: 22pt; }
.grid { display: flex; flex-direction: column; gap: 4mm; padding: 8mm; }
.tile { background: white; padding: 4mm; border-radius: 3mm; text-align: center; }
.badge { position: absolute; top: 10mm; right: 6mm; background: #e76f51; color: white; padding: 3mm 5mm; border-radius: 30mm; transform: rotate(-10deg); font-weight: bold; font-size: 9pt; }
"#,
    ),
];

pub fn new(template: &str, target: &Path) -> Result<(), Vec<Diagnostic>> {
    let files = match template.to_lowercase().as_str() {
        "empty" | "blank" => EMPTY,
        "letter" => LETTER,
        "invoice" => INVOICE,
        "thesis" => THESIS,
        "report" => REPORT,
        "flyer" => FLYER,
        other => {
            return Err(vec![
                Diagnostic::error(format!("unknown template `{other}`"))
                    .hint("available templates: empty, letter, invoice, thesis, report, flyer"),
            ]);
        }
    };
    if target.exists() {
        return Err(vec![Diagnostic::error(format!("{} already exists", target.display()))]);
    }
    for (path, content) in files {
        let full = target.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", parent.display()))])?;
        }
        std::fs::write(&full, content).map_err(|e| vec![Diagnostic::error(format!("{}: {e}", full.display()))])?;
    }
    println!("\x1b[1;32m✓\x1b[0m created {} – build with: papyros build {}", target.display(), target.display());
    Ok(())
}
