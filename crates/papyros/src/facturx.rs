//! Factur-X / ZUGFeRD XMP metadata for PDF/A-3 e-invoices.
//!
//! ZUGFeRD 2.3 / Factur-X 1.07 require the PDF's XMP packet to name the embedded invoice
//! (`fx:DocumentType`, `fx:DocumentFileName`, `fx:Version`, `fx:ConformanceLevel`) and to
//! declare that custom namespace in a PDF/A extension schema. Typst/krilla have no hook to
//! extend the XMP packet, so we append a standard PDF **incremental update** that replaces the
//! catalog's `/Metadata` stream with an extended copy. Everything else in the file stays
//! byte-identical, the update keeps the original `/ID`, and PDF/A allows incremental updates.

use crate::codes::zugferd::ZugferdProfile;

pub const FX_NS: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";

/// Embedded e-invoice found in a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EInvoice {
    pub profile: ZugferdProfile,
    pub file_name: String,
}

/// File names under which ZUGFeRD / Factur-X / XRechnung XML is recognised.
pub fn is_einvoice_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    matches!(name.as_str(), "factur-x.xml" | "zugferd-invoice.xml" | "xrechnung.xml")
}

/// Identify the profile from the CII `GuidelineSpecifiedDocumentContextParameter`.
pub fn detect(file_name: &str, xml: &[u8]) -> EInvoice {
    let text = String::from_utf8_lossy(xml);
    let guideline = text.find("GuidelineSpecifiedDocumentContextParameter").and_then(|i| {
        let rest = &text[i..];
        let start = rest.find("ID>")? + 3;
        let end = rest[start..].find('<')? + start;
        Some(rest[start..end].trim().to_string())
    });
    let profile = guideline.as_deref().and_then(ZugferdProfile::from_guideline).unwrap_or(
        if file_name.eq_ignore_ascii_case("xrechnung.xml") { ZugferdProfile::XRechnung } else { ZugferdProfile::En16931 },
    );
    EInvoice { profile, file_name: file_name.rsplit('/').next().unwrap_or(file_name).to_string() }
}

fn fx_schema() -> String {
    let prop = |name: &str, desc: &str| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>{name}</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>{desc}</pdfaProperty:description></rdf:li>"
        )
    };
    format!(
        "<rdf:li rdf:parseType=\"Resource\"><pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema><pdfaSchema:namespaceURI>{FX_NS}</pdfaSchema:namespaceURI><pdfaSchema:prefix>fx</pdfaSchema:prefix><pdfaSchema:property><rdf:Seq>{}{}{}{}</rdf:Seq></pdfaSchema:property></rdf:li>",
        prop("DocumentFileName", "The name of the embedded XML document"),
        prop("DocumentType", "The type of the hybrid document in capital letters, e.g. INVOICE or ORDER"),
        prop("Version", "The actual version of the standard applying to the embedded XML document"),
        prop("ConformanceLevel", "The conformance level of the embedded XML document"),
    )
}

/// Insert the Factur-X properties and their extension schema into an XMP packet.
pub fn extend_xmp(xmp: &str, inv: &EInvoice) -> Result<String, String> {
    if xmp.contains(FX_NS) && xmp.contains("<fx:ConformanceLevel>") {
        return Ok(xmp.to_string());
    }
    let mut out = xmp.to_string();
    let schema = fx_schema();
    if let Some(pos) = out.find("</rdf:Bag></pdfaExtension:schemas>") {
        out.insert_str(pos, &schema);
    } else {
        let close = out.rfind("</rdf:RDF>").ok_or("XMP packet without </rdf:RDF>")?;
        out.insert_str(
            close,
            &format!(
                "<rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\"><pdfaExtension:schemas><rdf:Bag>{schema}</rdf:Bag></pdfaExtension:schemas></rdf:Description>"
            ),
        );
    }
    let close = out.rfind("</rdf:RDF>").ok_or("XMP packet without </rdf:RDF>")?;
    out.insert_str(
        close,
        &format!(
            "<rdf:Description rdf:about=\"\" xmlns:fx=\"{FX_NS}\"><fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>{}</fx:ConformanceLevel></rdf:Description>",
            crate::codes::zugferd::esc_xml(&inv.file_name),
            inv.profile.conformance_level()
        ),
    );
    Ok(out)
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// Value after `key` in a PDF dictionary snippet, up to the next delimiter.
fn dict_ref(dict: &str, key: &str) -> Option<u32> {
    let i = dict.find(key)? + key.len();
    let rest = dict[i..].trim_start();
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Byte range of `<dict>` (with nested `<<>>`) that starts at `start`.
fn dict_at(pdf: &[u8], start: usize) -> Option<&str> {
    let mut depth = 0usize;
    let mut i = start;
    while i + 1 < pdf.len() {
        if pdf[i] == b'<' && pdf[i + 1] == b'<' {
            depth += 1;
            i += 2;
            continue;
        }
        if pdf[i] == b'>' && pdf[i + 1] == b'>' {
            depth = depth.checked_sub(1)?;
            i += 2;
            if depth == 0 {
                return std::str::from_utf8(&pdf[start..i]).ok();
            }
            continue;
        }
        i += 1;
    }
    None
}

/// Offset of object `num` from the classic cross-reference table at `xref`.
fn xref_lookup(pdf: &[u8], xref: usize, num: u32) -> Option<usize> {
    let text = std::str::from_utf8(pdf.get(xref..)?.get(..pdf.len().saturating_sub(xref).min(1 << 22))?).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "xref" {
        return None;
    }
    loop {
        let header = lines.next()?.trim();
        if header.starts_with("trailer") {
            return None;
        }
        let mut it = header.split_whitespace();
        let start: u32 = it.next()?.parse().ok()?;
        let count: u32 = it.next()?.parse().ok()?;
        for i in 0..count {
            let entry = lines.next()?;
            if start + i == num {
                let mut f = entry.split_whitespace();
                let off: usize = f.next()?.parse().ok()?;
                let _gen = f.next()?;
                return (f.next()? == "n").then_some(off);
            }
        }
    }
}

/// Offset of `N 0 obj` (at a line start) – the *last* definition wins, as in a PDF reader.
fn object_offset(pdf: &[u8], num: u32) -> Option<usize> {
    let pat = format!("{num} 0 obj");
    let mut best = None;
    let mut from = 0;
    while let Some(p) = find(pdf, pat.as_bytes(), from) {
        if p == 0 || matches!(pdf[p - 1], b'\n' | b'\r') {
            best = Some(p);
        }
        from = p + 1;
    }
    best
}

/// Append an incremental update that replaces the document's XMP metadata stream with one
/// that carries the Factur-X extension schema and properties.
pub fn add_facturx_xmp(pdf: &[u8], inv: &EInvoice) -> Result<Vec<u8>, String> {
    let trailer_pos = rfind(pdf, b"trailer").ok_or("PDF without classic trailer (cross-reference streams are not supported)")?;
    let trailer = dict_at(pdf, find(pdf, b"<<", trailer_pos).ok_or("malformed trailer")?).ok_or("malformed trailer")?;
    let size = dict_ref(trailer, "/Size").ok_or("trailer without /Size")?;
    let root = dict_ref(trailer, "/Root").ok_or("trailer without /Root")?;
    let info = dict_ref(trailer, "/Info");
    let id = trailer.find("/ID").and_then(|i| {
        let rest = &trailer[i + 3..];
        let s = rest.find('[')?;
        let e = rest.find(']')?;
        Some(rest[s..=e].to_string())
    });
    let sx = rfind(pdf, b"startxref").ok_or("PDF without startxref")?;
    let prev: usize = std::str::from_utf8(&pdf[sx + 9..])
        .ok()
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse().ok())
        .ok_or("unreadable startxref")?;

    let locate = |num: u32| {
        xref_lookup(pdf, prev, num)
            .filter(|&o| pdf.get(o..).is_some_and(|r| r.starts_with(format!("{num} 0 obj").as_bytes())))
            .or_else(|| object_offset(pdf, num))
    };
    let cat_off = locate(root).ok_or("catalog object not found")?;
    let cat = dict_at(pdf, find(pdf, b"<<", cat_off).ok_or("malformed catalog")?).ok_or("malformed catalog")?;
    let meta = dict_ref(cat, "/Metadata").ok_or("catalog without /Metadata (XMP)")?;
    let meta_off = locate(meta).ok_or("metadata object not found")?;
    let s = find(pdf, b"stream", meta_off).ok_or("metadata stream not found")?;
    let mut data_start = s + 6;
    if pdf.get(data_start) == Some(&b'\r') {
        data_start += 1;
    }
    if pdf.get(data_start) == Some(&b'\n') {
        data_start += 1;
    }
    let data_end = find(pdf, b"endstream", data_start).ok_or("metadata stream not terminated")?;
    let mut xmp_end = data_end;
    while xmp_end > data_start && matches!(pdf[xmp_end - 1], b'\n' | b'\r') {
        xmp_end -= 1;
    }
    let xmp = std::str::from_utf8(&pdf[data_start..xmp_end]).map_err(|_| "XMP metadata is not UTF-8 (compressed?)")?;
    if !xmp.contains("<x:xmpmeta") {
        return Err("metadata stream is not an uncompressed XMP packet".into());
    }
    let new_xmp = extend_xmp(xmp, inv)?;

    let mut out = Vec::with_capacity(pdf.len() + new_xmp.len() + 512);
    out.extend_from_slice(pdf);
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let obj_off = out.len();
    out.extend_from_slice(
        format!("{meta} 0 obj\n<</Length {}/Type/Metadata/Subtype/XML>>\nstream\n", new_xmp.len()).as_bytes(),
    );
    out.extend_from_slice(new_xmp.as_bytes());
    out.extend_from_slice(b"\nendstream\nendobj\n");
    let xref_off = out.len();
    let mut tail = format!("xref\n{meta} 1\n{obj_off:010} 00000 n\r\ntrailer\n<</Size {size}/Root {root} 0 R");
    if let Some(i) = info {
        tail.push_str(&format!("/Info {i} 0 R"));
    }
    if let Some(id) = id {
        tail.push_str(&format!("/ID{id}"));
    }
    tail.push_str(&format!("/Prev {prev}>>\nstartxref\n{xref_off}\n%%EOF\n"));
    out.extend_from_slice(tail.as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XMP: &str = "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\"><pdfaid:part>3</pdfaid:part></rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"r\"?>";

    fn mini_pdf() -> Vec<u8> {
        let mut pdf = b"%PDF-1.7\n".to_vec();
        let o1 = pdf.len();
        pdf.extend_from_slice(b"1 0 obj\n<</Type/Catalog/Metadata 2 0 R>>\nendobj\n");
        let o2 = pdf.len();
        pdf.extend_from_slice(format!("2 0 obj\n<</Length {}/Type/Metadata/Subtype/XML>>\nstream\n{XMP}\nendstream\nendobj\n", XMP.len()).as_bytes());
        let x = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 3\n0000000000 65535 f\r\n{o1:010} 00000 n\r\n{o2:010} 00000 n\r\ntrailer\n<</Size 3/Root 1 0 R/ID[(a)(b)]>>\nstartxref\n{x}\n%%EOF").as_bytes(),
        );
        pdf
    }

    #[test]
    fn incremental_update_adds_facturx_xmp() {
        let inv = EInvoice { profile: ZugferdProfile::XRechnung, file_name: "xrechnung.xml".into() };
        let out = add_facturx_xmp(&mini_pdf(), &inv).unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.starts_with("%PDF-1.7\n1 0 obj"), "original bytes must stay untouched");
        assert!(s.contains("<fx:ConformanceLevel>XRECHNUNG</fx:ConformanceLevel>"));
        assert!(s.contains("<fx:DocumentFileName>xrechnung.xml</fx:DocumentFileName>"));
        assert!(s.contains("<pdfaSchema:prefix>fx</pdfaSchema:prefix>"));
        assert!(s.contains("/Prev ") && s.contains("/ID[(a)(b)]"));
        // the new xref entry points at the new object
        let xref = s.rfind("xref\n2 1\n").unwrap();
        let off: usize = s[xref + 9..xref + 19].parse().unwrap();
        assert!(s[off..].starts_with("2 0 obj"));
        let sx = s.rfind("startxref\n").unwrap();
        let x: usize = s[sx + 10..].lines().next().unwrap().parse().unwrap();
        assert_eq!(x, xref);
    }

    #[test]
    fn detects_profile_from_guideline() {
        let xml = b"<ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>urn:factur-x.eu:1p0:basicwl</ram:ID>";
        assert_eq!(detect("factur-x.xml", xml).profile, ZugferdProfile::BasicWl);
        assert_eq!(detect("xrechnung.xml", b"").profile, ZugferdProfile::XRechnung);
        assert!(is_einvoice_name("factur-x.xml") && !is_einvoice_name("notes.xml"));
    }
}
