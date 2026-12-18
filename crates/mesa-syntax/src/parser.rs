//! Hand-written recursive descent parser. Follows `spec/grammar.ebnf`
//! production by production. Stops at the first syntax error.

use crate::ast::*;
use crate::diag::{Diagnostic, codes};
use crate::lexer::{Kw, Tok, Token, lex};
use crate::span::{FileId, Ident, Span};

type PResult<T> = Result<T, Diagnostic>;

const GRAMMAR_HINT: &str = "die erlaubte Schreibweise steht in spec/grammar.ebnf";

/// Parses one source file.
pub fn parse(file: FileId, src: &str) -> PResult<File> {
    let toks = lex(file, src)?;
    let mut p = Parser { toks, pos: 0 };
    p.file()
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

impl Parser {
    // ----- token helpers ---------------------------------------------------

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    /// Span of the most recently consumed token.
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn at(&self, tok: &Tok) -> bool {
        self.peek() == tok
    }

    fn at_kw(&self, kw: Kw) -> bool {
        *self.peek() == Tok::Kw(kw)
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        if self.at(tok) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn unexpected(&self, expected: &str) -> Diagnostic {
        Diagnostic::new(
            codes::UNEXPECTED_TOKEN,
            format!("erwartet {expected}, gefunden {}", self.peek()),
            self.span(),
            format!("hier wird {expected} erwartet"),
            GRAMMAR_HINT,
        )
    }

    fn expect(&mut self, tok: Tok) -> PResult<Span> {
        if self.at(&tok) {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(&tok.to_string()))
        }
    }

    fn expect_kw(&mut self, kw: Kw) -> PResult<Span> {
        self.expect(Tok::Kw(kw))
    }

    fn ident(&mut self, what: &str) -> PResult<Ident> {
        match self.peek().clone() {
            Tok::Ident(name) => {
                let span = self.bump().span;
                Ok(Ident { name, span })
            }
            Tok::Kw(Kw::Ctx) => Err(Diagnostic::new(
                codes::RESERVED_WORD,
                "`ctx` ist reserviert und kann kein Name sein",
                self.span(),
                format!("hier wird {what} erwartet"),
                "`ctx` ist für den Sitzungskontext vorgesehen; wähle einen anderen Namen",
            )),
            Tok::Kw(kw) => Err(Diagnostic::new(
                codes::RESERVED_WORD,
                format!("das Schlüsselwort `{}` kann kein Name sein", kw.as_str()),
                self.span(),
                format!("hier wird {what} erwartet"),
                "wähle einen anderen Namen; die Schlüsselwörter stehen in spec/grammar.ebnf",
            )),
            _ => Err(self.unexpected(what)),
        }
    }

    /// Parses `item { "," item } [","]` until `close`, consuming `close`.
    fn comma_list<T>(
        &mut self,
        close: Tok,
        mut item: impl FnMut(&mut Self) -> PResult<T>,
    ) -> PResult<Vec<T>> {
        let mut out = Vec::new();
        while !self.at(&close) {
            out.push(item(self)?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(close)?;
        Ok(out)
    }

    // ----- items -----------------------------------------------------------

    fn file(&mut self) -> PResult<File> {
        let mut items = Vec::new();
        loop {
            let item = match self.peek() {
                Tok::Eof => break,
                Tok::Kw(Kw::Enum) => Item::Enum(self.enum_decl()?),
                Tok::Kw(Kw::Table) => Item::Table(self.table_decl()?),
                Tok::Kw(Kw::Record) => Item::Record(self.record_decl()?),
                Tok::Kw(Kw::Query) => Item::Query(Box::new(self.query_decl()?)),
                Tok::Kw(Kw::Txn) => Item::Txn(Box::new(self.txn_decl()?)),
                _ => {
                    return Err(self.unexpected("`enum`, `table`, `record`, `query` oder `txn`"));
                }
            };
            items.push(item);
        }
        Ok(File { items })
    }

    fn enum_decl(&mut self) -> PResult<EnumDecl> {
        let start = self.expect_kw(Kw::Enum)?;
        let name = self.ident("ein Enum-Name")?;
        self.expect(Tok::LBrace)?;
        let first = self.ident("eine Variante")?;
        let mut variants = vec![first];
        if self.eat(&Tok::Comma) {
            variants.extend(self.comma_list(Tok::RBrace, |p| p.ident("eine Variante"))?);
        } else {
            self.expect(Tok::RBrace)?;
        }
        Ok(EnumDecl {
            name,
            variants,
            span: start.to(self.prev_span()),
        })
    }

    fn table_decl(&mut self) -> PResult<TableDecl> {
        let start = self.expect_kw(Kw::Table)?;
        let name = self.ident("ein Tabellenname")?;
        self.expect(Tok::LBrace)?;
        let mut fields = Vec::new();
        let mut indexes = Vec::new();
        while !self.eat(&Tok::RBrace) {
            if self.at_kw(Kw::Index) {
                indexes.push(self.index_decl()?);
            } else {
                fields.push(self.field_decl()?);
            }
        }
        Ok(TableDecl {
            name,
            fields,
            indexes,
            span: start.to(self.prev_span()),
        })
    }

    fn field_decl(&mut self) -> PResult<FieldDecl> {
        let name = self.ident("ein Feldname, `index` oder `}`")?;
        self.expect(Tok::Colon)?;
        let ty = self.type_expr()?;
        let attr = match self.peek() {
            Tok::Kw(Kw::Key) => Some(FieldAttr::Key(self.bump().span)),
            Tok::Kw(Kw::Ref) => {
                let start = self.bump().span;
                let table = self.ident("ein Tabellenname")?;
                self.expect(Tok::Dot)?;
                let field = self.ident("ein Feldname")?;
                Some(FieldAttr::Ref {
                    table,
                    field,
                    span: start.to(self.prev_span()),
                })
            }
            _ => None,
        };
        Ok(FieldDecl {
            span: name.span.to(self.prev_span()),
            name,
            ty,
            attr,
        })
    }

    fn index_decl(&mut self) -> PResult<IndexDecl> {
        let start = self.expect_kw(Kw::Index)?;
        let name = self.ident("ein Indexname")?;
        self.expect(Tok::LParen)?;
        let first = self.ident("ein Feldname")?;
        let mut fields = vec![first];
        if self.eat(&Tok::Comma) {
            fields.extend(self.comma_list(Tok::RParen, |p| p.ident("ein Feldname"))?);
        } else {
            self.expect(Tok::RParen)?;
        }
        let unique = self.eat(&Tok::Kw(Kw::Unique));
        // `include` is a word only here, followed by `(`; elsewhere it is
        // an ordinary name (ADR 0020).
        let mut include = Vec::new();
        if matches!(self.peek(), Tok::Ident(w) if w == "include") && *self.peek_at(1) == Tok::LParen
        {
            self.bump();
            self.bump();
            include.push(self.ident("ein Feldname")?);
            if self.eat(&Tok::Comma) {
                include.extend(self.comma_list(Tok::RParen, |p| p.ident("ein Feldname"))?);
            } else {
                self.expect(Tok::RParen)?;
            }
        }
        Ok(IndexDecl {
            name,
            fields,
            unique,
            include,
            span: start.to(self.prev_span()),
        })
    }

    fn record_decl(&mut self) -> PResult<RecordDecl> {
        let start = self.expect_kw(Kw::Record)?;
        let name = self.ident("ein Record-Name")?;
        self.expect(Tok::LBrace)?;
        let mut fields = Vec::new();
        while !self.eat(&Tok::RBrace) {
            let name = self.ident("ein Feldname oder `}`")?;
            self.expect(Tok::Colon)?;
            let ty = self.type_expr()?;
            fields.push(RecordField { name, ty });
        }
        Ok(RecordDecl {
            name,
            fields,
            span: start.to(self.prev_span()),
        })
    }

    fn type_expr(&mut self) -> PResult<TypeExpr> {
        let name = self.ident("ein Typ")?;
        let mut ty = if name.name == "str" {
            self.expect(Tok::LBracket)?;
            self.expect(Tok::DotDot)?;
            let max = match self.peek() {
                Tok::Int(v) => *v,
                _ => return Err(self.unexpected("die Längengrenze als Zahl")),
            };
            self.bump();
            self.expect(Tok::RBracket)?;
            TypeExpr {
                kind: TypeKind::Str { max },
                span: name.span.to(self.prev_span()),
            }
        } else if self.eat(&Tok::Lt) {
            let arg = self.type_expr()?;
            self.expect(Tok::Gt)?;
            TypeExpr {
                span: name.span.to(self.prev_span()),
                kind: TypeKind::Generic {
                    name,
                    arg: Box::new(arg),
                },
            }
        } else {
            TypeExpr {
                span: name.span,
                kind: TypeKind::Named(name),
            }
        };
        if self.eat(&Tok::Question) {
            ty = TypeExpr {
                span: ty.span.to(self.prev_span()),
                kind: TypeKind::Optional(Box::new(ty)),
            };
        }
        Ok(ty)
    }

    fn params(&mut self) -> PResult<Vec<Param>> {
        self.expect(Tok::LParen)?;
        self.comma_list(Tok::RParen, |p| {
            let name = p.ident("ein Parametername")?;
            p.expect(Tok::Colon)?;
            let ty = p.type_expr()?;
            Ok(Param { name, ty })
        })
    }

    // ----- queries ---------------------------------------------------------

    fn query_decl(&mut self) -> PResult<QueryDecl> {
        let start = self.expect_kw(Kw::Query)?;
        let name = self.ident("ein Abfragename")?;
        let params = self.params()?;
        self.expect(Tok::Arrow)?;
        let ret = self.type_expr()?;
        self.expect(Tok::LBrace)?;
        let access = self.call()?;

        let mut filter = None;
        let mut map = None;
        let mut limit = None;
        // Position of the last stage seen: 1 filter, 2 map, 3 limit.
        let mut last = 0;
        while self.eat(&Tok::Pipe) {
            let stage_span = self.span();
            let (rank, word) = match self.peek() {
                Tok::Kw(Kw::Filter) => (1, "filter"),
                Tok::Kw(Kw::Map) => (2, "map"),
                Tok::Kw(Kw::Limit) => (3, "limit"),
                _ => return Err(self.unexpected("`filter`, `map` oder `limit`")),
            };
            if rank <= last {
                let what = if rank == last {
                    format!("`{word}` kommt doppelt vor")
                } else {
                    format!("`{word}` steht an falscher Stelle")
                };
                return Err(Diagnostic::new(
                    codes::PIPELINE_ORDER,
                    what,
                    stage_span,
                    "hier",
                    "die Reihenfolge ist `<Zugriff> |> filter |> map |> limit`, jeder Teil höchstens einmal",
                ));
            }
            last = rank;
            self.bump();
            match rank {
                1 => filter = Some(self.cond()?),
                2 => {
                    self.expect(Tok::LBrace)?;
                    let fields = self.comma_list(Tok::RBrace, |p| p.ident("ein Feldname"))?;
                    map = Some(MapStage {
                        fields,
                        span: stage_span.to(self.prev_span()),
                    });
                }
                _ => {
                    let value = match self.peek() {
                        Tok::Int(v) => *v,
                        _ => return Err(self.unexpected("eine Zahl")),
                    };
                    self.bump();
                    limit = Some(Limit {
                        value,
                        span: stage_span.to(self.prev_span()),
                    });
                }
            }
        }
        if !self.at(&Tok::RBrace) {
            return Err(self.unexpected("`|>` oder `}`"));
        }
        self.bump();
        Ok(QueryDecl {
            name,
            params,
            ret,
            access,
            filter,
            map,
            limit,
            span: start.to(self.prev_span()),
        })
    }

    /// `<table> "." <method> ...` with the shape of the method.
    fn call(&mut self) -> PResult<Call> {
        let table = self.ident("ein Tabellenname")?;
        self.expect(Tok::Dot)?;
        let method_span = self.span();
        let (kind, args) = match self.peek().clone() {
            Tok::Kw(Kw::Get) => {
                self.bump();
                (CallKind::Get, self.args()?)
            }
            Tok::Kw(Kw::Delete) => {
                self.bump();
                (CallKind::Delete, self.args()?)
            }
            Tok::Kw(Kw::Update) => {
                self.bump();
                let args = self.args()?;
                (CallKind::Update(self.assigns()?), args)
            }
            Tok::Kw(Kw::Insert) => {
                self.bump();
                (CallKind::Insert(self.assigns()?), Vec::new())
            }
            Tok::Ident(_) => {
                let name = self.ident("ein Indexname")?;
                (CallKind::Index(name), self.args()?)
            }
            _ => {
                return Err(
                    self.unexpected("`get`, `insert`, `update`, `delete` oder ein Indexname")
                );
            }
        };
        Ok(Call {
            span: table.span.to(self.prev_span()),
            table,
            kind,
            method_span,
            args,
        })
    }

    fn args(&mut self) -> PResult<Vec<Arg>> {
        self.expect(Tok::LParen)?;
        self.comma_list(Tok::RParen, |p| {
            let start = p.span();
            let name = if matches!(p.peek(), Tok::Ident(_)) && *p.peek_at(1) == Tok::Eq {
                let name = p.ident("ein Feldname")?;
                p.bump();
                Some(name)
            } else {
                None
            };
            let value = p.expr()?;
            Ok(Arg {
                name,
                span: start.to(p.prev_span()),
                value,
            })
        })
    }

    fn assigns(&mut self) -> PResult<Assigns> {
        let start = self.expect(Tok::LBrace)?;
        let items = self.comma_list(Tok::RBrace, |p| {
            let field = p.ident("ein Feldname")?;
            let value = if p.eat(&Tok::Colon) {
                p.expr()?
            } else {
                Expr {
                    kind: ExprKind::Name(field.name.clone()),
                    span: field.span,
                }
            };
            Ok(Assign { field, value })
        })?;
        Ok(Assigns {
            items,
            span: start.to(self.prev_span()),
        })
    }

    // ----- conditions and expressions --------------------------------------

    fn cond(&mut self) -> PResult<Cond> {
        let mut lhs = self.cond_and()?;
        while self.eat(&Tok::Kw(Kw::Or)) {
            let rhs = self.cond_and()?;
            lhs = Cond::Or(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn cond_and(&mut self) -> PResult<Cond> {
        let mut lhs = self.cond_unary()?;
        while self.eat(&Tok::Kw(Kw::And)) {
            let rhs = self.cond_unary()?;
            lhs = Cond::And(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn cond_unary(&mut self) -> PResult<Cond> {
        let start = self.span();
        match self.peek() {
            Tok::Kw(Kw::Not) => {
                self.bump();
                let inner = self.cond_unary()?;
                let span = start.to(inner.span());
                Ok(Cond::Not(Box::new(inner), span))
            }
            Tok::LParen => {
                self.bump();
                let inner = self.cond()?;
                self.expect(Tok::RParen)?;
                Ok(inner)
            }
            Tok::Kw(Kw::Exists) => {
                self.bump();
                self.expect(Tok::LParen)?;
                let call = self.call()?;
                self.expect(Tok::RParen)?;
                Ok(Cond::Exists {
                    call,
                    span: start.to(self.prev_span()),
                })
            }
            _ => {
                let lhs = self.expr()?;
                let op = match self.peek() {
                    Tok::EqEq => CmpOp::Eq,
                    Tok::Ne => CmpOp::Ne,
                    Tok::Lt => CmpOp::Lt,
                    Tok::Le => CmpOp::Le,
                    Tok::Gt => CmpOp::Gt,
                    Tok::Ge => CmpOp::Ge,
                    _ => {
                        return Err(
                            self.unexpected("ein Vergleich (`==`, `!=`, `<`, `<=`, `>`, `>=`)")
                        );
                    }
                };
                self.bump();
                let rhs = self.expr()?;
                Ok(Cond::Cmp {
                    span: lhs.span.to(rhs.span),
                    lhs,
                    op,
                    rhs,
                })
            }
        }
    }

    fn expr(&mut self) -> PResult<Expr> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Int(v) => {
                self.bump();
                ExprKind::Int(i128::from(v))
            }
            Tok::Minus => {
                self.bump();
                match self.peek() {
                    Tok::Int(v) => {
                        let v = -i128::from(*v);
                        self.bump();
                        ExprKind::Int(v)
                    }
                    _ => return Err(self.unexpected("eine Zahl")),
                }
            }
            Tok::Str(s) => {
                self.bump();
                ExprKind::Str(s)
            }
            Tok::Kw(Kw::True) => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::Kw(Kw::False) => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Kw(Kw::Auto) => {
                self.bump();
                ExprKind::Auto
            }
            Tok::Kw(Kw::Now) => {
                self.bump();
                self.expect(Tok::LParen)?;
                self.expect(Tok::RParen)?;
                ExprKind::Now
            }
            Tok::Ident(_) | Tok::Kw(Kw::Ctx) => {
                let base = self.ident("ein Name")?;
                if self.eat(&Tok::Dot) {
                    let field = self.ident("ein Feldname")?;
                    ExprKind::Field { base, field }
                } else {
                    ExprKind::Name(base.name)
                }
            }
            _ => return Err(self.unexpected("ein Wert")),
        };
        Ok(Expr {
            kind,
            span: start.to(self.prev_span()),
        })
    }

    // ----- transactions ----------------------------------------------------

    fn txn_decl(&mut self) -> PResult<TxnDecl> {
        let start = self.expect_kw(Kw::Txn)?;
        let name = self.ident("ein Transaktionsname")?;
        let params = self.params()?;
        let ret = if self.eat(&Tok::Arrow) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.expect(Tok::LBrace)?;
        let mut body = Vec::new();
        while !self.eat(&Tok::RBrace) {
            let stmt = self.stmt()?;
            let is_return = matches!(stmt.kind, StmtKind::Return(_));
            body.push(stmt);
            if is_return && !self.at(&Tok::RBrace) {
                return Err(Diagnostic::new(
                    codes::RETURN_NOT_LAST,
                    "`return` muss die letzte Anweisung sein",
                    self.span(),
                    "nach `return` folgt noch etwas",
                    "schreibe `return` ans Ende der Transaktion",
                ));
            }
        }
        Ok(TxnDecl {
            name,
            params,
            ret,
            body,
            span: start.to(self.prev_span()),
        })
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        let kind = match self.peek() {
            Tok::Kw(Kw::Let) => {
                self.bump();
                let name = self.ident("ein Variablenname")?;
                self.expect(Tok::Eq)?;
                let call = self.call()?;
                let else_abort = if self.eat(&Tok::Kw(Kw::Else)) {
                    Some(self.abort()?)
                } else {
                    None
                };
                StmtKind::Let {
                    name,
                    call,
                    else_abort,
                }
            }
            Tok::Kw(Kw::If) => {
                self.bump();
                let cond = self.cond()?;
                self.expect(Tok::LBrace)?;
                let abort = self.abort()?;
                self.expect(Tok::RBrace)?;
                StmtKind::If { cond, abort }
            }
            Tok::Kw(Kw::Return) => {
                self.bump();
                StmtKind::Return(self.expr()?)
            }
            Tok::Ident(_) => StmtKind::Exec(self.call()?),
            _ => {
                return Err(self.unexpected(
                    "eine Anweisung (`let`, `if`, `return`, `update`, `delete`) oder `}`",
                ));
            }
        };
        Ok(Stmt {
            kind,
            span: start.to(self.prev_span()),
        })
    }

    fn abort(&mut self) -> PResult<Abort> {
        let start = self.expect_kw(Kw::Abort)?;
        // A name follows unless the next token starts the next statement
        // (`table.method`), which happens when the name is missing.
        let name = if matches!(self.peek(), Tok::Ident(_)) && *self.peek_at(1) != Tok::Dot {
            Some(self.ident("ein Abbruchname")?)
        } else {
            None
        };
        Ok(Abort {
            name,
            span: start.to(self.prev_span()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(src: &str) -> File {
        match parse(0, src) {
            Ok(f) => f,
            Err(d) => panic!("{}: {}", d.code, d.message),
        }
    }

    fn parse_err(src: &str) -> Diagnostic {
        parse(0, src).expect_err("expected a syntax error")
    }

    #[test]
    fn todo_example_parses() {
        let src = include_str!("../../../examples/todo/todo.mesa");
        let file = parse_ok(src);
        assert_eq!(file.items.len(), 16);
    }

    #[test]
    fn shorthand_assign_becomes_name() {
        let f = parse_ok("txn t(x: bool) { a.update(x) { done } }");
        let Item::Txn(t) = &f.items[0] else { panic!() };
        let StmtKind::Exec(call) = &t.body[0].kind else {
            panic!()
        };
        let CallKind::Update(assigns) = &call.kind else {
            panic!()
        };
        assert_eq!(assigns.items[0].value.kind, ExprKind::Name("done".into()));
    }

    #[test]
    fn condition_precedence() {
        let f = parse_ok("query q() -> Seq<R> { t.i() |> filter not a == 1 and b == 2 or c == 3 }");
        let Item::Query(q) = &f.items[0] else {
            panic!()
        };
        let Some(Cond::Or(lhs, _)) = &q.filter else {
            panic!()
        };
        let Cond::And(not, _) = lhs.as_ref() else {
            panic!()
        };
        assert!(matches!(not.as_ref(), Cond::Not(..)));
    }

    #[test]
    fn abort_without_name_before_next_statement() {
        let f = parse_ok("txn t(x: Id<a>) { let _ = a.get(x) else abort\n a.delete(x) }");
        let Item::Txn(t) = &f.items[0] else { panic!() };
        let StmtKind::Let { else_abort, .. } = &t.body[0].kind else {
            panic!()
        };
        assert_eq!(else_abort.as_ref().unwrap().name, None);
        assert_eq!(t.body.len(), 2);
    }

    #[test]
    fn negative_literal() {
        let f = parse_ok("query q(x: i64) -> Seq<R> { t.i() |> filter a > -5 }");
        let Item::Query(q) = &f.items[0] else {
            panic!()
        };
        let Some(Cond::Cmp { rhs, .. }) = &q.filter else {
            panic!()
        };
        assert_eq!(rhs.kind, ExprKind::Int(-5));
    }

    #[test]
    fn syntax_errors() {
        assert_eq!(parse_err("table").code, codes::UNEXPECTED_TOKEN);
        assert_eq!(parse_err("table ctx {}").code, codes::RESERVED_WORD);
        assert_eq!(parse_err("table let {}").code, codes::RESERVED_WORD);
        assert_eq!(
            parse_err("query q() -> Seq<R> { t.i() |> limit 1 |> map { a } }").code,
            codes::PIPELINE_ORDER
        );
        assert_eq!(
            parse_err("query q() -> Seq<R> { t.i() |> limit 1 |> limit 2 }").code,
            codes::PIPELINE_ORDER
        );
        assert_eq!(
            parse_err("txn t() -> u64 { return 1 a.delete(1) }").code,
            codes::RETURN_NOT_LAST
        );
        assert_eq!(
            parse_err("table t { a: str }").code,
            codes::UNEXPECTED_TOKEN
        );
    }
}
