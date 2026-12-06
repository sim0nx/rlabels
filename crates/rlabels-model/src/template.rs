//! `{{name}}` placeholders in text and barcode data. Spaces inside the braces are ignored; a `{{`
//! without a closing `}}` is plain text.

use std::borrow::Cow;

/// The placeholder names in `text`, in order of appearance, without duplicates.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    scan(text, |piece| {
        if let Piece::Field(name) = piece
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_owned());
        }
    });
    names
}

/// `text` with every placeholder replaced by `lookup(name)`. A name `lookup` does not know stays
/// as written, so a design without data shows its placeholders.
pub fn expand<'a>(text: &'a str, lookup: impl Fn(&str) -> Option<Cow<'a, str>>) -> String {
    let mut out = String::with_capacity(text.len());
    scan(text, |piece| match piece {
        Piece::Literal(s) => out.push_str(s),
        Piece::Field(name) => match lookup(name) {
            Some(value) => out.push_str(&value),
            None => {
                out.push_str("{{");
                out.push_str(name);
                out.push_str("}}");
            }
        },
    });
    out
}

enum Piece<'a> {
    Literal(&'a str),
    Field(&'a str),
}

fn scan<'a>(text: &'a str, mut f: impl FnMut(Piece<'a>)) {
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        let body = &rest[at + 2..];
        let Some(end) = body.find("}}") else { break };
        let name = body[..end].trim();
        if name.is_empty() || name.contains(['{', '}']) {
            // Not a placeholder here: keep one brace and look again from the next.
            f(Piece::Literal(&rest[..at + 1]));
            rest = &rest[at + 1..];
            continue;
        }
        f(Piece::Literal(&rest[..at]));
        f(Piece::Field(name));
        rest = &body[end + 2..];
    }
    f(Piece::Literal(rest));
}

/// Rewrites the version 1 syntax (`${name}`, `$$` for `$`) as `{{name}}`, for file migration.
pub fn from_dollar_syntax(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some(tail) = after.strip_prefix('$') {
            out.push('$');
            rest = tail;
        } else if let Some(body) = after.strip_prefix('{')
            && let Some(end) = body.find('}')
        {
            out.push_str("{{");
            out.push_str(body[..end].trim());
            out.push_str("}}");
            rest = &body[end + 1..];
        } else {
            out.push('$');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_expands_fields() {
        let t = "Item {{ name }}: {{sku}} {{name}} costs ${5}, {{}} {{missing";
        assert_eq!(placeholders(t), ["name", "sku"]);
        let out = expand(t, |n| match n {
            "name" => Some("Bolt".into()),
            _ => None,
        });
        assert_eq!(out, "Item Bolt: {{sku}} Bolt costs ${5}, {{}} {{missing");
    }

    #[test]
    fn nested_braces_find_the_inner_field() {
        assert_eq!(placeholders("{{{a}}}"), ["a"]);
        assert_eq!(expand("{{{a}}}", |_| Some("x".into())), "{x}");
    }

    #[test]
    fn converts_dollar_syntax() {
        assert_eq!(from_dollar_syntax("A ${ name } $$5 ${x"), "A {{name}} $5 ${x");
    }
}
