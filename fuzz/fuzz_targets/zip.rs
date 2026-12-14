//! `.papyros` archive loader (zip bombs, path traversal, broken archives).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(project) = papyros::Project::from_zip(data) {
        for name in project.files().keys() {
            assert!(!name.starts_with('/') && !name.split('/').any(|s| s == ".."), "unsafe path {name}");
        }
    }
});
