use dreammaker::ast::{AssignOp, Expression, Follow, PropertyAccessKind};

use crate::{
    compiler::{CompileError, Compiler, EvalKind},
    operands::{Label, Variable},
    Instruction,
};

fn peek_is_conditional(expr: &Expression) -> bool {
    if super::statements::safe_place(expr).is_some() || super::unary::is_deref_unary_safe(expr) {
        return true;
    }
    match expr {
        Expression::Base { term: _, follow } => {
            for follow in follow {
                match follow.elem {
                    Follow::Index(kind, _) => match kind {
                        dreammaker::ast::ListAccessKind::Normal => {}
                        dreammaker::ast::ListAccessKind::Safe => return true,
                    },

                    Follow::Field(kind, _) => match kind {
                        PropertyAccessKind::Dot
                        | PropertyAccessKind::Colon
                        | PropertyAccessKind::Scope => {}
                        PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon => return true,
                    },

                    Follow::Call(kind, _, _) => match kind {
                        PropertyAccessKind::Dot
                        | PropertyAccessKind::Colon
                        | PropertyAccessKind::Scope => {}
                        PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon => return true,
                    },

                    Follow::StaticField(_) => {}
                    Follow::ProcReference(_) => {}
                    Follow::Unary(_) => {}
                }
            }
        }

        Expression::BinaryOp { .. } => {}
        Expression::AssignOp { .. } => {}
        Expression::TernaryOp { .. } => {}
    }

    false
}

fn emit_conditional(
    compiler: &mut Compiler<'_>,
    op: AssignOp,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    compiler.place = op != AssignOp::Assign;
    compiler.safe_place = compiler.debugger;
    let var = match compiler.emit_inner_expr(lhs)? {
        EvalKind::Field(builder, field) => {
            let field = compiler.refuse_constant(field)?;
            let holder = builder.get();
            compiler.emit_ins(Instruction::GetVar(holder));
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));

            field.var()
        }

        EvalKind::ListRef => {
            compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));

            Variable::CacheIndex
        }

        _ => return Err(CompileError::ExpectedLValue),
    };

    match op {
        AssignOp::Assign
        | AssignOp::AddAssign
        | AssignOp::SubAssign
        | AssignOp::MulAssign
        | AssignOp::DivAssign
        | AssignOp::ModAssign
        | AssignOp::AssignInto
        | AssignOp::BitAndAssign
        | AssignOp::BitOrAssign
        | AssignOp::BitXorAssign
        | AssignOp::LShiftAssign
        | AssignOp::RShiftAssign
        | AssignOp::FloatModAssign => {
            compiler.emit_ins(Instruction::PushCache);
            compiler.emit_ins(Instruction::PushCacheKey);

            let rhs = compiler.emit_expr(rhs)?;
            compiler.emit_move_to_stack(rhs)?;

            compiler.emit_ins(Instruction::PopCacheKey);
            compiler.emit_ins(Instruction::PopCache);

            match op {
                AssignOp::Assign => compiler.emit_ins(Instruction::SetVarExpr(var)),
                AssignOp::AddAssign => {
                    compiler.emit_ins(Instruction::AugAdd(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::SubAssign => {
                    compiler.emit_ins(Instruction::AugSub(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::MulAssign => {
                    compiler.emit_ins(Instruction::AugMul(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::DivAssign => {
                    compiler.emit_ins(Instruction::AugDiv(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::ModAssign => {
                    compiler.emit_ins(Instruction::AugMod(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::AssignInto => {
                    compiler.emit_ins(Instruction::AssignInto(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::BitAndAssign => {
                    compiler.emit_ins(Instruction::AugBand(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::BitOrAssign => {
                    compiler.emit_ins(Instruction::AugBor(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::BitXorAssign => {
                    compiler.emit_ins(Instruction::AugXor(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::LShiftAssign => {
                    compiler.emit_ins(Instruction::AugLShift(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::RShiftAssign => {
                    compiler.emit_ins(Instruction::AugRShift(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                AssignOp::FloatModAssign => {
                    compiler.emit_ins(Instruction::AugFloatMod(var));
                    compiler.emit_ins(Instruction::PushEval);
                }
                _ => unreachable!(),
            };
        }

        AssignOp::AndAssign | AssignOp::OrAssign => {
            let label = format!("LAB_{:0>4X}", compiler.label_count);
            compiler.label_count += 1;

            let test_ins = match op {
                AssignOp::AndAssign => Instruction::JmpAnd(Label::Named(label.clone())),
                AssignOp::OrAssign => Instruction::JmpOr(Label::Named(label.clone())),
                _ => unreachable!(),
            };

            compiler.emit_ins(Instruction::GetVar(var.clone()));
            compiler.emit_ins(test_ins);

            compiler.emit_ins(Instruction::PushCache);
            compiler.emit_ins(Instruction::PushCacheKey);

            let rhs = compiler.emit_expr(rhs)?;
            compiler.emit_move_to_stack(rhs)?;

            compiler.emit_ins(Instruction::PopCacheKey);
            compiler.emit_ins(Instruction::PopCache);
            compiler.emit_ins(Instruction::SetVarExpr(var));

            compiler.emit_label(label);
        }
    }

    Ok(EvalKind::Stack)
}

pub(super) fn emit(
    compiler: &mut Compiler<'_>,
    op: AssignOp,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    let implicit = Some(compiler.assignment_destination(op, &lhs));
    let outer = std::mem::replace(&mut compiler.implicit_type, implicit);
    let kind = emit_assignment(compiler, op, lhs, rhs);
    compiler.implicit_type = outer;
    kind
}

fn emit_assignment(
    compiler: &mut Compiler<'_>,
    op: AssignOp,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    let mut lhs = lhs;
    while let Expression::Base { term, follow } = &lhs {
        match &term.elem {
            dreammaker::ast::Term::Expr(inner) if follow.is_empty() => lhs = (**inner).clone(),
            _ => break,
        }
    }
    if op == AssignOp::AssignInto
        && peek_is_conditional(&lhs)
        && super::statements::emit_safe_assign_into(compiler, &lhs, &rhs, true)?
    {
        return Ok(EvalKind::Stack);
    }
    if peek_is_conditional(&lhs) && !matches!(op, AssignOp::AndAssign | AssignOp::OrAssign) {
        use super::statements::SafeWrite;
        let to_field = move |var: Variable| {
            if op == AssignOp::Assign {
                vec![Instruction::SetVarExpr(var)]
            } else {
                vec![
                    super::statements::aug_instruction(op, var),
                    Instruction::PushEval,
                ]
            }
        };
        let element = matches!(&lhs, Expression::Base { follow, .. }
            if matches!(follow.last().map(|f| &f.elem), Some(Follow::Index(..))));
        let write = if element && op == AssignOp::Assign {
            SafeWrite::Assign
        } else {
            SafeWrite::Change(&to_field)
        };
        if super::statements::emit_safe_write(compiler, &lhs, Some(&rhs), write, true)? {
            return Ok(EvalKind::Stack);
        }
    }
    if peek_is_conditional(&lhs)
        && matches!(op, AssignOp::AndAssign | AssignOp::OrAssign)
        && super::statements::emit_safe_logical_assign(
            compiler,
            &lhs,
            &rhs,
            op == AssignOp::OrAssign,
        )?
    {
        return Ok(EvalKind::Stack);
    }
    if peek_is_conditional(&lhs) && matches!(op, AssignOp::AndAssign | AssignOp::OrAssign) {
        let write = super::statements::SafeWrite::Logical {
            or: op == AssignOp::OrAssign,
        };
        if super::statements::emit_safe_write(compiler, &lhs, Some(&rhs), write, true)? {
            return Ok(EvalKind::Stack);
        }
    }
    if peek_is_conditional(&lhs) {
        if super::unary::is_deref_unary_safe(&lhs) {
            return Err(CompileError::UnsupportedStatement(ASSIGN_DEREF_UNARY_SAFE));
        }
        return emit_conditional(compiler, op, lhs, rhs);
    }
    super::statements::warn_pointer_index(compiler, &lhs);
    super::statements::warn_dereferenced_proc_call(compiler, &lhs);
    super::statements::warn_type_scope_write(compiler, &lhs);

    if let Some(kind) = emit_value_assignment(compiler, op, &lhs, &rhs)? {
        return Ok(kind);
    }

    let rhs = compiler.emit_expr(rhs)?;
    compiler.emit_move_to_stack(rhs)?;
    let var = match compiler.emit_place(op, lhs)?.kind {
        EvalKind::Var(var) if compiler.is_writable(&var) => var,
        EvalKind::Field(builder, field) => compiler.written_field(builder, field)?,
        EvalKind::ListRef => {
            compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));
            Variable::CacheIndex
        }
        _ => return Err(CompileError::ExpectedLValue),
    };
    super::unary::warn_deref_update_receiver(compiler, &var);
    compiler.emit_ins(Instruction::AssignInto(var));
    compiler.emit_ins(Instruction::PushEval);
    Ok(EvalKind::Stack)
}

pub(super) fn is_list_index(expr: &Expression) -> bool {
    matches!(expr, Expression::Base { follow, .. }
        if matches!(follow.last().map(|f| &f.elem), Some(Follow::Index(dreammaker::ast::ListAccessKind::Normal, _))))
}

fn emit_value_assignment(
    compiler: &mut Compiler<'_>,
    op: AssignOp,
    lhs: &Expression,
    rhs: &Expression,
) -> Result<Option<EvalKind>, CompileError> {
    let list = is_list_index(lhs);
    let store = |compiler: &mut Compiler<'_>| -> Result<(), CompileError> {
        if list {
            compiler.emit_ins(Instruction::PushTop);
            let kind = compiler.emit_place(op, lhs.clone())?.kind;
            if kind != EvalKind::ListRef {
                return Err(CompileError::ExpectedLValue);
            }
            compiler.emit_ins(Instruction::ListSet);
            return Ok(());
        }
        let keeps_value = compiler.speculate(|compiler, _| {
            compiler
                .emit_place(op, lhs.clone())
                .map(|place| place.computed || place.kind == EvalKind::ListRef)
        })?;
        if keeps_value {
            compiler.emit_ins(Instruction::PushTop);
        }
        let place = compiler.emit_place(op, lhs.clone())?;
        let var = match place.kind {
            EvalKind::Var(var) if compiler.is_writable(&var) => var,
            EvalKind::Field(builder, field) => compiler.written_field(builder, field)?,
            EvalKind::ListRef => {
                compiler.emit_ins(Instruction::ListSet);
                return Ok(());
            }
            _ => return Err(CompileError::ExpectedLValue),
        };
        if place.computed {
            compiler.emit_ins(Instruction::SetVar(var));
        } else {
            compiler.emit_ins(Instruction::SetVarExpr(var));
        }
        Ok(())
    };
    match op {
        AssignOp::Assign => {
            let kind = compiler.emit_expr(rhs.clone())?;
            compiler.emit_move_to_stack(kind)?;
            store(compiler)?;
        }
        AssignOp::AndAssign | AssignOp::OrAssign => {
            let end = compiler.new_label();
            let (var, cached) = match compiler.emit_place(op, lhs.clone())?.kind {
                EvalKind::ListRef => {
                    compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                    compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                    (Variable::CacheIndex, true)
                }
                EvalKind::Field(builder, field) => (compiler.written_field(builder, field)?, true),
                EvalKind::Var(var) if compiler.is_writable(&var) => {
                    let held = super::follow::holds_scoped_static(compiler, lhs)
                        || matches!(var, Variable::SetCache(..))
                            && super::unary::is_dereference(&var);
                    (var, held)
                }
                _ => return Err(CompileError::ExpectedLValue),
            };
            super::unary::warn_deref_update_receiver(compiler, &var);
            let before = compiler.cache.clone();
            compiler.emit_ins(Instruction::GetVar(var.clone()));
            if super::unary::is_dereference(&var) {
                compiler.cache = before;
            }
            compiler.emit_ins(if op == AssignOp::OrAssign {
                Instruction::JmpOr(Label::Named(end.clone()))
            } else {
                Instruction::JmpAnd(Label::Named(end.clone()))
            });
            compiler.end_assignment_statement();
            let start = compiler.nodes.len();
            let outer_global = std::mem::replace(&mut compiler.global_field, false);
            let kind = compiler.emit_expr(rhs.clone())?;
            compiler.emit_move_to_stack(kind)?;
            let read_global = compiler.global_field;
            if cached {
                let element = var == Variable::CacheIndex;
                super::statements::keep_cache_across_value(compiler, start, rhs, element);
            }
            compiler.global_field = outer_global || read_global;
            compiler.emit_ins(Instruction::SetVarExpr(var));
            compiler.emit_label(end);
        }
        AssignOp::AddAssign
        | AssignOp::SubAssign
        | AssignOp::MulAssign
        | AssignOp::DivAssign
        | AssignOp::ModAssign
        | AssignOp::FloatModAssign
        | AssignOp::BitAndAssign
        | AssignOp::BitOrAssign
        | AssignOp::BitXorAssign
        | AssignOp::LShiftAssign
        | AssignOp::RShiftAssign => {
            let kind = compiler.emit_expr(rhs.clone())?;
            compiler.emit_move_to_stack(kind)?;
            let var = match compiler.emit_place(op, lhs.clone())?.kind {
                EvalKind::ListRef => {
                    compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
                    compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                    Variable::CacheIndex
                }
                EvalKind::Field(builder, field) => compiler.written_field(builder, field)?,
                EvalKind::Var(var) if compiler.is_writable(&var) => var,
                _ => return Err(CompileError::ExpectedLValue),
            };
            super::unary::warn_deref_update_receiver(compiler, &var);
            compiler.emit_ins(super::statements::aug_instruction(op, var));
            compiler.emit_ins(Instruction::PushEval);
        }
        AssignOp::AssignInto => return Ok(None),
    }
    Ok(Some(EvalKind::Stack))
}

const ASSIGN_DEREF_UNARY_SAFE: &str = "value-used assignment to a dereferenced unary expression over a safe chain (such as `(*-a?.v = 2)` or `(*-a?.v ||= 2)`): before 516.1668 DreamMaker drops the operator and `null` test (or refuses `||=`), and from 516.1668 it dereferences the negated or inverted result through `cache_key`";
