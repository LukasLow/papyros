//! Full compile under the strict sandbox: no panics, and limits (pages, loops,
//! repetition) must stop runaway documents.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() > 4096 {
        return;
    }
    if let Ok(src) = std::str::from_utf8(data) {
        let project = papyros::Project::from_source(src);
        let opts = papyros::Options::strict().with_today((2026, 1, 1));
        let _ = project.check(&opts);
    }
});
