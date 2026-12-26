//! Alle Integrationstests dieser Crate in **einem** Binary (schnelleres Linken).
//! Neue Testdatei ⇒ hier eintragen (autotests ist aus). Schnell: `cargo soft`, vollständig: `cargo slow`.

#[cfg(unix)]
#[path = "build-script.rs"]
mod build_script;
#[path = "wasm-native-api.rs"]
mod wasm_native_api;
#[path = "wasm-validation.rs"]
mod wasm_validation;
