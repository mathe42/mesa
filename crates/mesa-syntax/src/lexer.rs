//! Turns source text into tokens. See `spec/grammar.ebnf`, section "Lexik".

use std::fmt;

use crate::diag::{Diagnostic, codes};
use crate::span::{FileId, Span};

/// Reserved words. All of them are unusable as names, including some that
/// the MVP does not use yet (`ctx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kw {
    Enum,
    Table,
    Record,
    Query,
    Txn,
    Key,
    Ref,
    Index,
    Unique,
    Let,
    Else,
    Abort,
    If,
    Return,
    And,
    Or,
    Not,
    True,
    False,
    Auto,
    Exists,
    Now,
    Filter,
    Map,
    Limit,
    Get,
    Insert,
    Update,
    Delete,
    Ctx,
}

impl Kw {
    pub const ALL: &[(&str, Kw)] = &[
        ("enum", Kw::Enum),
        ("table", Kw::Table),
        ("record", Kw::Record),
        ("query", Kw::Query),
        ("txn", Kw::Txn),
        ("key", Kw::Key),
        ("ref", Kw::Ref),
        ("index", Kw::Index),
        ("unique", Kw::Unique),
        ("let", Kw::Let),
        ("else", Kw::Else),
        ("abort", Kw::Abort),
        ("if", Kw::If),
        ("return", Kw::Return),
        ("and", Kw::And),
        ("or", Kw::Or),
        ("not", Kw::Not),
        ("true", Kw::True),
        ("false", Kw::False),
        ("auto", Kw::Auto),
        ("exists", Kw::Exists),
        ("now", Kw::Now),
        ("filter", Kw::Filter),
        ("map", Kw::Map),
        ("limit", Kw::Limit),
        ("get", Kw::Get),
        ("insert", Kw::Insert),
        ("update", Kw::Update),
        ("delete", Kw::Delete),
        ("ctx", Kw::Ctx),
    ];

    pub fn as_str(self) -> &'static str {
        Kw::ALL
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(s, _)| *s)
            .expect("every keyword is listed")
    }

    fn lookup(word: &str) -> Option<Kw> {
        Kw::ALL.iter().find(|(s, _)| *s == word).map(|(_, k)| *k)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    Int(u64),
    Str(String),
    Kw(Kw),
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Lt,
    Gt,
    Le,
    Ge,
    EqEq,
    Ne,
    Eq,
    Comma,
    Colon,
    Dot,
    DotDot,
    Question,
    Arrow,
    Pipe,
    Minus,
    Eof,
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sym = match self {
            Tok::Ident(name) => return write!(f, "Name `{name}`"),
            Tok::Int(v) => return write!(f, "Zahl `{v}`"),
            Tok::Str(_) => return write!(f, "Zeichenkette"),
            Tok::Kw(k) => return write!(f, "Schlüsselwort `{}`", k.as_str()),
            Tok::Eof => return write!(f, "Dateiende"),
            Tok::LBrace => "{",
            Tok::RBrace => "}",
            Tok::LParen => "(",
            Tok::RParen => ")",
            Tok::LBracket => "[",
            Tok::RBracket => "]",
            Tok::Lt => "<",
            Tok::Gt => ">",
            Tok::Le => "<=",
            Tok::Ge => ">=",
            Tok::EqEq => "==",
            Tok::Ne => "!=",
            Tok::Eq => "=",
            Tok::Comma => ",",
            Tok::Colon => ":",
            Tok::Dot => ".",
            Tok::DotDot => "..",
            Tok::Question => "?",
            Tok::Arrow => "->",
            Tok::Pipe => "|>",
            Tok::Minus => "-",
        };
        write!(f, "`{sym}`")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Splits `src` into tokens. The last token is always `Tok::Eof`.
pub fn lex(file: FileId, src: &str) -> Result<Vec<Token>, Diagnostic> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let span = |a: usize, b: usize| Span::new(file, a, b);

    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        let tok = match c {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &src[start..i];
                match Kw::lookup(word) {
                    Some(k) => Tok::Kw(k),
                    None => Tok::Ident(word.to_string()),
                }
            }
            b'0'..=b'9' => {
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let text = &src[start..i];
                match text.parse::<u64>() {
                    Ok(v) => Tok::Int(v),
                    Err(_) => {
                        return Err(Diagnostic::new(
                            codes::NUMBER_TOO_LARGE,
                            "Zahl ist größer als 2^64 - 1",
                            span(start, i),
                            "passt in keinen Zahlentyp",
                            "Zahlen in Mesa sind höchstens `u64`",
                        ));
                    }
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' {
                        // Reserved for escapes, so that adding them later
                        // does not change the meaning of existing literals.
                        return Err(Diagnostic::new(
                            codes::BACKSLASH_IN_STRING,
                            "`\\` ist in Zeichenketten nicht erlaubt",
                            span(i, i + 1),
                            "reserviert",
                            "`\\` ist für spätere Escape-Sequenzen reserviert; im MVP gibt es keine",
                        ));
                    }
                    i += 1;
                }
                if bytes.get(i) != Some(&b'"') {
                    let end = if i > start + 1 && bytes[i - 1] == b'\r' {
                        i - 1
                    } else {
                        i
                    };
                    return Err(Diagnostic::new(
                        codes::UNTERMINATED_STRING,
                        "Zeichenkette ist nicht abgeschlossen",
                        span(start, end),
                        "hier fehlt das schließende `\"`",
                        "eine Zeichenkette endet mit `\"` in derselben Zeile",
                    ));
                }
                i += 1;
                Tok::Str(src[start + 1..i - 1].to_string())
            }
            _ => {
                let two = bytes.get(i + 1).copied();
                let (tok, len) = match (c, two) {
                    (b'{', _) => (Tok::LBrace, 1),
                    (b'}', _) => (Tok::RBrace, 1),
                    (b'(', _) => (Tok::LParen, 1),
                    (b')', _) => (Tok::RParen, 1),
                    (b'[', _) => (Tok::LBracket, 1),
                    (b']', _) => (Tok::RBracket, 1),
                    (b',', _) => (Tok::Comma, 1),
                    (b':', _) => (Tok::Colon, 1),
                    (b'?', _) => (Tok::Question, 1),
                    (b'.', Some(b'.')) => (Tok::DotDot, 2),
                    (b'.', _) => (Tok::Dot, 1),
                    (b'=', Some(b'=')) => (Tok::EqEq, 2),
                    (b'=', _) => (Tok::Eq, 1),
                    (b'!', Some(b'=')) => (Tok::Ne, 2),
                    (b'<', Some(b'=')) => (Tok::Le, 2),
                    (b'<', _) => (Tok::Lt, 1),
                    (b'>', Some(b'=')) => (Tok::Ge, 2),
                    (b'>', _) => (Tok::Gt, 1),
                    (b'-', Some(b'>')) => (Tok::Arrow, 2),
                    (b'-', _) => (Tok::Minus, 1),
                    (b'|', Some(b'>')) => (Tok::Pipe, 2),
                    _ => {
                        let ch = src[start..].chars().next().expect("not at end");
                        return Err(Diagnostic::new(
                            codes::UNEXPECTED_CHAR,
                            format!("unerwartetes Zeichen `{ch}`"),
                            span(start, start + ch.len_utf8()),
                            "dieses Zeichen gehört nicht zur Sprache",
                            "außerhalb von Zeichenketten und Kommentaren sind nur ASCII-Namen, Zahlen und die Symbole aus spec/grammar.ebnf erlaubt",
                        ));
                    }
                };
                i += len;
                tok
            }
        };
        out.push(Token {
            tok,
            span: span(start, i),
        });
    }
    out.push(Token {
        tok: Tok::Eof,
        span: span(bytes.len(), bytes.len()),
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(0, src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn symbols_and_words() {
        assert_eq!(
            toks("a |> b->c .. . == = != <= < >= > ?"),
            vec![
                Tok::Ident("a".into()),
                Tok::Pipe,
                Tok::Ident("b".into()),
                Tok::Arrow,
                Tok::Ident("c".into()),
                Tok::DotDot,
                Tok::Dot,
                Tok::EqEq,
                Tok::Eq,
                Tok::Ne,
                Tok::Le,
                Tok::Lt,
                Tok::Ge,
                Tok::Gt,
                Tok::Question,
                Tok::Eof,
            ]
        );
    }

    #[test]
    fn keywords_comments_literals() {
        assert_eq!(
            toks("let x // comment\r\n= \"\" 42 ctx _"),
            vec![
                Tok::Kw(Kw::Let),
                Tok::Ident("x".into()),
                Tok::Eq,
                Tok::Str(String::new()),
                Tok::Int(42),
                Tok::Kw(Kw::Ctx),
                Tok::Ident("_".into()),
                Tok::Eof,
            ]
        );
    }

    #[test]
    fn spans_are_byte_offsets() {
        let t = lex(3, "  abc").unwrap();
        assert_eq!(t[0].span, Span::new(3, 2, 5));
    }

    #[test]
    fn errors() {
        assert_eq!(
            lex(0, "\"abc").unwrap_err().code,
            codes::UNTERMINATED_STRING
        );
        assert_eq!(lex(0, "a ä").unwrap_err().code, codes::UNEXPECTED_CHAR);
        assert_eq!(
            lex(0, "\"a\\b\"").unwrap_err().code,
            codes::BACKSLASH_IN_STRING
        );
        assert_eq!(lex(0, "a | b").unwrap_err().code, codes::UNEXPECTED_CHAR);
        assert_eq!(
            lex(0, "99999999999999999999").unwrap_err().code,
            codes::NUMBER_TOO_LARGE
        );
    }
}
