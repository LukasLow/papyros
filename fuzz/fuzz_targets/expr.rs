//! Python-style expression translator.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = papyros::expr::translate(src);
        let _ = papyros::expr::translate_lang(src, "de");
    }
});
