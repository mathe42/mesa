//! Rust names for Mesa names.

use proc_macro2::{Ident, Span};

/// Words that cannot be plain identifiers; written as raw identifiers.
const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use", "where",
    "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv", "try",
    "typeof", "unsized", "virtual", "yield",
];

/// A field, parameter or function name as it is (Mesa names are
/// snake_case ASCII).
pub fn snake(name: &str) -> Ident {
    match name {
        // Cannot be raw identifiers.
        "self" | "Self" | "super" | "crate" => Ident::new(&format!("{name}_"), Span::call_site()),
        _ if KEYWORDS.contains(&name) => Ident::new_raw(name, Span::call_site()),
        _ => Ident::new(name, Span::call_site()),
    }
}

/// `open_todos` → `OpenTodos`, `low` → `Low`.
pub fn camel_str(name: &str) -> String {
    name.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

pub fn camel(name: &str) -> Ident {
    ident(&camel_str(name))
}

pub fn ident(name: &str) -> Ident {
    Ident::new(name, Span::call_site())
}

/// `open_todos` → `OPEN_TODOS`.
pub fn shout(name: &str) -> Ident {
    ident(&name.to_ascii_uppercase())
}
