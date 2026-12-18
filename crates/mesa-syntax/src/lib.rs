//! Lexer, parser and AST with source spans for the Mesa language.
//!
//! The grammar is specified in `spec/grammar.ebnf`.

pub mod ast;
pub mod diag;
pub mod lexer;
mod parser;
pub mod span;

pub use diag::{Code, Diagnostic, Label, Severity};
pub use parser::parse;
pub use span::{FileId, Ident, Span};
