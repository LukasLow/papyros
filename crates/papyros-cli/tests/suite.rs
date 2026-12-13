//! Alle Integrationstests dieser Crate in **einem** Binary (schnelleres Linken).
//! Neue Testdatei ⇒ hier eintragen (autotests ist aus). Schnell: `cargo soft`, vollständig: `cargo slow`.

#[path = "cli-check-extras.rs"]
mod cli_check_extras;
#[path = "cli-grundbefehle.rs"]
mod cli_grundbefehle;
#[path = "cli-out-time-pack.rs"]
mod cli_out_time_pack;
#[path = "empty-jsonl.rs"]
mod empty_jsonl;
#[path = "watch-status.rs"]
mod watch_status;
#[path = "watch_files.rs"]
mod watch_files;
#[path = "cli-tooling.rs"]
mod cli_tooling;
