//! Markdown-Edge-Cases und GFM-Durchstreichen (`~~text~~`).

use papyros::{Options, Project};

fn typst(src: &str) -> String {
    Project::from_source(src).typst_source(&Options::default()).expect("Codegen")
}

fn text(src: &str) -> String {
    Project::from_source(src).extract_text(&Options::default()).expect("Render").join("\n")
}

#[test]
fn ueberschrift_mit_schliessendem_rautezeichen() {
    // `# C#` darf nicht zu `C` verstümmelt werden (CommonMark: schließende #-Folge nur nach Leerzeichen).
    let t = typst("# C#\n\n# F#\n");
    // Rauten werden in Typst als Text escaped (`C\\#`), bleiben aber erhalten.
    assert!(t.contains("C") && t.contains("F"), "{t}");
    assert!(!t.contains("[C]"), "{t}");
    assert!(!t.contains("[F]"), "{t}");
    // Echte schließende Rauten werden entfernt, auch zusammen mit einem Label.
    let t = typst("# Titel ## {#kap-1}\n");
    assert!(t.contains("Titel"), "{t}");
    assert!(!t.contains("Titel ##"), "{t}");
    assert!(!t.contains("Titel #"), "{t}");
    let rendered = text("# C#\n");
    assert!(rendered.contains("C#"), "{rendered}");
}

#[test]
fn tabelle_ignoriert_pipes_in_formel_und_code() {
    let t = typst("| Formel | Code |\n|---|---|\n| $|x|$ | ``a|b`` |\n");
    // Zwei Spalten: die Pipes in `$|x|$` und ``a|b`` trennen keine Zellen.
    assert!(t.contains("columns: 2"), "{t}");
    assert!(t.contains("$|x|$"), "{t}");
    assert!(t.contains("a|b"), "{t}");
}

#[test]
fn fussnote_unterbricht_absatz() {
    let t = typst("Text mit Fußnote[^1].\n[^1]: Die Fußnote.\n");
    // Die Definition darf nicht als Fließtext im Absatz landen, sondern wird aufgelöst.
    assert!(t.contains("Die Fußnote."), "{t}");
    assert!(!t.contains("[^1]:"), "{t}");
    assert!(!t.contains("[^1]"), "{t}");
}

#[test]
fn fett_kursiv_kombiniert() {
    let t = typst("***fett und kursiv*** und **nur fett** und *nur kursiv*.\n");
    assert!(t.contains("#std.strong[#std.emph["), "{t}");
    assert!(t.contains("#std.strong[nur fett]"), "{t}");
    assert!(t.contains("#std.emph[nur kursiv]"), "{t}");
    // Die Kombination darf keine Sternchen übriglassen (der Codegen schließt mit `];`).
    assert!(!t.contains("fett und kursiv*"), "{t}");
}

#[test]
fn inline_display_math() {
    let t = typst("Inline $$x^2$$ und noch $a$ hier.\n");
    // `$$…$$` im Absatz wird als Formel erkannt, nicht als wörtliches `$$`.
    assert!(t.contains("$x^2$"), "{t}");
    assert!(!t.contains("$$"), "{t}");
}

#[test]
fn gfm_durchstreichen() {
    // Wie die übrigen Textauszeichnungen wird `~~…~~` als Content-Block ausgegeben.
    let t = typst("Ein ~~durchgestrichener~~ Text.\n");
    assert!(t.contains("#std.strike[durchgestrichener];"), "{t}");
    // Ein einzelnes Tilde bleibt Text.
    let t = typst("Ein ~normales~ Zeichen.\n");
    assert!(!t.contains("#std.strike"), "{t}");
    assert!(t.contains("normales"), "{t}");
}
