//! Links an Elementen deuten: Seite im Dokument oder Adresse.
//!
//! Die App öffnet damit angetippte Links, der PDF-Export schreibt daraus echte
//! Link-Anmerkungen (`/URI` bzw. Sprung zur Seite).

/// Ziel eines Links: Seite im Dokument oder Adresse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    Page(usize),
    Url(String),
    Invalid,
}

/// Link deuten: „Seite 3“, „S. 3“, „#3“ oder „3“ springen zur Seite (bei
/// `pages` Seiten); Adressen mit Schema bzw. „example.org“ sind Webadressen.
#[must_use]
pub fn parse(link: &str, pages: usize) -> LinkTarget {
    let l = link.trim();
    let lower = l.to_lowercase();
    let num = ["seite", "s.", "#"]
        .iter()
        .find_map(|p| lower.strip_prefix(p))
        .unwrap_or(&lower)
        .trim();
    if let Ok(n) = num.parse::<usize>() {
        return if (1..=pages).contains(&n) {
            LinkTarget::Page(n - 1)
        } else {
            LinkTarget::Invalid
        };
    }
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        return LinkTarget::Url(l.to_owned());
    }
    if l.contains('.') && !l.contains(char::is_whitespace) && !l.starts_with('.') {
        return LinkTarget::Url(format!("https://{l}"));
    }
    LinkTarget::Invalid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_point_to_pages_or_addresses() {
        assert_eq!(parse("Seite 3", 5), LinkTarget::Page(2));
        assert_eq!(parse(" s. 1 ", 5), LinkTarget::Page(0));
        assert_eq!(parse("#5", 5), LinkTarget::Page(4));
        assert_eq!(parse("6", 5), LinkTarget::Invalid);
        assert_eq!(parse("Seite 0", 5), LinkTarget::Invalid);
        assert_eq!(
            parse("https://example.org/a b", 5),
            LinkTarget::Url("https://example.org/a b".into())
        );
        assert_eq!(
            parse("example.org", 5),
            LinkTarget::Url("https://example.org".into())
        );
        assert_eq!(parse("irgendwas", 5), LinkTarget::Invalid);
    }
}
