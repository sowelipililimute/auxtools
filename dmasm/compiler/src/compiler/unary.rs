use dreammaker::ast::{Expression, Follow, PropertyAccessKind, Spanned, Term, UnaryOp};

use crate::{
    compiler::{is_variable, CompileError, Compiler, EvalKind},
    operands::Variable,
    Instruction,
};

pub(super) fn emit(
    compiler: &mut Compiler,
    unary: Vec<UnaryOp>,
    kind: EvalKind,
) -> Result<EvalKind, CompileError> {
    let mut kind = kind;
    for op in unary.into_iter().rev() {
        kind = emit_single(compiler, op, kind)?;
    }

    Ok(kind)
}

fn emit_single(
    compiler: &mut Compiler,
    op: UnaryOp,
    kind: EvalKind,
) -> Result<EvalKind, CompileError> {
    let mut return_kind = EvalKind::Stack;
    match op {
        UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot => {
            compiler.emit_move_to_stack(kind)?;

            match op {
                UnaryOp::Neg => compiler.emit_ins(Instruction::UnaryNeg),
                UnaryOp::Not => compiler.emit_ins(Instruction::Not),
                UnaryOp::BitNot => compiler.emit_ins(Instruction::Bnot),
                _ => unreachable!(),
            }
        }

        UnaryOp::PreIncr
        | UnaryOp::PostIncr
        | UnaryOp::PreDecr
        | UnaryOp::PostDecr
        | UnaryOp::Reference
        | UnaryOp::Dereference => {
            let var = match kind {
                EvalKind::Stack if op == UnaryOp::Dereference => {
                    compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                    Variable::CacheKey
                }

                EvalKind::Var(var) if compiler.is_writable(&var) => var,

                EvalKind::Var(var) if op == UnaryOp::Dereference && !is_variable(&var) => {
                    compiler.emit_ins(Instruction::GetVar(var));
                    compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                    Variable::CacheKey
                }

                EvalKind::Field(builder, field) => {
                    let field = compiler.refuse_constant(field)?;
                    let var = builder.get_field(field);
                    if op == UnaryOp::Dereference
                        && compiler.byond.derefs_computed_place_value()
                        && super::follow::receiver_in_cache(&var)
                    {
                        compiler.emit_ins(Instruction::GetVar(var));
                        compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                        Variable::CacheKey
                    } else {
                        var
                    }
                }

                EvalKind::ListRef => {
                    if op == UnaryOp::Dereference && compiler.byond.drops_pointer_index() {
                        compiler.warn_bug(
                            crate::diagnostic::Id::ByondPointerIndexDropped,
                            super::statements::POINTER_INDEX_BUG,
                            super::statements::POINTER_INDEX_OURS,
                        );
                    }
                    compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                    compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                    Variable::CacheIndex
                }

                _ => return Err(CompileError::ExpectedLValue),
            };

            match op {
                UnaryOp::PreIncr | UnaryOp::PostIncr | UnaryOp::PreDecr | UnaryOp::PostDecr => {
                    warn_deref_update_receiver(compiler, &var);
                    match op {
                        UnaryOp::PreIncr => compiler.emit_ins(Instruction::PreInc(var)),
                        UnaryOp::PostIncr => compiler.emit_ins(Instruction::PostInc(var)),
                        UnaryOp::PreDecr => compiler.emit_ins(Instruction::PreDec(var)),
                        UnaryOp::PostDecr => compiler.emit_ins(Instruction::PostDec(var)),
                        _ => unreachable!(),
                    }
                }
                UnaryOp::Reference => {
                    if is_dereference(&var) && !compiler.byond.derefs_made_pointer() {
                        return Err(CompileError::UnsupportedStatement(REFERENCE_OF_DEREFERENCE));
                    }
                    return_kind = EvalKind::Var(at_last_field(var, Variable::PtrRef))
                }
                UnaryOp::Dereference => {
                    return_kind = EvalKind::Var(at_last_field(var, Variable::PtrDeref))
                }
                _ => unreachable!(),
            }
        }
    }

    Ok(return_kind)
}

pub(super) fn warn_made_pointer(compiler: &Compiler, term: &Term, follow: &[Follow]) {
    if compiler.byond.derefs_made_pointer() {
        return;
    }
    let derefs_reference = follow.iter().enumerate().any(|(i, f)| {
        matches!(f, Follow::Unary(UnaryOp::Dereference))
            && match i {
                0 => ends_with_reference(term),
                _ => matches!(follow[i - 1], Follow::Unary(UnaryOp::Reference)),
            }
    });
    if derefs_reference {
        compiler.warn_bug(
            crate::diagnostic::Id::ByondDerefOfReference,
            "`*(&x)`: before 516.1668, DreamMaker compiles this as `*x`, causing a \"bad pointer\" \
             error unless `x` holds a pointer",
            ", whereas dmasm reads `x`",
        );
    }
}

type OperandWithoutOperators = (Box<Spanned<Term>>, Box<[Spanned<Follow>]>, Dropped);

#[derive(PartialEq)]
enum Dropped {
    Nothing,
    AsDreamMaker,
    ReadingAnotherPlace,
}

pub(super) fn refuse_unsupported_deref(
    compiler: &Compiler,
    follow: &[Spanned<Follow>],
) -> Result<(), CompileError> {
    if !compiler.byond.keeps_operators_under_deref() {
        return Ok(());
    }
    let change_of_unary = follow.windows(3).any(|w| {
        matches!(
            (&w[0].elem, &w[1].elem, &w[2].elem),
            (
                Follow::Unary(UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot),
                Follow::Unary(
                    UnaryOp::PreIncr | UnaryOp::PostIncr | UnaryOp::PreDecr | UnaryOp::PostDecr
                ),
                Follow::Unary(UnaryOp::Dereference),
            )
        )
    });
    if change_of_unary {
        return Err(CompileError::UnsupportedStatement(DEREF_CHANGE_OF_UNARY));
    }
    Ok(())
}

fn strip_parens(mut expr: &Expression) -> &Expression {
    while let Expression::Base { term, follow } = expr {
        if follow.is_empty() {
            if let Term::Expr(inner) = &term.elem {
                expr = inner;
                continue;
            }
        }
        break;
    }
    expr
}

pub(super) fn is_deref_unary_safe(expr: &Expression) -> bool {
    let Expression::Base { term, follow } = strip_parens(expr) else {
        return false;
    };
    let (base_term, prefix, op) = match follow.as_ref() {
        [prefix @ .., op, deref] if matches!(deref.elem, Follow::Unary(UnaryOp::Dereference)) => {
            (term, prefix, op)
        }
        [deref] if matches!(deref.elem, Follow::Unary(UnaryOp::Dereference)) => {
            let Term::Expr(inner) = &term.elem else {
                return false;
            };
            let Expression::Base { term, follow } = strip_parens(inner) else {
                return false;
            };
            let [prefix @ .., op] = follow.as_ref() else {
                return false;
            };
            (term, prefix, op)
        }
        _ => return false,
    };
    matches!(
        op.elem,
        Follow::Unary(UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot)
    ) && (prefix.iter().any(|f| is_safe_access(&f.elem)) || has_safe_access_inside(base_term))
}

pub(super) fn as_dreammaker_dereferences(
    compiler: &mut Compiler,
    term: Box<Spanned<Term>>,
    follow: Box<[Spanned<Follow>]>,
) -> (Box<Spanned<Term>>, Box<[Spanned<Follow>]>) {
    let parenthesized = std::mem::take(&mut compiler.parenthesized_postfix);
    let (term, follow, dropped) = match compiler.byond.keeps_operators_under_deref() {
        true => without_dereferenced_postfix(term, &follow, parenthesized),
        false => without_operators_under_deref(term, &follow),
    };
    match dropped {
        Dropped::Nothing => {}
        Dropped::AsDreamMaker => compiler.warn_bug(
            crate::diagnostic::Id::ByondDerefDropsOperator,
            DEREF_OPERATOR_BUG,
            DEREF_OPERATOR_OURS,
        ),
        Dropped::ReadingAnotherPlace => compiler.warn_bug(
            crate::diagnostic::Id::ByondDerefDropsOperator,
            DEREF_OPERATOR_BUG,
            DEREF_OPERATOR_ANOTHER_PLACE,
        ),
    }
    (term, follow)
}

fn without_dereferenced_postfix(
    term: Box<Spanned<Term>>,
    follow: &[Spanned<Follow>],
    parenthesized: bool,
) -> OperandWithoutOperators {
    let mut dropped = false;
    let mut kept = Vec::with_capacity(follow.len());
    for (i, f) in follow.iter().enumerate() {
        if matches!(f.elem, Follow::Unary(UnaryOp::Dereference))
            && i > 0
            && matches!(
                follow[i - 1].elem,
                Follow::Unary(UnaryOp::PostIncr | UnaryOp::PostDecr)
            )
            && !parenthesized
            && matches!(term.elem, Term::Ident(_))
            && follow[..i - 1].iter().all(|f| {
                matches!(
                    f.elem,
                    Follow::Field(PropertyAccessKind::Dot | PropertyAccessKind::Colon, _)
                )
            })
        {
            dropped = true;
            kept.pop();
        }
        kept.push(f.clone());
    }
    let dropped = match dropped {
        true => Dropped::AsDreamMaker,
        false => Dropped::Nothing,
    };
    (term, kept.into_boxed_slice(), dropped)
}

fn without_operators_under_deref(
    term: Box<Spanned<Term>>,
    follow: &[Spanned<Follow>],
) -> OperandWithoutOperators {
    let mut dropped = false;
    let mut prefix_dropped = false;
    let mut kept: Vec<Spanned<Follow>> = Vec::with_capacity(follow.len());
    for f in follow.iter() {
        if matches!(f.elem, Follow::Unary(UnaryOp::Dereference)) {
            let run = operator_run(&kept);
            if run > 0 {
                dropped = true;
                prefix_dropped |= drops_null_tests(&kept[kept.len() - run..]);
                kept.truncate(kept.len() - run);
            }
        }
        kept.push(f.clone());
    }
    let mut term = term;
    if matches!(
        kept.first().map(|f| &f.elem),
        Some(Follow::Unary(UnaryOp::Dereference))
    ) {
        if let Some((operand, value_dropped)) = stripped_operand(&term) {
            dropped = true;
            prefix_dropped |= value_dropped;
            term = Box::new(operand);
        }
    }
    let reads_another_place = prefix_dropped
        && (follow.iter().filter(|f| is_safe_access(&f.elem)).count() > 1
            || follow
                .iter()
                .skip_while(|f| !is_safe_access(&f.elem))
                .any(|f| matches!(f.elem, Follow::Index(..)))
            || has_safe_access_inside(&term));
    if prefix_dropped {
        kept = kept.into_iter().map(without_null_test).collect();
    }
    let dropped = match (dropped, reads_another_place) {
        (false, _) => Dropped::Nothing,
        (true, false) => Dropped::AsDreamMaker,
        (true, true) => Dropped::ReadingAnotherPlace,
    };
    (term, kept.into_boxed_slice(), dropped)
}

fn is_safe_access(f: &Follow) -> bool {
    matches!(
        f,
        Follow::Field(
            PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
            _
        ) | Follow::Call(
            PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
            ..
        ) | Follow::Index(dreammaker::ast::ListAccessKind::Safe, _)
    )
}

fn has_safe_access_inside(term: &Spanned<Term>) -> bool {
    match &term.elem {
        Term::Expr(inner) => match &**inner {
            Expression::Base { term, follow } => {
                follow.iter().any(|f| is_safe_access(&f.elem)) || has_safe_access_inside(term)
            }
            _ => false,
        },
        _ => false,
    }
}

fn operator_run(follow: &[Spanned<Follow>]) -> usize {
    follow
        .iter()
        .rev()
        .take_while(|f| matches!(f.elem, Follow::Unary(op) if op != UnaryOp::Reference))
        .count()
}

fn drops_null_tests(run: &[Spanned<Follow>]) -> bool {
    run.iter().any(|f| {
        matches!(
            f.elem,
            Follow::Unary(UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot)
        )
    })
}

fn stripped_operand(term: &Spanned<Term>) -> Option<(Spanned<Term>, bool)> {
    let Term::Expr(inner) = &term.elem else {
        return None;
    };
    let Expression::Base {
        term: inner_term,
        follow: inner_follow,
    } = &**inner
    else {
        return None;
    };
    let run = operator_run(inner_follow);
    let mut operand = (**inner_term).clone();
    let mut changed = run > 0;
    let kept = &inner_follow[..inner_follow.len() - run];
    let mut value_dropped = drops_null_tests(&inner_follow[kept.len()..]);
    if kept.is_empty() {
        if let Some((stripped, inner_dropped)) = stripped_operand(&operand) {
            operand = stripped;
            changed = true;
            value_dropped |= inner_dropped;
        }
    }
    if !changed {
        return None;
    }
    let follow = kept
        .iter()
        .cloned()
        .map(|f| match value_dropped {
            true => without_null_test(f),
            false => f,
        })
        .collect();
    let inner = Expression::Base {
        term: Box::new(operand),
        follow,
    };
    Some((
        Spanned::new(term.location, Term::Expr(Box::new(inner))),
        value_dropped,
    ))
}

fn without_null_test(f: Spanned<Follow>) -> Spanned<Follow> {
    use dreammaker::ast::ListAccessKind;
    let elem = match f.elem {
        Follow::Field(PropertyAccessKind::SafeDot, name) => {
            Follow::Field(PropertyAccessKind::Dot, name)
        }
        Follow::Field(PropertyAccessKind::SafeColon, name) => {
            Follow::Field(PropertyAccessKind::Colon, name)
        }
        Follow::Call(PropertyAccessKind::SafeDot, name, args) => {
            Follow::Call(PropertyAccessKind::Dot, name, args)
        }
        Follow::Call(PropertyAccessKind::SafeColon, name, args) => {
            Follow::Call(PropertyAccessKind::Colon, name, args)
        }
        Follow::Index(ListAccessKind::Safe, index) => Follow::Index(ListAccessKind::Normal, index),
        elem => elem,
    };
    Spanned::new(f.location, elem)
}

pub(super) fn is_safe_change(follow: &[Spanned<Follow>]) -> bool {
    matches!(
        follow.last().map(|f| &f.elem),
        Some(Follow::Unary(
            UnaryOp::PostIncr | UnaryOp::PostDecr | UnaryOp::PreIncr | UnaryOp::PreDecr
        ))
    ) && follow[..follow.len() - 1]
        .iter()
        .all(|f| !matches!(f.elem, Follow::Unary(_)))
        && follow.iter().any(|f| is_safe_access(&f.elem))
}

pub(super) fn is_safe_deref(follow: &[Spanned<Follow>]) -> bool {
    let mut end = follow.len();
    while end > 0 && matches!(follow[end - 1].elem, Follow::Unary(UnaryOp::Dereference)) {
        end -= 1;
    }
    if end == follow.len() {
        return false;
    }
    if end > 0
        && matches!(
            follow[end - 1].elem,
            Follow::Unary(
                UnaryOp::PostIncr | UnaryOp::PostDecr | UnaryOp::PreIncr | UnaryOp::PreDecr
            )
        )
    {
        end -= 1;
    }
    follow[..end]
        .iter()
        .all(|f| !matches!(f.elem, Follow::Unary(_)))
        && follow[..end].iter().any(|f| is_safe_access(&f.elem))
}

pub(super) fn is_flattenable_deref_operand(expr: &Expression) -> bool {
    if let Expression::Base { follow, .. } = expr {
        if !follow.iter().any(|f| matches!(f.elem, Follow::Unary(_))) {
            return true;
        }
    }
    let flat = super::statements::flatten_deref_operand(expr);
    let Expression::Base { follow, .. } = &flat else {
        return false;
    };
    is_safe_change(follow)
        || is_safe_deref(follow)
        || (!follow.iter().any(|f| matches!(f.elem, Follow::Unary(_)))
            && follow.iter().any(|f| is_safe_access(&f.elem)))
}

pub(super) fn has_postfix_under_deref(follow: &[Spanned<Follow>]) -> bool {
    follow.windows(2).any(|pair| {
        matches!(
            pair[0].elem,
            Follow::Unary(UnaryOp::PostIncr | UnaryOp::PostDecr)
        ) && matches!(pair[1].elem, Follow::Unary(UnaryOp::Dereference))
    })
}

pub(super) fn warn_deref_drops_operator(compiler: &Compiler) {
    compiler.warn_bug(
        crate::diagnostic::Id::ByondDerefDropsOperator,
        DEREF_OPERATOR_BUG,
        DEREF_OPERATOR_OURS,
    );
}

const DEREF_OPERATOR_BUG: &str =
    "`*p++` / `*(-p)`: DreamMaker omits unary operators under `*` (and `?.` `null` tests when omitting `-`, `!`, or `~`), dereferencing the operand directly";
const DEREF_OPERATOR_OURS: &str = ", and dmasm reproduces this behavior";
const DEREF_OPERATOR_ANOTHER_PLACE: &str = ", but dmasm does not reproduce DreamMaker on this form and reads the place written in the source";

fn ends_with_reference(term: &Term) -> bool {
    let Term::Expr(inner) = term else {
        return false;
    };
    match &**inner {
        Expression::Base { term, follow } => match follow.last() {
            Some(f) => matches!(f.elem, Follow::Unary(UnaryOp::Reference)),
            None => ends_with_reference(&term.elem),
        },
        _ => false,
    }
}

pub(super) fn at_last_field(var: Variable, modifier: fn(Box<Variable>) -> Variable) -> Variable {
    match var {
        Variable::SetCache(holder, field) => {
            Variable::SetCache(holder, Box::new(at_last_field(*field, modifier)))
        }
        var => modifier(Box::new(var)),
    }
}

pub(super) fn is_dereference(var: &Variable) -> bool {
    match var {
        Variable::SetCache(_, field) => is_dereference(field),
        var => matches!(var, Variable::PtrDeref(_)),
    }
}

pub(super) fn warn_deref_update_receiver(compiler: &Compiler, var: &Variable) {
    if !compiler.byond.loads_deref_update_receiver()
        && is_dereference(var)
        && !super::follow::receiver_in_cache(var)
    {
        compiler.warn_bug(
            crate::diagnostic::Id::ByondDerefUpdateReceiver,
            DEREF_UPDATE_RECEIVER_BUG,
            DEREF_UPDATE_RECEIVER_OURS,
        );
    }
}

const DEREF_UPDATE_RECEIVER_BUG: &str = "in-place update of a dereferenced field (such as `*a.v += 1`, `(*a.v)++`, or `*a.v ||= 1`): before 516.1668, DreamMaker omits loading the receiver into the cache and operates on whatever object the cache happens to hold";
const DEREF_UPDATE_RECEIVER_OURS: &str = ", whereas dmasm loads the receiver first";

const REFERENCE_OF_DEREFERENCE: &str = "`&` on a dereference before 516.1668 (such as `&*a.v`): DreamMaker omits `&` and reads through whatever the cache last held";
const DEREF_CHANGE_OF_UNARY: &str = "`++` or `--` on a negated or inverted value under `*` from 516.1668 (such as `*(-p)++`, `*++(-a?.v)`, or `*(-a?.v)++`): DreamMaker omits the inner unary operator and any `?.` `null` tests, incrementing the inner variable directly before dereferencing";
