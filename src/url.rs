//! URL normalization and search engine query builder for MDF Browser.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchEngine {
    Google = 0,
    DuckDuckGo = 1,
    Bing = 2,
    Wikipedia = 3,
    Yahoo = 4,
    Yandex = 5,
}

impl SearchEngine {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::DuckDuckGo,
            2 => Self::Bing,
            3 => Self::Wikipedia,
            4 => Self::Yahoo,
            5 => Self::Yandex,
            _ => Self::Google,
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let encoded = percent_encode_query(query.trim());
        match self {
            Self::Google => format!("https://www.google.com/search?q={encoded}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded}"),
            Self::Bing => format!("https://www.bing.com/search?q={encoded}"),
            Self::Wikipedia => format!("https://en.wikipedia.org/w/index.php?search={encoded}"),
            Self::Yahoo => format!("https://search.yahoo.com/search?p={encoded}"),
            Self::Yandex => format!("https://yandex.com/search/?text={encoded}"),
        }
    }
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            b => {
                out.push('%');
                out.push(hex_digit(b >> 4));
                out.push(hex_digit(b & 0x0f));
            }
        }
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

/// Resolves user input from the address bar into a navigable URL or search URL.
pub fn resolve_input(raw: &str, engine: SearchEngine) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "mdf://home".to_string();
    }

    if trimmed.starts_with("mdf://") {
        return trimmed.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://") {
        return trimmed.to_string();
    }
    // Reject potentially dangerous schemes by treating them as searches.
    if lower.starts_with("javascript:") || lower.starts_with("data:") {
        return engine.search_url(trimmed);
    }
    if !trimmed.contains(' ') && looks_like_host(trimmed) {
        let scheme = if lower.starts_with("localhost") || is_ipv4_prefix(trimmed) {
            "http"
        } else {
            "https"
        };
        return format!("{scheme}://{trimmed}");
    }
    engine.search_url(trimmed)
}

pub fn resolve_custom_input(
    raw: &str,
    engine: SearchEngine,
    custom_engines: &[crate::state::CustomSearchEngine],
    default_custom_id: usize,
) -> String {
    let trimmed = raw.trim();
    for custom in custom_engines {
        if custom.enabled
            && !custom.shortcut.is_empty()
            && trimmed
                .to_ascii_lowercase()
                .starts_with(&custom.shortcut.to_ascii_lowercase())
        {
            let query = trimmed[custom.shortcut.len()..].trim();
            return custom
                .url_template
                .replace("%s", &percent_encode_query(query))
                .replace("{searchTerms}", &percent_encode_query(query));
        }
    }
    if let Some(custom) = custom_engines
        .iter()
        .find(|custom| custom.enabled && custom.id == default_custom_id)
    {
        let query = trimmed;
        if !query.is_empty() {
            return custom
                .url_template
                .replace("%s", &percent_encode_query(query))
                .replace("{searchTerms}", &percent_encode_query(query));
        }
    }
    resolve_input(raw, engine)
}

fn looks_like_host(s: &str) -> bool {
    let host_part = s.split(['/', '?', '#']).next().unwrap_or("");
    let host_only = host_part.split(':').next().unwrap_or("");
    if host_only.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if is_ipv4_prefix(host_only) {
        return true;
    }
    if let Some((_, tld)) = host_only.rsplit_once('.') {
        !tld.is_empty() && tld.chars().all(|c| c.is_ascii_alphabetic())
    } else {
        false
    }
}

fn is_ipv4_prefix(s: &str) -> bool {
    let host_only = s.split(['/', '?', '#', ':']).next().unwrap_or("");
    let parts: Vec<&str> = host_only.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_urls_and_searches() {
        assert_eq!(resolve_input("", SearchEngine::Google), "mdf://home");
        assert_eq!(resolve_input("example.com", SearchEngine::Google), "https://example.com");
        assert_eq!(resolve_input("localhost:8080/app", SearchEngine::Google), "http://localhost:8080/app");
        assert_eq!(resolve_input("192.168.1.1", SearchEngine::Google), "http://192.168.1.1");
        assert_eq!(resolve_input("192.168.10.1", SearchEngine::Google), "http://192.168.10.1");
        assert_eq!(
            resolve_input("rust lang", SearchEngine::Wikipedia),
            "https://en.wikipedia.org/w/index.php?search=rust+lang"
        );
        let custom = crate::state::CustomSearchEngine {
            id: 101,
            name: "Example".into(),
            shortcut: "@example".into(),
            url_template: "https://example.com/?q=%s".into(),
            enabled: true,
        };
        assert_eq!(
            resolve_custom_input(
                "@example rust lang",
                SearchEngine::Google,
                &[custom],
                0,
            ),
            "https://example.com/?q=rust+lang"
        );
        assert_eq!(
            resolve_input("rust lang", SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=rust+lang"
        );
        assert!(resolve_input("javascript:alert(1)", SearchEngine::Google).starts_with("https://www.google.com/search"));
    }
}
