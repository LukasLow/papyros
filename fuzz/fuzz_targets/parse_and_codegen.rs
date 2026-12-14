//! Frontmatter + body parser and code generator must never panic on any `.ppr` input.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let project = papyros::Project::from_source(src);
        let _ = project.typst_source(&papyros::Options::safe());
    }
});
