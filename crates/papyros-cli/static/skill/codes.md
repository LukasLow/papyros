# QR, barcodes and matrix codes

All codes are rendered in pure Rust as vector graphics. Every component accepts `frame="none|card|badge"` and `label`.

## QR (`std/qr/`)

- `qr-code` takes `value` or a structured `payload`. ECC is set automatically, and ECI is written for non-Latin-1 text (`eci={false}` disables it).
- Styling props:
  - colors: `color`, `background`, `gradient={["#f59e0b", "#1d4e89"]}`, `gradient_angle={45}`
  - finder patterns: `eye_color`, `eye_dot_color`, `eye_style="square|rounded|circle"`
  - modules: `shape="square|rounded|dots|classy"`
  - error correction and margin: `ecc="L|M|Q|H"`, `quiet_zone`
- Logos: `logo="assets/logo.svg"` or a `<slot/>` emblem. Size it with `logo_size` (0.22), style it with `logo_bg`, `logo_shape` and `logo_padding`. A logo switches ECC to H and cuts out the background.
- Payload helpers: `link`, `girocode` (EPC SEPA), `wifi`, `vcard`, `email`, `phone`, `sms`, `event`, `geo`.

```html
<qr-code value="https://example.com" size="28mm" shape="dots" eye_style="rounded" label="Scan me"/>
<girocode name="Studio GmbH" iban="DE89370400440532013000" amount={1823.68} reference="RE-2026-042"/>
```

## 1D barcodes (`std/barcode/`)

- Components: `barcode` (generic, `format=`), `ean13`, `ean8`, `code128`, `code39`, `itf`, `itf14`, `gs1-128`, `isbn`, `issn`.
- Common props: `value`, `width`, `height`, `color`, `background`, `quiet_zone`, `show_text`, `text` (custom HRI), `check_digit`.
- Format-specific props:
  - `addon="12"` or `"51234"`: EAN-2/EAN-5 add-on for `ean13`, `isbn` and `issn`
  - `full_ascii={true}`: Code 39 Full ASCII
  - `guard_drop`: extended guard bars for EAN
- Check digits are computed or verified automatically. A wrong GTIN check digit is an error.
- GS1 data uses the HRI form with application identifiers: `<gs1-128 value="(00)340123450000000017"/>`. The AIs are validated: length, check digit and date.

## Matrix codes (`std/matrix/`)

- Components: `matrix-code` (generic, `format=`), `datamatrix`, `gs1-datamatrix`, `aztec`, `aztec-rune` (value 0–255), `pdf417`.
- Props: `size` or `width`/`height`, `ecc`, `cols` (PDF417), `row_height`, `shape="square|rectangle"` (DataMatrix), `quiet_zone`.

```html
<gs1-datamatrix value="(01)04150123456782(17)271231(10)LOT42" size="18mm"/>
<pdf417 value="Boarding pass …" width="70mm" ecc={4}/>
```
