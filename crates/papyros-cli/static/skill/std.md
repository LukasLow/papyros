# Standard library (`std/`)

Import a component with `use: std/<group>/<name>`. Its tag is the file name (`<din5008-invoice>`, `<A4>` for `std/paper/a4`). Run `papyros std` for the live list with every prop.

- **`std/paper/`**: `a3`, `a4`, `a5`, `a6`, `a7`, `dl`, `letter`, `legal`, `postcard`, `business-card`, `slides`, `flyer-third`, `flyer-half`, `flyer-quarter`, `trifold-wrap`, `trifold-z`, `bifold`, `cards-sheet`
- **`std/norm/`**: `us-letter`, `report`, `thesis`, `din5008-a`, `din5008-b`, `din5008-invoice` (see `papyros skill einvoice`)
- **`std/comp/`**: `callout`, `checklist`, `figure`, `key-value`, `line-items`, `bank-details`, `signature`, `letter-footer`, `letter-infoblock`, `german-letterwindow`, `fold-marks`, `title-page`, `toc`, `list-of-figures`, `bibliography`, `page-number`, `page-break`, `spacer`
- **`std/qr/`**, **`std/barcode/`**, **`std/matrix/`**: see `papyros skill codes`

## German business letter (DIN 5008)

`salutation` is the opening line ("Sehr geehrte …"). `greeting` is the closing phrase (default "Mit freundlichen Grüßen"); together with `name`/`role` it renders a signature. Set `greeting=""` when you place your own `<signature>`.

```html
---
lang: de
use: [std/norm/din5008-b, std/comp/signature]
---
<din5008-b
  sender="Erika Mustermann · Heidestr. 17 · 51147 Köln"
  recipient="Stadt Köln\nAmt für Bürgerdienste\nWilly-Brandt-Platz 2\n50679 Köln"
  date="14.12.2026"
  subject="Ihr Zeichen 32-41/2026"
  info={{"Ihr Zeichen": "32-41/2026"}}
  salutation="Sehr geehrte Damen und Herren,"
  greeting=""
>
  Text …

  <signature name="Erika Mustermann" place_date="Köln, den 14.12.2026" line={true}/>
</din5008-b>
```
