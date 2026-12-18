//! Code generation (MVP concept, section 6; ADR 0003).
//!
//! From the L-IR (schema, signatures) and the P-IR (plans) of a project it
//! writes Rust source: the server library with one function per operation
//! and the `Service` impl, the server's `main`, and `api.json`. The client
//! is generated from `api.json` alone ([`client`]), so a client for
//! another language needs nothing else.
//!
//! The generator does not reason about the language: the P-IR decides
//! every access and check, the generator writes them out in order. Each
//! generated function names its source position and shows its plan.
//! Code is built with `quote` and printed with `prettyplease`.

pub mod api;
pub mod client;
mod names;
pub mod server;
mod wire;

use std::fmt;

/// The settings a generated server starts with, from `[server]` in
/// `mesa.toml`; the command line overrides them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerDefaults {
    pub socket: String,
    pub data_dir: String,
    pub map_size: usize,
}

/// Something the generator cannot write. The checker rules it out for the
/// MVP language, so this names a gap of the generator, not a user error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodegenError(pub String);

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Codegenerator: {}", self.0)
    }
}

impl std::error::Error for CodegenError {}

/// A size in bytes from `mesa.toml`: a number, optionally followed by
/// `KiB`, `MiB` or `GiB`.
pub fn parse_size(s: &str) -> Option<usize> {
    let s = s.trim();
    let (digits, factor) = [("GiB", 1usize << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)]
        .iter()
        .find_map(|(suffix, f)| s.strip_suffix(suffix).map(|d| (d.trim(), *f)))
        .unwrap_or((s, 1));
    digits
        .parse::<usize>()
        .ok()?
        .checked_mul(factor)
        .filter(|&n| n > 0)
}

/// Prints tokens as a source file. The tokens come from this crate, so a
/// parse error is a bug of the generator.
pub(crate) fn print(header: &str, tokens: proc_macro2::TokenStream) -> String {
    let file: syn::File =
        syn::parse2(tokens).unwrap_or_else(|e| panic!("the generator built invalid Rust: {e}"));
    let mut out = String::new();
    for line in header.lines() {
        out.push_str("// ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out.push_str(&separate_items(&prettyplease::unparse(&file)));
    out
}

/// prettyplease writes items without blank lines between them; one blank
/// line before every top-level item (with its docs and attributes) makes
/// the file readable.
fn separate_items(code: &str) -> String {
    let is_use = |l: &str| l.starts_with("use ") || l.starts_with("pub use ");
    let is_inner = |l: &str| l.starts_with("//!") || l.starts_with("#![");
    let is_prefix = |l: &str| l.starts_with("///") || l.starts_with("#[");
    let mut out = String::with_capacity(code.len() + code.len() / 20);
    let mut prev: Option<&str> = None;
    for line in code.lines() {
        let top = !line.is_empty() && !line.starts_with([' ', '}', ')', ']']);
        if let Some(p) = prev {
            let attached =
                is_prefix(p) || (is_use(p) && is_use(line)) || (is_inner(p) && is_inner(line));
            // An item inside an impl or module after the end of the
            // previous one.
            let indent = line.len() - line.trim_start().len();
            let inner_item = indent > 0
                && p.len() - p.trim_start().len() == indent
                && p.trim_start() == "}"
                && !line.trim_start().starts_with(['}', ')', ']']);
            if (top && !attached) || inner_item {
                out.push('\n');
            }
        }
        out.push_str(line);
        out.push('\n');
        prev = Some(line);
    }
    out
}

#[cfg(test)]
mod tests;
