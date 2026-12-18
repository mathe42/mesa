//! One function per operation, its argument struct, its abort enum, and
//! the `Service` impl with the method table.

use std::collections::HashMap;

use mesa_ir::lir::{self, Expr, Param, RetKind, Type};
use mesa_ir::pir::{self, Check, EntryAt, KeyEnc, Plan, QueryPlan, Source, Step, Take, TxnPlan};
use mesa_proto::ids;
use proc_macro2::{Ident, Literal, TokenStream};
use quote::quote;

use super::expr::{Bound, CurrentRow, Scope, key_var, row_var};
use super::{
    doc, enc, field_init, fields_fn, hex_u32, include_fn, index_field, key_fn, method_consts,
    read_include_fn, row_type, rust_type, same_bytes, value_of,
};
use crate::CodegenError;
use crate::names::{camel, ident, shout, snake};

pub fn generate(module: &lir::Module, plans: &pir::Module) -> Result<TokenStream, CodegenError> {
    let schema = &module.schema;
    let mut items = Vec::new();
    let mut methods = Vec::new();
    let mut query_arms = Vec::new();
    let mut decode_arms = Vec::new();
    let mut run_arms = Vec::new();
    let mut calls = Vec::new();

    for plan in &plans.ops {
        let name = plan.name();
        let f = snake(name);
        let args = ident(&format!("{}Args", camel(name)));
        let m = shout(name);
        match plan {
            Plan::Query(q) => {
                items.push(args_struct(schema, &args, &q.params)?);
                let (typed, copy) = query(schema, q, &args)?;
                items.push(typed);
                methods.push(quote!(method::#m => Some(MethodKind::Query)));
                // The result straight into the response: by byte copy if
                // the projection allows it, else typed (ADR 0018).
                let arm = match copy {
                    Some(copy) => {
                        items.push(copy);
                        let into = ident(&format!("{name}_into"));
                        quote!(|a: #args, out| #into(txn, dbs, &a, out))
                    }
                    None => {
                        let write = match q.take {
                            Take::One => quote!(write_one),
                            Take::Limit(_) => quote!(write_rows),
                        };
                        quote!(|a: #args, out| Ok(service::#write(out, &#f(txn, dbs, &a)?)))
                    }
                };
                query_arms.push(quote! {
                    method::#m => service::query_into(payload, out, #arm)
                });
            }
            Plan::Txn(t) => {
                let variant = camel(name);
                items.push(args_struct(schema, &args, &t.params)?);
                items.push(aborts(t));
                items.push(txn(schema, t, &args)?);
                methods.push(quote!(method::#m => Some(MethodKind::Txn)));
                calls.push(quote!(#variant(#args)));
                decode_arms.push(quote! {
                    method::#m => service::txn_args(payload).map(|(a, c)| (TxnCall::#variant(a), c))
                });
                run_arms.push(quote! {
                    TxnCall::#variant(a) => service::outcome(#f(w, dbs, a))
                });
            }
        }
    }

    let consts = method_consts(module);
    Ok(quote! {
        #consts
        #(#items)*

        /// A decoded transaction call on its way to the writer thread.
        pub enum TxnCall { #(#calls),* }

        /// The generated part of the server, for `mesa_runtime`.
        pub struct Server;

        impl Service for Server {
            type Dbs = Dbs;
            type TxnCall = TxnCall;

            const SPEC: StoreSpec = SPEC;

            fn dbs<C: Clock>(store: &Store<C>) -> Dbs {
                Dbs::new(store)
            }

            fn method(id: u32) -> Option<MethodKind> {
                match id {
                    #(#methods,)*
                    _ => None,
                }
            }

            fn run_query(
                dbs: &Dbs,
                txn: &RoTxn,
                method: u32,
                payload: &[u8],
                out: &mut Vec<u8>,
            ) -> Result<(), RtError> {
                match method {
                    #(#query_arms,)*
                    _ => service::respond(out, &service::unknown_method(method)),
                }
            }

            fn decode_txn(method: u32, payload: &[u8]) -> Result<(TxnCall, Vec<u8>), String> {
                match method {
                    #(#decode_arms,)*
                    _ => Err(String::from("keine Transaktion")),
                }
            }

            fn run_txn(dbs: &Dbs, w: &mut Write<'_>, call: &TxnCall) -> Result<Outcome, RtError> {
                match call {
                    #(#run_arms,)*
                }
            }

            fn migrate_values(dbs: &Dbs, w: &mut Write<'_>) -> Result<(), RtError> {
                migrate_values(dbs, w)
            }
        }

        /// Starts the server with the system clock.
        pub fn run(config: &ServerConfig) -> Result<(), String> {
            mesa_runtime::run::<Server, _>(config, mesa_runtime::SystemClock)
        }
    })
}

fn args_struct(
    schema: &lir::Schema,
    name: &Ident,
    params: &[Param],
) -> Result<TokenStream, CodegenError> {
    let mut encs = Vec::new();
    for p in params {
        encs.push((snake(&p.name), enc(schema, &p.ty)?));
    }
    let wire = crate::wire::impl_wire(name, &encs);
    let fields = params.iter().map(|p| {
        let n = snake(&p.name);
        let ty = rust_type(&p.ty);
        quote!(pub #n: #ty)
    });
    let checks = params.iter().filter_map(|p| {
        let n = snake(&p.name);
        let label = Literal::string(&p.name);
        match &p.ty {
            Type::Str(max) => {
                let max = Literal::usize_unsuffixed(*max as usize);
                Some(quote!(service::check_str(#label, &self.#n, #max)?;))
            }
            Type::Opt(inner) => match inner.as_ref() {
                Type::Str(max) => {
                    let max = Literal::usize_unsuffixed(*max as usize);
                    Some(quote! {
                        if let Some(v) = &self.#n {
                            service::check_str(#label, v, #max)?;
                        }
                    })
                }
                _ => None,
            },
            _ => None,
        }
    });
    Ok(quote! {
        /// The parameters in order; postcard encodes them as a tuple.
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub struct #name { #(#fields),* }

        impl Args for #name {
            fn check(&self) -> Result<(), String> {
                #(#checks)*
                Ok(())
            }

            fn fast(payload: &[u8]) -> Option<Self> {
                wire::exact(payload, <Self as Wire>::read)
            }
        }

        #wire
    })
}

fn op_doc(plan: &dyn std::fmt::Display, origin: &lir::Origin, name: &str) -> TokenStream {
    doc(&format!("`{origin}` ({name})\n\n```text\n{plan}```"))
}

/// The typed function of a query and, where the projection allows it, the
/// function that writes the result as bytes into the response
/// (`<name>_into`, ADR 0018).
fn query(
    schema: &lir::Schema,
    q: &QueryPlan,
    args: &Ident,
) -> Result<(TokenStream, Option<TokenStream>), CodegenError> {
    let name = snake(&q.name);
    let record = schema
        .record(&q.record)
        .ok_or_else(|| CodegenError(format!("unbekannter Record `{}`", q.record)))?;
    let rec = camel(&record.name);
    if let Source::IndexOnlyScan { .. } = &q.source {
        return index_only(schema, q, args, &rec);
    }
    let fetched = fetching(&q.source);
    let (table_name, access) = match &fetched {
        Source::Fetch { table, .. }
        | Source::PrefixScan { table, .. }
        | Source::IndexOnlyScan { table, .. } => (table, &fetched),
    };
    let table = schema
        .table(table_name)
        .ok_or_else(|| CodegenError(format!("unbekannte Tabelle `{table_name}`")))?;
    let row = row_type(table_name);
    let t = snake(table_name);
    let plain = Scope {
        schema,
        params: &q.params,
        row: None,
        vars: HashMap::new(),
        reader: quote!(txn),
        may_fail: true,
    };
    let in_row = |may_fail| Scope {
        schema,
        params: &q.params,
        row: Some(CurrentRow::new(table)),
        vars: HashMap::new(),
        reader: quote!(txn),
        may_fail,
    };
    // The projection, over the owned row: a column taken once is moved
    // out of the row, one taken more often is cloned.
    let map_scope = in_row(true);
    let mut takes: HashMap<&str, usize> = HashMap::new();
    for fe in &q.fields {
        if let Expr::Col(c) = &fe.value {
            *takes.entry(c.as_str()).or_default() += 1;
        }
    }
    let mut fields = Vec::new();
    for fe in &q.fields {
        let f = snake(&fe.field);
        let v = match &fe.value {
            Expr::Col(c) if takes[c.as_str()] == 1 => map_scope.moved(&fe.value)?,
            _ => map_scope.owned(&fe.value)?,
        };
        fields.push(field_init(&f, v));
    }
    let project = quote!(#rec { #(#fields),* });
    let map_row = map_scope.row.as_ref().expect("set above");
    let (map_id, map_r) = (
        used(map_row.used_id.get(), "id"),
        used(map_row.used_row.get(), "row"),
    );

    let returns = match q.returns.kind {
        RetKind::Option => quote!(Option<#rec>),
        RetKind::Seq => quote!(Rows<#rec>),
    };
    let body = match (access, q.take) {
        (Source::PrefixScan { index, key, .. }, Take::Limit(n)) => {
            let ix = index_field(table_name, index);
            let key = plain.key(key)?;
            let limit = Literal::usize_unsuffixed(n as usize);
            let filter_scope = in_row(false);
            let filter = match &q.filter {
                Some(c) => filter_scope.cond(c)?,
                None => quote!(true),
            };
            let fr = filter_scope.row.as_ref().expect("set above");
            let (fid, frow) = (used(fr.used_id.get(), "id"), used(fr.used_row.get(), "row"));
            quote! {
                prefix_scan(
                    txn,
                    &db.#ix,
                    &db.#t,
                    &#key,
                    #limit,
                    |#fid, #frow: &#row| #filter,
                    |#map_id, #map_r: #row| #project,
                )
            }
        }
        (Source::Fetch { key, .. }, Take::One) => {
            let key = plain.owned(key)?;
            let guard = match &q.filter {
                Some(c) => {
                    let c = in_row(true).cond(c)?;
                    quote!(if #c)
                }
                None => quote!(),
            };
            quote! {
                let id: u64 = #key;
                Ok(match get_row::<#row>(txn, &db.#t, id)? {
                    Some(row) #guard => Some(#project),
                    _ => None,
                })
            }
        }
        _ => {
            return Err(CodegenError(format!(
                "`{}`: Zugriff passt nicht zur Rückgabe",
                q.name
            )));
        }
    };
    let doc = op_doc(q, &q.origin, &q.name);
    let a = used(uses(&body, "a"), "a");
    let typed = quote! {
        #doc
        pub fn #name(txn: &RoTxn, db: &Dbs, #a: &#args) -> Result<#returns, RtError> {
            #body
        }
    };
    let copy = match copy_segments(q, table, record)? {
        Some(segments) => Some(query_into(q, table, &plain, args, &segments)?),
        None => None,
    };
    Ok((typed, copy))
}

/// A piece of a record in the byte copy: the row key, or the stored bytes
/// of the columns `from..to` (positions among the non-key fields).
enum Segment {
    Key,
    Cols(usize, usize),
}

/// The segments of a projection that can copy bytes: no filter, and every
/// record field is the key or a column with the same bytes. `None`
/// otherwise.
fn copy_segments(
    q: &QueryPlan,
    table: &lir::Table,
    record: &lir::Record,
) -> Result<Option<Vec<Segment>>, CodegenError> {
    if q.filter.is_some() {
        return Ok(None);
    }
    let columns: Vec<&lir::Field> = table
        .fields
        .iter()
        .filter(|f| f.name != table.key)
        .collect();
    let mut segments: Vec<Segment> = Vec::new();
    for fe in &q.fields {
        let Expr::Col(c) = &fe.value else {
            return Ok(None);
        };
        // A field the record does not declare: no byte copy.
        let Some(target) = record.fields.iter().find(|f| f.name == fe.field) else {
            return Ok(None);
        };
        if *c == table.key {
            if !same_bytes(&target.ty, &Type::U64) {
                return Ok(None);
            }
            segments.push(Segment::Key);
            continue;
        }
        let Some(i) = columns.iter().position(|f| f.name == *c) else {
            return Ok(None);
        };
        if !same_bytes(&target.ty, &columns[i].ty) {
            return Ok(None);
        }
        match segments.last_mut() {
            Some(Segment::Cols(_, to)) if *to == i => *to = i + 1,
            _ => segments.push(Segment::Cols(i, i + 1)),
        }
    }
    // The record fields must be the projection, in record order.
    let projected: Vec<&str> = q.fields.iter().map(|f| f.field.as_str()).collect();
    let declared: Vec<&str> = record.fields.iter().map(|f| f.name.as_str()).collect();
    Ok((projected == declared).then_some(segments))
}

/// `<name>_into`: the result of the query as bytes into `out`, copied
/// from the stored rows; returns the response flags.
fn query_into(
    q: &QueryPlan,
    table: &lir::Table,
    plain: &Scope,
    args: &Ident,
    segments: &[Segment],
) -> Result<TokenStream, CodegenError> {
    let name = ident(&format!("{}_into", snake(&q.name)));
    let row = row_type(&table.name);
    let t = snake(&table.name);
    let check = fields_fn(&table.name);
    let uses_cols = segments.iter().any(|s| matches!(s, Segment::Cols(..)));
    let uses_key = segments.iter().any(|s| matches!(s, Segment::Key));
    let parts = segments.iter().map(|s| match s {
        Segment::Key => quote!(wire::put_u64(out, id);),
        Segment::Cols(from, to) => {
            let (from, to) = (
                Literal::usize_unsuffixed(*from),
                Literal::usize_unsuffixed(*to),
            );
            quote!(out.extend_from_slice(&row[at[#from]..at[#to]]);)
        }
    });
    let at = if uses_cols {
        quote!(let at =)
    } else {
        quote!()
    };
    let checked = quote! {
        #at #check(row).ok_or_else(|| row_error::<#row>(row))?;
    };
    let doc = doc(&format!(
        "`{}` as bytes: the record fields are copied from the stored row\n\
         (ADR 0018). The result is the same as [`{}`], encoded.",
        q.name,
        snake(&q.name)
    ));
    let body = match (&fetching(&q.source), q.take) {
        (Source::Fetch { key, .. }, Take::One) => {
            let key = plain.owned(key)?;
            quote! {
                let id: u64 = #key;
                match get_row_bytes(txn, &db.#t, id)? {
                    Some(row) => {
                        #checked
                        out.push(1);
                        #(#parts)*
                    }
                    None => out.push(0),
                }
                Ok(0)
            }
        }
        (Source::PrefixScan { index, key, .. }, Take::Limit(n)) => {
            let ix = index_field(&table.name, index);
            let key = plain.key(key)?;
            let limit = Literal::usize_unsuffixed(n as usize);
            let id = used(uses_key, "id");
            quote! {
                let truncated = prefix_scan_into(
                    txn,
                    &db.#ix,
                    &db.#t,
                    &#key,
                    #limit,
                    out,
                    |#id, row, out| {
                        #checked
                        if let Some(out) = out {
                            #(#parts)*
                        }
                        Ok(())
                    },
                )?;
                Ok(service::truncated_flag(truncated))
            }
        }
        _ => {
            return Err(CodegenError(format!(
                "`{}`: Zugriff passt nicht zur Rückgabe",
                q.name
            )));
        }
    };
    let a = used(uses(&body, "a"), "a");
    Ok(quote! {
        #doc
        pub fn #name(
            txn: &RoTxn,
            db: &Dbs,
            #a: &#args,
            out: &mut Vec<u8>,
        ) -> Result<u16, RtError> {
            #body
        }
    })
}

/// `name` if used, else `_name`, for closure parameters.
fn used(is_used: bool, name: &str) -> Ident {
    if is_used {
        ident(name)
    } else {
        ident(&format!("_{name}"))
    }
}

/// Whether the tokens contain the identifier `name`.
fn uses(tokens: &TokenStream, name: &str) -> bool {
    tokens.clone().into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == name,
        proc_macro2::TokenTree::Group(g) => uses(&g.stream(), name),
        _ => false,
    })
}

/// The abort enum of a transaction: its own aborts in order of first
/// appearance, then the built-in errors.
fn aborts(t: &TxnPlan) -> TokenStream {
    let name = abort_enum(&t.name);
    let mut variants = Vec::new();
    let mut arms = Vec::new();
    let mut add = |abort: &str, code: u32| {
        let v = camel(abort);
        let code = hex_u32(code);
        let d = doc(&format!("`{abort}`"));
        variants.push(quote!(#d #v));
        arms.push(quote!(#name::#v => #code));
    };
    for a in &t.aborts {
        add(a, ids::abort_code(a));
    }
    for &(a, code) in ids::BUILTIN_ABORTS {
        if !t.aborts.iter().any(|x| x == a) {
            add(a, code);
        }
    }
    let d = doc(&format!("Why `{}` can abort.", t.name));
    quote! {
        #d
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum #name { #(#variants),* }

        impl AbortCode for #name {
            fn code(&self) -> u32 {
                match self { #(#arms),* }
            }
        }
    }
}

fn abort_enum(txn: &str) -> Ident {
    ident(&format!("{}Abort", camel(txn)))
}

/// A step before the decision whether its bindings are used.
enum Out {
    Plain(TokenStream),
    /// `Read` with a binding: the row and key variables are only written
    /// if a later step uses them.
    Read {
        bind: String,
        table: String,
        key: TokenStream,
        abort: TokenStream,
    },
}

fn txn(schema: &lir::Schema, t: &TxnPlan, args: &Ident) -> Result<TokenStream, CodegenError> {
    let name = snake(&t.name);
    let aborts = abort_enum(&t.name);
    let abort = |a: &str| {
        let v = camel(a);
        quote!(return Err(TxnError::Abort(#aborts::#v));)
    };
    let mut scope = Scope {
        schema,
        params: &t.params,
        row: None,
        vars: HashMap::new(),
        reader: quote!(w.reader()),
        may_fail: true,
    };
    let table_of = |name: &str| {
        schema
            .table(name)
            .ok_or_else(|| CodegenError(format!("unbekannte Tabelle `{name}`")))
    };
    let mut steps = Vec::new();
    for step in &t.steps {
        match step {
            Step::Read {
                bind,
                table,
                key,
                else_abort,
            } => {
                let key = scope.owned(key)?;
                let ab = abort(else_abort);
                match bind {
                    Some(b) => {
                        steps.push(Out::Read {
                            bind: b.clone(),
                            table: table.clone(),
                            key,
                            abort: ab,
                        });
                        scope.vars.insert(
                            b.clone(),
                            Bound::Row {
                                table: table.clone(),
                            },
                        );
                    }
                    None => {
                        let tb = snake(table);
                        steps.push(Out::Plain(quote! {
                            if !key_exists(w.reader(), &db.#tb, #key)? { #ab }
                        }));
                    }
                }
            }
            Step::AbortIf { cond, abort: a } => {
                let c = scope.cond(cond)?;
                let ab = abort(a);
                steps.push(Out::Plain(quote!(if #c { #ab })));
            }
            Step::Insert {
                bind,
                table,
                values,
                checks,
            } => {
                let def = table_of(table)?;
                let row = row_type(table);
                let tb = snake(table);
                let mut fields = Vec::new();
                for f in def.fields.iter().filter(|f| f.name != def.key) {
                    let fe = values.iter().find(|fe| fe.field == f.name).ok_or_else(|| {
                        CodegenError(format!("`Insert` setzt `{}.{}` nicht", table, f.name))
                    })?;
                    let n = snake(&f.name);
                    let v = scope.owned(&fe.value)?;
                    fields.push(field_init(&n, v));
                }
                let checks = write_checks(table, checks, &abort, false)?;
                let insert = ident(&format!("insert_{table}"));
                let body = quote! {
                    let id = w.next_id(&db.#tb)?;
                    let row = #row { #(#fields),* };
                    #(#checks)*
                    #insert(w, db, id, &row)?;
                };
                match bind {
                    Some(b) => {
                        let k = key_var(b);
                        steps.push(Out::Plain(quote!(let #k: u64 = { #body id };)));
                        scope.vars.insert(
                            b.clone(),
                            Bound::Id {
                                table: table.clone(),
                            },
                        );
                    }
                    None => steps.push(Out::Plain(quote!({ #body }))),
                }
            }
            Step::Update {
                table,
                key,
                set,
                checks,
                reindex,
                rewrite,
            } => {
                let def = table_of(table)?;
                let row = row_type(table);
                let tb = snake(table);
                let key = scope.owned(key)?;
                let mut sets = Vec::new();
                for fe in set {
                    let n = snake(&fe.field);
                    let v = scope.owned(&fe.value)?;
                    sets.push(quote!(row.#n = #v;));
                }
                let checks = write_checks(table, checks, &abort, true)?;
                let mut moves = Vec::new();
                for ixn in reindex {
                    let ix = def.index(ixn).ok_or_else(|| {
                        CodegenError(format!("unbekannter Index `{table}.{ixn}`"))
                    })?;
                    let f = index_field(table, ixn);
                    let k = key_fn(table, ixn);
                    let v = value_of(table, ix, quote!(&row));
                    let (mv, put) = if ix.unique {
                        (
                            quote! {
                                w.unique_remove(&db.#f, &old_key)?;
                                w.unique_put(&db.#f, &new_key, id, #v)?;
                            },
                            quote!(w.unique_put(&db.#f, &new_key, id, #v)?;),
                        )
                    } else {
                        (
                            quote! {
                                w.index_remove(&db.#f, &old_key, id)?;
                                w.index_put(&db.#f, &new_key, id, #v)?;
                            },
                            quote!(w.index_put(&db.#f, &new_key, id, #v)?;),
                        )
                    };
                    // An entry that stays where it is still carries the
                    // new values of `include` (ADR 0020).
                    let stay = if ix.include.is_empty() {
                        quote!()
                    } else {
                        quote!(else { #put })
                    };
                    moves.push(quote! {
                        let (old_key, new_key) = (#k(id, &old), #k(id, &row));
                        if old_key != new_key { #mv } #stay
                    });
                }
                for ixn in rewrite {
                    let ix = def.index(ixn).ok_or_else(|| {
                        CodegenError(format!("unbekannter Index `{table}.{ixn}`"))
                    })?;
                    let f = index_field(table, ixn);
                    let k = key_fn(table, ixn);
                    let v = value_of(table, ix, quote!(&row));
                    moves.push(if ix.unique {
                        quote!(w.unique_put(&db.#f, &#k(id, &row), id, #v)?;)
                    } else {
                        quote!(w.index_put(&db.#f, &#k(id, &row), id, #v)?;)
                    });
                }
                let missing = Literal::string(&format!("`update` auf fehlende Zeile in `{table}`"));
                steps.push(Out::Plain(quote! {
                    {
                        let id: u64 = #key;
                        let old: #row = w
                            .get_row(&db.#tb, id)?
                            .ok_or_else(|| RtError::Corrupt(String::from(#missing)))?;
                        let mut row = old.clone();
                        #(#sets)*
                        #(#checks)*
                        #(#moves)*
                        w.put_row(&db.#tb, id, &row)?;
                    }
                }));
            }
            Step::Delete { table, key, checks } => {
                let row = row_type(table);
                let tb = snake(table);
                let key = scope.owned(key)?;
                let mut guards = Vec::new();
                for c in checks {
                    let Check::NoRefs {
                        table: other,
                        index,
                        ..
                    } = c
                    else {
                        return Err(CodegenError(format!("Prüfung {c:?} beim Löschen")));
                    };
                    let ix = index_field(other, index);
                    let ab = abort("ReferenceInUse");
                    if other == table {
                        // A row may refer to itself; only other rows count.
                        let ot = snake(other);
                        let orow = row_type(other);
                        guards.push(quote! {
                            if prefix_scan(
                                w.reader(), &db.#ix, &db.#ot, &KeyBuf::new().id(id), 0,
                                |rid, _: &#orow| rid != id, |_, _: #orow| (),
                            )?.truncated { #ab }
                        });
                    } else {
                        guards.push(quote! {
                            if prefix_exists(w.reader(), &db.#ix, &KeyBuf::new().id(id))? { #ab }
                        });
                    }
                }
                let delete = ident(&format!("delete_{table}"));
                let missing = Literal::string(&format!("`delete` auf fehlende Zeile in `{table}`"));
                steps.push(Out::Plain(quote! {
                    {
                        let id: u64 = #key;
                        let old: #row = w
                            .get_row(&db.#tb, id)?
                            .ok_or_else(|| RtError::Corrupt(String::from(#missing)))?;
                        #(#guards)*
                        #delete(w, db, id, &old)?;
                    }
                }));
            }
        }
    }
    let ret = match &t.ret {
        Some(e) => scope.owned(e)?,
        None => quote!(()),
    };
    let returns = match &t.returns {
        Some(ty) => rust_type(ty),
        None => quote!(()),
    };

    // Write the reads, now that it is known which bindings are used.
    let mut body: Vec<TokenStream> = Vec::new();
    let mut rest = quote!(#ret);
    for out in steps.into_iter().rev() {
        let ts = match out {
            Out::Plain(ts) => ts,
            Out::Read {
                bind,
                table,
                key,
                abort: ab,
            } => {
                let (r, k) = (row_var(&bind), key_var(&bind));
                let tb = snake(&table);
                let row = row_type(&table);
                match (uses(&rest, &r.to_string()), uses(&rest, &k.to_string())) {
                    (true, _) => quote! {
                        let #k: u64 = #key;
                        let Some(#r) = w.get_row::<#row>(&db.#tb, #k)? else { #ab };
                    },
                    (false, true) => quote! {
                        let #k: u64 = #key;
                        if !key_exists(w.reader(), &db.#tb, #k)? { #ab }
                    },
                    (false, false) => quote! {
                        if !key_exists(w.reader(), &db.#tb, #key)? { #ab }
                    },
                }
            }
        };
        rest = quote!(#ts #rest);
        body.push(ts);
    }
    body.reverse();
    let all = quote!(#(#body)* #ret);
    let a = used(uses(&all, "a"), "a");
    let doc = op_doc(t, &t.origin, &t.name);
    Ok(quote! {
        #doc
        pub fn #name(w: &mut Write<'_>, db: &Dbs, #a: &#args) -> Result<#returns, TxnError<#aborts>> {
            #(#body)*
            Ok(#ret)
        }
    })
}

/// The checks of an insert or update, over `row` with key `id`.
fn write_checks(
    table: &str,
    checks: &[Check],
    abort: &dyn Fn(&str) -> TokenStream,
    update: bool,
) -> Result<Vec<TokenStream>, CodegenError> {
    checks
        .iter()
        .map(|c| {
            Ok(match c {
                Check::RefExists { field, target } => {
                    let f = snake(field);
                    let tt = snake(target);
                    let ab = abort("ReferenceMissing");
                    quote!(if !key_exists(w.reader(), &db.#tt, row.#f)? { #ab })
                }
                Check::UniqueFree { index } => {
                    let ix = index_field(table, index);
                    let k = key_fn(table, index);
                    let ab = abort("Conflict");
                    if update {
                        quote! {
                            if let Some(other) = w.unique_get(&db.#ix, &#k(id, &row))? {
                                if other != id { #ab }
                            }
                        }
                    } else {
                        quote!(if w.unique_get(&db.#ix, &#k(id, &row))?.is_some() { #ab })
                    }
                }
                Check::NoRefs { .. } => {
                    return Err(CodegenError("`NoRefs` außerhalb von `Delete`".into()));
                }
            })
        })
        .collect()
}

/// The source of a query that reads the table. `IndexOnlyScan` has its
/// own generator ([`index_only`]); it never reaches the callers of this.
fn fetching(source: &Source) -> Source {
    source.clone()
}

/// How a column of an `IndexOnly` record is read from the entry.
enum Col<'a> {
    RowKey,
    /// A part of the index key, read into the variable `k<n>`.
    Key(usize, &'a KeyEnc),
    /// The `include` field `n`.
    Include(usize),
}

/// The typed function and the byte copy of a query that reads the index
/// only (`IndexOnly`, ADR 0020): every record field comes from the row key,
/// a part of the index key or the `include` value of the entry.
fn index_only(
    schema: &lir::Schema,
    q: &QueryPlan,
    args: &Ident,
    rec: &Ident,
) -> Result<(TokenStream, Option<TokenStream>), CodegenError> {
    let Source::IndexOnlyScan {
        table,
        index,
        key,
        columns,
        ..
    } = &q.source
    else {
        unreachable!("called for IndexOnlyScan only");
    };
    let Take::Limit(limit) = q.take else {
        return Err(CodegenError(format!(
            "`{}`: `IndexOnly` liefert immer `Seq`",
            q.name
        )));
    };
    let t = schema
        .table(table)
        .ok_or_else(|| CodegenError(format!("unbekannte Tabelle `{table}`")))?;
    let ix = t
        .index(index)
        .ok_or_else(|| CodegenError(format!("unbekannter Index `{table}.{index}`")))?;
    let plain = Scope {
        schema,
        params: &q.params,
        row: None,
        vars: HashMap::new(),
        reader: quote!(txn),
        may_fail: true,
    };
    let prefix = plain.key(key)?;
    let limit = Literal::usize_unsuffixed(limit as usize);
    let ixf = index_field(table, index);
    let check = include_fn(table, index);
    let read = read_include_fn(table, index);
    let bad = Literal::string(&format!("ein Eintrag von `{table}.{index}` ist ungültig"));

    // Each record field: its column and whether it is wrapped in `Some`.
    let mut fields = Vec::new();
    for fe in &q.fields {
        let (col, some) = match &fe.value {
            Expr::Col(c) => (c, false),
            Expr::Some(inner) => match inner.as_ref() {
                Expr::Col(c) => (c, true),
                _ => {
                    return Err(CodegenError(format!(
                        "`{}`: Ausdruck in `IndexOnly`",
                        q.name
                    )));
                }
            },
            _ => {
                return Err(CodegenError(format!(
                    "`{}`: Ausdruck in `IndexOnly`",
                    q.name
                )));
            }
        };
        let entry = columns
            .iter()
            .find(|c| c.field == *col)
            .ok_or_else(|| CodegenError(format!("`{}`: Spalte `{col}` fehlt", q.name)))?;
        let col = match &entry.at {
            EntryAt::RowKey => Col::RowKey,
            EntryAt::Key { n, enc } => Col::Key(*n, enc),
            EntryAt::Include { n } => Col::Include(*n),
        };
        fields.push((snake(&fe.field), col, some));
    }

    // The parts of the index key up to the last one used, in order.
    let last_key = fields
        .iter()
        .filter_map(|(_, c, _)| match c {
            Col::Key(n, _) => Some(*n),
            _ => None,
        })
        .max();
    let mut key_reads = Vec::new();
    if let Some(last) = last_key {
        for n in 0..=last {
            let name = ix
                .fields
                .get(n)
                .ok_or_else(|| CodegenError(format!("`{table}.{index}` hat kein Feld {n}")))?;
            let field = t
                .fields
                .iter()
                .find(|f| f.name == *name)
                .ok_or_else(|| CodegenError(format!("unbekanntes Feld `{table}.{name}`")))?;
            let used = fields
                .iter()
                .any(|(_, c, _)| matches!(c, Col::Key(m, _) if *m == n));
            let var = ident(&format!("k{n}"));
            let read = match &field.ty {
                Type::Bool => quote!(k.bool()?),
                Type::I64 | Type::Timestamp => quote!(k.i64()?),
                Type::U64 | Type::Id(_) => quote!(k.u64()?),
                Type::Enum(e) => {
                    let count = schema
                        .enums
                        .iter()
                        .find(|x| x.name == *e)
                        .map(|x| x.variants.len())
                        .ok_or_else(|| CodegenError(format!("unbekanntes Enum `{e}`")))?;
                    let count = Literal::usize_unsuffixed(count);
                    quote!(k.enum_variant(#count)?)
                }
                Type::Str(_) => quote!(k.skip_str()?),
                Type::Opt(_) => {
                    return Err(CodegenError(format!(
                        "optionales Feld `{table}.{name}` im Index"
                    )));
                }
            };
            key_reads.push(if used {
                quote!(let #var = #read;)
            } else {
                quote!(#read;)
            });
        }
    }
    let k = if key_reads.is_empty() {
        quote!()
    } else {
        quote!(let mut k = mesa_runtime::KeyReader::new(key);)
    };
    let uses_key = !key_reads.is_empty();
    let uses_id = fields.iter().any(|(_, c, _)| matches!(c, Col::RowKey));
    let uses_inc = fields.iter().any(|(_, c, _)| matches!(c, Col::Include(_)));

    // The typed function.
    let inits = fields.iter().map(|(f, c, some)| {
        let v = match c {
            Col::RowKey => quote!(id),
            Col::Key(n, enc) => {
                let var = ident(&format!("k{n}"));
                match enc {
                    KeyEnc::Enum(e) => {
                        let def = schema.enums.iter().find(|x| x.name == *e);
                        let name = camel(e);
                        let arms = def.into_iter().flat_map(|d| d.variants.iter()).enumerate().map(
                            |(i, v)| {
                                let i = Literal::u8_unsuffixed(i as u8);
                                let v = camel(v);
                                quote!(#i => #name::#v)
                            },
                        );
                        quote!(match #var { #(#arms,)* _ => return Err(RtError::Corrupt(String::from(#bad))) })
                    }
                    _ => quote!(#var),
                }
            }
            Col::Include(n) => {
                let n = proc_macro2::Literal::usize_unsuffixed(*n);
                quote!(inc.#n)
            }
        };
        let v = if *some { quote!(Some(#v)) } else { v };
        field_init(f, v)
    });
    let typed_inc = if uses_inc {
        quote!(let inc = #read(inc).ok_or_else(|| RtError::Corrupt(String::from(#bad)))?;)
    } else {
        quote!()
    };
    let (tid, tkey, tinc) = (
        used(uses_id, "id"),
        used(uses_key, "key"),
        used(uses_inc, "inc"),
    );
    let name = snake(&q.name);
    let doc = op_doc(q, &q.origin, &q.name);
    let typed_body = quote! {
        mesa_runtime::prefix_scan_entries(
            txn,
            &db.#ixf,
            &#prefix,
            #limit,
            |#tid, #tkey, #tinc| {
                #k
                #(#key_reads)*
                #typed_inc
                Ok(#rec { #(#inits),* })
            },
        )
    };
    let a = used(uses(&typed_body, "a"), "a");
    let typed = quote! {
        #doc
        pub fn #name(txn: &RoTxn, db: &Dbs, #a: &#args) -> Result<Rows<#rec>, RtError> {
            #typed_body
        }
    };

    // The byte copy: neighbouring `include` fields in one piece.
    let mut parts = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    let flush = |run: &mut Option<(usize, usize)>, parts: &mut Vec<TokenStream>| {
        if let Some((from, to)) = run.take() {
            let (from, to) = (
                Literal::usize_unsuffixed(from),
                Literal::usize_unsuffixed(to),
            );
            parts.push(quote!(out.extend_from_slice(&inc[at[#from]..at[#to]]);));
        }
    };
    for (_, c, some) in &fields {
        if let (Col::Include(n), false) = (c, some) {
            match &mut run {
                Some((_, to)) if *to == *n => *to = n + 1,
                _ => {
                    flush(&mut run, &mut parts);
                    run = Some((*n, n + 1));
                }
            }
            continue;
        }
        flush(&mut run, &mut parts);
        if *some {
            parts.push(quote!(out.push(1);));
        }
        parts.push(match c {
            Col::RowKey => quote!(wire::put_u64(out, id);),
            Col::Key(n, enc) => {
                let var = ident(&format!("k{n}"));
                match enc {
                    KeyEnc::Bool => quote!(wire::put_bool(out, #var);),
                    KeyEnc::I64 | KeyEnc::Timestamp => quote!(wire::put_i64(out, #var);),
                    KeyEnc::U64 | KeyEnc::Id(_) => quote!(wire::put_u64(out, #var);),
                    KeyEnc::Enum(_) => quote!(wire::put_u32(out, u32::from(#var));),
                    KeyEnc::Str => {
                        return Err(CodegenError(format!(
                            "`{}`: `str` aus dem Indexschlüssel",
                            q.name
                        )));
                    }
                }
            }
            Col::Include(n) => {
                let (from, to) = (
                    Literal::usize_unsuffixed(*n),
                    Literal::usize_unsuffixed(n + 1),
                );
                quote!(out.extend_from_slice(&inc[at[#from]..at[#to]]);)
            }
        });
    }
    flush(&mut run, &mut parts);
    let into_check = if uses_inc {
        quote!(let at = #check(inc).ok_or_else(|| RtError::Corrupt(String::from(#bad)))?;)
    } else {
        quote!()
    };
    let into_name = ident(&format!("{}_into", snake(&q.name)));
    let into_doc = super::doc(&format!(
        "`{}` as bytes: the record fields are copied from the index entries\n\
         (ADR 0020). The result is the same as [`{}`], encoded.",
        q.name,
        snake(&q.name)
    ));
    let into_body = quote! {
        let truncated = mesa_runtime::prefix_scan_entries_into(
            txn,
            &db.#ixf,
            &#prefix,
            #limit,
            out,
            |#tid, #tkey, #tinc, out| {
                #k
                #(#key_reads)*
                #into_check
                if let Some(out) = out {
                    #(#parts)*
                }
                Ok(())
            },
        )?;
        Ok(service::truncated_flag(truncated))
    };
    let a = used(uses(&into_body, "a"), "a");
    let into = quote! {
        #into_doc
        pub fn #into_name(
            txn: &RoTxn,
            db: &Dbs,
            #a: &#args,
            out: &mut Vec<u8>,
        ) -> Result<u16, RtError> {
            #into_body
        }
    };
    Ok((typed, Some(into)))
}
