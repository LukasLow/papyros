# Invoices and e-invoicing

## `std/comp/line-items`

`line-items` renders a positions table with net, VAT per rate or category, and gross totals. It calculates in integer cents, with prices to 6 decimals and quantities to 4 decimals.

- `items`: `[{ text, qty, unit?, price, vat?, tax_category? }]`. German aliases also work: `beschreibung`, `menge`, `preis`, `einheit`.
- `vat` (default 19), `small_business`, `tax_category`, `exemption_reason`
- `allowances` / `charges`: `[{ amount, reason?, vat?, tax_category? }]`
- `prepaid`, `currency`, `lang`

`invoice_totals(obj)` returns the same numbers for your own layouts: `lines`, `groups`, `net`, `tax`, `gross`, `prepaid`, `due`, `mixed_rates`, …

## VAT categories (`tax_category`)

| Code | Meaning | Note |
|---|---|---|
| `S` | Standard rate | default |
| `Z` | Zero rated | |
| `E` | Exempt | requires `exemption_reason` (small businesses get § 19 UStG automatically) |
| `AE` | Reverse charge | alias `reverse-charge`; buyer VAT ID required |
| `K` | Intra-EU supply | buyer VAT ID and delivery country required |
| `G` | Export outside EU | alias `export` |
| `O` | Not subject to VAT | cannot be mixed with other categories |
| `L` / `M` | Canary Islands / Ceuta & Melilla | |

## `std/norm/din5008-invoice`

This is a complete German invoice (DIN 5008), with optional GiroCode and an embedded e-invoice.

Main props:

- `number`, `date`, `type_code` (380 invoice, 381 credit note, 384 correction, …), `service_date` (date, period `2026-11-01..2026-11-30`, or month)
- `due_days`, `skonto={{"days": 7, "percent": 2}}`, `payment_means` (58 SEPA transfer, 59 direct debit, 30, 10, 48, 68, 57, ZZZ), `payment_terms`
- `order_reference`, `contract_reference`, `preceding_invoice`, `preceding_invoice_date`, `note`, `lang` (`de` default, or `en`)
- `sender`: `name`, `street`, `zip`, `city`, `country`, `contact`, `email`, `phone`, `iban`, `bic`, `bank`, `vat_id` / `tax_number` / `tax_id` (auto-detected), `legal_id`, `electronic_address`
- `customer`: `name`, `street`, `zip`, `city`, `country`, `email`, `number`, `contact`, `vat_id`, `legal_id`, `electronic_address` (Leitweg-ID)
- `girocode={true}`, `zugferd=…` (see below)

## ZUGFeRD 2.3 / Factur-X / XRechnung 3.0

`zugferd` selects the profile: `true` or `"en16931"`, `"basic"`, `"basic-wl"`, `"minimum"`, `"xrechnung"`.

The component then:
- embeds the CII XML as `factur-x.xml`, or as `xrechnung.xml` for XRechnung;
- writes the Factur-X XMP metadata;
- switches the PDF to PDF/A-3b automatically.

MINIMUM and BASIC WL are not full invoices under German law, and the build warns about them.

The business rules of EN 16931 and XRechnung are checked **before** rendering. A missing mandatory field is a build error, not an invalid XML.

```html
---
title: Rechnung RE-2026-042
lang: de
pdf-standard: [a-3b, ua-1]
use: std/norm/din5008-invoice
---
<din5008-invoice
  number="RE-2026-042"
  date="2026-12-13"
  service_date="2026-11"
  zugferd="xrechnung"
  buyer_reference="991-12345-67"
  girocode={true}
  sender={{ "name": "Studio GmbH", "street": "Hauptstr. 1", "zip": "10115", "city": "Berlin",
            "email": "billing@studio.example", "phone": "+49 30 123456",
            "iban": "DE89370400440532013000", "bic": "COBADEFFXXX", "vat_id": "DE123456789" }}
  customer={{ "name": "Kunde AG", "street": "Marktplatz 5", "zip": "80331", "city": "München",
              "email": "rechnung@kunde.example" }}
  items={[{ "text": "Beratung", "qty": 4, "unit": "Std.", "price": 125.0 }]}
/>
```

XRechnung additionally requires `buyer_reference` (Leitweg-ID), the seller's phone and email, and the buyer's email or `electronic_address`.

Validate the result externally with `python3 scripts/validate-einvoices.py` (uses `factur-x` and `saxonche` for XSD, XMP/PDF/A-3b metadata, and EN 16931 / XRechnung Schematron).
