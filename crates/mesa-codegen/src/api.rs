//! `api.json` from the L-IR (`spec/protocol.md`, section 6).

use mesa_ir::lir::{self, Op, RetKind};
use mesa_proto::api::{API_VERSION, Api, Code, Enum, Field, Kind, Method, Record, Returns, Type};
use mesa_proto::frame::{ErrorCode, VERSION};
use mesa_proto::ids;

/// The API of a project.
pub fn api(module: &lir::Module) -> Api {
    let schema = &module.schema;
    let digest = mesa_ir::digest::schema_digest(schema);
    Api {
        api_version: API_VERSION,
        protocol_version: VERSION,
        project: module.project.clone(),
        schema_digest: digest.iter().map(|b| format!("{b:02x}")).collect(),
        tables: schema.tables.iter().map(|t| t.name.clone()).collect(),
        enums: schema
            .enums
            .iter()
            .map(|e| Enum {
                name: e.name.clone(),
                variants: e.variants.clone(),
            })
            .collect(),
        records: schema
            .records
            .iter()
            .map(|r| Record {
                name: r.name.clone(),
                fields: r
                    .fields
                    .iter()
                    .map(|f| Field {
                        name: f.name.clone(),
                        ty: ty(&f.ty),
                    })
                    .collect(),
            })
            .collect(),
        methods: module.ops.iter().map(|op| method(schema, op)).collect(),
        errors: ErrorCode::ALL
            .iter()
            .map(|e| Code {
                name: e.name().to_string(),
                code: *e as u32,
            })
            .collect(),
    }
}

fn method(schema: &lir::Schema, op: &Op) -> Method {
    let signature = lir::signature(schema, op);
    let params = |ps: &[lir::Param]| {
        ps.iter()
            .map(|p| Field {
                name: p.name.clone(),
                ty: ty(&p.ty),
            })
            .collect()
    };
    let (kind, params, returns, aborts) = match op {
        Op::Query(q) => {
            let returns = match q.returns.kind {
                RetKind::Option => Returns::Option(q.returns.record.clone()),
                RetKind::Seq => Returns::Seq(q.returns.record.clone()),
            };
            (Kind::Query, params(&q.params), returns, Vec::new())
        }
        Op::Txn(t) => {
            let returns = t
                .returns
                .as_ref()
                .map_or(Returns::Unit, |r| Returns::Value(ty(r)));
            let mut aborts: Vec<Code> = t
                .aborts
                .iter()
                .map(|a| Code {
                    name: a.clone(),
                    code: ids::abort_code(a),
                })
                .collect();
            for &(name, code) in ids::BUILTIN_ABORTS {
                if !t.aborts.iter().any(|a| a == name) {
                    aborts.push(Code {
                        name: name.to_string(),
                        code,
                    });
                }
            }
            (Kind::Txn, params(&t.params), returns, aborts)
        }
    };
    Method {
        name: op.name().to_string(),
        kind,
        id: ids::method_id(&signature),
        signature,
        params,
        returns,
        aborts,
    }
}

fn ty(t: &lir::Type) -> Type {
    match t {
        lir::Type::Bool => Type::Bool,
        lir::Type::I64 => Type::I64,
        lir::Type::U64 => Type::U64,
        lir::Type::Timestamp => Type::Timestamp,
        lir::Type::Str(n) => Type::Str(*n),
        lir::Type::Enum(e) => Type::Enum(e.clone()),
        lir::Type::Id(t) => Type::Id(t.clone()),
        lir::Type::Opt(inner) => Type::Opt(Box::new(ty(inner))),
    }
}
