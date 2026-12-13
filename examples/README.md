# Papyros Examples (55 Use Cases)

Every `.papyros` folder below is a complete, warning-free project built and verified by `cargo slow` (`crates/papyros/tests/examples.rs`). Build any example with:

```sh
papyros build examples/<name>.papyros
```

## A. Rechnungen, Finanzen & Buchhaltung (10)
1. `rechnung.papyros` — DIN 5008 Standardrechnung mit JSON-Daten
2. `zugferd-xrechnung.papyros` — Hybride E-Rechnung (XRechnung 3.0 / ZUGFeRD 2.3, PDF/A-3b + PDF/UA-1 + GiroCode + Leitweg-ID)
3. `kleinunternehmer-rechnung.papyros` — § 19 UStG Kleinunternehmer-Rechnung inkl. GiroCode & ZUGFeRD (`CategoryCode=E`)
4. `gutschrift-storno.papyros` — Korrekturrechnung / Gutschrift mit negativen Positionen
5. `angebot-kostenvoranschlag.papyros` — Angebot mit Gültigkeitsfrist, Hinweisbox & Unterschriftsblock
6. `mahnung-zahlungserinnerung.papyros` — 1. Mahnung nach DIN 5008 Form B mit Mahngebühr & GiroCode
7. `spendenquittung.papyros` — Zuwendungsbestätigung (§ 10b EStG)
8. `reisekostenabrechnung.papyros` — Reisekostenabrechnung mit dynamischer Belegtabelle & Summenbildung
9. `gehaltsabrechnung.papyros` — Entgeltabrechnung / Lohnzettel mit Brutto-Netto-Aufstellung
10. `us-invoice.papyros` — US Commercial Invoice (US Letter, USD, Online-Payment-QR)

## B. Geschäftsbriefe, Verträge & Behörden (8)
11. `bewilligungsbescheid.papyros` — Behördlicher Bewilligungsbescheid inkl. JSONL-Serienbriefdaten
12. `geschaeftsbrief-din5008a.papyros` — Geschäftsbrief DIN 5008 Form A
13. `geschaeftsbrief-din5008b.papyros` — Geschäftsbrief DIN 5008 Form B mit Checkliste & Anlagen
14. `kuendigung-vertrag.papyros` — Ordentliche Vertragskündigung mit SEPA-Widerruf
15. `arbeitsvertrag.papyros` — Mehrseitiger Arbeitsvertrag mit laufender Kopf-/Fußzeile & 2-Spalten-Unterschrift
16. `nda-geheimhaltung.papyros` — Mutual Non-Disclosure Agreement (EN, US Letter)
17. `vollmacht.papyros` — Schriftliche Vollmacht mit Verifikations-QR-Code
18. `kuendigungsbestaetigung.papyros` — US Business Letter (`std/norm/us-letter`)

## C. HR, Karriere & Personal (5)
19. `lebenslauf-modern.papyros` — Moderner 2-Spalten-Lebenslauf (CV) mit vCard-QR
20. `arbeitszeugnis.papyros` — Qualifiziertes Arbeitszeugnis auf Firmenbriefpapier
21. `stellenanzeige.papyros` — Stellenanzeige mit Bewerbungs-QR (Farbverlauf) & Benefits-Grid
22. `teilnahmebescheinigung.papyros` — Kurs-Zertifikat im Querformat mit Verifikations-QR
23. `urlaubsantrag.papyros` — Personalformular Urlaubsantrag mit Übergabe-Checkliste

## D. Logistik, Versand, Handel & Lager (6)
24. `lieferschein.papyros` — Lieferschein mit Positionsliste & Code-128-Barcode
25. `versandetikett-paket.papyros` — A6-Paket-Versandetikett mit Code 128, PDF417 & DataMatrix
26. `warenetikett-ean13.papyros` — A7-Regal- & Warenetikett mit EAN-13-Barcode
27. `palettenschein-itf14.papyros` — A5-Palettenschein mit ITF-14 & GS1-DataMatrix
28. `inventurliste.papyros` — Lager-Inventurliste mit wiederholtem Tabellenkopf (`repeat`) & Code 128
29. `retourenschein.papyros` — Retourenschein mit Code-39-RMA-Barcode & Checkliste

## E. Events, Tickets, Gastronomie & Tourismus (6)
30. `bahnticket-aztec.papyros` — Online-Bahnticket mit Aztec-Kontrollcode
31. `konzertticket.papyros` — DL-Konzertticket mit Gelb-Blau-Gradient-QR & Code 128
32. `konferenzausweis-badge.papyros` — A6-Konferenz-Namensschild mit vCard-QR
33. `speisekarte-restaurant.papyros` — 2-spaltige Restaurant-Speisekarte mit Gäste-WLAN-QR
34. `hotelbuchung-bestaetigung.papyros` — Hotel-Buchungsbestätigung mit Geo-, WLAN- & Kalender-Event-QR
35. `einladung-hochzeit.papyros` — A5-Hochzeitseinladung mit Event-QR & RSVP-Link-QR

## F. Marketing, Print, Karten & Flyer (7)
36. `visitenkarten-bogen.papyros` — 10-fach Visitenkarten-Druckbogen auf A4 mit Schnittmarken & vCard-QR
37. `trifold-broschuere.papyros` — 6-seitiger Wickelfalz-Flyer (`std/paper/trifold-wrap`)
38. `zickzack-folder.papyros` — 6-seitiger Zickzackfalz-Folder (`std/paper/trifold-z`)
39. `bifold-programmheft.papyros` — 4-seitiges Programmheft (`std/paper/bifold`)
40. `postkarte-aktion.papyros` — Aktions-Postkarte (`std/paper/postcard`) mit Gradient-QR
41. `gutschein-geschenk.papyros` — DL-Geschenkgutschein mit Classy-QR & Code 128
42. `produktdatenblatt.papyros` — Technisches Produktdatenblatt mit KPI-Karten, Spezifikationstabelle & EAN-13

## G. Wissenschaft, Bildung & Verlage (5)
43. `pendel-paper.papyros` — Physik-Laborbericht mit Mathe, Messdaten-JSON & BibTeX
44. `bachelorarbeit-thesis.papyros` — Abschlussarbeit (`std/norm/thesis`) mit Titelseite, TOC & Literaturverzeichnis
45. `buchruecken-isbn.papyros` — Verlags-Umschlagbeiblatt (A5) mit ISBN-13-Barcode
46. `zeitschrift-issn.papyros` — Fachzeitschriften-Cover (2-spaltig) mit ISSN-Barcode
47. `klausur-pruefung.papyros` — Prüfungsbogen mit Typst-Formeln & Bewertungsraster

## H. Technik, IT, Compliance & Berichte (8)
48. `quartalsbericht-report.papyros` — Geschäfts-/Quartalsbericht (`std/norm/report`) mit Titelseite & KPI-Grid
49. `meeting-protokoll.papyros` — Sitzungsprotokoll mit Beschlüssen & Aufgaben-Tabelle
50. `wlan-gaeste-schild.papyros` — A5-Gäste-WLAN-Aufsteller mit Gradient-Wi-Fi-QR
51. `pharma-etikett-gs1.papyros` — A7-Pharma-Etikett mit GS1-DataMatrix (GTIN, EXP, LOT, SN)
52. `messbericht-pdfa3-anhang.papyros` — PDF/A-3b + PDF/UA-1 Prüfbericht mit eingebetteter CSV (`<attach>`)
53. `sla-incident-report.papyros` — IT Incident Post-Mortem mit Timeline-Tabelle
54. `praesentation-slides.papyros` — 16:9 Präsentationsfolien (`std/paper/slides`)
55. `qr-code-galerie.papyros` — Vollständige Übersicht aller QR-, Barcode- & Matrixcode-Komponenten inkl. Gradient, Logo-SVG & Slot-Emblem
