//! Structured QR payload formatters & validators:
//! EPC-QR / GiroCode (EPC069-12 v002), Wi-Fi, vCard 3.0, Email, Phone, SMS, iCal Event, Geo.

use crate::Json;
use akku::json::Object;

/// Build a standardized QR payload string from a structured JSON object (`"type": "epc" | "wifi" | ...`).
pub fn build_payload(p: &Object) -> Result<String, String> {
    let kind = p
        .get("type")
        .and_then(Json::as_str)
        .ok_or_else(|| "QR payload requires `type`".to_string())?;
    match kind {
        "epc" | "girocode" => build_epc(p),
        "wifi" => build_wifi(p),
        "vcard" => build_vcard(p),
        "email" => build_email(p),
        "phone" => build_phone(p),
        "sms" => build_sms(p),
        "event" => build_event(p),
        "geo" => build_geo(p),
        "link" | "url" => build_link(p),
        other => Err(format!("unknown QR payload type `{other}`")),
    }
}

fn get_str<'a>(p: &'a Object, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn get_num(p: &Object, key: &str) -> Option<f64> {
    match p.get(key) {
        Some(Json::Number(n)) => Some(n.as_f64()),
        Some(Json::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

fn get_bool(p: &Object, key: &str) -> bool {
    p.get(key).and_then(Json::as_bool).unwrap_or(false)
}

fn build_link(p: &Object) -> Result<String, String> {
    let url = get_str(p, "url").ok_or_else(|| "QR link requires `url`".to_string())?;
    if url.contains("://") {
        Ok(url.to_string())
    } else {
        Ok(format!("https://{url}"))
    }
}

/// EPC069-12 v002 (GiroCode / Stuzza-QR) SEPA Credit Transfer payload.
pub fn build_epc(p: &Object) -> Result<String, String> {
    let raw_iban = get_str(p, "iban").ok_or_else(|| "GiroCode requires `iban`".to_string())?;
    let iban: String = raw_iban.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    validate_iban(&iban)?;

    let name = get_str(p, "name").ok_or_else(|| "GiroCode requires recipient `name`".to_string())?;
    if name.chars().count() > 70 {
        return Err(format!("GiroCode `name` exceeds 70 characters (got {})", name.chars().count()));
    }

    let bic = get_str(p, "bic").unwrap_or("").to_ascii_uppercase();
    if !bic.is_empty() && !(matches!(bic.len(), 8 | 11) && bic.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return Err(format!("GiroCode invalid `bic` `{bic}` (expected 8 or 11 alphanumeric characters)"));
    }

    let amount_line = if let Some(amt) = get_num(p, "amount") {
        if !amt.is_finite() || amt < 0.01 || amt > 999_999_999.99 {
            return Err(format!("GiroCode `amount` must be between 0.01 and 999999999.99 (got {amt})"));
        }
        let currency = get_str(p, "currency").unwrap_or("EUR").to_ascii_uppercase();
        if currency != "EUR" {
            return Err(format!("GiroCode (EPC SEPA) only supports currency `EUR`, found `{currency}`"));
        }
        format!("EUR{amt:.2}")
    } else {
        String::new()
    };

    let purpose = get_str(p, "purpose").unwrap_or("").to_ascii_uppercase();
    if !purpose.is_empty() && (purpose.len() != 4 || !purpose.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return Err(format!("GiroCode `purpose` must be a 4-character SEPA code (got `{purpose}`)"));
    }

    let structured_ref = get_str(p, "structured_ref").unwrap_or("");
    let reference = get_str(p, "reference").unwrap_or("");
    if !structured_ref.is_empty() && !reference.is_empty() {
        return Err("GiroCode cannot combine `structured_ref` and unstructured `reference` (EPC069-12 allows only one)".into());
    }
    if structured_ref.chars().count() > 35 {
        return Err(format!("GiroCode `structured_ref` exceeds 35 characters (got {})", structured_ref.chars().count()));
    }
    let structured_ref = structured_ref.replace(' ', "");
    if structured_ref.len() >= 2 && structured_ref[..2].eq_ignore_ascii_case("RF") {
        validate_rf_reference(&structured_ref)?;
    }
    if reference.chars().count() > 140 {
        return Err(format!("GiroCode `reference` exceeds 140 characters (got {})", reference.chars().count()));
    }
    let info = get_str(p, "info").unwrap_or("");
    if info.chars().count() > 70 {
        return Err(format!("GiroCode `info` exceeds 70 characters (got {})", info.chars().count()));
    }

    let sanitize = |s: &str| s.replace(['\r', '\n'], " ");
    let mut lines = vec![
        "BCD".to_string(),
        "002".to_string(),
        "1".to_string(), // UTF-8
        "SCT".to_string(),
        bic,
        sanitize(name),
        iban,
        amount_line,
        purpose,
        sanitize(&structured_ref.to_ascii_uppercase()),
        sanitize(reference),
        sanitize(info),
    ];
    // EPC069-12: trim trailing empty optional lines (keep at least through IBAN, line 7)
    while lines.len() > 7 && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let payload = lines.join("\n");
    // EPC069-12 §3: at most 331 bytes, so that the code fits QR version 13 at ECC level M
    if payload.len() > 331 {
        return Err(format!("GiroCode payload is {} bytes; EPC069-12 allows at most 331 (shorten `reference`/`info`)", payload.len()));
    }
    Ok(payload)
}

/// ISO 11649 structured creditor reference: `RF` + 2 check digits + 1–21 alphanumerics, Mod-97 = 1.
pub fn validate_rf_reference(r: &str) -> Result<(), String> {
    let r = r.to_ascii_uppercase();
    let b = r.as_bytes();
    if !(5..=25).contains(&b.len()) || !b[2].is_ascii_digit() || !b[3].is_ascii_digit() || !b[4..].iter().all(u8::is_ascii_alphanumeric) {
        return Err(format!("invalid RF creditor reference `{r}` (expected RF + 2 check digits + up to 21 letters/digits)"));
    }
    let mut rem = 0u32;
    for &ch in b[4..].iter().chain(&b[..4]) {
        rem = if ch.is_ascii_digit() { (rem * 10 + (ch - b'0') as u32) % 97 } else { (rem * 100 + (ch - b'A' + 10) as u32) % 97 };
    }
    if rem != 1 {
        return Err(format!("invalid RF creditor reference `{r}` (ISO 11649 check digits do not match)"));
    }
    Ok(())
}

/// ISO 13616 IBAN syntax + Mod-97 checksum validation.
pub fn validate_iban(iban: &str) -> Result<(), String> {
    if iban.len() < 15 || iban.len() > 34 {
        return Err(format!("invalid IBAN `{iban}` (length must be 15–34 characters)"));
    }
    let b = iban.as_bytes();
    if !b[0].is_ascii_alphabetic() || !b[1].is_ascii_alphabetic() || !b[2].is_ascii_digit() || !b[3].is_ascii_digit() {
        return Err(format!("invalid IBAN `{iban}` (must start with 2-letter country code and 2 check digits)"));
    }
    if !b.iter().all(u8::is_ascii_alphanumeric) {
        return Err(format!("invalid IBAN `{iban}` (only letters and digits allowed)"));
    }
    // Rearrange: move first 4 chars to end, replace A..Z with 10..35, compute mod 97 == 1
    let mut rem = 0u32;
    for &ch in b[4..].iter().chain(&b[..4]) {
        if ch.is_ascii_digit() {
            rem = (rem * 10 + (ch - b'0') as u32) % 97;
        } else {
            let v = (ch.to_ascii_uppercase() - b'A' + 10) as u32;
            rem = (rem * 100 + v) % 97;
        }
    }
    if rem != 1 {
        return Err(format!("invalid IBAN checksum for `{iban}` (Mod-97 check failed)"));
    }
    Ok(())
}

/// Wi-Fi QR code (`WIFI:T:WPA;S:...;P:...;H:true;;`).
pub fn build_wifi(p: &Object) -> Result<String, String> {
    let ssid = get_str(p, "ssid").ok_or_else(|| "Wi-Fi QR requires `ssid`".to_string())?;
    let auth_raw = get_str(p, "auth").unwrap_or("WPA");
    let auth = match auth_raw.to_ascii_uppercase().as_str() {
        "WPA" | "WPA2" | "WPA3" | "WPA/WPA2" | "WPA2/WPA3" => "WPA",
        // WPA3-only networks (Simultaneous Authentication of Equals); WPA3 transition mode keeps `WPA`
        "SAE" | "WPA3-SAE" | "WPA3SAE" => "SAE",
        "WEP" => "WEP",
        "NOPASS" | "NONE" | "OPEN" => "nopass",
        other => return Err(format!("unknown Wi-Fi `auth` `{other}` (allowed: WPA, SAE, WEP, nopass)")),
    };
    let password = get_str(p, "password").unwrap_or("");
    let hidden = get_bool(p, "hidden");
    let mut out = format!("WIFI:T:{auth};S:{};", escape_wifi(ssid));
    if auth != "nopass" && !password.is_empty() {
        out.push_str(&format!("P:{};", escape_wifi(password)));
    }
    if hidden {
        out.push_str("H:true;");
    }
    out.push(';');
    Ok(out)
}

fn escape_wifi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// vCard 3.0 contact QR payload.
pub fn build_vcard(p: &Object) -> Result<String, String> {
    let first = get_str(p, "first_name").unwrap_or("");
    let last = get_str(p, "last_name").unwrap_or("");
    let full = get_str(p, "name").map(str::to_string).unwrap_or_else(|| format!("{first} {last}").trim().to_string());
    if full.is_empty() {
        return Err("vCard QR requires `name` (or `first_name` / `last_name`)".into());
    }
    // RFC 2426 §4: escape backslash, `;`, `,` and line breaks in every text value
    let esc = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace(['\n', '\r'], "\\n");
    let mut lines = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    let (n_last, n_first) = if !last.is_empty() || !first.is_empty() {
        (last.to_string(), first.to_string())
    } else if let Some((a, b)) = full.rsplit_once(' ') {
        (b.to_string(), a.to_string())
    } else {
        (full.clone(), String::new())
    };
    lines.push(format!("N:{};{};;;", esc(&n_last), esc(&n_first)));
    lines.push(format!("FN:{}", esc(&full)));
    if let Some(org) = get_str(p, "org") {
        lines.push(format!("ORG:{}", esc(org)));
    }
    if let Some(title) = get_str(p, "title") {
        lines.push(format!("TITLE:{}", esc(title)));
    }
    if let Some(phone) = get_str(p, "phone") {
        lines.push(format!("TEL;TYPE=WORK,VOICE:{}", esc(phone)));
    }
    if let Some(mobile) = get_str(p, "mobile") {
        lines.push(format!("TEL;TYPE=CELL:{}", esc(mobile)));
    }
    if let Some(email) = get_str(p, "email") {
        lines.push(format!("EMAIL:{}", esc(email)));
    }
    if let Some(url) = get_str(p, "url") {
        lines.push(format!("URL:{}", esc(url)));
    }
    let street = get_str(p, "street").unwrap_or("");
    let city = get_str(p, "city").unwrap_or("");
    let zip = get_str(p, "zip").unwrap_or("");
    let country = get_str(p, "country").unwrap_or("");
    if !street.is_empty() || !city.is_empty() || !zip.is_empty() || !country.is_empty() {
        lines.push(format!("ADR;TYPE=WORK:;;{};{};;{};{}", esc(street), esc(city), esc(zip), esc(country)));
    }
    lines.push("END:VCARD".to_string());
    Ok(lines.join("\n"))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn build_email(p: &Object) -> Result<String, String> {
    let to = get_str(p, "to").ok_or_else(|| "Email QR requires `to`".to_string())?;
    let mut params = vec![];
    if let Some(s) = get_str(p, "subject") {
        params.push(format!("subject={}", percent_encode(s)));
    }
    if let Some(b) = get_str(p, "body") {
        params.push(format!("body={}", percent_encode(b)));
    }
    if params.is_empty() {
        Ok(format!("mailto:{to}"))
    } else {
        Ok(format!("mailto:{to}?{}", params.join("&")))
    }
}

pub fn build_phone(p: &Object) -> Result<String, String> {
    let num = get_str(p, "number").ok_or_else(|| "Phone QR requires `number`".to_string())?;
    let clean: String = num.chars().filter(|c| !c.is_whitespace()).collect();
    Ok(format!("tel:{clean}"))
}

pub fn build_sms(p: &Object) -> Result<String, String> {
    let num = get_str(p, "number").ok_or_else(|| "SMS QR requires `number`".to_string())?;
    let clean: String = num.chars().filter(|c| !c.is_whitespace()).collect();
    let body = get_str(p, "text").unwrap_or("");
    Ok(format!("SMSTO:{clean}:{body}"))
}

fn ical_time(s: &str) -> Result<String, String> {
    // Accepts `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM`, `YYYY-MM-DDTHH:MM:SS[Z]`, or compact `YYYYMMDDTHHMMSS[Z]`
    let clean: String = s.chars().filter(|c| *c != '-' && *c != ':' && !c.is_whitespace()).collect();
    if clean.len() == 8 && clean.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(clean);
    }
    let z = clean.ends_with('Z') || clean.ends_with('z');
    let core = clean.trim_end_matches(['Z', 'z']);
    if let Some((d, t)) = core.split_once('T')
        && d.len() == 8
        && d.bytes().all(|b| b.is_ascii_digit())
        && matches!(t.len(), 4 | 6)
        && t.bytes().all(|b| b.is_ascii_digit())
    {
        let secs = if t.len() == 4 { format!("{t}00") } else { t.to_string() };
        return Ok(format!("{d}T{secs}{}", if z { "Z" } else { "" }));
    }
    Err(format!("Event QR invalid date/time `{s}` (expected e.g. `2026-12-24T18:00` or `2026-12-24`)"))
}

pub fn build_event(p: &Object) -> Result<String, String> {
    let title = get_str(p, "title").ok_or_else(|| "Event QR requires `title`".to_string())?;
    let start = get_str(p, "start").ok_or_else(|| "Event QR requires `start`".to_string())?;
    // RFC 2426 §4: escape backslash, `;`, `,` and line breaks in every text value
    let esc = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace(['\n', '\r'], "\\n");
    let mut lines = vec![
        "BEGIN:VEVENT".to_string(),
        format!("SUMMARY:{}", esc(title)),
        format!("DTSTART:{}", ical_time(start)?),
    ];
    if let Some(end) = get_str(p, "end") {
        lines.push(format!("DTEND:{}", ical_time(end)?));
    }
    if let Some(loc) = get_str(p, "location") {
        lines.push(format!("LOCATION:{}", esc(loc)));
    }
    if let Some(desc) = get_str(p, "description") {
        lines.push(format!("DESCRIPTION:{}", esc(desc)));
    }
    lines.push("END:VEVENT".to_string());
    Ok(lines.join("\n"))
}

pub fn build_geo(p: &Object) -> Result<String, String> {
    let lat = get_num(p, "lat").ok_or_else(|| "Geo QR requires numeric `lat`".to_string())?;
    let lon = get_num(p, "lon").ok_or_else(|| "Geo QR requires numeric `lon`".to_string())?;
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(format!("Geo QR `lat` must be in -90..=90 (got {lat})"));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(format!("Geo QR `lon` must be in -180..=180 (got {lon})"));
    }
    Ok(format!("geo:{lat},{lon}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(json: &str) -> Object {
        akku::json::parse(json).unwrap().as_object().unwrap().clone()
    }

    #[test]
    fn epc_girocode_format_and_iban_validation() {
        let p = build_epc(&obj(
            r#"{"iban":"DE89 3704 0044 0532 0130 00","name":"Muster GmbH","bic":"COBADEFFXXX","amount":123.45,"reference":"Rechnung 2026-001"}"#,
        ))
        .unwrap();
        assert_eq!(
            p,
            "BCD\n002\n1\nSCT\nCOBADEFFXXX\nMuster GmbH\nDE89370400440532013000\nEUR123.45\n\n\nRechnung 2026-001"
        );
        // Invalid IBAN checksum must fail!
        assert!(build_epc(&obj(r#"{"iban":"DE00 3704 0044 0532 0130 00","name":"Muster"}"#)).is_err());
    }

    #[test]
    fn wifi_vcard_email_event_geo_payloads() {
        assert_eq!(
            build_wifi(&obj(r#"{"ssid":"Café;Gast","password":"a:b\\c","hidden":true}"#)).unwrap(),
            r"WIFI:T:WPA;S:Café\;Gast;P:a\:b\\c;H:true;;"
        );
        let vc = build_vcard(&obj(r#"{"name":"Ada Lovelace","org":"Analytical Engine","email":"ada@example.com"}"#)).unwrap();
        assert!(vc.starts_with("BEGIN:VCARD\nVERSION:3.0\nN:Lovelace;Ada;;;") && vc.contains("EMAIL:ada@example.com") && vc.ends_with("END:VCARD"));
        assert_eq!(
            build_email(&obj(r#"{"to":"hi@example.com","subject":"Hallo Welt"}"#)).unwrap(),
            "mailto:hi@example.com?subject=Hallo%20Welt"
        );
        let ev = build_event(&obj(r#"{"title":"Launch","start":"2026-12-24T18:00","location":"Berlin"}"#)).unwrap();
        assert!(ev.contains("DTSTART:20261224T180000") && ev.contains("LOCATION:Berlin"));
        assert_eq!(build_geo(&obj(r#"{"lat":52.52,"lon":13.405}"#)).unwrap(), "geo:52.52,13.405");
    }
}
