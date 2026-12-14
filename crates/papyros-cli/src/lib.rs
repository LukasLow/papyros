//! `papyros` – Bibliothek der Kommandozeile. Eine Datei pro Concern:
//!
//! - `args-<befehl>.rs`: alles zu `papyros <befehl>` (Argumente, Ausführung, Helfer),
//! - `compile-flags.rs`: die gemeinsamen Flags von `build` und `check`,
//! - `input.rs`, `clock.rs`, `term.rs`, `static-files.rs`: gemeinsame Bausteine.
//!
//! Statische Inhalte liegen als Dateien unter `static/` (Skill-Texte, Init-Vorlagen).

#[path = "args-build.rs"]
pub mod args_build;
#[path = "args-check.rs"]
pub mod args_check;
#[path = "args-fmt.rs"]
pub mod args_fmt;
#[path = "args-init.rs"]
pub mod args_init;
#[path = "args-lsp.rs"]
pub mod args_lsp;
#[path = "args-pack.rs"]
pub mod args_pack;
#[path = "args-schema.rs"]
pub mod args_schema;
#[path = "args-skill.rs"]
pub mod args_skill;
#[path = "args-std.rs"]
pub mod args_std;
#[path = "args-watch.rs"]
pub mod args_watch;
pub mod clock;
#[path = "compile-flags.rs"]
pub mod compile_flags;
pub mod input;
#[path = "static-files.rs"]
pub mod static_files;
pub mod term;
