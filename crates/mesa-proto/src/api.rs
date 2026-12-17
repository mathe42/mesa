//! `api.json`: the language-independent description of a generated API
//! (`spec/protocol.md`, section 6). It lists every method with its ID,
//! parameters, result and aborts, and every type a client needs. The Rust
//! client is generated from it alone; later the TypeScript SDK too.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The format version of `api.json`. Readers accept exactly this version.
pub const API_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Api {
    pub api_version: u32,
    /// The protocol version of the frames ([`crate::frame::VERSION`]).
    pub protocol_version: u16,
    pub project: String,
    /// The schema digest of the database, hex (`spec/storage.md`).
    pub schema_digest: String,
    /// Tables, for the key types `Id<T>`.
    pub tables: Vec<String>,
    pub enums: Vec<Enum>,
    pub records: Vec<Record>,
    pub methods: Vec<Method>,
    /// The codes of `Error` responses.
    pub errors: Vec<Code>,
}

impl Api {
    /// Reads `api.json`; the version is checked first.
    pub fn from_json(text: &str) -> Result<Api, String> {
        let doc: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("ungültiges api.json: {e}"))?;
        let version = doc.get("api_version").and_then(serde_json::Value::as_u64);
        if version != Some(u64::from(API_VERSION)) {
            return Err(format!(
                "api.json hat Version {version:?}, erwartet {API_VERSION}"
            ));
        }
        serde_json::from_value(doc).map_err(|e| format!("ungültiges api.json: {e}"))
    }

    /// Pretty JSON with a trailing newline.
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("the API always serializes");
        s.push('\n');
        s
    }

    pub fn record(&self, name: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.name == name)
    }

    pub fn enum_def(&self, name: &str) -> Option<&Enum> {
        self.enums.iter().find(|e| e.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enum {
    pub name: String,
    /// In declaration order; the position is the encoded number.
    pub variants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub name: String,
    /// In order; the encoding is by position.
    pub fields: Vec<Field>,
}

/// A record field or a parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub ty: Type,
}

/// A value type, in the same JSON shape as in the L-IR.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Type {
    Bool,
    I64,
    U64,
    /// Microseconds since 1970, UTC.
    Timestamp,
    /// `str[..N]`, N in bytes.
    Str(u64),
    Enum(String),
    Id(String),
    Opt(Box<Type>),
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Bool => write!(f, "bool"),
            Type::I64 => write!(f, "i64"),
            Type::U64 => write!(f, "u64"),
            Type::Timestamp => write!(f, "timestamp"),
            Type::Str(n) => write!(f, "str[..{n}]"),
            Type::Enum(name) => write!(f, "{name}"),
            Type::Id(table) => write!(f, "Id<{table}>"),
            Type::Opt(inner) => write!(f, "{inner}?"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Reads; carries no request ID.
    Query,
    /// Writes; carries a request ID.
    Txn,
}

/// What a method returns on `Ok`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Returns {
    /// `Option<R>` of a query.
    Option(String),
    /// `Seq<R>` of a query; the `truncated` flag marks a cut result.
    Seq(String),
    /// A value returned by a transaction.
    Value(Type),
    /// A transaction without return value.
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Method {
    pub name: String,
    pub kind: Kind,
    /// The method ID ([`crate::ids::method_id`] of `signature`).
    pub id: u32,
    pub signature: String,
    pub params: Vec<Field>,
    pub returns: Returns,
    /// Abort names with their codes: those of the transaction in order of
    /// first appearance, then the built-in ones. Empty for a query.
    pub aborts: Vec<Code>,
}

/// A name with its numeric code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Code {
    pub name: String,
    pub code: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Api {
        Api {
            api_version: API_VERSION,
            protocol_version: crate::frame::VERSION,
            project: "t".into(),
            schema_digest: "00".repeat(32),
            tables: vec!["items".into()],
            enums: vec![Enum {
                name: "Color".into(),
                variants: vec!["red".into()],
            }],
            records: vec![Record {
                name: "Row".into(),
                fields: vec![Field {
                    name: "id".into(),
                    ty: Type::Id("items".into()),
                }],
            }],
            methods: vec![Method {
                name: "get".into(),
                kind: Kind::Query,
                id: 7,
                signature: "query get(Id<items>)->Option<Row{id:Id<items>}>".into(),
                params: vec![Field {
                    name: "item".into(),
                    ty: Type::Opt(Box::new(Type::Str(3))),
                }],
                returns: Returns::Option("Row".into()),
                aborts: vec![],
            }],
            errors: vec![Code {
                name: "UnknownMethod".into(),
                code: 1,
            }],
        }
    }

    #[test]
    fn json_round_trip() {
        let api = sample();
        assert_eq!(Api::from_json(&api.to_json()), Ok(api));
    }

    #[test]
    fn other_version_is_rejected() {
        let text = sample()
            .to_json()
            .replace("\"api_version\": 1", "\"api_version\": 2");
        assert!(Api::from_json(&text).unwrap_err().contains("Version"));
    }

    #[test]
    fn type_display() {
        assert_eq!(Type::Opt(Box::new(Type::Str(3))).to_string(), "str[..3]?");
        assert_eq!(Type::Id("lists".into()).to_string(), "Id<lists>");
    }
}
