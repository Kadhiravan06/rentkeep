//! FTS5 query sanitizing and index helpers.

/// Turn free-form user input into a safe FTS5 MATCH expression: each
/// whitespace-separated term is wrapped in double quotes with internal quotes
/// doubled, and terms are joined by spaces (implicit AND).
pub fn sanitize_fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_terms_and_escapes_internal_quotes() {
        assert_eq!(sanitize_fts_query("tap kitchen"), "\"tap\" \"kitchen\"");
        assert_eq!(sanitize_fts_query("a\"b"), "\"a\"\"b\"");
        assert_eq!(sanitize_fts_query("   "), "");
    }
}
