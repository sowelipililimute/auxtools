use dreammaker::ast::Expression;

use crate::{
    compiler::{CompileError, Compiler, EvalKind},
    operands::Label,
    Instruction,
};

pub(super) fn emit(
    compiler: &mut Compiler,
    condition: Expression,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    if compiler.live_only {
        if let Some(c) = super::fold::choice(compiler, &condition) {
            let kind = compiler.emit_expr(condition)?;
            compiler.emit_move_to_stack(kind)?;
            let kind = compiler.emit_expr(if c.truthy() { lhs } else { rhs })?;
            return compiler.emit_move_to_stack(kind);
        }
    }
    let logic = super::fold::is_logic(&condition);
    let condition = compiler.emit_expr_or_flag(condition)?;
    if !logic && matches!(condition, EvalKind::Flag { .. }) {
        return emit_branches(compiler, lhs, rhs);
    }
    compiler.emit_move_to_stack(condition)?;

    let label_rhs = format!("LAB_RHS_{:0>4X}", compiler.label_count);
    let label_end = format!("LAB_END_{:0>4X}", compiler.label_count);
    compiler.label_count += 1;

    compiler.emit_ins(Instruction::Test);
    emit_branches_after_test(compiler, lhs, rhs, label_rhs, label_end)
}

fn emit_branches(
    compiler: &mut Compiler,
    lhs: Expression,
    rhs: Expression,
) -> Result<EvalKind, CompileError> {
    let label_rhs = format!("LAB_RHS_{:0>4X}", compiler.label_count);
    let label_end = format!("LAB_END_{:0>4X}", compiler.label_count);
    compiler.label_count += 1;
    emit_branches_after_test(compiler, lhs, rhs, label_rhs, label_end)
}

fn emit_branches_after_test(
    compiler: &mut Compiler,
    lhs: Expression,
    rhs: Expression,
    label_rhs: String,
    label_end: String,
) -> Result<EvalKind, CompileError> {
    compiler.emit_ins(Instruction::Jz(Label::Named(label_rhs.clone())));

    let lhs = compiler.emit_expr(lhs)?;
    compiler.emit_move_to_stack(lhs)?;
    compiler.emit_ins(Instruction::Jmp(Label::Named(label_end.clone())));

    compiler.emit_label(label_rhs);
    compiler.cache = None;
    let rhs = compiler.emit_expr(rhs)?;
    compiler.emit_move_to_stack(rhs)?;

    compiler.emit_label(label_end);
    Ok(EvalKind::Stack)
}
