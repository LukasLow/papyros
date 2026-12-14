//! Shared invoice arithmetic for the PDF (`line-items`, `din5008-invoice`) **and** the
//! ZUGFeRD / XRechnung XML, so both always show the same amounts.
//!
//! All money is computed in integer cents with commercial rounding (half away from zero):
//! unit prices are fixed to 6 decimals, quantities to 4, each line total is rounded to the
//! cent, the net is the sum of the rounded lines (EN 16931 BR-CO-10), and the VAT of every
//! category/rate group is computed from the group's rounded basis (BR-CO-17).

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::Json;

/// VAT category codes of UNTDID 5305 allowed by EN 16931.
pub const TAX_CATEGORIES: &[&str] = &["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

#[derive(Debug, Clone)]
pub struct Line {
    pub name: String,
    /// Quantity × 10⁴ (negative for returns / cancellations).
    pub qty_e4: i64,
    /// Unit price × 10⁶ as given (may be negative; XML moves the sign to the quantity).
    pub price_e6: i64,
    pub unit: Option<String>,
    /// Rounded line net amount in cents.
    pub total: i64,
    pub category: &'static str,
    /// VAT rate × 100 (19 % → 1900).
    pub rate_bp: i64,
}

#[derive(Debug, Clone)]
pub struct AllowanceCharge {
    pub charge: bool,
    pub amount: i64,
    pub reason: String,
    pub category: &'static str,
    pub rate_bp: i64,
}

#[derive(Debug, Clone)]
pub struct TaxGroup {
    pub category: &'static str,
    pub rate_bp: i64,
    pub basis: i64,
    pub tax: i64,
    pub reason: Option<String>,
    pub reason_code: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Totals {
    pub lines: Vec<Line>,
    pub allowances_charges: Vec<AllowanceCharge>,
    pub groups: Vec<TaxGroup>,
    pub line_total: i64,
    pub allowance_total: i64,
    pub charge_total: i64,
    pub tax_basis: i64,
    pub tax_total: i64,
    pub grand_total: i64,
    pub prepaid: i64,
    pub due: i64,
    pub currency: String,
}

impl Totals {
    pub fn has_category(&self, cat: &str) -> bool {
        self.groups.iter().any(|g| g.category == cat)
    }
}

/// `a / b` rounded half away from zero.
pub fn div_round(a: i128, b: i128) -> i64 {
    let q = a / b;
    let r = a % b;
    let adj = if 2 * r.abs() >= b.abs() { if (a < 0) != (b < 0) { -1 } else { 1 } } else { 0 };
    (q + adj) as i64
}

/// Fixed-point conversion of a JSON number (`scale` = 10ⁿ), rounding half away from zero.
fn fixed(x: f64, scale: f64) -> Result<i64, String> {
    if !x.is_finite() || x.abs() > 1e12 {
        return Err(format!("amount `{x}` is out of range"));
    }
    Ok((x * scale).round() as i64)
}

pub fn fmt_cents(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Fixed-point value with `digits` decimals, trailing zeros trimmed down to `min_digits`.
pub fn fmt_fixed(v: i64, digits: u32, min_digits: u32) -> String {
    let scale = 10i64.pow(digits);
    let sign = if v < 0 { "-" } else { "" };
    let abs = v.unsigned_abs();
    let int = abs / scale as u64;
    let mut frac = format!("{:0width$}", abs % scale as u64, width = digits as usize);
    while frac.len() > min_digits as usize && frac.ends_with('0') {
        frac.pop();
    }
    if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}

/// Rate in basis points (1900) → `"19.00"`.
pub fn fmt_rate(rate_bp: i64) -> String {
    fmt_fixed(rate_bp, 2, 2)
}

pub(crate) fn num(v: Option<&Json>) -> Option<f64> {
    match v {
        Some(Json::Number(n)) => Some(n.as_f64()),
        Some(Json::String(s)) => s.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

pub(crate) fn text<'a>(obj: &'a akku::json::Object, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty()))
}

fn first_num(obj: &akku::json::Object, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| num(obj.get(*k)))
}

pub fn parse_category(raw: &str) -> Result<&'static str, String> {
    let up = raw.trim().to_ascii_uppercase();
    let alias = match up.as_str() {
        "STANDARD" => "S",
        "ZERO" | "ZERO-RATED" => "Z",
        "EXEMPT" | "SMALL-BUSINESS" | "KLEINUNTERNEHMER" => "E",
        "REVERSE-CHARGE" | "REVERSE_CHARGE" | "RC" | "13B" => "AE",
        "INTRA-EU" | "INTRA-COMMUNITY" | "IGL" => "K",
        "EXPORT" => "G",
        "OUTSIDE-SCOPE" | "NOT-SUBJECT" | "NON-TAXABLE" => "O",
        other => other,
    };
    TAX_CATEGORIES
        .iter()
        .copied()
        .find(|c| *c == alias)
        .ok_or_else(|| format!("unknown VAT category `{raw}` (expected one of S, Z, E, AE, K, G, O, L, M)"))
}

fn category_has_rate(cat: &str) -> bool {
    matches!(cat, "S" | "L" | "M")
}

/// Default exemption reason text and VATEX code per category (`lang` = `de` or `en`).
fn default_reason(cat: &str, small_business: bool, en: bool) -> (Option<String>, Option<&'static str>) {
    let pick = |de: &str, en_txt: &str| Some(if en { en_txt.to_string() } else { de.to_string() });
    match cat {
        "E" if small_business => (
            pick(
                "Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.",
                "No VAT charged: small business exemption under § 19 UStG.",
            ),
            None,
        ),
        "AE" => (pick("Steuerschuldnerschaft des Leistungsempfängers", "Reverse charge"), Some("VATEX-EU-AE")),
        "K" => (
            pick("Steuerfreie innergemeinschaftliche Lieferung", "Intra-Community supply, exempt from VAT"),
            Some("VATEX-EU-IC"),
        ),
        "G" => (pick("Steuerfreie Ausfuhrlieferung", "Export outside the EU, exempt from VAT"), Some("VATEX-EU-G")),
        "O" => (pick("Nicht im Inland steuerbare Leistung", "Not subject to VAT"), Some("VATEX-EU-O")),
        _ => (None, None),
    }
}

/// Compute all amounts of an invoice JSON object (`items`, `vat`, `small_business`,
/// `tax_category`, `exemption_reason`, `allowances`, `charges`, `prepaid`, `currency`, `lang`).
pub fn compute(obj: &akku::json::Object) -> Result<Totals, String> {
    let small_business = obj.get("small_business").and_then(Json::as_bool).unwrap_or(false);
    let default_vat = num(obj.get("vat")).unwrap_or(19.0);
    let en = text(obj, &["lang"]).is_some_and(|l| l.to_ascii_lowercase().starts_with("en"));
    let currency = text(obj, &["currency"]).unwrap_or("EUR").to_ascii_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(format!("currency `{currency}` must be an ISO 4217 code like EUR"));
    }
    let doc_category = match text(obj, &["tax_category", "vat_category"]) {
        Some(c) => Some(parse_category(c)?),
        None => None,
    };
    let doc_reason = text(obj, &["exemption_reason"]);

    let resolve = |cat_raw: Option<&str>, vat: Option<f64>, ctx: &str| -> Result<(&'static str, i64), String> {
        let explicit = match cat_raw {
            Some(c) => Some(parse_category(c)?),
            None => doc_category,
        };
        let rate = vat.unwrap_or(default_vat);
        if !(0.0..=100.0).contains(&rate) {
            return Err(format!("{ctx}: VAT rate {rate} is out of range"));
        }
        let rate_bp = (rate * 100.0).round() as i64;
        let cat = match explicit {
            Some(c) => c,
            None if small_business => "E",
            None if rate_bp == 0 => "Z",
            None => "S",
        };
        if category_has_rate(cat) {
            if cat == "S" && rate_bp == 0 {
                return Err(format!("{ctx}: VAT category S needs a rate above 0 % (use Z, E, AE, K, G or O)"));
            }
            Ok((cat, rate_bp))
        } else {
            Ok((cat, 0))
        }
    };

    let items = obj.get("items").and_then(Json::as_array).ok_or_else(|| "invoice requires an `items` list".to_string())?;
    let mut lines = Vec::with_capacity(items.len());
    for (i, v) in items.iter().enumerate() {
        let ctx = format!("item #{}", i + 1);
        let item = v.as_object().ok_or_else(|| format!("{ctx} must be an object"))?;
        let name = text(item, &["text", "description", "beschreibung", "name", "title"]).unwrap_or("").to_string();
        let qty = first_num(item, &["qty", "menge", "quantity"]).unwrap_or(1.0);
        let price = first_num(item, &["price", "preis"]).unwrap_or(0.0);
        let qty_e4 = fixed(qty, 1e4).map_err(|e| format!("{ctx}: {e}"))?;
        let price_e6 = fixed(price, 1e6).map_err(|e| format!("{ctx}: {e}"))?;
        let total = div_round(qty_e4 as i128 * price_e6 as i128, 100_000_000);
        let (category, rate_bp) = resolve(text(item, &["tax_category", "vat_category"]), first_num(item, &["vat"]), &ctx)?;
        let unit = text(item, &["unit", "einheit"]).map(str::to_string);
        lines.push(Line { name, qty_e4, price_e6, unit, total, category, rate_bp });
    }

    // Document-level allowances (BG-20) and charges (BG-21).
    let only_group = {
        let mut keys: Vec<(&'static str, i64)> = lines.iter().map(|l| (l.category, l.rate_bp)).collect();
        keys.sort();
        keys.dedup();
        if keys.len() == 1 { Some(keys[0]) } else { None }
    };
    let mut acs = Vec::new();
    for (key, charge) in [("allowances", false), ("charges", true)] {
        let Some(list) = obj.get(key) else { continue };
        let list = match list {
            Json::Null => continue,
            Json::Array(a) => a,
            _ => return Err(format!("`{key}` must be a list of {{reason, amount}} objects")),
        };
        for (i, v) in list.iter().enumerate() {
            let ctx = format!("{key} #{}", i + 1);
            let o = v.as_object().ok_or_else(|| format!("{ctx} must be an object"))?;
            let amount = first_num(o, &["amount", "betrag"]).ok_or_else(|| format!("{ctx} requires `amount`"))?;
            let amount = fixed(amount, 100.0).map_err(|e| format!("{ctx}: {e}"))?;
            if amount < 0 {
                return Err(format!("{ctx}: amount must not be negative (use allowances for reductions)"));
            }
            let reason = text(o, &["reason", "text", "grund"]).map(str::to_string).unwrap_or_else(|| {
                match (charge, en) {
                    (false, false) => "Nachlass",
                    (false, true) => "Discount",
                    (true, false) => "Zuschlag",
                    (true, true) => "Surcharge",
                }
                .to_string()
            });
            let (category, rate_bp) = match (text(o, &["tax_category", "vat_category"]), first_num(o, &["vat"]), only_group) {
                (None, None, Some(g)) => g,
                (c, r, _) => resolve(c, r, &ctx)?,
            };
            acs.push(AllowanceCharge { charge, amount, reason, category, rate_bp });
        }
    }

    // VAT breakdown (BG-23), one group per category + rate.
    let mut basis: BTreeMap<(&'static str, i64), i64> = BTreeMap::new();
    for l in &lines {
        *basis.entry((l.category, l.rate_bp)).or_insert(0) += l.total;
    }
    for ac in &acs {
        *basis.entry((ac.category, ac.rate_bp)).or_insert(0) += if ac.charge { ac.amount } else { -ac.amount };
    }
    let mut groups = Vec::with_capacity(basis.len());
    for ((category, rate_bp), b) in basis {
        let tax = div_round(b as i128 * rate_bp as i128, 10_000);
        let (mut reason, code) = default_reason(category, small_business, en);
        if let Some(r) = doc_reason
            && !category_has_rate(category)
            && category != "Z"
        {
            reason = Some(r.to_string());
        }
        if category == "E" && reason.is_none() {
            return Err("VAT category E (exempt) requires `exemption_reason`, e.g. \"Steuerfrei gemäß § 4 Nr. 21 UStG\"".into());
        }
        groups.push(TaxGroup { category, rate_bp, basis: b, tax, reason, reason_code: code });
    }
    if groups.iter().any(|g| g.category == "O") && groups.len() > 1 {
        return Err("VAT category O (not subject to VAT) cannot be mixed with other categories in one invoice (BR-O-11)".into());
    }

    let line_total: i64 = lines.iter().map(|l| l.total).sum();
    let allowance_total: i64 = acs.iter().filter(|a| !a.charge).map(|a| a.amount).sum();
    let charge_total: i64 = acs.iter().filter(|a| a.charge).map(|a| a.amount).sum();
    let tax_basis = line_total - allowance_total + charge_total;
    let tax_total: i64 = groups.iter().map(|g| g.tax).sum();
    let grand_total = tax_basis + tax_total;
    let prepaid = match num(obj.get("prepaid")) {
        Some(p) => fixed(p, 100.0)?,
        None => 0,
    };
    Ok(Totals {
        lines,
        allowances_charges: acs,
        groups,
        line_total,
        allowance_total,
        charge_total,
        tax_basis,
        tax_total,
        grand_total,
        prepaid,
        due: grand_total - prepaid,
        currency,
    })
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// JSON for the template function `invoice_totals(...)` (amounts as decimal numbers).
pub fn totals_json(obj: &akku::json::Object) -> Result<String, String> {
    let t = compute(obj)?;
    let mut s = String::from("{\"lines\":[");
    for (i, l) in t.lines.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"total\":{},\"category\":{},\"rate\":{}}}",
            fmt_cents(l.total),
            json_str(l.category),
            fmt_fixed(l.rate_bp, 2, 0)
        );
    }
    s.push_str("],\"allowances\":[");
    let mut first = true;
    for ac in &t.allowances_charges {
        if !first {
            s.push(',');
        }
        first = false;
        let _ = write!(
            s,
            "{{\"charge\":{},\"reason\":{},\"amount\":{}}}",
            ac.charge,
            json_str(&ac.reason),
            fmt_cents(ac.amount)
        );
    }
    s.push_str("],\"groups\":[");
    for (i, g) in t.groups.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"category\":{},\"rate\":{},\"basis\":{},\"tax\":{},\"reason\":{}}}",
            json_str(g.category),
            fmt_fixed(g.rate_bp, 2, 0),
            fmt_cents(g.basis),
            fmt_cents(g.tax),
            g.reason.as_deref().map(json_str).unwrap_or_else(|| "null".into())
        );
    }
    let _ = write!(
        s,
        "],\"net\":{},\"allowance_total\":{},\"charge_total\":{},\"tax_basis\":{},\"tax\":{},\"gross\":{},\"prepaid\":{},\"due\":{},\"currency\":{},\"mixed_rates\":{}}}",
        fmt_cents(t.line_total),
        fmt_cents(t.allowance_total),
        fmt_cents(t.charge_total),
        fmt_cents(t.tax_basis),
        fmt_cents(t.tax_total),
        fmt_cents(t.grand_total),
        fmt_cents(t.prepaid),
        fmt_cents(t.due),
        json_str(&t.currency),
        t.groups.len() > 1
    );
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(raw: &str) -> Totals {
        let j = akku::json::parse(raw).unwrap();
        compute(j.as_object().unwrap()).unwrap()
    }

    #[test]
    fn commercial_rounding_in_integer_cents() {
        assert_eq!(div_round(5, 10), 1);
        assert_eq!(div_round(-5, 10), -1);
        assert_eq!(div_round(4, 10), 0);
        let t = totals(r#"{"items":[{"price":2.675},{"price":-2.675},{"price":0.125}]}"#);
        assert_eq!(t.lines.iter().map(|l| l.total).collect::<Vec<_>>(), vec![268, -268, 13]);
        let t = totals(r#"{"vat":19,"items":[{"price":1.111},{"price":1.111},{"price":1.111}]}"#);
        assert_eq!((t.line_total, t.tax_total, t.grand_total), (333, 63, 396));
        // many decimals in the unit price
        let t = totals(r#"{"vat":19,"items":[{"qty":10000,"price":0.00125}]}"#);
        assert_eq!(t.line_total, 1250);
    }

    #[test]
    fn mixed_rates_allowances_and_categories() {
        let t = totals(
            r#"{"vat":19,"items":[{"price":100},{"price":50,"vat":7}],
               "allowances":[{"amount":10,"vat":19,"reason":"Rabatt"}],"charges":[{"amount":5,"vat":7}]}"#,
        );
        assert_eq!(t.groups.len(), 2);
        assert_eq!((t.line_total, t.allowance_total, t.charge_total, t.tax_basis), (15000, 1000, 500, 14500));
        // 90.00 × 19 % = 17.10, 55.00 × 7 % = 3.85
        assert_eq!(t.tax_total, 1710 + 385);
        let rc = totals(r#"{"tax_category":"reverse-charge","items":[{"price":100}]}"#);
        assert_eq!(rc.groups[0].category, "AE");
        assert_eq!(rc.groups[0].reason_code, Some("VATEX-EU-AE"));
        assert_eq!(rc.tax_total, 0);
        let ku = totals(r#"{"small_business":true,"items":[{"price":100}]}"#);
        assert_eq!(ku.groups[0].category, "E");
        assert!(ku.groups[0].reason_code.is_none());
        let j = akku::json::parse(r#"{"tax_category":"E","items":[{"price":1}]}"#).unwrap();
        assert!(compute(j.as_object().unwrap()).is_err(), "E without reason must fail");
        let j = akku::json::parse(r#"{"items":[{"price":1,"tax_category":"O"},{"price":1}]}"#).unwrap();
        assert!(compute(j.as_object().unwrap()).is_err(), "O mixed with S must fail");
    }

    #[test]
    fn totals_json_is_valid() {
        let j = akku::json::parse(r#"{"items":[{"text":"A \"x\"","price":10}],"allowances":[{"amount":1}]}"#).unwrap();
        let out = totals_json(j.as_object().unwrap()).unwrap();
        let back = akku::json::parse(&out).unwrap();
        assert_eq!(back.as_object().unwrap().get("gross").and_then(|v| num(Some(v))), Some(10.71));
    }
}
