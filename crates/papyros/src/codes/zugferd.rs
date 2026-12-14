//! Pure-Rust UN/CEFACT CII (D16B) electronic invoice XML generator for
//! **ZUGFeRD 2.3 / Factur-X 1.07** (MINIMUM, BASIC WL, BASIC, EN 16931) and **XRechnung 3.0**.
//!
//! Amounts come from [`super::invoice::compute`], the same integer-cent arithmetic the PDF
//! templates use, so the visible invoice and the XML always agree. Every profile only emits
//! the elements its XSD allows, and the EN 16931 / XRechnung business rules that depend on the
//! input (seller identifiers, VAT categories, payment means, mandatory XRechnung fields) are
//! checked up front with a clear error instead of producing an invalid e-invoice.

use std::fmt::Write;

use super::invoice::{self, Totals, fmt_cents, fmt_fixed, fmt_rate, num, text};
use super::payloads::validate_iban;
use crate::Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZugferdProfile {
    Minimum,
    BasicWl,
    Basic,
    En16931,
    XRechnung,
}

impl ZugferdProfile {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "minimum" | "min" => Ok(Self::Minimum),
            "basic-wl" | "basicwl" => Ok(Self::BasicWl),
            "basic" => Ok(Self::Basic),
            "en16931" | "en-16931" | "comfort" | "zugferd" | "factur-x" | "facturx" | "true" => Ok(Self::En16931),
            "xrechnung" | "xrechnung-3.0" | "xrechnung3" => Ok(Self::XRechnung),
            other => Err(format!(
                "unsupported ZUGFeRD profile `{other}` (expected minimum, basic-wl, basic, en16931, xrechnung)"
            )),
        }
    }

    pub fn guideline_urn(self) -> &'static str {
        match self {
            Self::Minimum => "urn:factur-x.eu:1p0:minimum",
            Self::BasicWl => "urn:factur-x.eu:1p0:basicwl",
            Self::Basic => "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic",
            Self::En16931 => "urn:cen.eu:en16931:2017",
            Self::XRechnung => "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0",
        }
    }

    /// Profile from the `GuidelineSpecifiedDocumentContextParameter` of a CII document.
    pub fn from_guideline(urn: &str) -> Option<Self> {
        let u = urn.trim();
        if u.contains("xrechnung") {
            Some(Self::XRechnung)
        } else if u.ends_with(":minimum") {
            Some(Self::Minimum)
        } else if u.ends_with(":basicwl") {
            Some(Self::BasicWl)
        } else if u.ends_with(":basic") {
            Some(Self::Basic)
        } else if u.starts_with("urn:cen.eu:en16931:2017") {
            Some(Self::En16931)
        } else {
            None
        }
    }

    /// `fx:ConformanceLevel` value of the Factur-X XMP extension schema.
    pub fn conformance_level(self) -> &'static str {
        match self {
            Self::Minimum => "MINIMUM",
            Self::BasicWl => "BASIC WL",
            Self::Basic => "BASIC",
            Self::En16931 => "EN 16931",
            Self::XRechnung => "XRECHNUNG",
        }
    }

    /// MINIMUM and BASIC WL do not satisfy EN 16931 and are not valid invoices in Germany (since 2025).
    pub fn is_full_invoice(self) -> bool {
        matches!(self, Self::Basic | Self::En16931 | Self::XRechnung)
    }

    pub fn business_process_urn(self) -> Option<&'static str> {
        match self {
            Self::XRechnung => Some("urn:fdc:peppol.eu:2017:poacc:billing:01:1.0"),
            _ => None,
        }
    }

    pub fn includes_lines(self) -> bool {
        matches!(self, Self::Basic | Self::En16931 | Self::XRechnung)
    }

    fn includes_contacts(self) -> bool {
        matches!(self, Self::En16931 | Self::XRechnung)
    }
}

/// Invoice type codes (UNTDID 1001) allowed by EN 16931.
const TYPE_CODES: &[&str] = &[
    "71", "80", "81", "82", "83", "84", "102", "130", "202", "203", "204", "211", "218", "219", "261", "262", "295",
    "296", "308", "325", "326", "331", "380", "381", "382", "383", "384", "385", "386", "387", "388", "389", "390",
    "393", "394", "395", "396", "420", "456", "457", "458", "527", "532", "553", "575", "623", "633", "751", "780",
    "817", "870", "875", "876", "877", "935",
];
/// XRechnung 3.0 restriction (BR-DE-17).
const XRECHNUNG_TYPE_CODES: &[&str] = &["326", "380", "384", "389", "381", "875", "876", "877"];

/// EU member states (+ XI for Northern Ireland) and common European VAT prefixes.
const VAT_PREFIXES: &[&str] = &[
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "EL", "ES", "FI", "FR", "HR", "HU", "IE", "IT", "LT", "LU", "LV",
    "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK", "XI", "GB", "CH", "NO",
];

/// Date of performance: a single day (BT-72) or a billing period (BG-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceDate {
    Day((i32, u8, u8)),
    Period((i32, u8, u8), (i32, u8, u8)),
}

struct Party<'a> {
    name: &'a str,
    street: Option<&'a str>,
    zip: String,
    city: String,
    country: String,
    vat_id: Option<String>,
    tax_number: Option<String>,
    legal_id: Option<&'a str>,
    email: Option<&'a str>,
    phone: Option<&'a str>,
    contact: Option<&'a str>,
    /// Electronic address (BT-34 / BT-49) with scheme (`EM` for e-mail, `0204` for Leitweg-ID, …).
    endpoint: Option<(String, String)>,
    id: Option<String>,
}

fn party<'a>(o: &'a akku::json::Object, role: &str) -> Result<Party<'a>, String> {
    let name = text(o, &["name"]).ok_or_else(|| format!("ZUGFeRD requires `{role}.name`"))?;
    let (zip, city) = split_zip_city(text(o, &["city", "ort"]).unwrap_or(""), text(o, &["zip", "plz", "postcode"]));
    let country = text(o, &["country", "land"]).unwrap_or("DE").to_ascii_uppercase();
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(format!("`{role}.country` must be an ISO 3166-1 alpha-2 code like DE, got `{country}`"));
    }
    let mut vat_id = text(o, &["vat_id", "ust_id", "ustid"]).map(compact_id);
    let mut tax_number = text(o, &["tax_number", "steuernummer"]).map(|s| s.to_string());
    if let Some(t) = text(o, &["tax_id"]) {
        if is_eu_vat_id(t) {
            vat_id.get_or_insert_with(|| compact_id(t));
        } else {
            tax_number.get_or_insert_with(|| t.to_string());
        }
    }
    if let Some(v) = &vat_id
        && !is_eu_vat_id(v)
    {
        return Err(format!("`{role}.vat_id` `{v}` is not a VAT identifier with a country prefix (e.g. DE123456789)"));
    }
    let email = text(o, &["email"]);
    let endpoint = match text(o, &["electronic_address", "endpoint", "leitweg_id"]) {
        Some(addr) => {
            let scheme = text(o, &["electronic_address_scheme", "endpoint_scheme"])
                .map(str::to_string)
                .unwrap_or_else(|| if addr.contains('@') { "EM".into() } else { "0204".into() });
            Some((addr.to_string(), scheme))
        }
        None => email.map(|e| (e.to_string(), "EM".to_string())),
    };
    Ok(Party {
        name,
        street: text(o, &["street", "strasse", "straße", "address"]),
        zip,
        city,
        country,
        vat_id,
        tax_number,
        legal_id: text(o, &["legal_id", "register", "registration"]),
        email,
        phone: text(o, &["phone", "telefon", "tel"]),
        contact: text(o, &["contact", "ansprechpartner"]),
        endpoint,
        id: text(o, &["id", "number", "customer_number"]).map(str::to_string),
    })
}

fn compact_id(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '.')).collect::<String>().to_ascii_uppercase()
}

enum PaymentMeans {
    Code(&'static str),
    Raw(String),
}

impl PaymentMeans {
    fn code(&self) -> &str {
        match self {
            Self::Code(c) => c,
            Self::Raw(c) => c,
        }
    }
}

fn parse_payment_means(raw: &str) -> Result<PaymentMeans, String> {
    let l = raw.trim().to_ascii_lowercase();
    Ok(match l.as_str() {
        "sepa" | "sepa-transfer" | "ueberweisung" | "überweisung" | "58" => PaymentMeans::Code("58"),
        "transfer" | "credit-transfer" | "30" => PaymentMeans::Code("30"),
        "cash" | "bar" | "barzahlung" | "10" => PaymentMeans::Code("10"),
        "card" | "karte" | "credit-card" | "kreditkarte" | "48" => PaymentMeans::Code("48"),
        "direct-debit" | "sepa-direct-debit" | "lastschrift" | "59" => PaymentMeans::Code("59"),
        "online" | "paypal" | "68" => PaymentMeans::Code("68"),
        "standing-agreement" | "57" => PaymentMeans::Code("57"),
        "other" | "zzz" => PaymentMeans::Code("ZZZ"),
        "1" => PaymentMeans::Code("1"),
        other if !other.is_empty() && other.len() <= 3 && other.bytes().all(|b| b.is_ascii_digit()) => {
            PaymentMeans::Raw(other.to_string())
        }
        other => {
            return Err(format!(
                "unknown `payment_means` `{other}` (expected sepa, transfer, cash, card, direct-debit, online or a UNTDID 4461 code)"
            ));
        }
    })
}

fn clean_iban(raw: &str) -> Result<String, String> {
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_ascii_uppercase()).collect();
    validate_iban(&clean)?;
    Ok(clean)
}

fn ymd102((y, m, d): (i32, u8, u8)) -> String {
    format!("{y:04}{m:02}{d:02}")
}

/// Generate UN/CEFACT CII XML from a JSON invoice object (matching `din5008-invoice` fields).
pub fn render_xml_from_json(obj: &akku::json::Object) -> Result<String, String> {
    let profile = match obj.get("profile") {
        Some(Json::Bool(true)) | None => ZugferdProfile::En16931,
        Some(Json::String(s)) if !s.trim().is_empty() => ZugferdProfile::parse(s)?,
        _ => ZugferdProfile::En16931,
    };
    let xr = profile == ZugferdProfile::XRechnung;
    let min = profile == ZugferdProfile::Minimum;
    let en = text(obj, &["lang"]).is_some_and(|l| l.to_ascii_lowercase().starts_with("en"));

    let number = text(obj, &["number"]).ok_or("ZUGFeRD requires a non-empty invoice `number` (BT-1)")?;
    let type_code = match obj.get("type_code") {
        Some(Json::Number(n)) => format!("{}", n.as_f64() as i64),
        _ => text(obj, &["type_code"]).unwrap_or("380").to_string(),
    };
    if !TYPE_CODES.contains(&type_code.as_str()) {
        return Err(format!("invoice `type_code` {type_code} is not an EN 16931 document type (e.g. 380 invoice, 381 credit note, 384 corrected invoice)"));
    }
    if xr && !XRECHNUNG_TYPE_CODES.contains(&type_code.as_str()) {
        return Err(format!("XRechnung allows the type codes 326, 380, 381, 384, 389, 875, 876, 877 only (BR-DE-17), got {type_code}"));
    }
    let issue = parse_iso_date(text(obj, &["date"]).ok_or("ZUGFeRD requires the invoice `date` (BT-2)")?)?;
    let service = match text(obj, &["service_date", "service_period"]) {
        Some(s) => parse_service_date(s)?,
        None => ServiceDate::Day(issue),
    };
    let due_days = num(obj.get("due_days")).map(|n| n.round() as i32).unwrap_or(14).max(0);
    let due = add_days(issue, due_days);

    let totals = invoice::compute(obj).map_err(|e| format!("ZUGFeRD: {e}"))?;
    if totals.lines.is_empty() {
        return Err("ZUGFeRD requires at least one invoice line item".into());
    }
    if type_code == "381" && totals.grand_total < 0 {
        return Err("credit note (type_code 381) amounts must be positive: the type code already marks the credit".into());
    }
    for (i, l) in totals.lines.iter().enumerate() {
        if l.name.is_empty() {
            return Err(format!("ZUGFeRD item #{} requires `text` or `description` (BT-153)", i + 1));
        }
    }
    let units: Vec<String> = totals
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| map_unit_code(l.unit.as_deref()).map_err(|e| format!("ZUGFeRD item #{}: {e}", i + 1)))
        .collect::<Result<_, _>>()?;

    let sender = obj.get("sender").and_then(Json::as_object).ok_or("ZUGFeRD requires a `sender` object (BG-4)")?;
    let customer = obj.get("customer").and_then(Json::as_object).ok_or("ZUGFeRD requires a `customer` object (BG-7)")?;
    let mut seller = party(sender, "sender")?;
    let mut buyer = party(customer, "customer")?;
    if seller.contact.is_none() {
        seller.contact = Some(seller.name);
    }

    let iban = text(sender, &["iban"]).map(clean_iban).transpose()?;
    let bic = text(sender, &["bic"]);
    let means = match text(obj, &["payment_means"]) {
        Some(m) => Some(parse_payment_means(m)?),
        None if iban.is_some() => Some(PaymentMeans::Code("58")),
        None => None,
    };
    let direct_debit = obj.get("direct_debit").and_then(Json::as_object);
    let buyer_reference = text(obj, &["buyer_reference", "leitweg_id"]);
    let order_reference = text(obj, &["order_reference", "order_number", "bestellnummer"]);
    let contract_reference = text(obj, &["contract_reference"]);
    let (preceding, preceding_date) = match obj.get("preceding_invoice") {
        Some(Json::Object(o)) => (text(o, &["number"]), text(o, &["date"])),
        _ => (text(obj, &["preceding_invoice"]), text(obj, &["preceding_invoice_date"])),
    };
    let preceding_date = preceding_date.map(parse_iso_date).transpose()?;

    // ── Business rules that depend on the input ─────────────────────────────
    if let Some(m) = &means {
        if matches!(m.code(), "30" | "58") && iban.is_none() {
            return Err(format!(
                "payment means {} (credit transfer) requires `sender.iban` (BR-61); set `payment_means` to cash, card, … otherwise",
                m.code()
            ));
        }
        if m.code() == "59" {
            let dd = direct_debit.ok_or("payment means 59 (SEPA direct debit) requires `direct_debit: {mandate, creditor_id, iban}`")?;
            for k in ["mandate", "creditor_id", "iban"] {
                if text(dd, &[k]).is_none() {
                    return Err(format!("SEPA direct debit requires `direct_debit.{k}` (BT-89..BT-91)"));
                }
            }
        }
    }
    if profile != ZugferdProfile::Minimum {
        let seller_has_tax = seller.vat_id.is_some() || seller.tax_number.is_some();
        if !seller_has_tax && seller.legal_id.is_none() && seller.id.is_none() {
            return Err(
                "the seller needs `sender.vat_id`, `sender.tax_number`/`tax_id`, `sender.legal_id` or `sender.id` (BR-CO-26)".into(),
            );
        }
        for g in &totals.groups {
            match g.category {
                "S" | "Z" | "E" | "L" | "M" if !seller_has_tax => {
                    return Err(format!(
                        "VAT category {} requires the seller's VAT ID or tax number (`sender.tax_id`, BR-{}-02)",
                        g.category,
                        if g.category == "S" { "S" } else { g.category }
                    ));
                }
                "AE" if !seller_has_tax || buyer.vat_id.is_none() => {
                    return Err("reverse charge (AE) requires the seller's tax ID and the buyer's VAT ID `customer.vat_id` (BR-AE-02)".into());
                }
                "K" if seller.vat_id.is_none() || buyer.vat_id.is_none() => {
                    return Err("intra-community supply (K) requires the VAT IDs of seller and buyer (BR-IC-02)".into());
                }
                "G" if seller.vat_id.is_none() => {
                    return Err("export (G) requires the seller's VAT ID `sender.vat_id` (BR-G-02)".into());
                }
                _ => {}
            }
        }
    }
    if totals.has_category("O") {
        // BR-O-02: no VAT identifiers for supplies outside the scope of VAT.
        seller.vat_id = None;
        buyer.vat_id = None;
    }
    // BR-CO-26 accepts only a seller identifier (BT-29), legal registration (BT-30) or VAT ID
    // (BT-31) – a German tax number (BT-32, e.g. small businesses without VAT ID) does not
    // count. Then the tax number doubles as the seller identifier.
    if seller.vat_id.is_none() && seller.legal_id.is_none() && seller.id.is_none() {
        seller.id = seller.tax_number.clone();
    }
    if xr {
        let mut missing = vec![];
        if buyer_reference.is_none() {
            missing.push("`buyer_reference` (BT-10 Leitweg-ID / buyer reference, BR-DE-15)");
        }
        if seller.city.is_empty() {
            missing.push("seller city `sender.city` (BR-DE-3)");
        }
        if seller.zip.is_empty() {
            missing.push("seller postcode (`sender.zip` or \"12345 City\", BR-DE-4)");
        }
        if seller.phone.is_none() {
            missing.push("seller phone `sender.phone` (BR-DE-6)");
        }
        if seller.email.is_none() {
            missing.push("seller e-mail `sender.email` (BR-DE-7)");
        }
        if seller.endpoint.is_none() {
            missing.push("seller electronic address (`sender.email` or `sender.electronic_address`, BT-34)");
        }
        if buyer.city.is_empty() {
            missing.push("buyer city `customer.city` (BR-DE-8)");
        }
        if buyer.zip.is_empty() {
            missing.push("buyer postcode (`customer.zip` or \"12345 City\", BR-DE-9)");
        }
        if buyer.endpoint.is_none() {
            missing.push("buyer electronic address (`customer.email` or `customer.electronic_address`, BT-49)");
        }
        if means.is_none() {
            missing.push("payment information: `sender.iban` or `payment_means` (BR-DE-1)");
        }
        if type_code == "384" && preceding.is_none() {
            missing.push("`preceding_invoice` for a corrected invoice (BG-3)");
        }
        if !missing.is_empty() {
            return Err(format!("XRechnung 3.0 is missing mandatory fields: {}", missing.join("; ")));
        }
    }

    // ── XML ─────────────────────────────────────────────────────────────────
    let cur = &totals.currency;
    let mut x = String::with_capacity(8192);
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str(
        "<rsm:CrossIndustryInvoice \
         xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
         xmlns:qdt=\"urn:un:unece:uncefact:data:standard:QualifiedDataType:100\" \
         xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
         xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">\n",
    );

    x.push_str("  <rsm:ExchangedDocumentContext>\n");
    if let Some(bp) = profile.business_process_urn() {
        let _ = writeln!(x, "    <ram:BusinessProcessSpecifiedDocumentContextParameter><ram:ID>{bp}</ram:ID></ram:BusinessProcessSpecifiedDocumentContextParameter>");
    }
    let _ = writeln!(
        x,
        "    <ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>{}</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter>",
        profile.guideline_urn()
    );
    x.push_str("  </rsm:ExchangedDocumentContext>\n");

    x.push_str("  <rsm:ExchangedDocument>\n");
    let _ = writeln!(x, "    <ram:ID>{}</ram:ID>", esc_xml(number));
    let _ = writeln!(x, "    <ram:TypeCode>{type_code}</ram:TypeCode>");
    let _ = writeln!(x, "    <ram:IssueDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:IssueDateTime>", ymd102(issue));
    if !min {
        let notes: Vec<&str> = match obj.get("note") {
            Some(Json::Array(a)) => a.iter().filter_map(Json::as_str).map(str::trim).filter(|s| !s.is_empty()).collect(),
            _ => text(obj, &["note"]).into_iter().collect(),
        };
        for n in notes {
            let _ = writeln!(x, "    <ram:IncludedNote><ram:Content>{}</ram:Content></ram:IncludedNote>", esc_xml(n));
        }
        if let Some(g) = totals.groups.iter().find(|g| g.category == "E" && obj.get("small_business").and_then(Json::as_bool) == Some(true))
            && let Some(r) = &g.reason
        {
            let _ = writeln!(x, "    <ram:IncludedNote><ram:Content>{}</ram:Content><ram:SubjectCode>REG</ram:SubjectCode></ram:IncludedNote>", esc_xml(r));
        }
    }
    x.push_str("  </rsm:ExchangedDocument>\n");

    x.push_str("  <rsm:SupplyChainTradeTransaction>\n");
    if profile.includes_lines() {
        for (i, li) in totals.lines.iter().enumerate() {
            // BR-27: the net price must not be negative → move the sign to the quantity.
            let (qty, price) = if li.price_e6 < 0 { (-li.qty_e4, -li.price_e6) } else { (li.qty_e4, li.price_e6) };
            x.push_str("    <ram:IncludedSupplyChainTradeLineItem>\n");
            let _ = writeln!(x, "      <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>", i + 1);
            let _ = writeln!(x, "      <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>", esc_xml(&li.name));
            let _ = writeln!(
                x,
                "      <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>",
                fmt_fixed(price, 6, 2)
            );
            let _ = writeln!(
                x,
                "      <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"{}\">{}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>",
                units[i],
                fmt_fixed(qty, 4, 0)
            );
            x.push_str("      <ram:SpecifiedLineTradeSettlement>\n");
            let _ = writeln!(x, "        <ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{}</ram:CategoryCode>{}</ram:ApplicableTradeTax>", li.category, rate_xml(li.category, li.rate_bp));
            let _ = writeln!(
                x,
                "        <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>",
                fmt_cents(li.total)
            );
            x.push_str("      </ram:SpecifiedLineTradeSettlement>\n");
            x.push_str("    </ram:IncludedSupplyChainTradeLineItem>\n");
        }
    }

    // Header agreement
    x.push_str("    <ram:ApplicableHeaderTradeAgreement>\n");
    if let Some(b) = buyer_reference {
        let _ = writeln!(x, "      <ram:BuyerReference>{}</ram:BuyerReference>", esc_xml(b));
    }
    x.push_str("      <ram:SellerTradeParty>\n");
    write_party(&mut x, &seller, profile, true);
    x.push_str("      </ram:SellerTradeParty>\n");
    x.push_str("      <ram:BuyerTradeParty>\n");
    write_party(&mut x, &buyer, profile, false);
    x.push_str("      </ram:BuyerTradeParty>\n");
    if let Some(o) = order_reference {
        let _ = writeln!(x, "      <ram:BuyerOrderReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID></ram:BuyerOrderReferencedDocument>", esc_xml(o));
    }
    if !min && let Some(c) = contract_reference {
        let _ = writeln!(x, "      <ram:ContractReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID></ram:ContractReferencedDocument>", esc_xml(c));
    }
    x.push_str("    </ram:ApplicableHeaderTradeAgreement>\n");

    // Header delivery
    if min {
        x.push_str("    <ram:ApplicableHeaderTradeDelivery/>\n");
    } else {
        x.push_str("    <ram:ApplicableHeaderTradeDelivery>\n");
        if totals.has_category("K") {
            // BR-IC-12: deliver-to country for intra-community supplies.
            let _ = writeln!(
                x,
                "      <ram:ShipToTradeParty><ram:Name>{}</ram:Name><ram:PostalTradeAddress><ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress></ram:ShipToTradeParty>",
                esc_xml(buyer.name),
                buyer.country
            );
        }
        if let ServiceDate::Day(d) = service {
            let _ = writeln!(
                x,
                "      <ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent>",
                ymd102(d)
            );
        }
        x.push_str("    </ram:ApplicableHeaderTradeDelivery>\n");
    }

    // Header settlement
    x.push_str("    <ram:ApplicableHeaderTradeSettlement>\n");
    if !min {
        if let Some(dd) = direct_debit
            && let Some(cid) = text(dd, &["creditor_id"])
            && means.as_ref().is_some_and(|m| m.code() == "59")
        {
            let _ = writeln!(x, "      <ram:CreditorReferenceID>{}</ram:CreditorReferenceID>", esc_xml(cid));
        }
        let pref = text(obj, &["payment_reference"]).unwrap_or(number);
        let _ = writeln!(x, "      <ram:PaymentReference>{}</ram:PaymentReference>", esc_xml(pref));
    }
    let _ = writeln!(x, "      <ram:InvoiceCurrencyCode>{cur}</ram:InvoiceCurrencyCode>");
    if !min {
        if let Some(m) = &means {
            x.push_str("      <ram:SpecifiedTradeSettlementPaymentMeans>\n");
            let _ = writeln!(x, "        <ram:TypeCode>{}</ram:TypeCode>", m.code());
            if m.code() == "59" {
                if let Some(dd) = direct_debit
                    && let Some(di) = text(dd, &["iban"])
                {
                    let _ = writeln!(x, "        <ram:PayerPartyDebtorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayerPartyDebtorFinancialAccount>", esc_xml(&clean_iban(di)?));
                }
            } else if matches!(m.code(), "30" | "58")
                && let Some(iban) = &iban
            {
                let _ = writeln!(x, "        <ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayeePartyCreditorFinancialAccount>", esc_xml(iban));
                if let Some(bic) = bic
                    && profile.includes_contacts()
                {
                    let _ = writeln!(x, "        <ram:PayeeSpecifiedCreditorFinancialInstitution><ram:BICID>{}</ram:BICID></ram:PayeeSpecifiedCreditorFinancialInstitution>", esc_xml(bic.trim()));
                }
            }
            x.push_str("      </ram:SpecifiedTradeSettlementPaymentMeans>\n");
        }
        for g in &totals.groups {
            x.push_str("      <ram:ApplicableTradeTax>\n");
            let _ = writeln!(x, "        <ram:CalculatedAmount>{}</ram:CalculatedAmount>", fmt_cents(g.tax));
            x.push_str("        <ram:TypeCode>VAT</ram:TypeCode>\n");
            if let Some(r) = &g.reason {
                let _ = writeln!(x, "        <ram:ExemptionReason>{}</ram:ExemptionReason>", esc_xml(r));
            }
            let _ = writeln!(x, "        <ram:BasisAmount>{}</ram:BasisAmount>", fmt_cents(g.basis));
            let _ = writeln!(x, "        <ram:CategoryCode>{}</ram:CategoryCode>", g.category);
            if let Some(code) = g.reason_code {
                let _ = writeln!(x, "        <ram:ExemptionReasonCode>{code}</ram:ExemptionReasonCode>");
            }
            if g.category != "O" {
                let _ = writeln!(x, "        <ram:RateApplicablePercent>{}</ram:RateApplicablePercent>", fmt_rate(g.rate_bp));
            }
            x.push_str("      </ram:ApplicableTradeTax>\n");
        }
        if let ServiceDate::Period(a, b) = service {
            let _ = writeln!(
                x,
                "      <ram:BillingSpecifiedPeriod><ram:StartDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:StartDateTime><ram:EndDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:EndDateTime></ram:BillingSpecifiedPeriod>",
                ymd102(a),
                ymd102(b)
            );
        }
        for ac in &totals.allowances_charges {
            x.push_str("      <ram:SpecifiedTradeAllowanceCharge>\n");
            let _ = writeln!(x, "        <ram:ChargeIndicator><udt:Indicator>{}</udt:Indicator></ram:ChargeIndicator>", ac.charge);
            let _ = writeln!(x, "        <ram:ActualAmount>{}</ram:ActualAmount>", fmt_cents(ac.amount));
            let _ = writeln!(x, "        <ram:Reason>{}</ram:Reason>", esc_xml(&ac.reason));
            let _ = writeln!(x, "        <ram:CategoryTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{}</ram:CategoryCode>{}</ram:CategoryTradeTax>", ac.category, rate_xml(ac.category, ac.rate_bp));
            x.push_str("      </ram:SpecifiedTradeAllowanceCharge>\n");
        }
        x.push_str("      <ram:SpecifiedTradePaymentTerms>\n");
        let _ = writeln!(x, "        <ram:Description>{}</ram:Description>", esc_xml(&payment_terms(obj, due_days, en)?));
        if totals.due > 0 {
            let _ = writeln!(x, "        <ram:DueDateDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:DueDateDateTime>", ymd102(due));
        }
        if let Some(dd) = direct_debit
            && let Some(mandate) = text(dd, &["mandate"])
            && means.as_ref().is_some_and(|m| m.code() == "59")
        {
            let _ = writeln!(x, "        <ram:DirectDebitMandateID>{}</ram:DirectDebitMandateID>", esc_xml(mandate));
        }
        x.push_str("      </ram:SpecifiedTradePaymentTerms>\n");
    }

    write_summation(&mut x, &totals, profile);
    if !min && let Some(p) = preceding {
        x.push_str("      <ram:InvoiceReferencedDocument>\n");
        let _ = writeln!(x, "        <ram:IssuerAssignedID>{}</ram:IssuerAssignedID>", esc_xml(p));
        if let Some(d) = preceding_date {
            let _ = writeln!(x, "        <ram:FormattedIssueDateTime><qdt:DateTimeString format=\"102\">{}</qdt:DateTimeString></ram:FormattedIssueDateTime>", ymd102(d));
        }
        x.push_str("      </ram:InvoiceReferencedDocument>\n");
    }
    x.push_str("    </ram:ApplicableHeaderTradeSettlement>\n");
    x.push_str("  </rsm:SupplyChainTradeTransaction>\n");
    x.push_str("</rsm:CrossIndustryInvoice>\n");
    Ok(x)
}

fn rate_xml(category: &str, rate_bp: i64) -> String {
    if category == "O" {
        String::new()
    } else {
        format!("<ram:RateApplicablePercent>{}</ram:RateApplicablePercent>", fmt_rate(rate_bp))
    }
}

fn write_party(x: &mut String, p: &Party, profile: ZugferdProfile, seller: bool) {
    let min = profile == ZugferdProfile::Minimum;
    if !min && let Some(id) = &p.id {
        let _ = writeln!(x, "        <ram:ID>{}</ram:ID>", esc_xml(id));
    }
    let _ = writeln!(x, "        <ram:Name>{}</ram:Name>", esc_xml(p.name));
    if let Some(l) = p.legal_id
        && (seller || !min)
    {
        let _ = writeln!(x, "        <ram:SpecifiedLegalOrganization><ram:ID>{}</ram:ID></ram:SpecifiedLegalOrganization>", esc_xml(l));
    }
    if min && !seller {
        return;
    }
    if profile.includes_contacts() && (p.contact.is_some() || p.phone.is_some() || p.email.is_some()) && (seller || p.contact.is_some()) {
        x.push_str("        <ram:DefinedTradeContact>\n");
        if let Some(c) = p.contact {
            let _ = writeln!(x, "          <ram:PersonName>{}</ram:PersonName>", esc_xml(c));
        }
        if let Some(ph) = p.phone {
            let _ = writeln!(x, "          <ram:TelephoneUniversalCommunication><ram:CompleteNumber>{}</ram:CompleteNumber></ram:TelephoneUniversalCommunication>", esc_xml(ph));
        }
        if let Some(e) = p.email {
            let _ = writeln!(x, "          <ram:EmailURIUniversalCommunication><ram:URIID>{}</ram:URIID></ram:EmailURIUniversalCommunication>", esc_xml(e));
        }
        x.push_str("        </ram:DefinedTradeContact>\n");
    }
    x.push_str("        <ram:PostalTradeAddress>\n");
    if !min {
        if !p.zip.is_empty() {
            let _ = writeln!(x, "          <ram:PostcodeCode>{}</ram:PostcodeCode>", esc_xml(&p.zip));
        }
        if let Some(st) = p.street {
            let _ = writeln!(x, "          <ram:LineOne>{}</ram:LineOne>", esc_xml(st));
        }
        if !p.city.is_empty() {
            let _ = writeln!(x, "          <ram:CityName>{}</ram:CityName>", esc_xml(&p.city));
        }
    }
    let _ = writeln!(x, "          <ram:CountryID>{}</ram:CountryID>", p.country);
    x.push_str("        </ram:PostalTradeAddress>\n");
    if !min && let Some((addr, scheme)) = &p.endpoint {
        let _ = writeln!(x, "        <ram:URIUniversalCommunication><ram:URIID schemeID=\"{}\">{}</ram:URIID></ram:URIUniversalCommunication>", esc_xml(scheme), esc_xml(addr));
    }
    if let Some(v) = &p.vat_id {
        let _ = writeln!(x, "        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>", esc_xml(v));
    }
    if seller && let Some(t) = &p.tax_number {
        let _ = writeln!(x, "        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"FC\">{}</ram:ID></ram:SpecifiedTaxRegistration>", esc_xml(t));
    }
}

fn write_summation(x: &mut String, t: &Totals, profile: ZugferdProfile) {
    let min = profile == ZugferdProfile::Minimum;
    x.push_str("      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n");
    if !min {
        let _ = writeln!(x, "        <ram:LineTotalAmount>{}</ram:LineTotalAmount>", fmt_cents(t.line_total));
        if t.allowances_charges.iter().any(|a| a.charge) {
            let _ = writeln!(x, "        <ram:ChargeTotalAmount>{}</ram:ChargeTotalAmount>", fmt_cents(t.charge_total));
        }
        if t.allowances_charges.iter().any(|a| !a.charge) {
            let _ = writeln!(x, "        <ram:AllowanceTotalAmount>{}</ram:AllowanceTotalAmount>", fmt_cents(t.allowance_total));
        }
    }
    let _ = writeln!(x, "        <ram:TaxBasisTotalAmount>{}</ram:TaxBasisTotalAmount>", fmt_cents(t.tax_basis));
    let _ = writeln!(x, "        <ram:TaxTotalAmount currencyID=\"{}\">{}</ram:TaxTotalAmount>", t.currency, fmt_cents(t.tax_total));
    let _ = writeln!(x, "        <ram:GrandTotalAmount>{}</ram:GrandTotalAmount>", fmt_cents(t.grand_total));
    if !min && t.prepaid != 0 {
        let _ = writeln!(x, "        <ram:TotalPrepaidAmount>{}</ram:TotalPrepaidAmount>", fmt_cents(t.prepaid));
    }
    let _ = writeln!(x, "        <ram:DuePayableAmount>{}</ram:DuePayableAmount>", fmt_cents(t.due));
    x.push_str("      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n");
}

/// Payment terms text (BT-20) in the document language, with XRechnung `#SKONTO#` lines first.
fn payment_terms(obj: &akku::json::Object, due_days: i32, en: bool) -> Result<String, String> {
    let mut out = String::new();
    let skonto: Vec<&akku::json::Object> = match obj.get("skonto") {
        Some(Json::Object(o)) => vec![o],
        Some(Json::Array(a)) => a.iter().filter_map(Json::as_object).collect(),
        _ => vec![],
    };
    for s in skonto {
        let days = num(s.get("days")).ok_or("`skonto` needs `days` and `percent`")?;
        let pct = num(s.get("percent")).ok_or("`skonto` needs `days` and `percent`")?;
        let _ = writeln!(out, "#SKONTO#TAGE={}#PROZENT={}#", days.round() as i64, fmt_fixed((pct * 100.0).round() as i64, 2, 2));
    }
    if let Some(t) = text(obj, &["payment_terms"]) {
        out.push_str(t);
    } else if en {
        if due_days == 0 {
            out.push_str("Payable immediately without deduction.");
        } else {
            let _ = write!(out, "Payable within {due_days} days without deduction.");
        }
    } else if due_days == 0 {
        out.push_str("Zahlbar sofort ohne Abzug.");
    } else {
        let _ = write!(out, "Zahlbar innerhalb von {due_days} Tagen ohne Abzug.");
    }
    Ok(out)
}

/// XML 1.0 escaping that also drops characters XML cannot carry (C0 controls except
/// TAB/LF/CR, U+FFFE, U+FFFF).
pub(crate) fn esc_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Split a combined `"10115 Berlin"` into `("10115", "Berlin")` when no explicit `zip` was given.
/// Understands DACH (`D-10115`), Dutch (`1012 AB`), Swedish/Czech (`114 55`), Polish/Portuguese
/// (`00-950`, `1000-001`) postcodes.
fn split_zip_city(city: &str, explicit_zip: Option<&str>) -> (String, String) {
    if let Some(z) = explicit_zip {
        return (z.trim().to_string(), city.trim().to_string());
    }
    let trimmed = city.trim();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() < 2 {
        return (String::new(), trimmed.to_string());
    }
    let rest_from = |n: usize| tokens[n..].join(" ");
    let first = tokens[0];
    let first = ["D-", "A-", "CH-", "L-", "B-", "F-", "I-", "NL-"]
        .iter()
        .find_map(|p| first.strip_prefix(p))
        .unwrap_or(first);
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    // Dutch "1012 AB Amsterdam"
    if tokens.len() >= 3 && first.len() == 4 && digits(first) && tokens[1].len() == 2 && tokens[1].bytes().all(|b| b.is_ascii_uppercase()) {
        return (format!("{first} {}", tokens[1]), rest_from(2));
    }
    // Swedish / Czech / Slovak / Greek "114 55 Stockholm"
    if tokens.len() >= 3 && first.len() == 3 && digits(first) && tokens[1].len() == 2 && digits(tokens[1]) {
        return (format!("{first} {}", tokens[1]), rest_from(2));
    }
    // Polish / Portuguese "00-950 Warszawa", "1000-001 Lisboa"
    if let Some((a, b)) = first.split_once('-')
        && digits(a)
        && digits(b)
        && (2..=4).contains(&a.len())
        && (3..=3).contains(&b.len())
    {
        return (first.to_string(), rest_from(1));
    }
    if (4..=6).contains(&first.len()) && digits(first) {
        return (first.to_string(), rest_from(1));
    }
    (String::new(), trimmed.to_string())
}

/// VAT identifier with a European country prefix (`DE123456789`, `ATU12345678`, `CHE-123.456.789`).
/// Local tax numbers (`42/123/45678`) and register numbers (`HRB 12345`) are rejected.
fn is_eu_vat_id(s: &str) -> bool {
    let c = compact_id(s);
    let c = c.strip_suffix("MWST").or_else(|| c.strip_suffix("TVA")).or_else(|| c.strip_suffix("IVA")).unwrap_or(&c);
    if c.len() < 8 || c.len() > 16 || !c.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let (prefix, rest) = c.split_at(2);
    VAT_PREFIXES.contains(&prefix) && rest.bytes().filter(u8::is_ascii_digit).count() >= 7
}

/// Map common German/English invoice units to UN/ECE Recommendation 20/21 codes. Codes given
/// directly (`C62`, `HUR`, `XPP`, …) are passed through; unknown words are an error rather than
/// a silent `C62`.
fn map_unit_code(unit: Option<&str>) -> Result<String, String> {
    let Some(raw) = unit.map(str::trim) else { return Ok("C62".into()) };
    let u = raw.to_lowercase();
    let code = match u.trim_end_matches('.') {
        "" | "pauschal" | "psch" | "pausch" | "ls" | "lump sum" | "flat" | "flat rate" | "einheit" | "unit" | "units"
        | "x" | "mal" | "lizenz" | "lizenzen" | "license" | "licence" | "licenses" | "pos" | "position" => "C62",
        "h" | "std" | "stunde" | "stunden" | "hr" | "hrs" | "hour" | "hours" => "HUR",
        "min" | "minute" | "minuten" | "minutes" => "MIN",
        "s" | "sek" | "sekunde" | "sekunden" | "sec" | "second" | "seconds" => "SEC",
        "d" | "tag" | "tage" | "day" | "days" | "pt" | "personentag" | "personentage" => "DAY",
        "woche" | "wochen" | "week" | "weeks" => "WEE",
        "monat" | "monate" | "month" | "months" => "MON",
        "jahr" | "jahre" | "year" | "years" => "ANN",
        "stk" | "stück" | "stueck" | "pcs" | "pc" | "piece" | "pieces" | "st" => "H87",
        "kg" | "kilogramm" | "kilogram" => "KGM",
        "g" | "gramm" | "gram" => "GRM",
        "t" | "tonne" | "tonnen" | "ton" => "TNE",
        "mm" => "MMT",
        "cm" => "CMT",
        "m" | "meter" | "metre" => "MTR",
        "km" | "kilometer" => "KMT",
        "m2" | "m²" | "qm" => "MTK",
        "m3" | "m³" | "cbm" => "MTQ",
        "l" | "liter" | "litre" => "LTR",
        "ml" | "milliliter" => "MLT",
        "kwh" => "KWH",
        "paar" | "pair" | "pairs" => "PR",
        "set" | "sets" | "satz" => "SET",
        "paket" | "pakete" | "package" | "pack" | "pkg" => "XPK",
        "karton" | "kartons" | "carton" | "box" => "XCT",
        "palette" | "paletten" | "pallet" => "XPX",
        "rolle" | "rollen" | "roll" => "XRO",
        "flasche" | "flaschen" | "bottle" => "XBO",
        "blatt" | "sheet" | "sheets" => "ST",
        _ => {
            // Raw UN/ECE code like `C62`, `E48`, `XPP` – accepted when written in capitals.
            let is_code = (2..=3).contains(&raw.len())
                && raw.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                && raw.bytes().any(|b| b.is_ascii_uppercase());
            if is_code {
                return Ok(raw.to_string());
            }
            return Err(format!(
                "unknown unit `{raw}`: use a UN/ECE Rec. 20 code (e.g. C62 piece, HUR hour, DAY day, KGM kg) or a common word like Std., Stk., Tag, kg"
            ));
        }
    };
    Ok(code.to_string())
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

fn valid_ymd(y: i32, m: u8, d: u8) -> bool {
    (1900..=2999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

/// Parse `YYYY-MM-DD` (optionally with a time part) or `DD.MM.YYYY` with real calendar checks.
pub fn parse_iso_date(raw: &str) -> Result<(i32, u8, u8), String> {
    let s = raw.trim();
    let err = || format!("invalid date `{raw}` (expected YYYY-MM-DD or DD.MM.YYYY)");
    let parts: Option<(i32, u8, u8)> = if let Some((y, rest)) = s.split_once('-') {
        rest.split_once('-').and_then(|(m, d)| {
            let d = d.split(['T', ' ']).next().unwrap_or(d);
            Some((y.parse().ok()?, m.parse().ok()?, d.parse().ok()?))
        })
    } else if let Some((d, rest)) = s.split_once('.') {
        rest.split_once('.').and_then(|(m, y)| Some((y.trim().parse().ok()?, m.parse().ok()?, d.parse().ok()?)))
    } else {
        None
    };
    match parts {
        Some((y, m, d)) if valid_ymd(y, m, d) => Ok((y, m, d)),
        _ => Err(err()),
    }
}

/// A single performance date, a period (`2026-11-01..2026-11-30`, `01.11.2026 – 30.11.2026`,
/// `… bis …`, ISO `start/end`) or a month (`2026-11`, `11/2026`, `11.2026`).
pub fn parse_service_date(raw: &str) -> Result<ServiceDate, String> {
    let s = raw.trim();
    if let Ok(d) = parse_iso_date(s) {
        return Ok(ServiceDate::Day(d));
    }
    for sep in ["..", " bis ", " to ", " – ", " — ", " - ", "–", "—", "/"] {
        if let Some((a, b)) = s.split_once(sep)
            && let (Ok(a), Ok(b)) = (parse_iso_date(a), parse_iso_date(b))
        {
            if b < a {
                return Err(format!("service period `{raw}` ends before it starts"));
            }
            return Ok(ServiceDate::Period(a, b));
        }
    }
    let month = if let Some((y, m)) = s.split_once('-') {
        y.parse::<i32>().ok().zip(m.parse::<u8>().ok())
    } else if let Some((m, y)) = s.split_once(['/', '.']) {
        y.parse::<i32>().ok().zip(m.parse::<u8>().ok())
    } else {
        None
    };
    if let Some((y, m)) = month
        && valid_ymd(y, m, 1)
    {
        return Ok(ServiceDate::Period((y, m, 1), (y, m, days_in_month(y, m))));
    }
    Err(format!(
        "`service_date` `{raw}` is neither a date (2026-11-30, 30.11.2026), a period (2026-11-01..2026-11-30) nor a month (2026-11)"
    ))
}

/// Howard Hinnant's civil-from-days / days-from-civil algorithm (exact Gregorian calendar math).
fn add_days((y, m, d): (i32, u8, u8), delta: i32) -> (i32, u8, u8) {
    let y0 = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y0 >= 0 { y0 } else { y0 - 399 } / 400;
    let yoe = (y0 - era * 400) as u64;
    let m0 = m as u64;
    let doy = (153 * (if m0 > 2 { m0 - 3 } else { m0 + 9 }) + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let z = era * 146097 + doe as i64 - 719468 + delta as i64;

    let z2 = z + 719468;
    let era2 = if z2 >= 0 { z2 } else { z2 - 146096 } / 146097;
    let doe2 = (z2 - era2 * 146097) as u64;
    let yoe2 = (doe2 - doe2 / 1460 + doe2 / 36524 - doe2 / 146096) / 365;
    let y2 = yoe2 as i64 + era2 * 400;
    let doy2 = doe2 - (365 * yoe2 + yoe2 / 4 - yoe2 / 100);
    let mp = (5 * doy2 + 2) / 153;
    let d2 = doy2 - (153 * mp + 2) / 5 + 1;
    let m2 = if mp < 10 { mp + 3 } else { mp - 9 };
    let y_out = (y2 + if m2 <= 2 { 1 } else { 0 }) as i32;
    (y_out, m2 as u8, d2 as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen_xml(raw: &str) -> Result<String, String> {
        let json = akku::json::parse(raw).unwrap();
        render_xml_from_json(json.as_object().unwrap())
    }

    const XR: &str = r#"{
        "profile": "xrechnung",
        "number": "RE-2026-042",
        "date": "2026-12-20",
        "due_days": 14,
        "vat": 19,
        "buyer_reference": "991-12345-67",
        "sender": {
            "name": "Muster Studio GmbH", "street": "Hauptstr. 1", "city": "10115 Berlin",
            "email": "rechnung@muster.de", "phone": "+49 30 123456",
            "iban": "DE89 3704 0044 0532 0130 00", "bic": "COBADEFFXXX", "tax_id": "DE123456789"
        },
        "customer": { "name": "Behörde & Co. AG", "street": "Marktplatz 5", "city": "80331 München", "email": "eingang@behoerde.de" },
        "items": [
            { "text": "Konzeption & Design", "qty": 4, "unit": "Std.", "price": 125.00 },
            { "text": "Druckvorstufe", "qty": 1, "unit": "Pauschal", "price": 300.00 }
        ]
    }"#;

    #[test]
    fn zugferd_en16931_and_xrechnung_xml_totals_and_structure() {
        let xml = gen_xml(XR).unwrap();
        assert!(xml.contains("urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0"));
        assert!(xml.contains("<ram:BuyerReference>991-12345-67</ram:BuyerReference>"));
        assert!(xml.contains("<ram:PostcodeCode>10115</ram:PostcodeCode>"));
        assert!(xml.contains("<ram:CityName>Berlin</ram:CityName>"));
        assert!(xml.contains("<ram:ID schemeID=\"VA\">DE123456789</ram:ID>"));
        assert!(xml.contains("<ram:IBANID>DE89370400440532013000</ram:IBANID>"));
        assert!(xml.contains("<ram:URIID schemeID=\"EM\">eingang@behoerde.de</ram:URIID>"));
        assert!(xml.contains("unitCode=\"HUR\""));
        assert!(xml.contains("Behörde &amp; Co. AG"));
        // 2026-12-20 + 14 days = 2027-01-03
        assert!(xml.contains("<udt:DateTimeString format=\"102\">20270103</udt:DateTimeString>"));
        assert!(xml.contains("<ram:LineTotalAmount>800.00</ram:LineTotalAmount>"));
        assert!(xml.contains("<ram:TaxTotalAmount currencyID=\"EUR\">152.00</ram:TaxTotalAmount>"));
        assert!(xml.contains("<ram:GrandTotalAmount>952.00</ram:GrandTotalAmount>"));
    }

    #[test]
    fn xrechnung_reports_missing_mandatory_fields() {
        let raw = XR.replace("\"buyer_reference\": \"991-12345-67\",", "").replace("\"phone\": \"+49 30 123456\",", "");
        let err = gen_xml(&raw).unwrap_err();
        assert!(err.contains("BT-10") && err.contains("BR-DE-6"), "{err}");
        let raw = XR.replace("\"iban\": \"DE89 3704 0044 0532 0130 00\", ", "");
        assert!(gen_xml(&raw).unwrap_err().contains("BR-DE-1"));
    }

    #[test]
    fn zugferd_kleinunternehmer_uses_category_e_without_vatex_o() {
        let xml = gen_xml(
            r#"{
            "profile": "en16931", "number": "KU-2026-01", "date": "2026-03-01", "small_business": true,
            "sender": { "name": "Solo Studio", "city": "20095 Hamburg", "tax_id": "42/123/45678", "iban": "DE89370400440532013000" },
            "customer": { "name": "Kunde GmbH", "city": "50667 Köln" },
            "items": [{ "text": "Beratung", "qty": 2, "price": 100.00 }]
        }"#,
        )
        .unwrap();
        assert!(xml.contains("<ram:ID schemeID=\"FC\">42/123/45678</ram:ID>"));
        assert!(xml.contains("<ram:CategoryCode>E</ram:CategoryCode>"));
        assert!(xml.contains("§ 19 UStG"));
        assert!(!xml.contains("VATEX-EU-O"), "§ 19 UStG is an exemption (E), not outside scope (O)");
        assert!(xml.contains("<ram:TaxTotalAmount currencyID=\"EUR\">0.00</ram:TaxTotalAmount>"));
        assert!(xml.contains("<ram:GrandTotalAmount>200.00</ram:GrandTotalAmount>"));
    }

    #[test]
    fn minimum_profile_only_emits_allowed_elements() {
        let xml = gen_xml(&XR.replace("\"xrechnung\"", "\"minimum\"")).unwrap();
        assert!(!xml.contains("IncludedSupplyChainTradeLineItem"));
        assert!(!xml.contains("PostcodeCode") && !xml.contains("CityName") && !xml.contains("LineOne"));
        assert!(!xml.contains("URIUniversalCommunication") && !xml.contains("DefinedTradeContact"));
        assert!(!xml.contains("PaymentMeans") && !xml.contains("LineTotalAmount"));
        assert!(xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(xml.contains("<ram:CountryID>DE</ram:CountryID>"));
        assert!(xml.contains("<ram:GrandTotalAmount>952.00</ram:GrandTotalAmount>"));
        let wl = super::render_xml_from_json(akku::json::parse(&XR.replace("\"xrechnung\"", "\"basic-wl\"")).unwrap().as_object().unwrap()).unwrap();
        assert!(!wl.contains("DefinedTradeContact") && !wl.contains("IncludedSupplyChainTradeLineItem"));
        assert!(wl.contains("<ram:CityName>Berlin</ram:CityName>"));
    }

    #[test]
    fn credit_note_negative_prices_and_references() {
        let raw = XR
            .replace("\"due_days\": 14,", "\"due_days\": 14, \"type_code\": \"384\", \"preceding_invoice\": {\"number\": \"RE-2026-001\", \"date\": \"2026-11-02\"}, \"order_reference\": \"PO-77\",")
            .replace("\"price\": 300.00", "\"price\": -300.00");
        let xml = gen_xml(&raw).unwrap();
        assert!(xml.contains("<ram:TypeCode>384</ram:TypeCode>"));
        assert!(xml.contains("<ram:IssuerAssignedID>RE-2026-001</ram:IssuerAssignedID>"));
        assert!(xml.contains("<qdt:DateTimeString format=\"102\">20261102</qdt:DateTimeString>"));
        assert!(xml.contains("<ram:BuyerOrderReferencedDocument><ram:IssuerAssignedID>PO-77</ram:IssuerAssignedID>"));
        assert!(xml.contains("<ram:ChargeAmount>300.00</ram:ChargeAmount>"), "BR-27: price stays positive");
        assert!(xml.contains("unitCode=\"C62\">-1</ram:BilledQuantity>"));
        assert!(xml.contains("<ram:LineTotalAmount>-300.00</ram:LineTotalAmount>"));
        assert!(xml.contains("<ram:LineTotalAmount>200.00</ram:LineTotalAmount>"));
        let bad = XR.replace("\"due_days\": 14,", "\"type_code\": \"999\",");
        assert!(xml_err(&bad).contains("type_code"));
    }

    fn xml_err(raw: &str) -> String {
        gen_xml(raw).unwrap_err()
    }

    #[test]
    fn categories_allowances_skonto_period_and_units() {
        let raw = XR
            .replace(
                "\"vat\": 19,",
                "\"vat\": 19, \"service_date\": \"2026-11-01..2026-11-30\", \"skonto\": {\"days\": 7, \"percent\": 2}, \"allowances\": [{\"amount\": 50, \"reason\": \"Treuerabatt\"}], \"charges\": [{\"amount\": 10}], \"lang\": \"en\",",
            )
            .replace("\"unit\": \"Pauschal\"", "\"unit\": \"XPP\"");
        let xml = gen_xml(&raw).unwrap();
        assert!(xml.contains("<ram:BillingSpecifiedPeriod><ram:StartDateTime><udt:DateTimeString format=\"102\">20261101</udt:DateTimeString>"));
        assert!(!xml.contains("ActualDeliverySupplyChainEvent"));
        assert!(xml.contains("#SKONTO#TAGE=7#PROZENT=2.00#\nPayable within 14 days without deduction."));
        assert!(xml.contains("<ram:Reason>Treuerabatt</ram:Reason>"));
        assert!(xml.contains("<ram:AllowanceTotalAmount>50.00</ram:AllowanceTotalAmount>"));
        assert!(xml.contains("<ram:ChargeTotalAmount>10.00</ram:ChargeTotalAmount>"));
        // 800 − 50 + 10 = 760 → 19 % = 144.40
        assert!(xml.contains("<ram:TaxBasisTotalAmount>760.00</ram:TaxBasisTotalAmount>"));
        assert!(xml.contains("<ram:GrandTotalAmount>904.40</ram:GrandTotalAmount>"));
        assert!(xml.contains("unitCode=\"XPP\""));

        let rc = XR.replace("\"vat\": 19,", "\"tax_category\": \"AE\",").replace("\"email\": \"eingang@behoerde.de\"", "\"email\": \"eingang@behoerde.de\", \"vat_id\": \"ATU12345678\"");
        let rc_xml = gen_xml(&rc).unwrap();
        assert!(rc_xml.contains("<ram:CategoryCode>AE</ram:CategoryCode>") && rc_xml.contains("VATEX-EU-AE"));
        assert!(rc_xml.contains("<ram:GrandTotalAmount>800.00</ram:GrandTotalAmount>"));
        assert!(xml_err(&XR.replace("\"vat\": 19,", "\"tax_category\": \"AE\",")).contains("BR-AE-02"));
        assert!(xml_err(&XR.replace("\"unit\": \"Std.\"", "\"unit\": \"Wolken\"")).contains("unknown unit"));
    }

    #[test]
    fn helpers_dates_vat_ids_zip_and_escaping() {
        assert!(parse_iso_date("2026-02-31").is_err());
        assert!(parse_iso_date("2028-02-29").is_ok());
        assert!(parse_iso_date("2026-02-29").is_err());
        assert_eq!(parse_iso_date("31.12.2026"), Ok((2026, 12, 31)));
        assert_eq!(parse_service_date("2026-11"), Ok(ServiceDate::Period((2026, 11, 1), (2026, 11, 30))));
        assert_eq!(parse_service_date("01.02.2028 bis 29.02.2028"), Ok(ServiceDate::Period((2028, 2, 1), (2028, 2, 29))));
        assert!(parse_service_date("im Dezember").is_err());
        assert!(is_eu_vat_id("DE123456789") && is_eu_vat_id("ATU12345678") && is_eu_vat_id("CHE-123.456.789 MWST"));
        assert!(!is_eu_vat_id("HRB12345") && !is_eu_vat_id("42/123/45678") && !is_eu_vat_id("XX123456789"));
        assert_eq!(split_zip_city("1012 AB Amsterdam", None), ("1012 AB".into(), "Amsterdam".into()));
        assert_eq!(split_zip_city("D-10115 Berlin", None), ("10115".into(), "Berlin".into()));
        assert_eq!(split_zip_city("00-950 Warszawa", None), ("00-950".into(), "Warszawa".into()));
        assert_eq!(split_zip_city("114 55 Stockholm", None), ("114 55".into(), "Stockholm".into()));
        assert_eq!(esc_xml("a\u{1}b\u{8}<c>\n"), "ab&lt;c&gt;\n");
    }
}
