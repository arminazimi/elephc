//! Purpose:
//! Finds the variables a body binds by reference, so a `static` among them is given the boxed
//! storage that can serve as its own reference cell.
//!
//! Called from:
//! - `crate::ir_lower::function::lower_body_into_function()`.
//!
//! Key details:
//! - The scan is syntactic and over-approximates: a static boxed without need only loses its
//!   fixed storage type.

use std::cell::RefCell;
use std::collections::HashSet;

use crate::magic_constants::walker::{walk_program, Pass};
use crate::parser::ast::{Expr, ExprKind, MagicConstant, Stmt, StmtKind};
use crate::span::Span;

/// The walker hook that records the names taken by reference.
#[derive(Default)]
struct Scan {
    names: RefCell<HashSet<String>>,
    /// Whether `$alias =& $name` counts, not only reference markers.
    aliases: bool,
}

impl Scan {
    /// Records `source` when it names a variable.
    fn take(&self, source: &Expr) {
        if let ExprKind::Variable(name) = &source.kind {
            self.names.borrow_mut().insert(name.clone());
        }
    }
}

impl Pass for Scan {
    /// Leaves a magic constant as written; this walk only reads.
    fn transform_magic(&self, _span: Span, mc: MagicConstant) -> ExprKind {
        ExprKind::MagicConstant(mc)
    }

    /// Records the source of `$alias =& $name`.
    fn transform_stmt(&self, stmt: Stmt) -> Stmt {
        if let StmtKind::RefAssign { source, .. } = &stmt.kind {
            if self.aliases {
                self.take(source);
            }
        }
        stmt
    }

    /// Records the `&$name` of an array element or other reference marker.
    fn transform_expr(&self, expr: Expr) -> Expr {
        if let ExprKind::Reference(source) = &expr.kind {
            self.take(source);
        }
        expr
    }
}

/// Returns the variables `body` takes by reference.
pub(super) fn reference_taken_names(body: &[Stmt]) -> HashSet<String> {
    scan(body, true)
}

/// Returns the variables `body` stores by reference as an array element (`&$name`).
pub(crate) fn array_reference_names(body: &[Stmt]) -> HashSet<String> {
    scan(body, false)
}

/// Walks a copy of `body`, since the walker rebuilds what it visits.
fn scan(body: &[Stmt], aliases: bool) -> HashSet<String> {
    let mut scan = Scan { aliases, ..Scan::default() };
    walk_program(body.to_vec(), &mut scan);
    scan.names.into_inner()
}
