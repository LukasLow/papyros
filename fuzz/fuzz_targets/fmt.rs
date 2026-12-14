//! Formatter: never panics and is idempotent.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let once = papyros::fmt::format_source(src);
        let twice = papyros::fmt::format_source(&once);
        assert_eq!(once, twice, "formatter is not idempotent");
        let _ = papyros::fmt::format_css(src);
    }
});
