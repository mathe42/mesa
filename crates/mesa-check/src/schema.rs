//! Top-level names, type resolution and schema rules (tables, indexes, refs).

use std::collections::HashMap;

use mesa_syntax::ast::{self, FieldAttr, Item, TypeExpr, TypeKind};
use mesa_syntax::diag::codes;
use mesa_syntax::{Diagnostic, Ident, Span};

use crate::types::*;

/// Variants an enum may have: the key encoding writes variants 0 to 254
/// as one byte and reserves `FF` (ADR 0012, `spec/keys.md`).
const MAX_ENUM_VARIANTS: usize = 255;

/// The longest key LMDB accepts, in bytes (ADR 0013).
const MAX_KEY_LEN: u128 = 511;

const BUILTIN_TYPES: &[&str] = &[
    "bool",
    "i64",
    "u64",
    "timestamp",
    "str",
    "Id",
    "Seq",
    "Option",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Enum,
    Table,
    Record,
    Query,
    Txn,
}

impl Kind {
    fn describe(self) -> &'static str {
        match self {
            Kind::Enum => "ein Enum",
            Kind::Table => "eine Tabelle",
            Kind::Record => "ein Record",
            Kind::Query => "eine Abfrage",
            Kind::Txn => "eine Transaktion",
        }
    }
}

/// All top-level names of a program.
pub(crate) struct Names {
    kinds: HashMap<String, (Kind, Span)>,
}

impl Names {
    /// Collects top-level names; reports duplicates and built-in names.
    pub(crate) fn collect(files: &[ast::File], diags: &mut Vec<Diagnostic>) -> Names {
        let mut kinds: HashMap<String, (Kind, Span)> = HashMap::new();
        for item in files.iter().flat_map(|f| &f.items) {
            let (kind, name) = match item {
                Item::Enum(e) => (Kind::Enum, &e.name),
                Item::Table(t) => (Kind::Table, &t.name),
                Item::Record(r) => (Kind::Record, &r.name),
                Item::Query(q) => (Kind::Query, &q.name),
                Item::Txn(t) => (Kind::Txn, &t.name),
            };
            if BUILTIN_TYPES.contains(&name.name.as_str()) {
                diags.push(Diagnostic::new(
                    codes::DUPLICATE_NAME,
                    format!("`{}` ist ein eingebauter Typ", name.name),
                    name.span,
                    "dieser Name ist schon vergeben",
                    "wähle einen anderen Namen",
                ));
            } else if let Some((_, first)) = kinds.get(&name.name) {
                diags.push(duplicate(name, *first));
            } else {
                kinds.insert(name.name.clone(), (kind, name.span));
            }
        }
        Names { kinds }
    }

    pub(crate) fn kind(&self, name: &str) -> Option<Kind> {
        self.kinds.get(name).map(|(k, _)| *k)
    }

    /// Resolves a value type: what fields, parameters and record fields hold.
    pub(crate) fn value_type(&self, te: &TypeExpr, diags: &mut Vec<Diagnostic>) -> Option<Ty> {
        match &te.kind {
            TypeKind::Str { max } => {
                if *max == 0 {
                    diags.push(Diagnostic::new(
                        codes::TYPE_NOT_ALLOWED,
                        "`str[..0]` kann nur die leere Zeichenkette halten",
                        te.span,
                        "Grenze 0",
                        "gib eine Grenze von mindestens 1 Byte an",
                    ));
                    return None;
                }
                Some(Ty::Str(*max))
            }
            TypeKind::Optional(inner) => {
                let inner = self.value_type(inner, diags)?;
                Some(Ty::Opt(Box::new(inner)))
            }
            TypeKind::Named(name) => match name.name.as_str() {
                "bool" => Some(Ty::Bool),
                "i64" => Some(Ty::I64),
                "u64" => Some(Ty::U64),
                "timestamp" => Some(Ty::Timestamp),
                "Id" | "Seq" | "Option" => {
                    diags.push(Diagnostic::new(
                        codes::TYPE_NOT_ALLOWED,
                        format!("`{}` braucht ein Typargument", name.name),
                        te.span,
                        "Typargument fehlt",
                        format!("schreibe `{}<…>`", name.name),
                    ));
                    None
                }
                other => match self.kind(other) {
                    Some(Kind::Enum) => Some(Ty::Enum(other.to_string())),
                    Some(Kind::Table) => {
                        diags.push(Diagnostic::new(
                            codes::TYPE_NOT_ALLOWED,
                            format!("`{other}` ist eine Tabelle, kein Typ"),
                            te.span,
                            "hier wird ein Werttyp erwartet",
                            format!("für einen Verweis auf eine Zeile schreibe `Id<{other}>`"),
                        ));
                        None
                    }
                    Some(kind @ (Kind::Record | Kind::Query | Kind::Txn)) => {
                        diags.push(Diagnostic::new(
                            codes::TYPE_NOT_ALLOWED,
                            format!("`{other}` ist {}, hier ist nur ein Werttyp erlaubt", kind.describe()),
                            te.span,
                            "kein Werttyp",
                            "Werttypen sind `bool`, `i64`, `u64`, `str[..N]`, `timestamp`, Enums und `Id<T>`, jeweils auch mit `?`",
                        ));
                        None
                    }
                    None => {
                        diags.push(unknown_type(&name.name, te.span));
                        None
                    }
                },
            },
            TypeKind::Generic { name, arg } => match name.name.as_str() {
                "Id" => {
                    let TypeKind::Named(table) = &arg.kind else {
                        diags.push(id_needs_table(arg.span));
                        return None;
                    };
                    match self.kind(&table.name) {
                        Some(Kind::Table) => Some(Ty::Id(table.name.clone())),
                        None => {
                            diags.push(unknown_table(table));
                            None
                        }
                        Some(_) => {
                            diags.push(id_needs_table(arg.span));
                            None
                        }
                    }
                }
                "Seq" | "Option" => {
                    diags.push(Diagnostic::new(
                        codes::TYPE_NOT_ALLOWED,
                        format!(
                            "`{}<…>` ist nur als Rückgabetyp einer Abfrage erlaubt",
                            name.name
                        ),
                        te.span,
                        "hier wird ein Werttyp erwartet",
                        "für optionale Werte schreibe `T?`",
                    ));
                    None
                }
                _ => {
                    diags.push(unknown_type(&name.name, name.span));
                    None
                }
            },
        }
    }

    /// Resolves the return type of a query: `Seq<R>` or `Option<R>`.
    pub(crate) fn query_ret(
        &self,
        te: &TypeExpr,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<(RetKind, String)> {
        let not_allowed = || {
            Diagnostic::new(
                codes::RETURN_KIND_MISMATCH,
                "eine Abfrage liefert `Seq<R>` oder `Option<R>` mit einem Record `R`",
                te.span,
                "ungültiger Rückgabetyp",
                "`get` liefert `Option<R>`, ein Indexzugriff `Seq<R>`",
            )
        };
        let TypeKind::Generic { name, arg } = &te.kind else {
            diags.push(not_allowed());
            return None;
        };
        let kind = match name.name.as_str() {
            "Seq" => RetKind::Seq,
            "Option" => RetKind::Option,
            _ => {
                diags.push(not_allowed());
                return None;
            }
        };
        let TypeKind::Named(record) = &arg.kind else {
            diags.push(not_allowed());
            return None;
        };
        match self.kind(&record.name) {
            Some(Kind::Record) => Some((kind, record.name.clone())),
            None => {
                diags.push(unknown_type(&record.name, record.span));
                None
            }
            Some(other) => {
                diags.push(Diagnostic::new(
                    codes::TYPE_NOT_ALLOWED,
                    format!("`{}` ist {}, kein Record", record.name, other.describe()),
                    record.span,
                    "hier wird ein Record erwartet",
                    "lege einen `record` mit den Ergebnisfeldern an",
                ));
                None
            }
        }
    }
}

pub(crate) fn duplicate(name: &Ident, first: Span) -> Diagnostic {
    Diagnostic::new(
        codes::DUPLICATE_NAME,
        format!("`{}` ist doppelt vergeben", name.name),
        name.span,
        "zweite Vergabe",
        "jeder Name darf hier nur einmal vorkommen",
    )
    .with_secondary(first, "zuerst hier vergeben")
}

pub(crate) fn unknown_table(table: &Ident) -> Diagnostic {
    Diagnostic::new(
        codes::UNKNOWN_TABLE,
        format!("unbekannte Tabelle `{}`", table.name),
        table.span,
        "keine Tabelle dieses Namens",
        "prüfe die Schreibweise oder lege die Tabelle mit `table` an",
    )
}

pub(crate) fn unknown_field(field: &Ident, table: &str) -> Diagnostic {
    Diagnostic::new(
        codes::UNKNOWN_FIELD,
        format!("`{table}` hat kein Feld `{}`", field.name),
        field.span,
        "unbekanntes Feld",
        format!("prüfe die Schreibweise; die Felder stehen in `table {table}`"),
    )
}

fn unknown_type(name: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        codes::UNKNOWN_TYPE,
        format!("unbekannter Typ `{name}`"),
        span,
        "kein Typ dieses Namens",
        "eingebaut sind `bool`, `i64`, `u64`, `str[..N]`, `timestamp` und `Id<T>`; eigene Typen entstehen mit `enum` oder `record`",
    )
}

fn id_needs_table(span: Span) -> Diagnostic {
    Diagnostic::new(
        codes::TYPE_NOT_ALLOWED,
        "`Id<…>` braucht eine Tabelle als Argument",
        span,
        "keine Tabelle",
        "schreibe `Id<tabelle>`",
    )
}

/// Builds the schema from enums, tables and records.
pub(crate) fn build(files: &[ast::File], names: &Names, diags: &mut Vec<Diagnostic>) -> Schema {
    let mut schema = Schema::default();
    let items = || files.iter().flat_map(|f| &f.items);

    for item in items() {
        if let Item::Enum(e) = item {
            let mut seen: HashMap<&str, Span> = HashMap::new();
            for v in &e.variants {
                if let Some(first) = seen.get(v.name.as_str()) {
                    diags.push(duplicate(v, *first));
                } else {
                    seen.insert(&v.name, v.span);
                }
            }
            if e.variants.len() > MAX_ENUM_VARIANTS {
                diags.push(Diagnostic::new(
                    codes::ENUM_TOO_LARGE,
                    format!(
                        "Enum `{}` hat {} Varianten, erlaubt sind höchstens {MAX_ENUM_VARIANTS}",
                        e.name.name,
                        e.variants.len()
                    ),
                    e.name.span,
                    "zu viele Varianten",
                    "im Schlüssel steht eine Variante als ein Byte, `FF` ist reserviert; für so viele Werte lege eine Tabelle an und verweise mit `Id<T>` darauf",
                ));
            }
            schema.enums.push(EnumDef {
                name: e.name.name.clone(),
                variants: e.variants.iter().map(|v| v.name.clone()).collect(),
                span: e.span,
            });
        }
    }

    for item in items() {
        match item {
            Item::Table(t) => schema.tables.push(table(t, names, diags)),
            Item::Record(r) => {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                let mut seen: HashMap<&str, Span> = HashMap::new();
                for f in &r.fields {
                    if let Some(first) = seen.get(f.name.name.as_str()) {
                        diags.push(duplicate(&f.name, *first));
                        continue;
                    }
                    seen.insert(&f.name.name, f.name.span);
                    if let Some(ty) = names.value_type(&f.ty, diags) {
                        fields.push((f.name.name.clone(), ty));
                    }
                }
                schema.records.push(RecordDef {
                    name: r.name.name.clone(),
                    fields,
                    span: r.span,
                });
            }
            _ => {}
        }
    }

    for item in items() {
        if let Item::Table(t) = item {
            refs(t, &schema, diags);
        }
    }
    schema
}

/// Fields, key and indexes of one table.
fn table(t: &ast::TableDecl, names: &Names, diags: &mut Vec<Diagnostic>) -> TableDef {
    let table_name = &t.name.name;
    let mut fields: Vec<FieldDef> = Vec::new();
    let mut key: Option<(usize, Span)> = None;

    for f in &t.fields {
        if let Some(first) = fields.iter().find(|x| x.name == f.name.name) {
            diags.push(duplicate(&f.name, first.span));
            continue;
        }
        let mut ty = names.value_type(&f.ty, diags);
        let mut reference = None;
        match &f.attr {
            Some(FieldAttr::Key(span)) => {
                if let Some((_, first)) = key {
                    diags.push(
                        Diagnostic::new(
                            codes::KEY_COUNT,
                            format!("Tabelle `{table_name}` hat mehr als ein Schlüsselfeld"),
                            *span,
                            "zweites Schlüsselfeld",
                            "jede Tabelle hat genau ein Schlüsselfeld; für weitere eindeutige Felder lege einen `index … unique` an",
                        )
                        .with_secondary(first, "erstes Schlüsselfeld"),
                    );
                } else {
                    key = Some((fields.len(), *span));
                    match &ty {
                        Some(Ty::U64) | None => {}
                        Some(Ty::Opt(_)) => diags.push(Diagnostic::new(
                            codes::OPTIONAL_IN_KEY,
                            "das Schlüsselfeld darf nicht optional sein",
                            f.ty.span,
                            "optional",
                            "schreibe das Schlüsselfeld als `u64 key`",
                        )),
                        Some(other) => diags.push(Diagnostic::new(
                            codes::KEY_NOT_U64,
                            format!("das Schlüsselfeld hat den Typ `{other}`, erlaubt ist nur `u64`"),
                            f.ty.span,
                            "kein `u64`",
                            "Schlüssel sind immer `u64` und werden mit `auto` vergeben; als Wert haben sie den Typ `Id<…>`",
                        )),
                    }
                    ty = Some(Ty::Id(table_name.clone()));
                }
            }
            Some(FieldAttr::Ref { table, .. }) => reference = Some(table.name.clone()),
            None => {}
        }
        fields.push(FieldDef {
            name: f.name.name.clone(),
            // An unresolvable type is reported already; keep the field so
            // that later lookups do not report it as unknown.
            ty: ty.unwrap_or(Ty::Bool),
            reference,
            span: f.name.span,
        });
    }

    let key = match key {
        Some((pos, _)) => pos,
        None => {
            diags.push(Diagnostic::new(
                codes::KEY_COUNT,
                format!("Tabelle `{table_name}` hat kein Schlüsselfeld"),
                t.name.span,
                "ohne Schlüsselfeld",
                "füge ein Feld `id: u64 key` hinzu",
            ));
            usize::MAX
        }
    };

    let mut indexes: Vec<IndexDef> = Vec::new();
    for idx in &t.indexes {
        if let Some(first) = indexes.iter().find(|x| x.name == idx.name.name) {
            diags.push(duplicate(&idx.name, first.span));
            continue;
        }
        let mut positions = Vec::new();
        for field in &idx.fields {
            let Some(pos) = fields.iter().position(|f| f.name == field.name) else {
                diags.push(unknown_field(field, table_name));
                continue;
            };
            if let Some(first) = idx.fields.iter().find(|f| f.name == field.name)
                && first.span != field.span
            {
                diags.push(duplicate(field, first.span));
                continue;
            }
            if fields[pos].ty.is_optional() {
                diags.push(Diagnostic::new(
                    codes::OPTIONAL_IN_KEY,
                    format!(
                        "das optionale Feld `{}` kann nicht im Index stehen",
                        field.name
                    ),
                    field.span,
                    format!("`{}` hat den Typ `{}`", field.name, fields[pos].ty),
                    "Indexfelder sind Teil eines Schlüssels und dürfen nicht optional sein",
                ));
                continue;
            }
            positions.push(pos);
        }
        if positions.len() == idx.fields.len() {
            let fields_len: u128 = positions.iter().map(|&p| key_len(&fields[p].ty)).sum();
            // `i/` appends the row key (8 bytes), `iu/` does not.
            let total = if idx.unique {
                fields_len
            } else {
                fields_len + 8
            };
            if total > MAX_KEY_LEN {
                let row_key = if idx.unique {
                    ""
                } else {
                    ", dazu kommen 8 Bytes Zeilenschlüssel"
                };
                diags.push(Diagnostic::new(
                    codes::INDEX_KEY_TOO_LONG,
                    format!(
                        "ein Schlüssel von `{table_name}.{}` kann {total} Bytes lang werden, erlaubt sind {MAX_KEY_LEN}",
                        idx.name.name
                    ),
                    idx.name.span,
                    format!("bis zu {total} Bytes"),
                    format!(
                        "`str[..N]` braucht im Schlüssel bis zu 2N + 2 Bytes, die übrigen Typen 1 oder 8{row_key}; verkleinere die Grenze oder nimm das Feld aus dem Index"
                    ),
                ));
            }
        }
        let mut include = Vec::new();
        for field in &idx.include {
            let Some(pos) = fields.iter().position(|f| f.name == field.name) else {
                diags.push(unknown_field(field, table_name));
                continue;
            };
            if let Some(first) = idx.include.iter().find(|f| f.name == field.name)
                && first.span != field.span
            {
                diags.push(duplicate(field, first.span));
                continue;
            }
            let in_key = pos == key || idx.fields.iter().any(|f| f.name == field.name);
            if in_key {
                let what = if pos == key {
                    "der Zeilenschlüssel steht in jedem Indexeintrag"
                } else {
                    "es ist ein Feld des Indexschlüssels"
                };
                diags.push(Diagnostic::new(
                    codes::INCLUDE_IN_KEY,
                    format!(
                        "`{}` steht schon im Schlüssel von `{table_name}.{}`",
                        field.name, idx.name.name
                    ),
                    field.span,
                    what,
                    "`include` nennt nur Felder, die der Indexeintrag sonst nicht enthält; nimm das Feld aus `include`",
                ));
                continue;
            }
            include.push(pos);
        }
        indexes.push(IndexDef {
            name: idx.name.name.clone(),
            fields: positions,
            unique: idx.unique,
            include,
            span: idx.name.span,
        });
    }

    TableDef {
        name: table_name.clone(),
        fields,
        key,
        indexes,
        span: t.name.span,
    }
}

/// The longest key encoding of a value of this type (`spec/keys.md`): a
/// string doubles every zero byte and ends with `00 00`.
fn key_len(ty: &Ty) -> u128 {
    match ty {
        Ty::Bool | Ty::Enum(_) => 1,
        Ty::I64 | Ty::U64 | Ty::Timestamp | Ty::Id(_) => 8,
        Ty::Str(n) => 2 * u128::from(*n) + 2,
        // Optional fields are rejected in indexes (M2303).
        Ty::Opt(inner) => key_len(inner),
    }
}

/// `ref` targets and the index each `ref` needs.
fn refs(t: &ast::TableDecl, schema: &Schema, diags: &mut Vec<Diagnostic>) {
    let Some(def) = schema.table(&t.name.name) else {
        return;
    };
    for f in &t.fields {
        let Some(FieldAttr::Ref {
            table: target,
            field: target_field,
            span,
        }) = &f.attr
        else {
            continue;
        };
        let Some((pos, field)) = def.field(&f.name.name) else {
            continue;
        };
        if field.span != f.name.span {
            // A duplicate field; already reported.
            continue;
        }
        let Some(target_def) = schema.table(&target.name) else {
            diags.push(unknown_table(target));
            continue;
        };
        let Some((target_pos, _)) = target_def.field(&target_field.name) else {
            diags.push(unknown_field(target_field, &target.name));
            continue;
        };
        if !target_def.is_key(target_pos) {
            diags.push(Diagnostic::new(
                codes::REF_TARGET,
                format!(
                    "`ref` zeigt auf `{}.{}`, das ist nicht der Schlüssel",
                    target.name, target_field.name
                ),
                *span,
                "kein Schlüsselfeld",
                "ein Verweis zeigt immer auf das Schlüsselfeld der Zieltabelle",
            ));
            continue;
        }
        let wanted = Ty::Id(target.name.clone());
        if field.ty != wanted {
            diags.push(Diagnostic::new(
                codes::REF_TARGET,
                format!(
                    "das Feld `{}` hat den Typ `{}`, ein Verweis auf `{}` braucht `{wanted}`",
                    f.name.name, field.ty, target.name
                ),
                f.ty.span,
                format!("erwartet `{wanted}`"),
                format!(
                    "deklariere das Feld als `{}: {wanted} ref {}.{}`",
                    f.name.name, target.name, target_field.name
                ),
            ));
            continue;
        }
        if !def.indexes.iter().any(|i| i.fields.first() == Some(&pos)) {
            diags.push(Diagnostic::new(
                codes::REF_WITHOUT_INDEX,
                format!("zum Verweis `{}` fehlt ein Index, der mit diesem Feld beginnt", f.name.name),
                *span,
                "kein passender Index",
                format!(
                    "lege einen Index an, etwa `index by_{0}({0})`; ohne ihn ließe sich beim Löschen in `{1}` nicht prüfen, ob noch verwiesen wird",
                    f.name.name, target.name
                ),
            ));
        }
    }
}
