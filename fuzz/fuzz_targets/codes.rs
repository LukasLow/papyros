//! QR / barcode / matrix code generators with arbitrary JSON parameters.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&kind, rest)) = data.split_first() else { return };
    let Ok(text) = std::str::from_utf8(rest) else { return };
    let Ok(json) = papyros::parse_json(text) else { return };
    let kind = ["qr", "barcode", "matrix"][kind as usize % 3];
    let _ = papyros::code_svg(kind, &json);
});
