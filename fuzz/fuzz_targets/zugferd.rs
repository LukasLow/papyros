//! ZUGFeRD / XRechnung XML generator with arbitrary invoice JSON.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let Ok(json) = papyros::parse_json(text) else { return };
    if let Ok(xml) = papyros::zugferd_xml(&json) {
        assert!(xml.starts_with("<?xml"));
    }
});
