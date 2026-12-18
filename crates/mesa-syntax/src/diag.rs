//! Diagnostics shared by all compiler stages.
//!
//! Codes are stable: tests and later agents rely on them. Never renumber or
//! reuse a code; the registry is documented in `spec/diagnostics.md`.

use std::fmt;

use crate::span::Span;

/// A stable diagnostic code, rendered as `M` followed by four digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Code(pub u16);

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "M{:04}", self.0)
    }
}

/// A labelled source location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

/// How serious a diagnostic is. An error stops the build, a warning is
/// only reported (ADR 0020).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One compiler diagnostic: severity, code, message, primary location,
/// optional secondary locations and a mandatory hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Code,
    pub message: String,
    pub primary: Label,
    pub secondary: Vec<Label>,
    pub hint: String,
}

impl Diagnostic {
    /// An error.
    pub fn new(
        code: Code,
        message: impl Into<String>,
        span: Span,
        label: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            primary: Label {
                span,
                message: label.into(),
            },
            secondary: Vec::new(),
            hint: hint.into(),
        }
    }

    /// A warning: reported, but the build goes on.
    pub fn warning(
        code: Code,
        message: impl Into<String>,
        span: Span,
        label: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            ..Diagnostic::new(code, message, span, label, hint)
        }
    }

    pub fn with_secondary(mut self, span: Span, message: impl Into<String>) -> Self {
        self.secondary.push(Label {
            span,
            message: message.into(),
        });
        self
    }
}

/// The registry of all diagnostic codes.
///
/// Ranges: `M1xxx` lexer and syntax, `M20xx` names and types, `M21xx`
/// queries, `M22xx` transactions, `M23xx` schema, `M24xx` protocol,
/// `M25xx` warnings (the build goes on).
pub mod codes {
    use super::Code;

    // Lexer and syntax.
    pub const UNEXPECTED_CHAR: Code = Code(1001);
    pub const UNTERMINATED_STRING: Code = Code(1002);
    pub const NUMBER_TOO_LARGE: Code = Code(1003);
    pub const UNEXPECTED_TOKEN: Code = Code(1004);
    pub const RESERVED_WORD: Code = Code(1005);
    pub const PIPELINE_ORDER: Code = Code(1006);
    pub const RETURN_NOT_LAST: Code = Code(1007);
    pub const BACKSLASH_IN_STRING: Code = Code(1008);

    // Names and types.
    pub const DUPLICATE_NAME: Code = Code(2001);
    pub const UNKNOWN_TYPE: Code = Code(2002);
    pub const UNKNOWN_TABLE: Code = Code(2003);
    pub const UNKNOWN_FIELD: Code = Code(2004);
    pub const UNKNOWN_NAME: Code = Code(2005);
    pub const UNKNOWN_INDEX: Code = Code(2006);
    pub const UNKNOWN_VARIANT: Code = Code(2007);
    pub const AMBIGUOUS_NAME: Code = Code(2008);
    pub const TXN_ONLY: Code = Code(2009);
    pub const TYPE_MISMATCH: Code = Code(2010);
    pub const LITERAL_OUT_OF_RANGE: Code = Code(2011);
    pub const STR_BOUND_TOO_LARGE: Code = Code(2012);
    pub const ID_MISMATCH: Code = Code(2013);
    pub const TYPE_NOT_ALLOWED: Code = Code(2014);

    // Queries.
    pub const GET_NOT_ON_KEY: Code = Code(2101);
    pub const INDEX_ARG_UNNAMED: Code = Code(2102);
    pub const RETURN_KIND_MISMATCH: Code = Code(2103);
    pub const NOT_A_PREFIX: Code = Code(2104);
    pub const SEQ_WITHOUT_LIMIT: Code = Code(2105);
    pub const WRITE_IN_READ: Code = Code(2106);
    pub const OPTIONAL_IN_CONDITION: Code = Code(2107);
    pub const MAP_MISMATCH: Code = Code(2108);
    pub const LIMIT_NOT_ALLOWED: Code = Code(2109);
    pub const FILTER_FORM: Code = Code(2110);

    // Transactions.
    pub const INSERT_INCOMPLETE: Code = Code(2201);
    pub const UPDATE_KEY: Code = Code(2202);
    pub const ABORT_WITHOUT_NAME: Code = Code(2203);
    pub const AUTO_MISPLACED: Code = Code(2204);
    pub const STATEMENT_FORM: Code = Code(2205);
    pub const RETURN_MISMATCH: Code = Code(2206);
    pub const ROW_NOT_READ: Code = Code(2207);

    // Schema.
    pub const KEY_COUNT: Code = Code(2301);
    pub const KEY_NOT_U64: Code = Code(2302);
    pub const OPTIONAL_IN_KEY: Code = Code(2303);
    pub const REF_WITHOUT_INDEX: Code = Code(2304);
    pub const REF_TARGET: Code = Code(2305);
    pub const ENUM_TOO_LARGE: Code = Code(2306);
    pub const INDEX_KEY_TOO_LONG: Code = Code(2307);
    pub const INCLUDE_IN_KEY: Code = Code(2308);

    // Protocol.
    pub const METHOD_ID_COLLISION: Code = Code(2401);
    pub const ABORT_CODE_COLLISION: Code = Code(2402);

    // Warnings.
    pub const COVERING_INDEX: Code = Code(2501);

    /// The codes that are warnings; all others are errors.
    pub const WARNINGS: &[Code] = &[COVERING_INDEX];

    /// Every code with a short German title, in ascending order.
    pub const ALL: &[(Code, &str)] = &[
        (UNEXPECTED_CHAR, "unerwartetes Zeichen"),
        (UNTERMINATED_STRING, "Zeichenkette nicht abgeschlossen"),
        (NUMBER_TOO_LARGE, "Zahl zu groß"),
        (UNEXPECTED_TOKEN, "unerwartetes Symbol"),
        (RESERVED_WORD, "reserviertes Wort als Name"),
        (
            PIPELINE_ORDER,
            "Teil der Abfrage doppelt oder in falscher Reihenfolge",
        ),
        (RETURN_NOT_LAST, "`return` ist nicht die letzte Anweisung"),
        (BACKSLASH_IN_STRING, "`\\` in einer Zeichenkette"),
        (DUPLICATE_NAME, "Name doppelt vergeben"),
        (UNKNOWN_TYPE, "unbekannter Typ"),
        (UNKNOWN_TABLE, "unbekannte Tabelle"),
        (UNKNOWN_FIELD, "unbekanntes Feld"),
        (UNKNOWN_NAME, "unbekannter Name"),
        (UNKNOWN_INDEX, "unbekannter Index"),
        (UNKNOWN_VARIANT, "unbekannte Enum-Variante"),
        (AMBIGUOUS_NAME, "Name ist mehrdeutig"),
        (TXN_ONLY, "nur in Transaktionen erlaubt"),
        (TYPE_MISMATCH, "Typen passen nicht"),
        (LITERAL_OUT_OF_RANGE, "Literal passt nicht in den Typ"),
        (STR_BOUND_TOO_LARGE, "Längengrenze zu groß"),
        (ID_MISMATCH, "ID-Typen sind nicht austauschbar"),
        (TYPE_NOT_ALLOWED, "Typ hier nicht erlaubt"),
        (GET_NOT_ON_KEY, "Zugriff nicht über den Schlüssel"),
        (INDEX_ARG_UNNAMED, "Indexzugriff mit unbenanntem Argument"),
        (RETURN_KIND_MISMATCH, "Rückgabetyp passt nicht zum Zugriff"),
        (NOT_A_PREFIX, "Indexzugriff nennt kein Präfix"),
        (SEQ_WITHOUT_LIMIT, "`Seq` ohne `limit`"),
        (WRITE_IN_READ, "Schreibzugriff, wo nur gelesen wird"),
        (OPTIONAL_IN_CONDITION, "optionaler Wert in einer Bedingung"),
        (MAP_MISMATCH, "`map` passt nicht zum Ergebnistyp"),
        (LIMIT_NOT_ALLOWED, "`limit` hier nicht erlaubt"),
        (FILTER_FORM, "Bedingung in `filter` hat keine erlaubte Form"),
        (INSERT_INCOMPLETE, "`insert` setzt nicht alle Felder"),
        (UPDATE_KEY, "`update` ändert den Schlüssel"),
        (ABORT_WITHOUT_NAME, "`abort` ohne Namen"),
        (AUTO_MISPLACED, "`auto` falsch verwendet"),
        (STATEMENT_FORM, "Anweisung hat keine erlaubte Form"),
        (RETURN_MISMATCH, "Rückgabe fehlt oder ist nicht erlaubt"),
        (
            ROW_NOT_READ,
            "`update` oder `delete` ohne vorher gelesene Zeile",
        ),
        (KEY_COUNT, "Tabelle braucht genau ein Schlüsselfeld"),
        (KEY_NOT_U64, "Schlüsselfeld ist nicht `u64`"),
        (OPTIONAL_IN_KEY, "optionales Feld in Schlüssel oder Index"),
        (REF_WITHOUT_INDEX, "`ref` ohne passenden Index"),
        (
            REF_TARGET,
            "`ref` zeigt nicht auf einen passenden Schlüssel",
        ),
        (ENUM_TOO_LARGE, "Enum mit mehr als 255 Varianten"),
        (INDEX_KEY_TOO_LONG, "Indexschlüssel kann zu lang werden"),
        (
            INCLUDE_IN_KEY,
            "`include` nennt ein Feld, das schon im Schlüssel steht",
        ),
        (
            METHOD_ID_COLLISION,
            "zwei Operationen haben dieselbe Methoden-ID",
        ),
        (ABORT_CODE_COLLISION, "zwei Abbrüche haben denselben Code"),
        (
            COVERING_INDEX,
            "Abfrage liest jede Zeile, obwohl `include` sie aus dem Index liefern könnte",
        ),
    ];
}

#[cfg(test)]
mod tests {
    use super::codes::ALL;

    #[test]
    fn codes_are_unique_and_sorted() {
        for pair in ALL.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{} vor {}", pair[0].0, pair[1].0);
        }
    }

    #[test]
    fn code_display() {
        assert_eq!(super::codes::NOT_A_PREFIX.to_string(), "M2104");
    }
}
