//! The one AST walk the tools share.
//!
//! Code actions and semantic tokens both need to visit every expression in a
//! module — the first to find the thing under the cursor, the second to find
//! the unit literals. Doing that with one recursive walk keeps them from
//! disagreeing about which node is where, which is the same reason the
//! occurrence walk exists for names.
//!
//! The walk is total over [`ExprKind`]: every child expression is visited,
//! including `do` statements, block statements, match guards, index slices and
//! string interpolations.

use aevia_syntax::ast::BlockStmt;
use aevia_syntax::ast::Decl;
use aevia_syntax::ast::DeclKind;
use aevia_syntax::ast::DoStmt;
use aevia_syntax::ast::Expr;
use aevia_syntax::ast::ExprKind;
use aevia_syntax::ast::Module;
use aevia_syntax::ast::SliceAst;
use aevia_syntax::ast::StrPiece;

/// Visits every expression reachable from `declaration`, outermost first.
pub fn declaration_exprs<'a>(
    declaration: &'a Decl,
    visit: &mut impl FnMut(&'a Expr),
) {
    match &declaration.kind {
        | DeclKind::Fn { body, .. } | DeclKind::Test { body, .. } => expression(body, visit),
        | DeclKind::Let { value, .. } => expression(value, visit),
        | DeclKind::Instance { methods, .. } => {
            for method in methods {
                expression(&method.body, visit);
            }
        },
        | DeclKind::Import { .. }
        | DeclKind::Dimension { .. }
        | DeclKind::Unit { .. }
        | DeclKind::Type { .. }
        | DeclKind::Class { .. }
        | DeclKind::Derive { .. } => {},
    }
}

/// Visits every expression in `module`, in source order.
pub fn module_exprs<'a>(
    module: &'a Module,
    mut visit: impl FnMut(&'a Expr),
) {
    for declaration in &module.decls {
        declaration_exprs(declaration, &mut visit);
    }
}

/// Visits `expr` and every expression inside it, outermost first.
#[allow(
    clippy::too_many_lines,
    reason = "expression walker covers all AST expression variants uniformly"
)]
pub fn expression<'a>(
    expr: &'a Expr,
    visit: &mut impl FnMut(&'a Expr),
) {
    visit(expr);
    match &expr.kind {
        | ExprKind::UnitLit
        | ExprKind::Error
        | ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Quantity { .. }
        | ExprKind::Var(_)
        | ExprKind::QName(_)
        | ExprKind::Placeholder => {},
        | ExprKind::Str(pieces) => {
            for piece in pieces {
                if let StrPiece::Expr(inner) = piece {
                    expression(inner, visit);
                }
            }
        },
        | ExprKind::Binary { left, right, .. }
        | ExprKind::LetIn {
            value: left,
            body: right,
            ..
        } => {
            expression(left, visit);
            expression(right, visit);
        },
        | ExprKind::Call { callee, args } => {
            expression(callee, visit);
            for argument in args {
                expression(argument, visit);
            }
        },
        | ExprKind::Assuming { condition, body } => {
            expression(condition, visit);
            expression(body, visit);
        },
        | ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expression(cond, visit);
            expression(then_branch, visit);
            expression(else_branch, visit);
        },
        | ExprKind::Match { scrutinee, arms } => {
            expression(scrutinee, visit);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    expression(guard, visit);
                }
                expression(&arm.body, visit);
            }
        },
        | ExprKind::Block { stmts, tail } => {
            for statement in stmts {
                match statement {
                    | BlockStmt::Let { value, .. } => expression(value, visit),
                    | BlockStmt::Fn(declaration) => declaration_exprs(declaration, visit),
                }
            }
            if let Some(tail) = tail {
                expression(tail, visit);
            }
        },
        | ExprKind::Do { stmts } => {
            for statement in stmts {
                let expr = match statement {
                    | DoStmt::Let { value, .. }
                    | DoStmt::Bind { value, .. }
                    | DoStmt::Expr(value) => value,
                };
                expression(expr, visit);
            }
        },
        | ExprKind::Record { base, fields } => {
            if let Some(base) = base {
                expression(base, visit);
            }
            for (_, value) in fields {
                expression(value, visit);
            }
        },
        | ExprKind::Tuple(items) | ExprKind::Tensor(items) => {
            for item in items {
                expression(item, visit);
            }
        },
        | ExprKind::Index { base, indices } => {
            expression(base, visit);
            for index in indices {
                slice_exprs(index, visit);
            }
        },
        | ExprKind::Unary { operand: expr, .. }
        | ExprKind::TypeApp { callee: expr, .. }
        | ExprKind::Lambda { body: expr, .. }
        | ExprKind::Field { base: expr, .. }
        | ExprKind::Annot { expr, .. }
        | ExprKind::Try(expr)
        | ExprKind::Factorial { expr, .. } => expression(expr, visit),
    }
}

#[cfg_attr(
    not(test),
    expect(
        clippy::single_call_fn,
        reason = "visit an index or each written range bound"
    )
)]
fn slice_exprs<'a>(
    slice: &'a SliceAst,
    visit: &mut impl FnMut(&'a Expr),
) {
    match slice {
        | SliceAst::Index(inner) => expression(inner, visit),
        | SliceAst::Range { start, end, step, .. } => {
            for part in [start, end, step].into_iter().flatten() {
                expression(part, visit);
            }
        },
    }
}

/// The expression whose span is exactly `span`, when there is one.
pub fn exactly(
    module: &Module,
    span: aevia_syntax::Span,
) -> Option<&Expr> {
    let mut found = None;
    module_exprs(module, |expr| {
        if expr.span == span {
            found = Some(expr);
        }
    });
    found
}

/// True when `span` and the request `[start, end)` touch.
///
/// A cursor is a zero-width request; then "touch" means the cursor is inside
/// the span, which is what a menu opened at a position expects.
pub const fn touches(
    span: aevia_syntax::Span,
    start: u32,
    end: u32,
) -> bool {
    if start == end {
        span.start <= start && start <= span.end
    } else {
        span.start <= end && start <= span.end
    }
}
