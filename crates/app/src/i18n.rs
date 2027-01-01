//! Texte in Deutsch und Englisch. Im Code stehen die englischen Texte, die deutschen in `assets/de.json`.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

fn table() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("../assets/de.json")).expect("de.json"))
}

pub fn is_german() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

/// `choice`: „de“, „en“ oder leer für die Sprache des Macs.
pub fn set(choice: &str) {
    let german = match choice {
        "de" => true,
        "en" => false,
        _ => objc2_foundation::NSLocale::preferredLanguages()
            .iter()
            .map(|l| l.to_string())
            .find(|l| l.starts_with("de") || l.starts_with("en"))
            .is_some_and(|l| l.starts_with("de")),
    };
    GERMAN.store(german, Ordering::Relaxed);
}

/// Text in der eingestellten Sprache.
pub fn t(text: &str) -> &str {
    if is_german() { table().get(text).map_or(text, String::as_str) } else { text }
}

/// Wie [`t`], `{}` wird der Reihe nach ersetzt.
pub fn tf(text: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut parts = t(text).split("{}");
    out += parts.next().unwrap_or_default();
    for (i, part) in parts.enumerate() {
        out += &values.get(i).map(ToString::to_string).unwrap_or_default();
        out += part;
    }
    out
}

/// Merkt einen Text zum Übersetzen vor, der erst später mit [`t`] angezeigt wird.
pub const fn n(text: &'static str) -> &'static str {
    text
}

/// Anzahl mit Einzahl oder Mehrzahl.
pub fn count(n: u64, one: &str, many: &str) -> String {
    tf(if n == 1 { one } else { many }, &[&number(n)])
}

/// `12345` → `12.345` oder `12,345`
pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(if is_german() { '.' } else { ',' });
        }
        out.push(c);
    }
    out
}

/// Datum `2026-12-04…` → `4. Dez. 2026` oder `Dec 4, 2026`.
pub fn date(iso: &str) -> String {
    const DE: [&str; 12] =
        ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];
    const EN: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some((y, m, d)) = crate::dates::parse(iso) else { return iso.to_owned() };
    let i = m as usize - 1;
    if is_german() { format!("{d}. {} {y}", DE[i]) } else { format!("{} {d}, {y}", EN[i]) }
}

/// Zeitpunkt in der Zeitzone des Macs.
pub fn date_time(iso: &str) -> String {
    let Some(local) = crate::dates::local(iso) else { return date(iso) };
    format!("{}, {}", date(&local), &local[11..16])
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (n as f64, 0);
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    let digits = usize::from(unit > 1);
    let text = format!("{value:.digits$} {}", UNITS[unit]);
    if is_german() { text.replace('.', ",") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alle englischen Texte aus `t("…")`, `tf("…")`, `n("…")` und `count(…, "…", "…")`.
    fn used() -> Vec<(String, String)> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let code = std::fs::read_to_string(entry.path()).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap();
            for start in ["t(", "tf(", "n(", "count("] {
                for (at, _) in code.match_indices(start) {
                    let before = code[..at].chars().next_back().unwrap_or(' ');
                    if before.is_alphanumeric() || before == '_' || before == '.' {
                        continue;
                    }
                    let mut rest = code[at + start.len()..].trim_start();
                    if start == "count(" {
                        // Die Anzahl davor kann selbst Texte enthalten; gesucht ist „{} …“.
                        let end = rest.find(';').unwrap_or(rest.len()).min(400);
                        let Some(quote) = rest.get(..end).and_then(|r| r.find("\"{}")) else { continue };
                        rest = &rest[quote..];
                    }
                    while let Some(body) = rest.strip_prefix('"') {
                        let mut text = String::new();
                        let mut chars = body.char_indices();
                        let mut end = 0;
                        while let Some((i, c)) = chars.next() {
                            match c {
                                '\\' => match chars.next() {
                                    Some((_, 'n')) => text.push('\n'),
                                    Some((_, c)) => text.push(c),
                                    None => {}
                                },
                                '"' => {
                                    end = i + 1;
                                    break;
                                }
                                c => text.push(c),
                            }
                        }
                        out.push((name.clone(), text));
                        rest = body[end..].trim_start_matches([',', ' ', '\n']);
                        if start != "count(" {
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn everything_is_translated() {
        let missing: std::collections::BTreeSet<_> = used()
            .into_iter()
            // Namen von JSON-Feldern in `count(…)` sind keine Texte.
            .filter(|(_, text)| !["", "document_count", "permissions", "zones"].contains(&&**text))
            .filter(|(_, text)| !table().contains_key(text))
            .collect();
        let list: Vec<String> = missing.iter().map(|(f, t)| format!("{f}: {t:?}")).collect();
        assert!(list.is_empty(), "{} ohne Übersetzung:\n{}", list.len(), list.join("\n"));
    }

    #[test]
    fn placeholders_match() {
        for (en, de) in table() {
            assert_eq!(en.matches("{}").count(), de.matches("{}").count(), "{en}");
        }
    }

    #[test]
    fn numbers_and_sizes() {
        assert_eq!(number(1_234_567), "1,234,567");
        assert_eq!(bytes(1_500_000), "1.5 MB");
        assert_eq!(date("2026-12-04"), "Dec 4, 2026");
    }
}
