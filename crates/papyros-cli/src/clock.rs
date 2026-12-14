//! Heutiges Datum in der lokalen Zeitzone (für `today` in Rechnungen und Briefen).

/// Heutiges Datum in der **lokalen** Zeitzone.
///
/// `today` landet in Rechnungen und Briefen; in UTC wäre es kurz nach
/// Mitternacht einen Tag daneben. Den Versatz zur Ortszeit liefert unter Unix
/// `libc::localtime_r` – `libc` ist über akku/typst ohnehin im Abhängigkeitsbaum,
/// damit kommt keine neue Crate dazu.
pub fn today() -> Option<(i32, u8, u8)> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(civil_from_unix(secs, utc_offset_secs()))
}

/// Versatz der lokalen Zeitzone zu UTC in Sekunden (0, wenn nicht ermittelbar).
///
/// Ohne Unix (oder wenn die C-Bibliothek nichts liefert) bleibt es bei UTC – das
/// ist immer noch besser als ein geratenes Datum.
#[cfg(unix)]
pub fn utc_offset_secs() -> i64 {
    // `localtime_r` füllt `tm` mit der Ortszeit zum Zeitstempel; `tm_gmtoff`
    // ist der zugehörige Versatz in Sekunden (inkl. Sommerzeit).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as libc::time_t).unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `secs` und `&mut tm` sind gültige, lokale Werte; `localtime_r`
    // schreibt ausschließlich in `tm` und liest `secs`.
    let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
    if ok { tm.tm_gmtoff as i64 } else { 0 }
}

/// Ohne Unix gibt es keinen `localtime_r`: dann bleibt es bei UTC.
#[cfg(not(unix))]
pub fn utc_offset_secs() -> i64 {
    0
}

/// Datum `(Jahr, Monat, Tag)` für einen Unix-Zeitstempel plus Zeitzonen-Versatz.
///
/// Algorithmus von Howard Hinnant (`civil_from_days`), nur um den Versatz
/// verschoben – dadurch ist die Umrechnung ohne Uhr und ohne Zeitzone testbar.
pub fn civil_from_unix(secs: i64, utc_offset_secs: i64) -> (i32, u8, u8) {
    let days = (secs + utc_offset_secs).div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((y + i64::from(m <= 2)) as i32, m as u8, d as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_unix_beruecksichtigt_den_zeitzonen_versatz() {
        // 2026-01-01T00:00:00Z
        let secs = 1_767_225_600;
        assert_eq!(civil_from_unix(secs, 0), (2026, 1, 1));
        // Eine Stunde westlich ist noch der 31.12.
        assert_eq!(civil_from_unix(secs, -3600), (2025, 12, 31));
        // Östlich bleibt es der 1.1. (05:30 in Indien).
        assert_eq!(civil_from_unix(secs, 19_800), (2026, 1, 1));
        // Sommerzeit-Versatz und ein Zeitstempel mitten am Tag.
        assert_eq!(civil_from_unix(secs + 43_200, 7_200), (2026, 1, 1));
        // Vor der Epoche (negativer Zeitstempel) darf nichts unter null rutschen.
        assert_eq!(civil_from_unix(-1, 0), (1969, 12, 31));
    }

    #[test]
    fn versatz_zur_ortszeit_ist_plausibel() {
        // Unter Unix liefert `localtime_r` einen echten Versatz; realistisch sind
        // -12 h bis +14 h (mit Sommerzeit). Ohne Unix bleibt es bei 0.
        let versatz = utc_offset_secs();
        assert!((-12 * 3600..=14 * 3600).contains(&versatz), "unplausibler Zeitzonen-Versatz: {versatz}");
    }

    #[test]
    fn today_liegt_auf_dem_lokalen_kalendertag() {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!(today(), Some(civil_from_unix(secs, utc_offset_secs())));
    }
}

