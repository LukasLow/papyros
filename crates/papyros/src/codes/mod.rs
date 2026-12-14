//! Native vector code generators (QR-Code; extensible to Barcode & Matrixcode)
//! served dynamically through `MemoryWorld::file()` under `/__pp_code/<kind>/<hex>.svg`.

pub mod barcode;
pub mod gs1;
pub mod invoice;
pub mod matrix;
pub mod payloads;
mod pdf417_table;
pub mod qr;
pub mod zugferd;

use crate::Json;
use crate::value::named_color;

/// Dispatch `/__pp_code/<subpath>` virtual SVG/text/XML asset requests.
pub fn render_virtual_code(subpath: &str) -> Result<Vec<u8>, String> {
    let Some((kind, file)) = subpath.split_once('/') else {
        return Err(format!("invalid code asset path `{subpath}`"));
    };
    let hex = file
        .strip_suffix(".svg")
        .or_else(|| file.strip_suffix(".txt"))
        .or_else(|| file.strip_suffix(".xml"))
        .or_else(|| file.strip_suffix(".json"))
        .unwrap_or(file);
    let raw = decode_hex(hex)?;
    let json_str = std::str::from_utf8(&raw).map_err(|_| "invalid UTF-8 in code parameters".to_string())?;
    let val = akku::json::parse(json_str).map_err(|e| format!("invalid code JSON parameters: {e}"))?;
    let obj = val.as_object().ok_or_else(|| "code parameters must be a JSON object".to_string())?;
    render_code_from_json(kind, obj).map(String::into_bytes)
}

/// Render one code (`qr`, `barcode`, `barcode-hri`, `matrix`, `zugferd`, `invoice-totals`) from its JSON parameters.
pub fn render_code_from_json(kind: &str, obj: &akku::json::Object) -> Result<String, String> {
    match kind {
        "qr" => render_qr_from_json(obj),
        "barcode" => render_barcode_from_json(obj),
        "barcode-hri" => render_barcode_hri_from_json(obj),
        "matrix" => render_matrix_from_json(obj),
        "zugferd" => zugferd::render_xml_from_json(obj),
        "invoice-totals" => invoice::totals_json(obj),
        other => Err(format!("unknown code generator `{other}`")),
    }
}

fn render_matrix_from_json(obj: &akku::json::Object) -> Result<String, String> {
    let value = obj
        .get("value")
        .and_then(Json::as_str)
        .ok_or_else(|| "matrix code requires `value`".to_string())?;
    let format = match obj.get("format").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(f) => matrix::MatrixFormat::parse(f)?,
        None => matrix::MatrixFormat::DataMatrix,
    };
    let color = match obj.get("color").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, false)?,
        _ => "#000000".into(),
    };
    let background = match obj.get("background").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, true)?,
        _ => "#ffffff".into(),
    };
    let quiet_zone = json_num(obj.get("quiet_zone")).map(|n| n.clamp(0.0, 16.0) as usize).unwrap_or(2);
    let ecc = json_num(obj.get("ecc")).map(|n| n.max(0.0) as usize);
    let cols = json_num(obj.get("cols")).map(|n| n.max(1.0) as usize);
    let row_height = json_num(obj.get("row_height")).unwrap_or(3.0);
    let gs1 = obj.get("gs1").and_then(Json::as_bool).unwrap_or(false);
    let shape = matrix::DmShape::parse(obj.get("shape").and_then(Json::as_str).unwrap_or(""))?;
    let opts = matrix::MatrixOptions {
        shape,
        format,
        color,
        background,
        quiet_zone,
        ecc,
        cols,
        row_height,
        gs1,
    };
    matrix::render_svg(value, &opts)
}

fn render_barcode_from_json(obj: &akku::json::Object) -> Result<String, String> {
    let value = obj
        .get("value")
        .and_then(Json::as_str)
        .ok_or_else(|| "barcode requires `value`".to_string())?;
    let format = match obj.get("format").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(f) => barcode::BarcodeFormat::parse(f)?,
        None => barcode::BarcodeFormat::Code128,
    };
    let color = match obj.get("color").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, false)?,
        _ => "#000000".into(),
    };
    let background = match obj.get("background").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, true)?,
        _ => "#ffffff".into(),
    };
    let quiet_zone = json_num(obj.get("quiet_zone")).map(|n| n.clamp(0.0, 40.0) as usize).unwrap_or(10);
    let bar_height = json_num(obj.get("bar_height")).unwrap_or(40.0);
    let check_digit = obj.get("check_digit").and_then(Json::as_bool).unwrap_or(false);
    let guard_drop = obj.get("guard_drop").and_then(Json::as_bool).unwrap_or(true);
    let opts = barcode::BarcodeOptions {
        format,
        color,
        background,
        quiet_zone,
        bar_height,
        check_digit,
        guard_drop,
        full_ascii: obj.get("full_ascii").and_then(Json::as_bool).unwrap_or(false),
        addon: obj.get("addon").and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_string),
    };
    barcode::render_svg(value, &opts)
}

fn render_barcode_hri_from_json(obj: &akku::json::Object) -> Result<String, String> {
    let value = obj
        .get("value")
        .and_then(Json::as_str)
        .ok_or_else(|| "barcode requires `value`".to_string())?;
    let format = match obj.get("format").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(f) => barcode::BarcodeFormat::parse(f)?,
        None => barcode::BarcodeFormat::Code128,
    };
    let opts = barcode::BarcodeOptions {
        format,
        check_digit: obj.get("check_digit").and_then(Json::as_bool).unwrap_or(false),
        full_ascii: obj.get("full_ascii").and_then(Json::as_bool).unwrap_or(false),
        addon: obj.get("addon").and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_string),
        ..Default::default()
    };
    Ok(barcode::encode(value, &opts)?.hri)
}

fn render_qr_from_json(obj: &akku::json::Object) -> Result<String, String> {
    // EPC069-12 (GiroCode) declares its character set inside the payload; banking apps expect no ECI.
    let is_epc = matches!(obj.get("payload"), Some(Json::Object(p))
        if matches!(p.get("type").and_then(Json::as_str), Some("girocode" | "epc" | "sepa")));
    let eci = !is_epc && obj.get("eci").and_then(Json::as_bool).unwrap_or(true);
    let value = if let Some(Json::Object(p)) = obj.get("payload") {
        payloads::build_payload(p)?
    } else {
        let s = obj
            .get("value")
            .and_then(Json::as_str)
            .ok_or_else(|| "QR code requires `value`".to_string())?;
        if s.is_empty() {
            return Err("QR code `value` must not be empty".into());
        }
        s.to_string()
    };

    let has_logo = obj.get("has_logo").and_then(Json::as_bool).unwrap_or(false);
    let ecc = match obj.get("ecc").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(e) => qr::Ecc::parse(e)?,
        None => if has_logo { qr::Ecc::High } else { qr::Ecc::Medium },
    };
    if is_epc {
        // EPC069-12 §3: error correction level M, version ≤ 13 (ensured by the 331-byte limit)
        if has_logo {
            return Err("GiroCode (EPC069-12) requires error correction level M; a centre logo is not allowed".into());
        }
        if ecc != qr::Ecc::Medium {
            return Err("GiroCode (EPC069-12) requires error correction level M".into());
        }
    }

    let color = match obj.get("color").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, false)?,
        _ => "#000000".into(),
    };
    let background = match obj.get("background").and_then(Json::as_str) {
        Some(c) if !c.is_empty() => validate_svg_color(c, true)?,
        _ => "#ffffff".into(),
    };
    let mut gradient = vec![];
    if let Some(Json::Array(arr)) = obj.get("gradient") {
        for item in arr {
            let Some(s) = item.as_str() else {
                return Err("QR `gradient` entries must be color strings".into());
            };
            gradient.push(validate_svg_color(s, false)?);
        }
        if gradient.len() == 1 {
            return Err("QR `gradient` requires at least 2 colors".into());
        }
    }
    let gradient_angle = json_num(obj.get("gradient_angle")).unwrap_or(45.0);
    let eye_color = match obj.get("eye_color").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(c) => Some(validate_svg_color(c, false)?),
        None => None,
    };
    let eye_dot_color = match obj.get("eye_dot_color").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(c) => Some(validate_svg_color(c, false)?),
        None => None,
    };
    let shape = match obj.get("shape").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(s) => qr::ModuleShape::parse(s)?,
        None => qr::ModuleShape::Square,
    };
    let eye_style = match obj.get("eye_style").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(s) => qr::EyeStyle::parse(s)?,
        None => qr::EyeStyle::Square,
    };
    let quiet_zone = json_num(obj.get("quiet_zone")).map(|n| n.clamp(0.0, 16.0) as usize).unwrap_or(4);
    let logo_size = json_num(obj.get("logo_size")).unwrap_or(0.22);
    let logo_padding = json_num(obj.get("logo_padding")).unwrap_or(1.0);
    let logo_bg = match obj.get("logo_bg").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(c) => Some(validate_svg_color(c, true)?),
        None => None,
    };
    let logo_shape = match obj.get("logo_shape").and_then(Json::as_str).filter(|s| !s.is_empty()) {
        Some(s) => qr::LogoShape::parse(s)?,
        None => qr::LogoShape::Rounded,
    };

    let opts = qr::QrRenderOptions {
        ecc,
        quiet_zone,
        color,
        background,
        gradient,
        gradient_angle,
        eye_color,
        eye_dot_color,
        shape,
        eye_style,
        has_logo,
        logo_size,
        logo_padding,
        logo_bg,
        logo_shape,
        eci,
    };
    qr::render_svg(&value, &opts)
}

fn json_num(v: Option<&Json>) -> Option<f64> {
    match v {
        Some(Json::Number(n)) => Some(n.as_f64()),
        Some(Json::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Validate a color string for safe emission inside SVG attributes (prevents SVG injection).
pub(crate) fn validate_svg_color(raw: &str, allow_transparent: bool) -> Result<String, String> {
    let s = raw.trim();
    if allow_transparent && (s.eq_ignore_ascii_case("transparent") || s.eq_ignore_ascii_case("none")) {
        return Ok("transparent".into());
    }
    if s.eq_ignore_ascii_case("currentcolor") {
        return Ok("currentColor".into());
    }
    if let Some(hex) = s.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(s.to_string());
        }
        return Err(format!("invalid hex color `{s}`"));
    }
    if let Some(hex) = named_color(&s.to_ascii_lowercase()) {
        return Ok(hex.to_string());
    }
    Err(format!("invalid QR color `{s}` (use hex like `#1d4e89`, named color, or `var(--token)`)"))
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    let b = hex.as_bytes();
    if b.len() % 2 != 0 {
        return Err("invalid hex code asset path".into());
    }
    let val = |c: u8| -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err("invalid hex character in code asset path".into()),
        }
    };
    let mut out = Vec::with_capacity(b.len() / 2);
    for chunk in b.chunks_exact(2) {
        out.push((val(chunk[0])? << 4) | val(chunk[1])?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_color_validation_blocks_injection() {
        assert_eq!(validate_svg_color("#1d4e89", false).unwrap(), "#1d4e89");
        assert_eq!(validate_svg_color("navy", false).unwrap(), "#000080");
        assert_eq!(validate_svg_color("transparent", true).unwrap(), "transparent");
        assert!(validate_svg_color("transparent", false).is_err());
        assert!(validate_svg_color("\"/><script>alert(1)</script>", false).is_err());
    }
}
