//! Elements the user hides on a site, kept as one CSS selector each.

use std::collections::HashMap;

pub const MAX_HIDE_SELECTOR_BYTES: usize = 2048;

/// A selector a hide rule may hold. Each becomes page CSS followed by
/// `{display:none!important;}`, and a brace, at-rule, semicolon, comment or
/// trailing backslash are escaped.
pub fn is_hide_selector(selector: &str) -> bool {
    if selector.trim().is_empty()
        || selector.len() > MAX_HIDE_SELECTOR_BYTES
        || selector.contains("/*")
        || selector.contains("*/")
    {
        return false;
    }
    let mut escaped = false;
    for ch in selector.chars() {
        match (escaped, ch) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '{' | '}' | '@' | ';') => return false,
            _ => {}
        }
    }
    !escaped
}

/// The rules with only selectors a hide rule may hold, and no empty sites.
pub fn sanitize_hide_rules(rules: HashMap<String, Vec<String>>) -> HashMap<String, Vec<String>> {
    rules
        .into_iter()
        .filter_map(|(site, selectors)| {
            let kept: Vec<String> = selectors
                .into_iter()
                .filter(|selector| is_hide_selector(selector))
                .collect();
            (!kept.is_empty()).then_some((site, kept))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selector_can_only_hide() {
        for kept in [
            "#ad",
            "div.banner > span:nth-of-type(2)",
            r"#main > .md\:flex",
            r".a\{b",
            r"#a\@b\;c",
            "[data-x=\"1\"]",
        ] {
            assert!(is_hide_selector(kept), "{kept}");
        }
        let long = "a".repeat(MAX_HIDE_SELECTOR_BYTES + 1);
        for refused in [
            "",
            "  ",
            "x{} body::before{content:'Call us'}",
            "@import url(https://evil.example/x.css);",
            "a; b",
            "x}",
            r"x\\{",
            "x /*",
            "*/ y",
            r"x\",
            long.as_str(),
        ] {
            assert!(!is_hide_selector(refused), "{refused}");
        }
    }

    #[test]
    fn sites_keep_only_selectors_that_hide() {
        let rules = HashMap::from([
            (
                "bank.example".to_owned(),
                vec!["#ad".to_owned(), "x{} body{color:red}".to_owned()],
            ),
            ("evil.example".to_owned(), vec!["x}".to_owned()]),
        ]);
        assert_eq!(
            sanitize_hide_rules(rules),
            HashMap::from([("bank.example".to_owned(), vec!["#ad".to_owned()])])
        );
    }
}
