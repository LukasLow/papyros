//! Regressionstests für Papyros 0.0.4:
//! - Transparenter Seitenhintergrund (`@page { background: transparent; }` / PDF & SVG Overlay / PDF/A-1b / Kaskade)
//! - Leerer `display: flex`-Container mit `justify-content`
//! - Dynamisches `class={expr}` mit mehrfach gleichem Layout & Kaskadenreihenfolge
//! - `cmyk(c, m, y, k)` ohne `%` in `css::color()` und `css::color_hex()`
//! - Formatter (`fmt::format_source`) erhält verschachtelte Markdown-Listen in Blöcken

use papyros::{Options, PdfStandard, Project, css, fmt, parse_json};

#[test]
fn transparent_page_background_svg_and_pdf_a1b() {
    let default_doc = Project::from_source("<style>@page { size: a4; }</style>\n# Overlay");
    let default_svg = default_doc.render_svg(&Options::strict()).expect("default SVG");
    assert!(
        default_svg.pages[0].contains("fill=\"#ffffff\""),
        "default page should emit white SVG background"
    );

    // Transparent via keyword (case-insensitive), `none`, `rgba(..., 0)`, `#rrggbb00`, and dynamic prop.
    for decl in [
        "background: transparent;",
        "background: Transparent;",
        "background: NONE;",
        "background: rgba(255, 255, 255, 0);",
        "background: #ffffff00;",
    ] {
        let src = format!(
            "---\nuse:\n  - std/paper/a4\n---\n<style>@page {{ {decl} }}</style>\n<A4>\n# Overlay\n</A4>\n"
        );
        let p = Project::from_source(&src);
        let svg = p.render_svg(&Options::strict()).expect(decl);
        assert!(
            svg.source.contains("fill: none"),
            "expected `fill: none` in generated Typst for `{decl}`, got:\n{}",
            svg.source
        );
        assert!(
            !svg.pages[0].contains("fill=\"#ffffff\""),
            "transparent page `{decl}` must not emit white SVG background"
        );

        // Must remain valid PDF/A-1b (no ExtGState transparency rectangle emitted).
        let opts = Options::strict().with_today((2026, 12, 26)).with_pdf_standard(PdfStandard::A1b);
        let pdf = p.render(&opts).expect("transparent page must compile as PDF/A-1b").pdf;
        assert!(pdf.starts_with(b"%PDF-"));
    }

    // Dynamic page background prop `"transparent"`.
    let dyn_src = "---\nprops:\n  bg: string = \"transparent\"\n---\n<style>@page { size: a4; background: {bg}; }</style>\n# Dynamic\n";
    let dyn_svg = Project::from_source(dyn_src).render_svg(&Options::strict()).expect("dynamic transparent SVG");
    assert!(
        !dyn_svg.pages[0].contains("fill=\"#ffffff\""),
        "dynamic transparent page must not emit white SVG background"
    );
}

#[test]
fn page_background_image_none_and_transparent_override_cascade() {
    // Minimal 1x1 PNG in memory
    let png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
        0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
        0x42, 0x60, 0x82,
    ];

    // 1. `@page { background: transparent; }` resets an earlier `@page { background-image: url(...); }`
    let doc1 = "<style>\n@page { size: a4; background-image: url(bg.png); }\n@page { background: transparent; }\n</style>\n# Overlay\n";
    let p = Project::from_files([
        ("+document.ppr".into(), doc1.as_bytes().to_vec()),
        ("bg.png".into(), png.to_vec()),
    ])
    .expect("project 1");
    let svg = p.render_svg(&Options::strict()).expect("background: transparent overrides background-image");
    assert!(!svg.source.contains("std.image(\"/bg.png\""), "background image should be cleared:\n{}", svg.source);
    assert!(svg.source.contains("fill: none"), "fill: none expected:\n{}", svg.source);
    assert!(!svg.pages[0].contains("fill=\"#ffffff\""));

    // 2. `background-image: none;` clears only the image and preserves `background-color`
    let doc2 = "<style>\n@page { size: a4; background-color: #ffeecc; background-image: url(bg.png); }\n@page { background-image: none; }\n</style>\n# Colored\n";
    let p2 = Project::from_files([
        ("+document.ppr".into(), doc2.as_bytes().to_vec()),
        ("bg.png".into(), png.to_vec()),
    ])
    .expect("project 2");
    let svg2 = p2.render_svg(&Options::strict()).expect("background-image: none preserves background-color");
    assert!(!svg2.source.contains("std.image(\"/bg.png\""), "background image should be cleared:\n{}", svg2.source);
    assert!(svg2.source.contains("#ffeecc"), "background-color should be preserved:\n{}", svg2.source);
}

#[test]
fn empty_flex_container_with_justify_content_renders_without_crash() {
    for justify in ["flex-end", "center", "space-between", "space-around", "space-evenly"] {
        let src = format!(
            "<style>.row {{ display: flex; justify-content: {justify}; gap: 4mm; }}</style>\n\
             <comp class=\"row\">{{#each [] as x}}<comp>{{x}}</comp>{{/each}}</comp>\n\
             After\n"
        );
        let text = Project::from_source(&src)
            .extract_text(&Options::strict())
            .unwrap_or_else(|e| panic!("empty flex with justify-content: {justify} failed: {e:?}"));
        assert!(text.join("\n").contains("After"));
    }
}

#[test]
fn dynamic_class_preserves_duplicate_layouts_and_cascade_order() {
    // Two classes sharing `display: none` must both hide the element.
    let src = r#"---
props:
  cls: string = "hide-a"
---
<style>
.hide-a { display: none; }
.hide-b { display: none; }
</style>
<comp class={cls}>HIDDEN</comp>
VISIBLE
"#;
    let p = Project::from_source(src);
    for cls in ["hide-a", "hide-b"] {
        let data = parse_json(&format!(r#"{{"cls":"{cls}"}}"#)).unwrap();
        let opts = Options::strict().with_data(&data);
        let text = p.extract_text(&opts).expect("render").join("\n");
        assert!(!text.contains("HIDDEN"), "class `{cls}` should hide element, got: {text}");
        assert!(text.contains("VISIBLE"));
    }

    // Interleaved cascade: `.a { display: none } .b { display: block } .c { display: none }`
    let cascade_src = r#"---
props:
  cls: string = "a b"
---
<style>
.a { display: none; }
.b { display: block; }
.c { display: none; }
</style>
<comp class={cls}>ITEM</comp>
ALWAYS
"#;
    let pc = Project::from_source(cascade_src);
    // `a b` -> `.b` comes after `.a` so ITEM must be visible.
    let d_ab = parse_json(r#"{"cls":"a b"}"#).unwrap();
    let t_ab = pc.extract_text(&Options::strict().with_data(&d_ab)).expect("a b").join("\n");
    assert!(t_ab.contains("ITEM"), "`.b` should override `.a`: {t_ab}");
    // `b c` -> `.c` comes after `.b` so ITEM must be hidden.
    let d_bc = parse_json(r#"{"cls":"b c"}"#).unwrap();
    let t_bc = pc.extract_text(&Options::strict().with_data(&d_bc)).expect("b c").join("\n");
    assert!(!t_bc.contains("ITEM"), "`.c` should override `.b`: {t_bc}");
    // `a` alone -> hidden.
    let d_a = parse_json(r#"{"cls":"a"}"#).unwrap();
    let t_a = pc.extract_text(&Options::strict().with_data(&d_a)).expect("a").join("\n");
    assert!(!t_a.contains("ITEM"), "`.a` should hide element: {t_a}");
}

#[test]
fn cmyk_without_percent_compiles_and_converts_to_hex() {
    assert_eq!(css::color("cmyk(0, 0.8, 1, 0)").as_deref(), Ok("std.cmyk(0%, 80%, 100%, 0%)"));
    assert_eq!(css::color("cmyk(0%, 80%, 100%, 0%)").as_deref(), Ok("std.cmyk(0%, 80%, 100%, 0%)"));
    assert_eq!(css::color_hex("cmyk(0, 1, 1, 0)").as_deref(), Some("#ff0000"));
    assert_eq!(css::color_hex("cmyk(0%, 100%, 100%, 0%)").as_deref(), Some("#ff0000"));
    assert_eq!(css::color_hex("cmyk(1, 0, 0, 0)").as_deref(), Some("#00ffff"));
    assert_eq!(css::color_hex("cmyk(0, 0, 0, 1)").as_deref(), Some("#000000"));

    let src = "<style>p { color: cmyk(0, 0.8, 1, 0); }</style>\nCMYK Test\n";
    let pdf = Project::from_source(src).render(&Options::strict()).expect("cmyk without % must render").pdf;
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn formatter_preserves_nested_markdown_lists_in_blocks() {
    let input = "<A4>\n  - Oberpunkt\n    - Unterpunkt\n      - Ebene 3\n  - Zweiter Punkt\n</A4>\n";
    let once = fmt::format_source(input);
    assert_eq!(once, input, "nested list indentation inside <A4> must be preserved");
    assert_eq!(fmt::format_source(&once), once, "formatting must be idempotent");

    // Unindented list inside block gets normalized while keeping relative sub-indentation.
    let unindented = "<A4>\n- Oberpunkt\n  - Unterpunkt\n    1. Nummeriert\n</A4>\n";
    let expected = "<A4>\n  - Oberpunkt\n    - Unterpunkt\n      1. Nummeriert\n</A4>\n";
    let formatted = fmt::format_source(unindented);
    assert_eq!(formatted, expected);
    assert_eq!(fmt::format_source(&formatted), formatted);
}
