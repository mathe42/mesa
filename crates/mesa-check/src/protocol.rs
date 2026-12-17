//! Protocol rules (`M24xx`): method IDs and abort codes are hashes, so two
//! names can collide. A collision stops the build; there is no silent way
//! out (ADR 0014).

use std::collections::HashMap;

use mesa_ir::lir;
use mesa_proto::ids::{abort_code, method_id};
use mesa_syntax::Diagnostic;
use mesa_syntax::ast::{Item, StmtKind};
use mesa_syntax::diag::codes;
use mesa_syntax::span::Ident;

use crate::Program;

/// Checks that every operation has its own method ID and every abort of a
/// transaction its own code. `module` is the lowering of `program`.
pub(crate) fn check(program: &Program, module: &lir::Module, diags: &mut Vec<Diagnostic>) {
    let names: Vec<&Ident> = program
        .items()
        .filter_map(|item| match item {
            Item::Query(q) => Some(&q.name),
            Item::Txn(t) => Some(&t.name),
            _ => None,
        })
        .collect();
    let mut seen: HashMap<u32, &Ident> = HashMap::new();
    for (name, op) in names.iter().zip(&module.ops) {
        let id = method_id(&lir::signature(&module.schema, op));
        match seen.get(&id) {
            Some(first) => diags.push(
                Diagnostic::new(
                    codes::METHOD_ID_COLLISION,
                    format!(
                        "`{}` und `{}` haben dieselbe Methoden-ID {id:#010x}",
                        first.name, name.name
                    ),
                    name.span,
                    "zweite Operation mit dieser Methoden-ID",
                    "eine umbenennen: die Methoden-ID ist ein Hash der Signatur, \
                     ein anderer Name ergibt eine andere ID",
                )
                .with_secondary(first.span, "erste Operation mit dieser Methoden-ID"),
            ),
            None => {
                seen.insert(id, name);
            }
        }
    }

    for item in program.items() {
        let Item::Txn(t) = item else { continue };
        // Built-in codes are 1 to 3, user codes have bit 31 set: only
        // user aborts can collide, and only with each other.
        let mut seen: HashMap<u32, &Ident> = HashMap::new();
        for stmt in &t.body {
            let abort = match &stmt.kind {
                StmtKind::Let {
                    else_abort: Some(a),
                    ..
                } => a,
                StmtKind::If { abort, .. } => abort,
                _ => continue,
            };
            let Some(name) = &abort.name else { continue };
            let code = abort_code(&name.name);
            match seen.get(&code) {
                Some(first) if first.name != name.name => diags.push(
                    Diagnostic::new(
                        codes::ABORT_CODE_COLLISION,
                        format!(
                            "`{}` und `{}` haben in `{}` denselben Abbruchcode {code:#010x}",
                            first.name, name.name, t.name.name
                        ),
                        name.span,
                        "zweiter Abbruch mit diesem Code",
                        "eine umbenennen: der Abbruchcode ist ein Hash des Namens, \
                         ein anderer Name ergibt einen anderen Code",
                    )
                    .with_secondary(first.span, "erster Abbruch mit diesem Code"),
                ),
                Some(_) => {}
                None => {
                    seen.insert(code, name);
                }
            }
        }
    }
}
