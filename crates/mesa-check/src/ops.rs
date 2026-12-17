//! Rules for queries and transactions.

use std::collections::HashMap;

use mesa_syntax::ast::{
    Abort, Assigns, Call, CallKind, Cond, Expr, ExprKind, Param, QueryDecl, StmtKind, TxnDecl,
};
use mesa_syntax::diag::codes;
use mesa_syntax::{Diagnostic, Ident, Span};

use crate::schema::{Names, duplicate, unknown_field, unknown_table};
use crate::types::*;

/// Error names every transaction already has.
const BUILTIN_ERRORS: &[&str] = &["Conflict", "ReferenceMissing", "ReferenceInUse"];

/// What a name in an expression stands for.
#[derive(Clone, Debug)]
enum Var {
    Param(Ty),
    /// `let x = T.get(..)`: a row of table `T`.
    Row(String),
    /// `let x = T.insert {..}`: the new key.
    NewId(String),
}

struct Env {
    vars: HashMap<String, (Var, Span)>,
    in_txn: bool,
}

/// The value of an expression before it meets an expected type.
#[derive(Clone, Debug)]
enum Val {
    Ty(Ty),
    Int(i128),
    Str(String),
    Bool,
    Auto,
    Row(String),
}

impl Val {
    fn describe(&self) -> String {
        match self {
            Val::Ty(t) => format!("`{t}`"),
            Val::Int(_) => "eine Zahl".into(),
            Val::Str(_) => "eine Zeichenkette".into(),
            Val::Bool => "`bool`".into(),
            Val::Auto => "`auto`".into(),
            Val::Row(t) => format!("eine Zeile von `{t}`"),
        }
    }

    fn is_literal(&self) -> bool {
        matches!(self, Val::Int(_) | Val::Str(_) | Val::Bool)
    }
}

pub(crate) struct OpChecker<'a> {
    pub(crate) schema: &'a Schema,
    pub(crate) names: &'a Names,
    pub(crate) diags: &'a mut Vec<Diagnostic>,
}

impl<'a> OpChecker<'a> {
    fn push(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn env(&mut self, params: &[Param], in_txn: bool) -> Env {
        let mut vars = HashMap::new();
        for p in params {
            if let Some((_, first)) = vars.get(&p.name.name) {
                let d = duplicate(&p.name, *first);
                self.push(d);
                continue;
            }
            let ty = self.names.value_type(&p.ty, self.diags);
            if let Some(ty) = ty {
                vars.insert(p.name.name.clone(), (Var::Param(ty), p.name.span));
            }
        }
        Env { vars, in_txn }
    }

    fn table(&mut self, name: &Ident) -> Option<&'a TableDef> {
        let t = self.schema.table(&name.name);
        if t.is_none() {
            self.push(unknown_table(name));
        }
        t
    }

    // ----- queries ---------------------------------------------------------

    pub(crate) fn query(&mut self, q: &QueryDecl) {
        let env = self.env(&q.params, false);
        let ret = self.names.query_ret(&q.ret, self.diags);
        let Some(table) = self.table(&q.access.table) else {
            return;
        };

        let kind = match &q.access.kind {
            CallKind::Get => {
                self.key_arg(&q.access, table, &env);
                RetKind::Option
            }
            CallKind::Index(index) => {
                self.index_args(&q.access, index, table, &env);
                RetKind::Seq
            }
            CallKind::Insert(_) | CallKind::Update(_) | CallKind::Delete => {
                self.push(Diagnostic::new(
                    codes::WRITE_IN_READ,
                    format!(
                        "die Abfrage `{}` schreibt mit `{}`",
                        q.name.name,
                        q.access.kind.method_name()
                    ),
                    q.access.method_span,
                    "Schreibzugriff",
                    "Abfragen lesen nur; Änderungen gehören in eine `txn`",
                ));
                return;
            }
        };

        if let Some((ret_kind, _)) = &ret
            && *ret_kind != kind
        {
            let access = if kind == RetKind::Option {
                "`get` liefert höchstens eine Zeile"
            } else {
                "ein Indexzugriff liefert mehrere Zeilen"
            };
            self.push(
                Diagnostic::new(
                    codes::RETURN_KIND_MISMATCH,
                    format!(
                        "die Abfrage gibt `{}<…>` zurück, der Zugriff liefert `{}<…>`",
                        ret_kind.name(),
                        kind.name()
                    ),
                    q.ret.span,
                    format!("hier müsste `{}<…>` stehen", kind.name()),
                    "`get` liefert `Option<R>`, ein Indexzugriff `Seq<R>`",
                )
                .with_secondary(q.access.span, access),
            );
        }

        if let Some(cond) = &q.filter {
            self.filter(cond, table, &env);
        }

        match &q.map {
            None => self.push(Diagnostic::new(
                codes::MAP_MISMATCH,
                format!("der Abfrage `{}` fehlt `map`", q.name.name),
                q.ret.span,
                "das Ergebnis ist ein Record",
                "wähle die Felder des Ergebnisses mit `|> map { … }` aus",
            )),
            Some(map) => {
                let mut chosen: Vec<(&Ident, &FieldDef)> = Vec::new();
                for f in &map.fields {
                    if let Some((first, _)) = chosen.iter().find(|(x, _)| x.name == f.name) {
                        let d = duplicate(f, first.span);
                        self.push(d);
                    } else if let Some((_, def)) = table.field(&f.name) {
                        chosen.push((f, def));
                    } else {
                        self.push(unknown_field(f, &table.name));
                    }
                }
                if let Some((_, record)) = &ret
                    && let Some(record) = self.schema.record(record)
                {
                    self.map_to_record(map.span, &chosen, record, table);
                }
            }
        }

        match (&q.limit, kind) {
            (None, RetKind::Seq) => self.push(Diagnostic::new(
                codes::SEQ_WITHOUT_LIMIT,
                format!("die Abfrage `{}` liefert `Seq<…>` ohne `limit`", q.name.name),
                q.access.span,
                "ohne Obergrenze",
                "hänge `|> limit <Zahl>` an; längere Ergebnisse werden abgeschnitten und als `truncated` markiert",
            )),
            (Some(limit), RetKind::Option) => self.push(Diagnostic::new(
                codes::LIMIT_NOT_ALLOWED,
                "`limit` ist bei `get` nicht erlaubt",
                limit.span,
                "`get` liefert höchstens eine Zeile",
                "entferne `limit`",
            )),
            (Some(limit), RetKind::Seq) if limit.value == 0 => self.push(Diagnostic::new(
                codes::LIMIT_NOT_ALLOWED,
                "`limit 0` liefert nie eine Zeile",
                limit.span,
                "Grenze 0",
                "gib eine Grenze von mindestens 1 an",
            )),
            _ => {}
        }
    }

    fn map_to_record(
        &mut self,
        map_span: Span,
        chosen: &[(&Ident, &FieldDef)],
        record: &RecordDef,
        table: &TableDef,
    ) {
        for (name, ty) in &record.fields {
            match chosen.iter().find(|(f, _)| f.name == *name) {
                Some((ident, def)) => self.assign(&def.ty, ty, ident.span),
                None => self.push(Diagnostic::new(
                    codes::MAP_MISMATCH,
                    format!(
                        "`map` wählt das Feld `{name}` von `{}` nicht aus",
                        record.name
                    ),
                    map_span,
                    format!("`{name}` fehlt"),
                    format!(
                        "`map` wählt genau die Felder von `{}` aus `{}` aus",
                        record.name, table.name
                    ),
                )),
            }
        }
        for (ident, _) in chosen {
            if !record.fields.iter().any(|(n, _)| *n == ident.name) {
                self.push(Diagnostic::new(
                    codes::MAP_MISMATCH,
                    format!("`{}` hat kein Feld `{}`", record.name, ident.name),
                    ident.span,
                    "nicht im Ergebnistyp",
                    format!(
                        "entferne `{}` aus `map` oder ergänze es in `record {}`",
                        ident.name, record.name
                    ),
                ));
            }
        }
    }

    /// A `filter` condition: comparisons between a row field and a
    /// parameter or literal.
    fn filter(&mut self, cond: &Cond, table: &TableDef, env: &Env) {
        match cond {
            Cond::And(a, b) | Cond::Or(a, b) => {
                self.filter(a, table, env);
                self.filter(b, table, env);
            }
            Cond::Not(inner, _) => self.filter(inner, table, env),
            Cond::Exists { span, .. } => self.push(Diagnostic::new(
                codes::FILTER_FORM,
                "`exists` ist in `filter` nicht erlaubt",
                *span,
                "nur in Transaktionen",
                "`filter` vergleicht Felder der Zeile mit Parametern oder Literalen",
            )),
            Cond::Cmp { lhs, rhs, span, .. } => {
                let (Some(l), Some(r)) = (
                    self.filter_side(lhs, table, env),
                    self.filter_side(rhs, table, env),
                ) else {
                    return;
                };
                let (field, field_span, other, other_span) = match (l, r) {
                    (Side::Field(t), Side::Value(v)) => (t, lhs.span, v, rhs.span),
                    (Side::Value(v), Side::Field(t)) => (t, rhs.span, v, lhs.span),
                    (Side::Field(_), Side::Field(_)) | (Side::Value(_), Side::Value(_)) => {
                        self.push(Diagnostic::new(
                            codes::FILTER_FORM,
                            "ein Vergleich in `filter` braucht genau ein Feld der Zeile",
                            *span,
                            "kein Vergleich zwischen Feld und Wert",
                            "vergleiche ein Feld mit einem Parameter oder Literal, etwa `done == false`",
                        ));
                        return;
                    }
                };
                if field.is_optional() {
                    self.push(Diagnostic::new(
                        codes::OPTIONAL_IN_CONDITION,
                        "optionale Felder sind in `filter` nicht erlaubt",
                        field_span,
                        format!("hat den Typ `{field}`"),
                        "im MVP vergleicht `filter` nur Pflichtfelder",
                    ));
                    return;
                }
                self.compare(Val::Ty(field), field_span, other, other_span);
            }
        }
    }

    fn filter_side(&mut self, e: &Expr, table: &TableDef, env: &Env) -> Option<Side> {
        match &e.kind {
            ExprKind::Name(name) => {
                let field = table.field(name);
                let param = env.vars.get(name);
                match (field, param) {
                    (Some(_), Some((_, pspan))) => {
                        self.push(
                            Diagnostic::new(
                                codes::AMBIGUOUS_NAME,
                                format!(
                                    "`{name}` ist ein Feld von `{}` und ein Parameter",
                                    table.name
                                ),
                                e.span,
                                "mehrdeutig",
                                "benenne den Parameter um",
                            )
                            .with_secondary(*pspan, "Parameter"),
                        );
                        None
                    }
                    (Some((_, def)), None) => Some(Side::Field(def.ty.clone())),
                    (None, Some(_)) => self.eval(e, env).map(Side::Value),
                    (None, None) => {
                        self.push(Diagnostic::new(
                            codes::UNKNOWN_NAME,
                            format!("unbekannter Name `{name}`"),
                            e.span,
                            format!("weder Feld von `{}` noch Parameter", table.name),
                            "prüfe die Schreibweise",
                        ));
                        None
                    }
                }
            }
            ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_) => {
                self.eval(e, env).map(Side::Value)
            }
            ExprKind::Field { .. } | ExprKind::Now | ExprKind::Auto => {
                self.push(Diagnostic::new(
                    codes::FILTER_FORM,
                    "in `filter` sind nur Felder, Parameter und Literale erlaubt",
                    e.span,
                    "nicht erlaubt",
                    "vergleiche ein Feld der Zeile mit einem Parameter oder Literal",
                ));
                None
            }
        }
    }

    // ----- transactions ----------------------------------------------------

    pub(crate) fn txn(&mut self, t: &TxnDecl) {
        let mut env = self.env(&t.params, true);
        let ret = t
            .ret
            .as_ref()
            .map(|te| (self.names.value_type(te, self.diags), te.span));
        let mut returned = false;
        let mut read = ReadRows::default();

        for stmt in &t.body {
            match &stmt.kind {
                StmtKind::Let {
                    name,
                    call,
                    else_abort,
                } => {
                    let bound = self.let_call(call, else_abort.as_ref(), &env);
                    read.after_let(name, call, self.schema);
                    if let Some(abort) = else_abort {
                        self.abort(abort);
                    }
                    if name.name != "_" {
                        if let Some((_, first)) = env.vars.get(&name.name) {
                            let d = duplicate(name, *first);
                            self.push(d);
                        } else if let Some(var) = bound {
                            env.vars.insert(name.name.clone(), (var, name.span));
                        }
                    }
                }
                StmtKind::If { cond, abort } => {
                    self.txn_cond(cond, &env);
                    self.abort(abort);
                }
                StmtKind::Exec(call) => {
                    self.exec_call(call, &env);
                    self.row_read(call, &mut read);
                }
                StmtKind::Return(expr) => {
                    returned = true;
                    match &ret {
                        None => self.push(Diagnostic::new(
                            codes::RETURN_MISMATCH,
                            format!("die Transaktion `{}` hat keinen Rückgabetyp", t.name.name),
                            stmt.span,
                            "Rückgabe ohne Typ",
                            "ergänze `-> <Typ>` nach den Parametern oder entferne `return`",
                        )),
                        Some((Some(ty), _)) => {
                            if let Some(v) = self.eval(expr, &env) {
                                self.fits(v, expr.span, ty);
                            }
                        }
                        Some((None, _)) => {}
                    }
                }
            }
        }

        if let Some((_, span)) = ret
            && !returned
        {
            self.push(Diagnostic::new(
                codes::RETURN_MISMATCH,
                format!("die Transaktion `{}` gibt nichts zurück", t.name.name),
                span,
                "Rückgabetyp ohne `return`",
                "beende die Transaktion mit `return <Wert>` oder entferne den Rückgabetyp",
            ));
        }
    }

    /// The call of `let x = <call> [else abort ...]`; returns what `x` binds.
    fn let_call(&mut self, call: &Call, else_abort: Option<&Abort>, env: &Env) -> Option<Var> {
        match &call.kind {
            CallKind::Get => {
                let table = self.table(&call.table)?;
                self.key_arg(call, table, env);
                if else_abort.is_none() {
                    self.push(Diagnostic::new(
                        codes::STATEMENT_FORM,
                        "`get` in `let` braucht `else abort <Name>`",
                        call.span,
                        "was passiert, wenn die Zeile fehlt?",
                        "schreibe `let x = T.get(id) else abort NotFound`",
                    ));
                }
                Some(Var::Row(table.name.clone()))
            }
            CallKind::Insert(assigns) => {
                let table = self.table(&call.table)?;
                if let Some(abort) = else_abort {
                    self.push(Diagnostic::new(
                        codes::STATEMENT_FORM,
                        "`insert` hat kein `else`",
                        abort.span,
                        "nicht erlaubt",
                        "`insert` scheitert nur an eingebauten Fehlern wie `Conflict`; entferne `else abort …`",
                    ));
                }
                self.insert(assigns, table, env);
                Some(Var::NewId(table.name.clone()))
            }
            CallKind::Update(_) | CallKind::Delete | CallKind::Index(_) => {
                self.push(Diagnostic::new(
                    codes::STATEMENT_FORM,
                    format!("`let` bindet nur `get` oder `insert`, nicht `{}`", call.kind.method_name()),
                    call.method_span,
                    "nicht erlaubt",
                    "`update` und `delete` stehen ohne `let`; Indexzugriffe gibt es in Transaktionen nur in `exists(…)`",
                ));
                None
            }
        }
    }

    fn exec_call(&mut self, call: &Call, env: &Env) {
        match &call.kind {
            CallKind::Update(assigns) => {
                let Some(table) = self.table(&call.table) else {
                    return;
                };
                self.key_arg(call, table, env);
                self.update(assigns, table, env);
            }
            CallKind::Delete => {
                let Some(table) = self.table(&call.table) else {
                    return;
                };
                self.key_arg(call, table, env);
            }
            CallKind::Get | CallKind::Insert(_) => self.push(Diagnostic::new(
                codes::STATEMENT_FORM,
                format!(
                    "das Ergebnis von `{}` wird nicht verwendet",
                    call.kind.method_name()
                ),
                call.span,
                "ohne `let`",
                "schreibe `let x = …` oder `let _ = …`",
            )),
            CallKind::Index(_) => self.push(Diagnostic::new(
                codes::STATEMENT_FORM,
                "ein Indexzugriff ist keine Anweisung",
                call.span,
                "nicht erlaubt",
                "in Transaktionen gibt es Indexzugriffe nur in `exists(…)`",
            )),
        }
    }

    /// M2207: `update` and `delete` need a row of the same table read
    /// (or inserted) before with the same key expression, and no `delete`
    /// on that table in between (ADR 0010).
    fn row_read(&mut self, call: &Call, read: &mut ReadRows) {
        if !matches!(call.kind, CallKind::Update(_) | CallKind::Delete)
            || self.schema.table(&call.table.name).is_none()
        {
            return;
        }
        let [arg] = call.args.as_slice() else {
            return;
        };
        if arg.name.is_some() {
            return;
        }
        let table = &call.table.name;
        let key = key_text(&arg.value);
        let known = key
            .as_ref()
            .is_some_and(|k| read.keys.contains(&(table.clone(), k.clone())));
        if !known {
            let method = call.kind.method_name();
            let shown = key.as_deref().unwrap_or("id");
            let mut d = Diagnostic::new(
                codes::ROW_NOT_READ,
                format!("`{method}` auf `{table}` ohne vorher gelesene Zeile"),
                call.span,
                "die Zeile könnte fehlen",
                format!(
                    "lies die Zeile vorher mit `let _ = {table}.get({shown}) else abort NotFound`"
                ),
            );
            if let Some((_, span)) = read.deletes.iter().rev().find(|(t, _)| t == table) {
                d = d.with_secondary(
                    *span,
                    format!("danach ist keine Zeile von `{table}` mehr sicher vorhanden"),
                );
            }
            self.push(d);
        }
        if matches!(call.kind, CallKind::Delete) {
            read.keys.retain(|(t, _)| t != table);
            read.deletes.push((table.clone(), call.span));
        }
    }

    fn insert(&mut self, assigns: &Assigns, table: &TableDef, env: &Env) {
        let mut seen: Vec<&Ident> = Vec::new();
        for item in &assigns.items {
            if let Some(first) = seen.iter().find(|x| x.name == item.field.name) {
                let d = duplicate(&item.field, first.span);
                self.push(d);
                continue;
            }
            seen.push(&item.field);
            let Some((pos, def)) = table.field(&item.field.name) else {
                self.push(unknown_field(&item.field, &table.name));
                continue;
            };
            let is_auto = matches!(item.value.kind, ExprKind::Auto);
            if table.is_key(pos) {
                if !is_auto {
                    self.push(Diagnostic::new(
                        codes::AUTO_MISPLACED,
                        "der Schlüssel wird beim Einfügen mit `auto` vergeben",
                        item.value.span,
                        "hier muss `auto` stehen",
                        format!("schreibe `{}: auto`", def.name),
                    ));
                }
                continue;
            }
            if let Some(v) = self.eval(&item.value, env) {
                self.fits(v, item.value.span, &def.ty);
            }
        }
        let missing: Vec<String> = table
            .fields
            .iter()
            .filter(|f| !seen.iter().any(|s| s.name == f.name))
            .map(|f| format!("`{}`", f.name))
            .collect();
        if !missing.is_empty() {
            self.push(Diagnostic::new(
                codes::INSERT_INCOMPLETE,
                format!("`insert` in `{}` setzt nicht alle Felder", table.name),
                assigns.span,
                if missing.len() == 1 {
                    format!("es fehlt {}", missing[0])
                } else {
                    format!("es fehlen {}", missing.join(", "))
                },
                "`insert` gibt jedem Feld einen Wert, dem Schlüssel `auto`",
            ));
        }
    }

    fn update(&mut self, assigns: &Assigns, table: &TableDef, env: &Env) {
        if assigns.items.is_empty() {
            self.push(Diagnostic::new(
                codes::STATEMENT_FORM,
                "`update` ändert kein Feld",
                assigns.span,
                "leer",
                "nenne die Felder, die sich ändern, etwa `{ done }`",
            ));
        }
        let mut seen: Vec<&Ident> = Vec::new();
        for item in &assigns.items {
            if let Some(first) = seen.iter().find(|x| x.name == item.field.name) {
                let d = duplicate(&item.field, first.span);
                self.push(d);
                continue;
            }
            seen.push(&item.field);
            let Some((pos, def)) = table.field(&item.field.name) else {
                self.push(unknown_field(&item.field, &table.name));
                continue;
            };
            if table.is_key(pos) {
                self.push(Diagnostic::new(
                    codes::UPDATE_KEY,
                    format!("`update` ändert den Schlüssel `{}`", def.name),
                    item.field.span,
                    "Schlüssel sind unveränderlich",
                    "lege eine neue Zeile an und lösche die alte",
                ));
                continue;
            }
            if let Some(v) = self.eval(&item.value, env) {
                self.fits(v, item.value.span, &def.ty);
            }
        }
    }

    fn abort(&mut self, abort: &Abort) {
        match &abort.name {
            None => self.push(Diagnostic::new(
                codes::ABORT_WITHOUT_NAME,
                "`abort` ohne Namen",
                abort.span,
                "Name fehlt",
                "gib dem Abbruch einen Namen, etwa `abort NotFound`; er wird zur Variante des Fehlertyps",
            )),
            Some(name) if BUILTIN_ERRORS.contains(&name.name.as_str()) => {
                self.push(Diagnostic::new(
                    codes::DUPLICATE_NAME,
                    format!("`{}` ist ein eingebauter Fehler", name.name),
                    name.span,
                    "schon vergeben",
                    "`Conflict`, `ReferenceMissing` und `ReferenceInUse` gibt es immer; wähle einen anderen Namen",
                ))
            }
            Some(_) => {}
        }
    }

    fn txn_cond(&mut self, cond: &Cond, env: &Env) {
        match cond {
            Cond::And(a, b) | Cond::Or(a, b) => {
                self.txn_cond(a, env);
                self.txn_cond(b, env);
            }
            Cond::Not(inner, _) => self.txn_cond(inner, env),
            Cond::Exists { call, .. } => match &call.kind {
                CallKind::Get => {
                    if let Some(table) = self.table(&call.table) {
                        self.key_arg(call, table, env);
                    }
                }
                CallKind::Index(index) => {
                    if let Some(table) = self.table(&call.table) {
                        self.index_args(call, index, table, env);
                    }
                }
                CallKind::Insert(_) | CallKind::Update(_) | CallKind::Delete => {
                    self.push(Diagnostic::new(
                        codes::WRITE_IN_READ,
                        format!("`exists` mit `{}`", call.kind.method_name()),
                        call.method_span,
                        "Schreibzugriff",
                        "`exists` prüft nur lesend, mit `get` oder einem Indexzugriff",
                    ))
                }
            },
            Cond::Cmp { lhs, rhs, .. } => {
                let (Some(l), Some(r)) = (self.eval(lhs, env), self.eval(rhs, env)) else {
                    return;
                };
                self.compare(l, lhs.span, r, rhs.span);
            }
        }
    }

    // ----- accesses --------------------------------------------------------

    /// `get(id)`, `update(id)`, `delete(id)`: exactly one positional key.
    fn key_arg(&mut self, call: &Call, table: &TableDef, env: &Env) {
        let method = call.kind.method_name();
        match call.args.as_slice() {
            [arg] if arg.name.is_none() => {
                if let Some(v) = self.eval(&arg.value, env) {
                    self.fits(v, arg.value.span, &Ty::Id(table.name.clone()));
                }
            }
            [arg] => self.push(Diagnostic::new(
                codes::GET_NOT_ON_KEY,
                format!("`{method}` greift nur über den Schlüssel zu"),
                arg.span,
                "benanntes Feld",
                format!(
                    "schreibe `{}.{method}(id)`; für andere Felder lege einen Index an und nutze `{}.<index>(feld = …)`",
                    table.name, table.name
                ),
            )),
            _ => self.push(Diagnostic::new(
                codes::GET_NOT_ON_KEY,
                format!("`{method}` braucht genau einen Schlüssel"),
                call.span,
                format!("{} Argumente", call.args.len()),
                format!("schreibe `{}.{method}(id)` mit einem `Id<{}>`", table.name, table.name),
            )),
        }
    }

    /// `T.<index>(f1 = a, f2 = b)`: equality on a prefix of the index fields.
    fn index_args(&mut self, call: &Call, index: &Ident, table: &TableDef, env: &Env) {
        let Some(def) = table.index(&index.name) else {
            let known: Vec<String> = table
                .indexes
                .iter()
                .map(|i| format!("`{}`", i.name))
                .collect();
            let hint = if known.is_empty() {
                format!(
                    "`{}` hat keinen Index; lege einen mit `index name(feld, …)` an",
                    table.name
                )
            } else {
                format!("Indizes von `{}`: {}", table.name, known.join(", "))
            };
            self.push(Diagnostic::new(
                codes::UNKNOWN_INDEX,
                format!("`{}` hat keinen Index `{}`", table.name, index.name),
                index.span,
                "unbekannter Index",
                hint,
            ));
            return;
        };
        let field_names: Vec<&str> = def
            .fields
            .iter()
            .map(|&f| table.fields[f].name.as_str())
            .collect();
        let signature = format!("{}.{}({})", table.name, def.name, field_names.join(", "));

        for (i, arg) in call.args.iter().enumerate() {
            let Some(name) = &arg.name else {
                self.push(Diagnostic::new(
                    codes::INDEX_ARG_UNNAMED,
                    "ein Indexzugriff braucht benannte Argumente",
                    arg.span,
                    "ohne Feldnamen",
                    match field_names.get(i) {
                        Some(f) => format!("schreibe `{f} = …`"),
                        None => format!("der Index hat die Felder {signature}"),
                    },
                ));
                return;
            };
            if field_names.get(i) != Some(&name.name.as_str()) {
                let label = if call.args[..i]
                    .iter()
                    .any(|a| a.name.as_ref().map(|n| &n.name) == Some(&name.name))
                {
                    format!("`{}` steht doppelt", name.name)
                } else {
                    match field_names.iter().position(|f| *f == name.name) {
                        Some(pos) => match field_names.get(i) {
                            Some(expected) => format!(
                                "`{}` steht an {} Stelle, `{expected}` fehlt",
                                name.name,
                                ordinal(pos + 1)
                            ),
                            None => format!("`{}` steht an {} Stelle", name.name, ordinal(pos + 1)),
                        },
                        None => format!("`{}` gehört nicht zum Index", name.name),
                    }
                };
                let hint = match field_names.get(i) {
                    Some(expected) => format!(
                        "gib zuerst `{expected} = …` an oder lege einen Index an, der mit `{}` beginnt",
                        name.name
                    ),
                    None => format!("der Index hat nur die Felder {signature}"),
                };
                self.push(Diagnostic::new(
                    codes::NOT_A_PREFIX,
                    format!("Indexzugriff nennt kein Präfix von {signature}"),
                    call.span,
                    label,
                    hint,
                ));
                return;
            }
            let ty = &table.fields[def.fields[i]].ty;
            if let Some(v) = self.eval(&arg.value, env) {
                self.fits(v, arg.value.span, ty);
            }
        }
    }

    // ----- expressions and types -------------------------------------------

    fn eval(&mut self, e: &Expr, env: &Env) -> Option<Val> {
        match &e.kind {
            ExprKind::Int(v) => Some(Val::Int(*v)),
            ExprKind::Str(s) => Some(Val::Str(s.clone())),
            ExprKind::Bool(_) => Some(Val::Bool),
            ExprKind::Auto => Some(Val::Auto),
            ExprKind::Now => {
                if env.in_txn {
                    Some(Val::Ty(Ty::Timestamp))
                } else {
                    self.push(Diagnostic::new(
                        codes::TXN_ONLY,
                        "`now()` gibt es nur in Transaktionen",
                        e.span,
                        "in einer Abfrage",
                        "übergib die Zeit als Parameter vom Typ `timestamp`",
                    ));
                    None
                }
            }
            ExprKind::Name(name) => match env.vars.get(name) {
                Some((Var::Param(ty), _)) => Some(Val::Ty(ty.clone())),
                Some((Var::Row(t), _)) => Some(Val::Row(t.clone())),
                Some((Var::NewId(t), _)) => Some(Val::Ty(Ty::Id(t.clone()))),
                None => {
                    let hint = if env.in_txn {
                        "erlaubt sind Parameter und mit `let` gebundene Namen"
                    } else {
                        "erlaubt sind die Parameter der Abfrage"
                    };
                    self.push(Diagnostic::new(
                        codes::UNKNOWN_NAME,
                        format!("unbekannter Name `{name}`"),
                        e.span,
                        "nicht definiert",
                        hint,
                    ));
                    None
                }
            },
            ExprKind::Field { base, field } => match env.vars.get(&base.name) {
                Some((Var::Row(t), _)) => {
                    let table = self.schema.table(t)?;
                    match table.field(&field.name) {
                        Some((_, def)) => Some(Val::Ty(def.ty.clone())),
                        None => {
                            self.push(unknown_field(field, t));
                            None
                        }
                    }
                }
                Some(_) => {
                    self.push(Diagnostic::new(
                        codes::TYPE_MISMATCH,
                        format!("`{}` hat keine Felder", base.name),
                        base.span,
                        "keine Zeile",
                        "Felder hat nur eine mit `let x = T.get(…)` gelesene Zeile",
                    ));
                    None
                }
                None => {
                    self.push(Diagnostic::new(
                        codes::UNKNOWN_NAME,
                        format!("unbekannter Name `{}`", base.name),
                        base.span,
                        "nicht definiert",
                        "Felder hat nur eine mit `let x = T.get(…)` gelesene Zeile",
                    ));
                    None
                }
            },
        }
    }

    /// Checks that `v` (at `span`) can be stored where `expected` is wanted.
    fn fits(&mut self, v: Val, span: Span, expected: &Ty) {
        match (v, expected) {
            (Val::Auto, _) => self.push(Diagnostic::new(
                codes::AUTO_MISPLACED,
                "`auto` ist nur für den Schlüssel in `insert` erlaubt",
                span,
                "nicht erlaubt",
                "`auto` vergibt beim Einfügen einen neuen Schlüssel",
            )),
            (Val::Row(t), _) => self.push(Diagnostic::new(
                codes::TYPE_MISMATCH,
                format!("erwartet `{expected}`, gefunden eine Zeile von `{t}`"),
                span,
                "eine ganze Zeile",
                "nutze ein Feld der Zeile, etwa `x.id`",
            )),
            (Val::Ty(src), dst) => self.assign(&src, dst, span),
            (lit, Ty::Opt(inner)) => self.fits(lit, span, inner),
            (Val::Int(v), Ty::U64) if u64::try_from(v).is_err() => {
                self.push(out_of_range(span, "`u64`", "0 bis 2^64 - 1"))
            }
            (Val::Int(v), Ty::I64 | Ty::Timestamp) if i64::try_from(v).is_err() => self.push(
                out_of_range(span, &format!("`{expected}`"), "-2^63 bis 2^63 - 1"),
            ),
            (Val::Int(_), Ty::U64 | Ty::I64 | Ty::Timestamp) => {}
            (Val::Int(_), Ty::Id(t)) => self.push(Diagnostic::new(
                codes::ID_MISMATCH,
                format!("eine Zahl ist kein `Id<{t}>`"),
                span,
                "Zahl statt ID",
                "IDs sind undurchsichtig und entstehen nur durch `auto`; übergib sie als Parameter",
            )),
            (Val::Str(s), Ty::Str(max)) => {
                if s.len() as u64 > *max {
                    self.push(Diagnostic::new(
                        codes::LITERAL_OUT_OF_RANGE,
                        format!(
                            "die Zeichenkette ist {} Bytes lang, erlaubt sind höchstens {max}",
                            s.len()
                        ),
                        span,
                        format!("länger als `str[..{max}]`"),
                        "kürze den Text oder erhöhe die Grenze des Felds",
                    ));
                }
            }
            (Val::Str(s), Ty::Enum(e)) => {
                let Some(def) = self.schema.enum_def(e) else {
                    return;
                };
                if !def.variants.contains(&s) {
                    self.push(Diagnostic::new(
                        codes::UNKNOWN_VARIANT,
                        format!("`{e}` hat keine Variante `{s}`"),
                        span,
                        "unbekannte Variante",
                        format!(
                            "Varianten von `{e}`: {}",
                            def.variants
                                .iter()
                                .map(|v| format!("`{v}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
            }
            (Val::Bool, Ty::Bool) => {}
            (v, _) => self.push(mismatch(expected, &v.describe(), span)),
        }
    }

    /// Assignment between two resolved types.
    fn assign(&mut self, src: &Ty, dst: &Ty, span: Span) {
        match (src, dst) {
            _ if src == dst => {}
            (Ty::Str(a), Ty::Str(b)) => {
                if a > b {
                    self.push(Diagnostic::new(
                        codes::STR_BOUND_TOO_LARGE,
                        format!("`{src}` passt nicht in `{dst}`"),
                        span,
                        format!("bis zu {a} Bytes, Platz für {b}"),
                        format!("verkleinere die Grenze auf höchstens `str[..{b}]`"),
                    ));
                }
            }
            (Ty::Opt(s), Ty::Opt(d)) => self.assign(s, d, span),
            (_, Ty::Opt(d)) => self.assign(src, d, span),
            (Ty::Opt(_), _) => self.push(Diagnostic::new(
                codes::TYPE_MISMATCH,
                format!("erwartet `{dst}`, gefunden den optionalen Wert `{src}`"),
                span,
                "kann fehlen",
                "ein optionaler Wert passt nur in ein optionales Ziel",
            )),
            (Ty::Id(_), Ty::Id(_) | Ty::U64) | (Ty::U64, Ty::Id(_)) => {
                self.push(id_mismatch(dst, src, span))
            }
            _ => self.push(mismatch(dst, &format!("`{src}`"), span)),
        }
    }

    /// A comparison in a condition.
    fn compare(&mut self, a: Val, sa: Span, b: Val, sb: Span) {
        for (v, s) in [(&a, sa), (&b, sb)] {
            match v {
                Val::Ty(t) if t.is_optional() => {
                    self.push(Diagnostic::new(
                        codes::OPTIONAL_IN_CONDITION,
                        "optionale Werte sind in Bedingungen nicht erlaubt",
                        s,
                        format!("hat den Typ `{t}`"),
                        "im MVP vergleichen Bedingungen nur Pflichtwerte",
                    ));
                    return;
                }
                Val::Row(t) => {
                    self.push(Diagnostic::new(
                        codes::TYPE_MISMATCH,
                        format!("eine ganze Zeile von `{t}` lässt sich nicht vergleichen"),
                        s,
                        "eine ganze Zeile",
                        "vergleiche ein Feld der Zeile, etwa `x.id`",
                    ));
                    return;
                }
                Val::Auto => {
                    self.fits(Val::Auto, s, &Ty::Bool);
                    return;
                }
                _ => {}
            }
        }
        match (a, b) {
            (Val::Ty(x), Val::Ty(y)) => {
                let comparable = matches!((&x, &y), (Ty::Str(_), Ty::Str(_))) || x == y;
                if !comparable {
                    if matches!(x, Ty::Id(_)) || matches!(y, Ty::Id(_)) {
                        self.push(id_mismatch(&x, &y, sb));
                    } else {
                        self.push(mismatch(&x, &format!("`{y}`"), sb));
                    }
                }
            }
            (Val::Ty(t), lit) => self.fits(lit, sb, &t),
            (lit, Val::Ty(t)) => self.fits(lit, sa, &t),
            (x, y) => {
                debug_assert!(x.is_literal() && y.is_literal());
                self.push(Diagnostic::new(
                    codes::TYPE_MISMATCH,
                    "Vergleich zweier Konstanten",
                    sa.to(sb),
                    "das Ergebnis steht schon fest",
                    "vergleiche einen Parameter oder ein Feld mit einem Wert",
                ));
            }
        }
    }
}

/// Rows of a transaction known to exist, as `(table, key expression)`.
#[derive(Default)]
struct ReadRows {
    keys: Vec<(String, String)>,
    deletes: Vec<(String, Span)>,
}

impl ReadRows {
    /// `let x = T.get(k)` makes `k` and `x.<key>` known, `let x = T.insert`
    /// makes `x` known.
    fn after_let(&mut self, name: &Ident, call: &Call, schema: &Schema) {
        let Some(table) = schema.table(&call.table.name) else {
            return;
        };
        let bound = name.name != "_";
        match &call.kind {
            CallKind::Get => {
                if let [arg] = call.args.as_slice()
                    && arg.name.is_none()
                    && let Some(key) = key_text(&arg.value)
                {
                    self.keys.push((table.name.clone(), key));
                }
                if bound {
                    let key = format!("{}.{}", name.name, table.fields[table.key].name);
                    self.keys.push((table.name.clone(), key));
                }
            }
            CallKind::Insert(_) if bound => {
                self.keys.push((table.name.clone(), name.name.clone()));
            }
            _ => {}
        }
    }
}

/// The key expression as written, if it is a name or a row field.
fn key_text(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Field { base, field } => Some(format!("{}.{}", base.name, field.name)),
        _ => None,
    }
}

enum Side {
    Field(Ty),
    Value(Val),
}

fn mismatch(expected: &Ty, found: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        codes::TYPE_MISMATCH,
        format!("Typen passen nicht: erwartet `{expected}`, gefunden {found}"),
        span,
        format!("ist {found}"),
        format!("hier ist ein Wert vom Typ `{expected}` nötig"),
    )
}

fn id_mismatch(expected: &Ty, found: &Ty, span: Span) -> Diagnostic {
    Diagnostic::new(
        codes::ID_MISMATCH,
        format!("ID-Typen sind nicht austauschbar: erwartet `{expected}`, gefunden `{found}`"),
        span,
        format!("ist `{found}`"),
        "jede Tabelle hat ihren eigenen ID-Typ; prüfe, ob der richtige Wert übergeben wird",
    )
}

fn out_of_range(span: Span, ty: &str, range: &str) -> Diagnostic {
    Diagnostic::new(
        codes::LITERAL_OUT_OF_RANGE,
        format!("die Zahl passt nicht in {ty}"),
        span,
        "außerhalb des Bereichs",
        format!("{ty} reicht von {range}"),
    )
}

fn ordinal(n: usize) -> String {
    const WORDS: &[&str] = &[
        "erster", "zweiter", "dritter", "vierter", "fünfter", "sechster", "siebter", "achter",
    ];
    match WORDS.get(n.wrapping_sub(1)) {
        Some(w) => (*w).to_string(),
        None => format!("{n}."),
    }
}
