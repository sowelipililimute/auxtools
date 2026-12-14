use dreammaker::ast::{BinaryOp, Expression};

use crate::{
    compiler::{CompileError, Compiler, EvalKind},
    operands::{self, Label},
    Instruction,
};

fn flatten(
    op: BinaryOp,
    expr: Expression,
    rhs_parens: bool,
    leftmost: bool,
    out: &mut Vec<Expression>,
) {
    use dreammaker::ast::Term;
    match expr {
        Expression::BinaryOp {
            op: inner,
            lhs,
            rhs,
        } if inner == op => {
            flatten(op, *lhs, rhs_parens, leftmost, out);
            flatten(op, *rhs, rhs_parens, false, out);
        }
        Expression::Base { term, follow }
            if (leftmost || rhs_parens)
                && follow.is_empty()
                && matches!(&term.elem, Term::Expr(_)) =>
        {
            let Term::Expr(inner) = term.elem else {
                unreachable!()
            };
            let mut probe = &*inner;
            while let Expression::Base { term, follow } = probe {
                match &term.elem {
                    Term::Expr(e) if follow.is_empty() => probe = e,
                    _ => break,
                }
            }
            if matches!(probe, Expression::BinaryOp { op: inner_op, .. } if *inner_op == op) {
                flatten(op, *inner, rhs_parens, leftmost, out);
            } else {
                out.push(Expression::Base {
                    term: Box::new(dreammaker::ast::Spanned::new(
                        term.location,
                        Term::Expr(inner),
                    )),
                    follow,
                });
            }
        }
        other => out.push(other),
    }
}

fn paren_op(op: BinaryOp, expr: &Expression) -> Option<&Expression> {
    let mut inner = expr;
    let mut parens = false;
    while let Expression::Base { term, follow } = inner {
        match &term.elem {
            dreammaker::ast::Term::Expr(e) if follow.is_empty() => {
                inner = e;
                parens = true;
            }
            _ => break,
        }
    }
    (parens
        && matches!(
            inner,
            Expression::BinaryOp { op: inner_op, .. } if *inner_op == op
        ))
    .then_some(inner)
}

fn parenthesized(expr: Expression) -> Expression {
    Expression::Base {
        term: Box::new(dreammaker::ast::Spanned::invalid(
            dreammaker::ast::Term::Expr(Box::new(expr)),
        )),
        follow: Box::new([]),
    }
}

fn regroup(op: BinaryOp, lhs: Expression, rhs: Expression) -> (Expression, Expression) {
    let lhs = match paren_op(op, &lhs) {
        Some(inner) => inner.clone(),
        None => lhs,
    };
    let lhs = match lhs {
        Expression::BinaryOp {
            op: o,
            lhs: a,
            rhs: b,
        } if o == op => {
            let (a, b) = regroup(op, *a, *b);
            Expression::BinaryOp {
                op,
                lhs: Box::new(a),
                rhs: Box::new(b),
            }
        }
        other => other,
    };
    match lhs {
        Expression::BinaryOp {
            op: o,
            lhs: a,
            rhs: group,
        } if o == op && paren_op(op, &group).is_some() => {
            let sum = Expression::BinaryOp {
                op,
                lhs: group,
                rhs: Box::new(rhs),
            };
            (*a, parenthesized(sum))
        }
        other => (other, rhs),
    }
}

fn regroup_all(expr: Expression) -> Expression {
    match expr {
        Expression::BinaryOp { op, lhs, rhs } => {
            let (lhs, rhs) = if matches!(
                op,
                BinaryOp::Add
                    | BinaryOp::Mul
                    | BinaryOp::BitAnd
                    | BinaryOp::BitOr
                    | BinaryOp::BitXor
            ) {
                regroup(op, *lhs, *rhs)
            } else {
                (*lhs, *rhs)
            };
            Expression::BinaryOp {
                op,
                lhs: Box::new(regroup_all(lhs)),
                rhs: Box::new(regroup_all(rhs)),
            }
        }
        other => other,
    }
}

pub(super) fn emit(
    compiler: &mut Compiler<'_>,
    op: BinaryOp,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    let mul_lhs = std::mem::take(&mut compiler.mul_lhs);
    let value_discarded = std::mem::take(&mut compiler.value_discarded);
    let associative = matches!(
        op,
        BinaryOp::Add | BinaryOp::Mul | BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor
    );
    let root = std::mem::take(&mut compiler.regroup_chain);
    let (lhs, rhs) = if root {
        let (lhs, rhs) = if associative {
            regroup(op, lhs, rhs)
        } else {
            (lhs, rhs)
        };
        (regroup_all(lhs), regroup_all(rhs))
    } else {
        (lhs, rhs)
    };
    let kind = match op {
        BinaryOp::And | BinaryOp::Or => {
            let mut operands = vec![];
            let rhs_parens = !std::mem::take(&mut compiler.condition_chain);
            let chain = Expression::BinaryOp {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
            flatten(op, chain, rhs_parens, true, &mut operands);

            let mut forget = vec![false; operands.len()];
            let mut i = 0;
            while i + 1 < operands.len() {
                let Some(c) = super::fold::choice(compiler, &operands[i]) else {
                    i += 1;
                    continue;
                };
                if c.truthy() == matches!(op, BinaryOp::Or) {
                    operands.truncate(i + 1);
                    forget.truncate(i + 1);
                    if i == 0 && !matches!(c, super::fold::Constant::Number(_)) {
                        forget[0] = true;
                    }
                } else {
                    operands.remove(i);
                    forget.remove(i);
                    forget[i] = true;
                }
            }
            if operands.len() == 1 {
                if forget[0] {
                    compiler.cache = None;
                }
                let only = operands.pop().unwrap();
                compiler.value_discarded = value_discarded;
                let kind = compiler.emit_expr_or_flag(only)?;
                return compiler.emit_move_to_stack_or_flag(kind);
            }

            let label = format!("LAB_{:0>4X}", compiler.label_count);
            compiler.label_count += 1;
            let count = operands.len();
            for (i, operand) in operands.into_iter().enumerate() {
                if forget[i] {
                    compiler.cache = None;
                }
                let kind = compiler.emit_expr(operand)?;
                compiler.emit_move_to_stack(kind)?;
                if i + 1 < count {
                    compiler.emit_ins(match op {
                        BinaryOp::And => Instruction::JmpAnd(Label::Named(label.clone())),
                        _ => Instruction::JmpOr(Label::Named(label.clone())),
                    });
                }
            }

            compiler.emit_label(label);
            EvalKind::Stack
        }

        BinaryOp::Pow if matches!(super::fold::number(compiler, &rhs), Some(n) if n == 2.0 || n == -1.0) =>
        {
            let square = super::fold::number(compiler, &rhs) == Some(2.0);
            let lhs = compiler.emit_expr(lhs)?;
            compiler.emit_move_to_stack(lhs)?;
            compiler.emit_ins(if square {
                Instruction::PowSquare
            } else {
                Instruction::PowNegativeOne
            });
            EvalKind::Stack
        }

        BinaryOp::Mul
            if !mul_lhs
                && same_variable(compiler, &lhs) == same_variable(compiler, &rhs)
                && is_plain_variable(&lhs) =>
        {
            let lhs = compiler.emit_expr(lhs)?;
            compiler.emit_move_to_stack(lhs)?;
            compiler.emit_ins(Instruction::PowSquare);
            EvalKind::Stack
        }

        BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::Div
        | BinaryOp::Pow
        | BinaryOp::Mod
        | BinaryOp::Eq
        | BinaryOp::NotEq
        | BinaryOp::Less
        | BinaryOp::LessEq
        | BinaryOp::Greater
        | BinaryOp::GreaterEq
        | BinaryOp::LessOrGreater
        | BinaryOp::Equiv
        | BinaryOp::NotEquiv
        | BinaryOp::BitAnd
        | BinaryOp::BitXor
        | BinaryOp::BitOr
        | BinaryOp::LShift
        | BinaryOp::RShift
        | BinaryOp::FloatMod => {
            let bit_op = matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor);
            for (i, operand) in vec![lhs, rhs].into_iter().enumerate() {
                match super::fold::number(compiler, &operand) {
                    Some(n) if bit_op && i == 0 && !(compiler.debugger && super::fold::wide(n)) => {
                        super::fold::warn_bits(compiler, n);
                        compiler.emit_number(super::fold::bits(n) as f32)
                    }
                    Some(n) if op == BinaryOp::Mul && i == 0 => compiler.emit_number(n),
                    _ => {
                        compiler.mul_lhs = op == BinaryOp::Mul
                            && i == 0
                            && (matches!(
                                operand,
                                Expression::BinaryOp {
                                    op: BinaryOp::Mul,
                                    ..
                                }
                            ) || paren_op(BinaryOp::Mul, &operand).is_some());
                        let kind = compiler.emit_expr(operand)?;
                        compiler.mul_lhs = false;
                        compiler.emit_move_to_stack(kind)?;
                    }
                }
            }

            if op == BinaryOp::Eq {
                compiler.emit_ins(Instruction::Teq);
                compiler.emit_ins(Instruction::Pop);
                return Ok(EvalKind::Flag { after_pop: true });
            }
            match op {
                BinaryOp::Add => compiler.emit_ins(Instruction::Add),
                BinaryOp::Sub => compiler.emit_ins(Instruction::Sub),
                BinaryOp::Mul => compiler.emit_ins(Instruction::Mul),
                BinaryOp::Div => compiler.emit_ins(Instruction::Div),
                BinaryOp::Pow => compiler.emit_ins(Instruction::Pow),
                BinaryOp::Mod => compiler.emit_ins(Instruction::Mod),
                BinaryOp::NotEq => compiler.emit_ins(Instruction::Tne),
                BinaryOp::Less => compiler.emit_ins(Instruction::Tl),
                BinaryOp::LessEq => compiler.emit_ins(Instruction::Tle),
                BinaryOp::Greater => compiler.emit_ins(Instruction::Tg),
                BinaryOp::GreaterEq => compiler.emit_ins(Instruction::Tge),
                BinaryOp::LessOrGreater => compiler.emit_ins(Instruction::Spaceship),
                BinaryOp::Equiv => compiler.emit_ins(Instruction::TestEquiv),
                BinaryOp::NotEquiv => compiler.emit_ins(Instruction::TestNotEquiv),
                BinaryOp::BitAnd => compiler.emit_ins(Instruction::Band),
                BinaryOp::BitXor => compiler.emit_ins(Instruction::Bxor),
                BinaryOp::BitOr => compiler.emit_ins(Instruction::Bor),
                BinaryOp::LShift => compiler.emit_ins(Instruction::LShift),
                BinaryOp::RShift => compiler.emit_ins(Instruction::RShift),
                BinaryOp::FloatMod => compiler.emit_ins(Instruction::FloatMod),
                _ => unreachable!(),
            }

            EvalKind::Stack
        }

        BinaryOp::In => {
            match compiler.emit_expr(rhs)? {
                EvalKind::Range => {
                    let lhs = compiler.emit_expr(lhs)?;
                    compiler.emit_move_to_stack(lhs)?;
                    compiler.emit_ins(Instruction::IsIn(operands::IsInParams::Range))
                }

                other => {
                    compiler.emit_move_to_stack(other)?;

                    let lhs = compiler.emit_expr(lhs)?;
                    compiler.emit_move_to_stack(lhs)?;

                    compiler.emit_ins(Instruction::IsIn(operands::IsInParams::Value));
                }
            }

            EvalKind::Flag { after_pop: false }
        }

        BinaryOp::To => {
            let lhs = compiler.emit_expr(lhs)?;
            compiler.emit_move_to_stack(lhs)?;

            let rhs = compiler.emit_expr(rhs)?;
            compiler.emit_move_to_stack(rhs)?;

            EvalKind::Range
        }
    };

    Ok(kind)
}

fn same_variable(compiler: &Compiler, expr: &Expression) -> Expression {
    use dreammaker::ast::{Follow, Term};
    let mut expr = expr;
    while let Expression::Base { term, follow } = expr {
        match &term.elem {
            Term::Expr(inner) if follow.is_empty() => expr = inner,
            _ => break,
        }
    }
    if let Expression::Base { term, follow } = expr {
        if let (Term::Ident(base), [first, rest @ ..]) = (&term.elem, &follow[..]) {
            if let Follow::Field(_, name) = &first.elem {
                let global = matches!(
                    super::procs::find_var(compiler, name.as_str()),
                    Some(EvalKind::Var(crate::operands::Variable::Global(g))) if g.scope == Some(crate::operands::StaticScope::Global)
                );
                if base.as_str() == "global" && global {
                    return Expression::Base {
                        term: Box::new(dreammaker::ast::Spanned::new(
                            term.location,
                            Term::Ident(name.clone()),
                        )),
                        follow: rest.to_vec().into_boxed_slice(),
                    };
                }
            }
        }
    }
    expr.clone()
}

fn is_plain_variable(expr: &Expression) -> bool {
    use dreammaker::ast::{Follow, Term, UnaryOp};
    match expr {
        Expression::Base { term, follow } => {
            let base = match &term.elem {
                Term::Ident(_) | Term::Int(_) => true,
                Term::String(_) | Term::Null | Term::Prefab(_) => true,
                Term::Expr(inner) => is_plain_variable(inner),
                _ => false,
            };
            base && follow
                .iter()
                .all(|f| matches!(f.elem, Follow::Field(..) | Follow::Unary(UnaryOp::Neg)))
        }
        Expression::BinaryOp { op, lhs, rhs } => {
            matches!(
                op,
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div
            ) && is_plain_variable(lhs)
                && is_plain_variable(rhs)
        }
        _ => false,
    }
}
