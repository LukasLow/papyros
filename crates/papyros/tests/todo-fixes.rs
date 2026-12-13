//! Lücken aus todo.md: Text-Extraktion, `today` ohne Options, `null` in Pflichtfeldern.

use papyros::{Options, Project, parse_json};

fn text(src: &str, json: Option<&str>, today: Option<(i32, u8, u8)>) -> String {
    let p = Project::from_source(src);
    let data = json.map(|j| parse_json(j).unwrap());
    let opts = Options { data: data.as_ref(), today, ..Default::default() };
    p.extract_text(&opts).unwrap().join("\n")
}

#[test]
fn text_extraktion_haelt_werte_am_gleichheitszeichen() {
    // Boolesche Werte und `content` (Seitenzähler) sind eigene Textläufe und dürfen
    // nicht durch ein zusätzliches Leerzeichen vom vorangehenden Text getrennt werden.
    let t = text("---\n---\nA={1 < 2}\nB={page}\nC={\"x\"}\n", None, Some((2026, 5, 7)));
    assert!(t.contains("A=true"), "{t}");
    assert!(t.contains("B=1"), "{t}");
    assert!(t.contains("C=x"), "{t}");
}

#[test]
fn today_ist_auch_ohne_options_definiert() {
    let p = Project::from_source("---\n---\nT={str(today)}\nOK\n");
    let text = p
        .extract_text(&Options::default())
        .expect("`today` muss auch ohne Options.today definiert sein")
        .join("\n");
    assert!(text.contains("T="), "{text}");
    assert!(text.contains("OK"), "{text}");
}

#[test]
fn and_und_or_werten_kurz_aus() {
    // `[]` ist falsy → das rechte Argument darf nicht ausgewertet werden
    // (`feld` gibt es auf einer Liste nicht).
    let p = Project::from_source("---\n---\n{@let leer = []}\nX={leer and leer.feld}\n");
    let rendered = p.extract_text(&Options::default()).expect("`and` muss kurzschließen").join("\n");
    assert!(rendered.contains("X="), "{rendered}");
    assert_eq!(text("---\n---\nY={[] or \"a\"}\nZ={0 or 5}\n", None, None), "Y=a Z=5");
}

#[test]
fn acos_und_atan_liefern_float() {
    let t = text("---\n---\nA={round(acos(0), 2)}\nB={round(atan(1), 2)}\n", None, None);
    assert!(t.contains("A=1.57"), "{t}");
    assert!(t.contains("B=0.79"), "{t}");
}

#[test]
fn null_im_pflichtfeld_objekt_prop_ist_fehler() {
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
    let err = p.extract_text(&opts).expect_err("null im Pflichtfeld muss ein Fehler sein");
    assert!(err.iter().any(|d| d.message.contains("name")), "{err:?}");
}

#[test]
fn null_im_optionalen_feld_bleibt_none() {
    let t = text(
        r#"---
props:
  user: { name: string? }
---
X={user.name == None}
"#,
        Some(r#"{"user": {"name": null}}"#),
        None,
    );
    assert!(t.contains("X=true"), "{t}");
}

#[test]
fn pp_obj_lehnt_none_im_pflichtfeld_ab() {
    // Prelude-Funktion direkt: `none` in einem Pflichtfeld muss abbrechen.
    let p = Project::from_source(
        "---\n---\nP={__pp_obj({\"name\": None}, (:), (\"name\",), \"user\")}\n",
    );
    assert!(p.extract_text(&Options::default()).is_err(), "`__pp_obj` muss `none` bei Pflichtfeldern ablehnen");
}

#[test]
fn content_prop_in_attribut_interpoliert() {
    // `content` (Seitenzähler) in einem interpolierten Attribut darf nicht abstürzen.
    let t = text(
        "---\nuse: std/comp/callout\n---\n<callout title=\"Info: {page}\" tone=\"info\">x</callout>\n",
        None,
        Some((2026, 5, 7)),
    );
    assert!(t.contains("Info: 1"), "{t}");
}

#[test]
fn today_ist_ohne_datum_none() {
    let t = text("---\n---\n{#if today == None}KEIN{/if}\n", None, None);
    assert!(t.contains("KEIN"), "{t}");
}

#[test]
fn filter_in_list_comprehension_und_argumenten() {
    let t = text(
        "---\nlang: de\n---\n{@let xs = [1, 2]}\nA={[x | num(0) for x in xs] | join(\"/\")}\nB={len([x | upper for x in [\"a\", \"b\"]])}\nC={sum([x | round(0) for x in xs], 10)}\n",
        None,
        None,
    );
    assert!(t.contains("A=1/2"), "{t}");
    assert!(t.contains("B=2"), "{t}");
    assert!(t.contains("C=13"), "{t}");
}
