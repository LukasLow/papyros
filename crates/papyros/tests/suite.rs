//! Alle Integrationstests dieser Crate in **einem** Binary (schnelleres Linken).
//! Neue Testdatei ⇒ hier eintragen (autotests ist aus). Schnell: `cargo soft`, vollständig: `cargo slow`.

#[path = "codegen_boxed_props.rs"]
mod codegen_boxed_props;
#[path = "codegen-classes-inline.rs"]
mod codegen_classes_inline;
#[path = "codegen-include-bib.rs"]
mod codegen_include_bib;
#[path = "codegen-layout.rs"]
mod codegen_layout;
#[path = "codegen-misc.rs"]
mod codegen_misc;
#[path = "codegen_modules.rs"]
mod codegen_modules;
#[path = "codegen-props.rs"]
mod codegen_props;
#[path = "compiled_document.rs"]
mod compiled_document;
#[path = "compiler-components.rs"]
mod compiler_components;
#[path = "css-details.rs"]
mod css_details;
#[path = "css-std-prefix-vars.rs"]
mod css_std_prefix_vars;
#[path = "css-security.rs"]
mod css_security;
#[path = "e2e-typst.rs"]
mod e2e_typst;
#[path = "examples.rs"]
mod examples;
#[path = "expr_prelude.rs"]
mod expr_prelude;
#[path = "fold_marks.rs"]
mod fold_marks;
#[path = "frontmatter.rs"]
mod frontmatter;
#[path = "lib-prepare-world.rs"]
mod lib_prepare_world;
#[path = "markdown-gfm.rs"]
mod markdown_gfm;
#[path = "paths_slots.rs"]
mod paths_slots;
#[path = "parse-attrs.rs"]
mod parse_attrs;
#[path = "parse-tags-scanner.rs"]
mod parse_tags_scanner;
#[path = "render.rs"]
mod render;
#[path = "snapshots.rs"]
mod snapshots;
#[path = "std-comp.rs"]
mod std_comp;
#[path = "std-invoice-theme.rs"]
mod std_invoice_theme;
#[path = "todo-fixes.rs"]
mod todo_fixes;
#[path = "value-parsers.rs"]
mod value_parsers;
#[path = "vscode_grammar.rs"]
mod vscode_grammar;
#[path = "zip_limits.rs"]
mod zip_limits;
#[path = "zugferd_attach.rs"]
mod zugferd_attach;
#[path = "codes_barcode_matrix.rs"]
mod codes_barcode_matrix;
#[path = "pdf_standards.rs"]
mod pdf_standards;
#[path = "qr_codes.rs"]
mod qr_codes;
#[path = "security.rs"]
mod security;
#[path = "feedback-0-0-2.rs"]
mod feedback_0_0_2;
#[path = "release-0-0-4.rs"]
mod release_0_0_4;
