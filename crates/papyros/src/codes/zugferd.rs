//! Pure-Rust UN/CEFACT CII (D16B) electronic invoice XML generator for
//! **ZUGFeRD 2.3 / Factur-X 1.07** and **XRechnung 3.0** (EN 16931).
//!
//! Zero external dependencies; mathematically consistent commercial rounding
//! (`LineTotalAmount == TaxBasisTotalAmount`, `GrandTotalAmount == Basis + Tax`),
//! ISO 13616 IBAN Mod-97 validation, automatic DACH postal code splitting,
//! UN/ECE Recommendation 20 unit mapping, and Kleinunternehmer (§ 19 UStG) support.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::Json;
use super::payloads::validate_iban;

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

    pub fn business_process_urn(self) -> Option<&'static str> {
        match self {
            Self::XRechnung => Some("urn:fdc:peppol.eu:2017:poacc:billing:01:1.0"),
            _ => None,
        }
    }

    pub fn includes_lines(self) -> bool {
        matches!(self, Self::Basic | Self::En16931 | Self::XRechnung)
    }
}

/// Generate UN/CEFACT CII XML from a JSON invoice object (matching `din5008-invoice` fields).
pub fn render_xml_from_json(obj: &akku::json::Object) -> Result<String, String> {
    let profile = match obj.get("profile") {
        Some(Json::Bool(true)) | None => ZugferdProfile::En16931,
        Some(Json::String(s)) if !s.trim().is_empty() => ZugferdProfile::parse(s)?,
        _ => ZugferdProfile::En16931,
    };

    let number = req_str(obj, "number", "invoice number (BT-1)")?;
    let type_code = opt_str(obj, "type_code").unwrap_or("380");
    let issue_date_raw = req_str(obj, "date", "invoice date (BT-2)")?;
    let (iy, im, id) = parse_iso_date(issue_date_raw)?;
    let issue_102 = format!("{iy:04}{im:02}{id:02}");

    let service_102 = match opt_str(obj, "service_date") {
        Some(s) => match parse_iso_date(s) {
            Ok((y, m, d)) => format!("{y:04}{m:02}{d:02}"),
            Err(_) => issue_102.clone(),
        },
        None => issue_102.clone(),
    };

    let due_days = opt_num(obj, "due_days").map(|n| n.round() as i32).unwrap_or(14);
    let (dy, dm, dd) = add_days(iy, im, id, due_days);
    let due_102 = format!("{dy:04}{dm:02}{dd:02}");

    let currency = opt_str(obj, "currency").unwrap_or("EUR").to_ascii_uppercase();
    let default_vat = opt_num(obj, "vat").unwrap_or(19.0);
    let small_business = obj.get("small_business").and_then(Json::as_bool).unwrap_or(false);
    let buyer_reference = opt_str(obj, "buyer_reference");
    let note = opt_str(obj, "note");

    let sender = obj
        .get("sender")
        .and_then(Json::as_object)
        .ok_or_else(|| "ZUGFeRD requires `sender` object (BT-27..BT-35)".to_string())?;
    let customer = obj
        .get("customer")
        .and_then(Json::as_object)
        .ok_or_else(|| "ZUGFeRD requires `customer` object (BT-44..BT-55)".to_string())?;

    let seller_name = req_str(sender, "name", "sender.name (BT-27)")?;
    let seller_street = opt_str(sender, "street");
    let (seller_zip, seller_city) = split_zip_city(opt_str(sender, "city").unwrap_or(""), opt_str(sender, "zip"));
    let seller_country = opt_str(sender, "country").unwrap_or("DE").to_ascii_uppercase();
    let seller_tax_id = opt_str(sender, "tax_id");
    let seller_iban = opt_str(sender, "iban");
    let seller_bic = opt_str(sender, "bic");
    let seller_email = opt_str(sender, "email");
    let seller_phone = opt_str(sender, "phone");
    let seller_contact = opt_str(sender, "contact").or(Some(seller_name));

    let buyer_name = req_str(customer, "name", "customer.name (BT-44)")?;
    let buyer_street = opt_str(customer, "street");
    let (buyer_zip, buyer_city) = split_zip_city(opt_str(customer, "city").unwrap_or(""), opt_str(customer, "zip"));
    let buyer_country = opt_str(customer, "country").unwrap_or("DE").to_ascii_uppercase();
    let buyer_email = opt_str(customer, "email");
    let buyer_number = opt_str(customer, "number");

    // Validate IBAN via ISO 13616 Mod-97 if present
    let normalized_iban = match seller_iban {
        Some(raw) => {
            let clean: String = raw.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_ascii_uppercase()).collect();
            validate_iban(&clean)?;
            Some(clean)
        }
        None => None,
    };

    // Parse line items and compute exact commercial-rounded totals
    let items_arr = obj
        .get("items")
        .and_then(Json::as_array)
        .ok_or_else(|| "ZUGFeRD requires `items` array".to_string())?;
    if items_arr.is_empty() {
        return Err("ZUGFeRD requires at least one invoice line item".into());
    }

    struct LineItem {
        id: usize,
        name: String,
        qty: f64,
        unit_code: &'static str,
        price: f64,
        line_total: i64, // in cents
        tax_cat: &'static str,
        tax_rate: f64,
    }

    let mut lines = Vec::with_capacity(items_arr.len());
    // Group tax bases by (category, rate_bp) so mixed VAT rates work cleanly
    let mut tax_groups: BTreeMap<(&'static str, i64), i64> = BTreeMap::new();
    let mut net_total_cents: i64 = 0;

    for (idx, item_val) in items_arr.iter().enumerate() {
        let item = item_val
            .as_object()
            .ok_or_else(|| format!("ZUGFeRD item #{} must be an object", idx + 1))?;
        let text = opt_str(item, "text")
            .or_else(|| opt_str(item, "description"))
            .or_else(|| opt_str(item, "name"))
            .ok_or_else(|| format!("ZUGFeRD item #{} requires `text` or `description`", idx + 1))?;
        let qty = opt_num(item, "qty").unwrap_or(1.0);
        let price = opt_num(item, "price").ok_or_else(|| format!("ZUGFeRD item #{} requires `price`", idx + 1))?;
        let unit_code = map_unit_code(opt_str(item, "unit"));
        let line_total = round_cents(qty * price);

        let (tax_cat, tax_rate) = if small_business {
            ("E", 0.0)
        } else {
            let r = opt_num(item, "vat").unwrap_or(default_vat);
            if r <= 0.0 { ("Z", 0.0) } else { ("S", r) }
        };
        let rate_bp = (tax_rate * 100.0).round() as i64;
        *tax_groups.entry((tax_cat, rate_bp)).or_insert(0) += line_total;
        net_total_cents += line_total;

        lines.push(LineItem {
            id: idx + 1,
            name: text.to_string(),
            qty,
            unit_code,
            price,
            line_total,
            tax_cat,
            tax_rate,
        });
    }

    let mut tax_breakdown = Vec::with_capacity(tax_groups.len());
    let mut tax_total_cents: i64 = 0;
    for ((cat, rate_bp), basis_cents) in tax_groups {
        let rate = rate_bp as f64 / 100.0;
        let calc_cents = round_cents((basis_cents as f64) * rate / 10000.0);
        tax_total_cents += calc_cents;
        tax_breakdown.push((cat, rate, basis_cents, calc_cents));
    }
    let grand_total_cents = net_total_cents + tax_total_cents;

    // Emit UN/CEFACT CrossIndustryInvoice (strict XSD sequence!)
    let mut xml = String::with_capacity(4096);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<rsm:CrossIndustryInvoice \
         xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
         xmlns:qdt=\"urn:un:unece:uncefact:data:standard:QualifiedDataType:100\" \
         xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
         xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">\n",
    );

    // 1. ExchangedDocumentContext
    xml.push_str("  <rsm:ExchangedDocumentContext>\n");
    if let Some(bp) = profile.business_process_urn() {
        let _ = writeln!(
            xml,
            "    <ram:BusinessProcessSpecifiedDocumentContextParameter><ram:ID>{bp}</ram:ID></ram:BusinessProcessSpecifiedDocumentContextParameter>"
        );
    }
    let _ = writeln!(
        xml,
        "    <ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>{}</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter>",
        profile.guideline_urn()
    );
    xml.push_str("  </rsm:ExchangedDocumentContext>\n");

    // 2. ExchangedDocument
    xml.push_str("  <rsm:ExchangedDocument>\n");
    let _ = writeln!(xml, "    <ram:ID>{}</ram:ID>", esc_xml(number));
    let _ = writeln!(xml, "    <ram:TypeCode>{}</ram:TypeCode>", esc_xml(type_code));
    let _ = writeln!(
        xml,
        "    <ram:IssueDateTime><udt:DateTimeString format=\"102\">{issue_102}</udt:DateTimeString></ram:IssueDateTime>"
    );
    if let Some(n) = note {
        let _ = writeln!(xml, "    <ram:IncludedNote><ram:Content>{}</ram:Content></ram:IncludedNote>", esc_xml(n));
    }
    if small_business {
        xml.push_str(
            "    <ram:IncludedNote><ram:Content>Gemäß § 19 UStG wird keine Umsatzsteuer berechnet.</ram:Content><ram:SubjectCode>REG</ram:SubjectCode></ram:IncludedNote>\n",
        );
    }
    xml.push_str("  </rsm:ExchangedDocument>\n");

    // 3. SupplyChainTradeTransaction
    xml.push_str("  <rsm:SupplyChainTradeTransaction>\n");

    // 3a. Line Items (Basic, EN 16931, XRechnung)
    if profile.includes_lines() {
        for li in &lines {
            xml.push_str("    <ram:IncludedSupplyChainTradeLineItem>\n");
            let _ = writeln!(
                xml,
                "      <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>",
                li.id
            );
            let _ = writeln!(
                xml,
                "      <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>",
                esc_xml(&li.name)
            );
            let _ = writeln!(
                xml,
                "      <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{:.2}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>",
                li.price
            );
            let _ = writeln!(
                xml,
                "      <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"{}\">{}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>",
                li.unit_code,
                fmt_qty(li.qty)
            );
            xml.push_str("      <ram:SpecifiedLineTradeSettlement>\n");
            let _ = writeln!(
                xml,
                "        <ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{}</ram:CategoryCode><ram:RateApplicablePercent>{:.2}</ram:RateApplicablePercent></ram:ApplicableTradeTax>",
                li.tax_cat, li.tax_rate
            );
            let _ = writeln!(
                xml,
                "        <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>",
                fmt_cents(li.line_total)
            );
            xml.push_str("      </ram:SpecifiedLineTradeSettlement>\n");
            xml.push_str("    </ram:IncludedSupplyChainTradeLineItem>\n");
        }
    }

    // 3b. ApplicableHeaderTradeAgreement
    xml.push_str("    <ram:ApplicableHeaderTradeAgreement>\n");
    if let Some(bref) = buyer_reference.or(if profile == ZugferdProfile::XRechnung { Some(number) } else { None }) {
        let _ = writeln!(xml, "      <ram:BuyerReference>{}</ram:BuyerReference>", esc_xml(bref));
    }

    // SellerTradeParty
    xml.push_str("      <ram:SellerTradeParty>\n");
    let _ = writeln!(xml, "        <ram:Name>{}</ram:Name>", esc_xml(seller_name));
    if profile != ZugferdProfile::Minimum && (seller_contact.is_some() || seller_phone.is_some() || seller_email.is_some()) {
        xml.push_str("        <ram:DefinedTradeContact>\n");
        if let Some(c) = seller_contact {
            let _ = writeln!(xml, "          <ram:PersonName>{}</ram:PersonName>", esc_xml(c));
        }
        if let Some(p) = seller_phone {
            let _ = writeln!(
                xml,
                "          <ram:TelephoneUniversalCommunication><ram:CompleteNumber>{}</ram:CompleteNumber></ram:TelephoneUniversalCommunication>",
                esc_xml(p)
            );
        }
        if let Some(e) = seller_email {
            let _ = writeln!(
                xml,
                "          <ram:EmailURIUniversalCommunication><ram:URIID>{}</ram:URIID></ram:EmailURIUniversalCommunication>",
                esc_xml(e)
            );
        }
        xml.push_str("        </ram:DefinedTradeContact>\n");
    }
    xml.push_str("        <ram:PostalTradeAddress>\n");
    if !seller_zip.is_empty() {
        let _ = writeln!(xml, "          <ram:PostcodeCode>{}</ram:PostcodeCode>", esc_xml(&seller_zip));
    }
    if let Some(st) = seller_street {
        let _ = writeln!(xml, "          <ram:LineOne>{}</ram:LineOne>", esc_xml(st));
    }
    if !seller_city.is_empty() {
        let _ = writeln!(xml, "          <ram:CityName>{}</ram:CityName>", esc_xml(&seller_city));
    }
    let _ = writeln!(xml, "          <ram:CountryID>{}</ram:CountryID>", esc_xml(&seller_country));
    xml.push_str("        </ram:PostalTradeAddress>\n");
    if let Some(e) = seller_email {
        let _ = writeln!(
            xml,
            "        <ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
            esc_xml(e)
        );
    }
    if let Some(tid) = seller_tax_id {
        let clean_tid = tid.trim();
        let scheme = if is_eu_vat_id(clean_tid) { "VA" } else { "FC" };
        let _ = writeln!(
            xml,
            "        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"{scheme}\">{}</ram:ID></ram:SpecifiedTaxRegistration>",
            esc_xml(clean_tid)
        );
    }
    xml.push_str("      </ram:SellerTradeParty>\n");

    // BuyerTradeParty
    xml.push_str("      <ram:BuyerTradeParty>\n");
    if let Some(bn) = buyer_number {
        let _ = writeln!(xml, "        <ram:ID>{}</ram:ID>", esc_xml(bn));
    }
    let _ = writeln!(xml, "        <ram:Name>{}</ram:Name>", esc_xml(buyer_name));
    if profile != ZugferdProfile::Minimum {
        xml.push_str("        <ram:PostalTradeAddress>\n");
        if !buyer_zip.is_empty() {
            let _ = writeln!(xml, "          <ram:PostcodeCode>{}</ram:PostcodeCode>", esc_xml(&buyer_zip));
        }
        if let Some(st) = buyer_street {
            let _ = writeln!(xml, "          <ram:LineOne>{}</ram:LineOne>", esc_xml(st));
        }
        if !buyer_city.is_empty() {
            let _ = writeln!(xml, "          <ram:CityName>{}</ram:CityName>", esc_xml(&buyer_city));
        }
        let _ = writeln!(xml, "          <ram:CountryID>{}</ram:CountryID>", esc_xml(&buyer_country));
        xml.push_str("        </ram:PostalTradeAddress>\n");
        if let Some(e) = buyer_email {
            let _ = writeln!(
                xml,
                "        <ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
                esc_xml(e)
            );
        }
    }
    xml.push_str("      </ram:BuyerTradeParty>\n");
    xml.push_str("    </ram:ApplicableHeaderTradeAgreement>\n");

    // 3c. ApplicableHeaderTradeDelivery
    if profile != ZugferdProfile::Minimum {
        xml.push_str("    <ram:ApplicableHeaderTradeDelivery>\n");
        let _ = writeln!(
            xml,
            "      <ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime><udt:DateTimeString format=\"102\">{service_102}</udt:DateTimeString></ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent>"
        );
        xml.push_str("    </ram:ApplicableHeaderTradeDelivery>\n");
    } else {
        xml.push_str("    <ram:ApplicableHeaderTradeDelivery/>\n");
    }

    // 3d. ApplicableHeaderTradeSettlement
    xml.push_str("    <ram:ApplicableHeaderTradeSettlement>\n");
    if profile != ZugferdProfile::Minimum {
        let _ = writeln!(xml, "      <ram:PaymentReference>{}</ram:PaymentReference>", esc_xml(number));
    }
    let _ = writeln!(xml, "      <ram:InvoiceCurrencyCode>{}</ram:InvoiceCurrencyCode>", esc_xml(&currency));

    if profile != ZugferdProfile::Minimum {
        xml.push_str("      <ram:SpecifiedTradeSettlementPaymentMeans>\n");
        if let Some(iban) = &normalized_iban {
            xml.push_str("        <ram:TypeCode>58</ram:TypeCode>\n");
            let _ = writeln!(
                xml,
                "        <ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayeePartyCreditorFinancialAccount>",
                esc_xml(iban)
            );
            if let Some(bic) = seller_bic {
                let _ = writeln!(
                    xml,
                    "        <ram:PayeeSpecifiedCreditorFinancialInstitution><ram:BICID>{}</ram:BICID></ram:PayeeSpecifiedCreditorFinancialInstitution>",
                    esc_xml(bic.trim())
                );
            }
        } else {
            xml.push_str("        <ram:TypeCode>30</ram:TypeCode>\n");
        }
        xml.push_str("      </ram:SpecifiedTradeSettlementPaymentMeans>\n");

        for (cat, rate, basis_cents, calc_cents) in &tax_breakdown {
            xml.push_str("      <ram:ApplicableTradeTax>\n");
            let _ = writeln!(xml, "        <ram:CalculatedAmount>{}</ram:CalculatedAmount>", fmt_cents(*calc_cents));
            xml.push_str("        <ram:TypeCode>VAT</ram:TypeCode>\n");
            if small_business && *cat == "E" {
                xml.push_str("        <ram:ExemptionReason>Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.</ram:ExemptionReason>\n");
            }
            let _ = writeln!(xml, "        <ram:BasisAmount>{}</ram:BasisAmount>", fmt_cents(*basis_cents));
            let _ = writeln!(xml, "        <ram:CategoryCode>{cat}</ram:CategoryCode>");
            if small_business && *cat == "E" {
                xml.push_str("        <ram:ExemptionReasonCode>VATEX-EU-O</ram:ExemptionReasonCode>\n");
            }
            let _ = writeln!(xml, "        <ram:RateApplicablePercent>{rate:.2}</ram:RateApplicablePercent>");
            xml.push_str("      </ram:ApplicableTradeTax>\n");
        }

        xml.push_str("      <ram:SpecifiedTradePaymentTerms>\n");
        let _ = writeln!(
            xml,
            "        <ram:Description>Zahlbar innerhalb von {due_days} Tagen ohne Abzug.</ram:Description>"
        );
        let _ = writeln!(
            xml,
            "        <ram:DueDateDateTime><udt:DateTimeString format=\"102\">{due_102}</udt:DateTimeString></ram:DueDateDateTime>"
        );
        xml.push_str("      </ram:SpecifiedTradePaymentTerms>\n");
    }

    xml.push_str("      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n");
    if profile != ZugferdProfile::Minimum {
        let _ = writeln!(xml, "        <ram:LineTotalAmount>{}</ram:LineTotalAmount>", fmt_cents(net_total_cents));
    }
    let _ = writeln!(xml, "        <ram:TaxBasisTotalAmount>{}</ram:TaxBasisTotalAmount>", fmt_cents(net_total_cents));
    let _ = writeln!(
        xml,
        "        <ram:TaxTotalAmount currencyID=\"{}\">{}</ram:TaxTotalAmount>",
        esc_xml(&currency),
        fmt_cents(tax_total_cents)
    );
    let _ = writeln!(xml, "        <ram:GrandTotalAmount>{}</ram:GrandTotalAmount>", fmt_cents(grand_total_cents));
    let _ = writeln!(xml, "        <ram:DuePayableAmount>{}</ram:DuePayableAmount>", fmt_cents(grand_total_cents));
    xml.push_str("      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n");
    xml.push_str("    </ram:ApplicableHeaderTradeSettlement>\n");
    xml.push_str("  </rsm:SupplyChainTradeTransaction>\n");
    xml.push_str("</rsm:CrossIndustryInvoice>\n");

    Ok(xml)
}

fn req_str<'a>(obj: &'a akku::json::Object, key: &str, label: &str) -> Result<&'a str, String> {
    opt_str(obj, key).ok_or_else(|| format!("ZUGFeRD requires non-empty `{label}`"))
}

fn opt_str<'a>(obj: &'a akku::json::Object, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn opt_num(obj: &akku::json::Object, key: &str) -> Option<f64> {
    match obj.get(key) {
        Some(Json::Number(n)) => Some(n.as_f64()),
        Some(Json::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

fn round_cents(eur: f64) -> i64 {
    // Commercial rounding (half away from zero) matching din5008-invoice & line-items
    let scaled = eur * 100.0;
    if scaled >= 0.0 {
        (scaled + 0.5 + 1e-9).floor() as i64
    } else {
        (scaled - 0.5 - 1e-9).ceil() as i64
    }
}

fn fmt_cents(cents: i64) -> String {
    let neg = cents < 0;
    let abs = cents.unsigned_abs();
    if neg {
        format!("-{}.{:02}", abs / 100, abs % 100)
    } else {
        format!("{}.{:02}", abs / 100, abs % 100)
    }
}

fn fmt_qty(q: f64) -> String {
    if (q - q.round()).abs() < 1e-6 {
        format!("{:.0}", q.round())
    } else {
        format!("{q:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn esc_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Split German/DACH combined `"10115 Berlin"` into `("10115", "Berlin")` if no explicit `zip` was given.
fn split_zip_city(city: &str, explicit_zip: Option<&str>) -> (String, String) {
    if let Some(z) = explicit_zip {
        return (z.trim().to_string(), city.trim().to_string());
    }
    let trimmed = city.trim();
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace) {
        let clean = first.trim_start_matches("D-").trim_start_matches("A-").trim_start_matches("CH-");
        if (4..=6).contains(&clean.len()) && clean.bytes().all(|b| b.is_ascii_digit()) && !rest.trim().is_empty() {
            return (clean.to_string(), rest.trim().to_string());
        }
    }
    (String::new(), trimmed.to_string())
}

/// Detect EU VAT ID (e.g. `DE123456789`, `ATU12345678`) vs local tax number (`FC`).
fn is_eu_vat_id(s: &str) -> bool {
    let compact: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    let b = compact.as_bytes();
    b.len() >= 8 && b[0].is_ascii_alphabetic() && b[1].is_ascii_alphabetic() && b[2..].iter().all(|c| c.is_ascii_alphanumeric())
}

/// Map common German/English invoice units to UN/ECE Recommendation 20 codes.
fn map_unit_code(unit: Option<&str>) -> &'static str {
    let Some(u) = unit.map(|s| s.trim().to_ascii_lowercase()) else {
        return "C62"; // one / unit
    };
    match u.as_str() {
        "h" | "std" | "std." | "stunde" | "stunden" | "hr" | "hrs" | "hour" | "hours" | "hur" => "HUR",
        "d" | "tag" | "tage" | "day" | "days" | "pt" | "personentag" | "personentage" => "DAY",
        "woche" | "wochen" | "week" | "weeks" | "wee" => "WEE",
        "monat" | "monate" | "month" | "months" | "mon" => "MON",
        "jahr" | "jahre" | "year" | "years" | "ann" => "ANN",
        "stk" | "stk." | "stück" | "stueck" | "pcs" | "piece" | "pieces" | "h87" => "H87",
        "kg" | "kgm" => "KGM",
        "g" | "grm" => "GRM",
        "m" | "meter" | "mtr" => "MTR",
        "km" | "kmt" => "KMT",
        "m2" | "m²" | "qm" | "mtk" => "MTK",
        "l" | "liter" | "ltr" => "LTR",
        "pauschal" | "psch" | "psch." | "ls" | "c62" | "" => "C62",
        _ => "C62",
    }
}

fn parse_iso_date(raw: &str) -> Result<(i32, u8, u8), String> {
    let s = raw.trim();
    // Accept YYYY-MM-DD or DD.MM.YYYY
    if let Some((y, rest)) = s.split_once('-')
        && let Some((m, d)) = rest.split_once('-')
    {
        let yi: i32 = y.parse().map_err(|_| format!("invalid date `{raw}`"))?;
        let mi: u8 = m.parse().map_err(|_| format!("invalid date `{raw}`"))?;
        let di: u8 = d.split('T').next().unwrap_or(d).parse().map_err(|_| format!("invalid date `{raw}`"))?;
        if (1..=12).contains(&mi) && (1..=31).contains(&di) {
            return Ok((yi, mi, di));
        }
    }
    if let Some((d, rest)) = s.split_once('.')
        && let Some((m, y)) = rest.split_once('.')
    {
        let di: u8 = d.parse().map_err(|_| format!("invalid date `{raw}`"))?;
        let mi: u8 = m.parse().map_err(|_| format!("invalid date `{raw}`"))?;
        let yi: i32 = y.parse().map_err(|_| format!("invalid date `{raw}`"))?;
        if (1..=12).contains(&mi) && (1..=31).contains(&di) {
            return Ok((yi, mi, di));
        }
    }
    Err(format!("ZUGFeRD: invalid date `{raw}` (expected YYYY-MM-DD)"))
}

/// Howard Hinnant's civil-from-days / days-from-civil algorithm (exact Gregorian calendar math).
fn add_days(y: i32, m: u8, d: u8, delta: i32) -> (i32, u8, u8) {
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

    #[test]
    fn zugferd_en16931_and_xrechnung_xml_totals_and_structure() {
        let raw = r#"{
            "profile": "xrechnung",
            "number": "RE-2026-042",
            "date": "2026-12-20",
            "due_days": 14,
            "vat": 19,
            "buyer_reference": "991-12345-67",
            "sender": {
                "name": "Muster Studio GmbH",
                "street": "Hauptstr. 1",
                "city": "10115 Berlin",
                "email": "rechnung@muster.de",
                "phone": "+49 30 123456",
                "iban": "DE89 3704 0044 0532 0130 00",
                "bic": "COBADEFFXXX",
                "tax_id": "DE123456789"
            },
            "customer": {
                "name": "Behörde & Co. AG",
                "street": "Marktplatz 5",
                "city": "80331 München",
                "email": "eingang@behoerde.de"
            },
            "items": [
                { "text": "Konzeption & Design", "qty": 4, "unit": "Std.", "price": 125.00 },
                { "text": "Druckvorstufe", "qty": 1, "unit": "Pauschal", "price": 300.00 }
            ]
        }"#;
        let json = akku::json::parse(raw).unwrap();
        let xml = render_xml_from_json(json.as_object().unwrap()).unwrap();

        assert!(xml.contains("urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0"));
        assert!(xml.contains("<ram:BuyerReference>991-12345-67</ram:BuyerReference>"));
        assert!(xml.contains("<ram:PostcodeCode>10115</ram:PostcodeCode>"));
        assert!(xml.contains("<ram:CityName>Berlin</ram:CityName>"));
        assert!(xml.contains("<ram:ID schemeID=\"VA\">DE123456789</ram:ID>"));
        assert!(xml.contains("<ram:IBANID>DE89370400440532013000</ram:IBANID>"));
        assert!(xml.contains("unitCode=\"HUR\""));
        assert!(xml.contains("Behörde &amp; Co. AG"));
        // 2026-12-20 + 14 days = 2027-01-03!
        assert!(xml.contains("<udt:DateTimeString format=\"102\">20270103</udt:DateTimeString>"));
        // 4*125 + 300 = 800.00 net, 19% = 152.00 tax, 952.00 gross
        assert!(xml.contains("<ram:LineTotalAmount>800.00</ram:LineTotalAmount>"));
        assert!(xml.contains("<ram:TaxTotalAmount currencyID=\"EUR\">152.00</ram:TaxTotalAmount>"));
        assert!(xml.contains("<ram:GrandTotalAmount>952.00</ram:GrandTotalAmount>"));
    }

    #[test]
    fn zugferd_kleinunternehmer_uses_category_e_and_vatex() {
        let raw = r#"{
            "profile": "en16931",
            "number": "KU-2026-01",
            "date": "2026-03-01",
            "small_business": true,
            "sender": { "name": "Solo Studio", "city": "20095 Hamburg", "tax_id": "42/123/45678", "iban": "DE89370400440532013000" },
            "customer": { "name": "Kunde GmbH", "city": "50667 Köln" },
            "items": [{ "text": "Beratung", "qty": 2, "price": 100.00 }]
        }"#;
        let json = akku::json::parse(raw).unwrap();
        let xml = render_xml_from_json(json.as_object().unwrap()).unwrap();
        assert!(xml.contains("<ram:ID schemeID=\"FC\">42/123/45678</ram:ID>"));
        assert!(xml.contains("<ram:CategoryCode>E</ram:CategoryCode>"));
        assert!(xml.contains("<ram:ExemptionReasonCode>VATEX-EU-O</ram:ExemptionReasonCode>"));
        assert!(xml.contains("<ram:TaxTotalAmount currencyID=\"EUR\">0.00</ram:TaxTotalAmount>"));
        assert!(xml.contains("<ram:GrandTotalAmount>200.00</ram:GrandTotalAmount>"));
    }
}
