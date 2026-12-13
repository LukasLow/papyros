//! Regressionstests für expr.rs und prelude.typ.

use papyros::{Options, Project, parse_json};

fn render_text(src: &str, json: Option<&str>) -> String {
    let p = Project::from_source(src);
    let data = json.map(|j| parse_json(j).unwrap());
    let opts = Options { data: data.as_ref(), today: Some((2026, 5, 7)), ..Default::default() };
    p.extract_text(&opts).unwrap().join("\n")
}

#[test]
fn python_truthiness_and_or() {
    let text = render_text(
        r#"---
props:
  empty: string?
  name: string?
---
OR={empty or "Fallback"}
AND={name and "Ok"}
SHORT={empty and empty.nicht_da}
ZERO={0 and "nope"}
"#,
        Some(r#"{"empty": "", "name": "Anna"}"#),
    );
    assert!(text.contains("OR=Fallback"), "{text}");
    assert!(text.contains("AND=Ok"), "{text}");
    assert!(text.contains("ZERO=0"), "{text}");
}

#[test]
fn tuple_unpacking_in_list_comprehension() {
    let text = render_text(
        r#"---
---
{@let xs = [10, 20, 30]}
RES={[i + x for i, x in enumerate(xs)] | join(",")}
START={[i * 10 + x for i, x in enumerate([1, 2], 1)] | join(",")}
"#,
        None,
    );
    assert!(text.contains("RES=10,21,32"), "{text}");
    assert!(text.contains("START=11,22"), "{text}");
}

#[test]
fn utf8_string_len_index_slice_and_iter() {
    let text = render_text(
        r#"---
---
LEN={len("München")}
SLICE={"München"[:2]}
LAST={"Straße"[-1]}
ITER={[c for c in "Üß"] | join("-")}
"#,
        None,
    );
    assert!(text.contains("LEN=7"), "{text}");
    assert!(text.contains("SLICE=Mü"), "{text}");
    assert!(text.contains("LAST=e"), "{text}");
    assert!(text.contains("ITER=Ü-ß"), "{text}");
}

#[test]
fn fstring_and_concat_with_content_page_pages() {
    let text = render_text(
        r#"---
---
{f"Seite {page} von {pages}"}
"#,
        None,
    );
    assert!(text.contains("Seite 1 von 1"), "{text}");
}

#[test]
fn filters_in_subexpressions_and_builtins() {
    let text = render_text(
        r#"---
lang: de
---
R1={round(3.14159, 2)}
R2={round(3.14159, digits=2)}
SUB={(10 | eur) + "!"}
COND={10 | eur if True else "–"}
RNG={range(0, 6, 2) | join(",")}
SRT={sorted([3, 1, 2], reverse=True) | join(",")}
SUM={sum([1, 2, 3], 10)}
JOIN_EMPTY={[] | join(", ")}
JOIN_M={",".join([])}
MOD={-1 % 5}
MOD2={1 % -5}
LOG={round(log(8, 2), 4)}
ASIN={round(asin(1), 2)}
STRIP={"xxHalloxx".strip("x")}
NONE_UP={None | upper}
NONE_LO={None | lower}
NONE_RD={None | round(2)}
MIN_EMPTY={min([]) == None}
MAX_EMPTY={max([]) == None}
"#,
        None,
    );
    assert!(text.contains("R1=3.14"), "{text}");
    assert!(text.contains("R2=3.14"), "{text}");
    assert!(text.contains("SUB=10,00\u{a0}€!"), "{text}");
    assert!(text.contains("COND=10,00\u{a0}€"), "{text}");
    assert!(text.contains("RNG=0,2,4"), "{text}");
    assert!(text.contains("SRT=3,2,1"), "{text}");
    assert!(text.contains("SUM=16"), "{text}");
    assert!(text.contains("JOIN_EMPTY="), "{text}");
    assert!(!text.contains("JOIN_EMPTY=none"), "{text}");
    assert!(!text.contains("JOIN_M=none"), "{text}");
    assert!(text.contains("MOD=4"), "{text}");
    assert!(text.contains("MOD2=\u{2212}4"), "{text}");
    assert!(text.contains("LOG=3"), "{text}");
    assert!(text.contains("ASIN=1.57"), "{text}");
    assert!(text.contains("STRIP=Hallo"), "{text}");
    assert!(text.contains("MIN_EMPTY=true"), "{text}");
    assert!(text.contains("MAX_EMPTY=true"), "{text}");
}

#[test]
fn fstring_no_double_unescape_and_length_field_and_units() {
    let text = render_text(
        r#"---
props:
  room: { length: number }
  txt: string
---
L={room.length}
F={f"X={txt.replace('\n', ' ')}"}
"#,
        Some(r#"{"room": {"length": 42}, "txt": "a\nb"}"#),
    );
    assert!(text.contains("L=42"), "{text}");
    assert!(text.contains("F=X=a b"), "{text}");

    // Unbekannte Zahleneinheiten ablehnen
    assert!(papyros::expr::translate("12px").is_err());
    assert!(papyros::expr::translate("5foo").is_err());
    assert!(papyros::expr::translate("10mm").is_ok());
}

#[test]
fn currency_negative_en_and_date_single_digit_and_prose_fmt() {
    let text = render_text(
        r#"---
lang: en
props:
  d: string
---
NEG={-12.5 | currency("USD")}
DATE={d | date("Date: D.M.YYYY")}
FMT_NEG_DIG={12.345 | num(-1)}
"#,
        Some(r#"{"d": "2026-5-7"}"#),
    );
    assert!(text.contains("NEG=−$12.50"), "{text}");
    assert!(text.contains("DATE=Date: 7.5.2026"), "{text}");
    assert!(text.contains("FMT_NEG_DIG=12"), "{text}");
}

#[test]
fn truthy_empty_content_and_obj_null_required() {
    let text = render_text(
        r#"---
---
{@let empty = []}
{#if empty}YES{:else}NO{/if}
"#,
        None,
    );
    // [] is empty list -> NO; also test empty slot content
    assert!(text.contains("NO"), "{text}");

    // __pp_obj mit null im Pflichtfeld muss fehlschlagen
    let p = Project::from_source(
        r#"---
props:
  user: { name: string }
---
{user.name}
"#,
    );
    let data = parse_json(r#"{"user": {"name": null}}"#).unwrap();
    let opts = Options { data: Some(&data), today: None , ..Default::default() };
    assert!(p.extract_text(&opts).is_err(), "null in required object field should fail");
}

#[test]
fn len_val_rem_vw_vh_and_raw_number() {
    let text = render_text(
        r#"---
---
<comp style="margin-top: {10}; padding-left: {'1.5rem'}; width: {'50vw'}">OK</comp>
"#,
        None,
    );
    assert!(text.contains("OK"), "{text}");
}
