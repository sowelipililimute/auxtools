use dreammaker::ast::{AssignOp, Expression, Term};

use crate::{
    compiler::{CompileError, Compiler, EvalKind},
    operands::{DMString, Value},
    Instruction,
};

fn unroll(expr: &Expression) -> &Expression {
    match expr {
        Expression::Base { term, follow } => {
            if follow.is_empty() {
                if let Term::Expr(inner) = &term.elem {
                    return unroll(inner.as_ref());
                }
            }

            expr
        }

        _ => expr,
    }
}

fn argument_lhs_uses_safe_access(lhs: &Expression) -> bool {
    fn uses_safe_access(expr: &Expression) -> bool {
        match expr {
            Expression::Base { follow, .. } => follow
                .iter()
                .any(|f| super::statements::is_safe_follow(&f.elem)),
            Expression::AssignOp { lhs, .. } => uses_safe_access(lhs),
            Expression::BinaryOp { .. } | Expression::TernaryOp { .. } => false,
        }
    }

    uses_safe_access(unroll(lhs))
}

fn has_assoc_argument(context: ArgsContext, args: &[Expression]) -> Result<bool, CompileError> {
    let mut found_associative = false;

    for arg in args {
        match context {
            ArgsContext::Proc => {
                if let Expression::AssignOp {
                    op: AssignOp::Assign,
                    lhs,
                    rhs: _,
                } = arg
                {
                    if argument_lhs_uses_safe_access(lhs) {
                        continue;
                    }

                    if !matches!(lhs.as_ref(), Expression::Base { term, .. } if matches!(term.elem, Term::Expr(_)))
                    {
                        found_associative = true;
                    }
                }
            }

            ArgsContext::List => {
                if let Expression::AssignOp {
                    op: AssignOp::Assign,
                    lhs,
                    rhs: _,
                } = unroll(arg)
                {
                    if argument_lhs_uses_safe_access(lhs) {
                        continue;
                    }

                    found_associative = true;
                }
            }
        }
    }

    Ok(found_associative)
}

#[derive(PartialEq, Clone, Copy)]
pub(super) enum ArgsContext {
    Proc,
    List,
}

pub(super) enum ArgsResult {
    Normal,

    Assoc,

    ArgList,
}

pub(super) fn emit(
    compiler: &mut Compiler,
    context: ArgsContext,
    args: Vec<Expression>,
) -> Result<ArgsResult, CompileError> {
    if has_assoc_argument(context, &args)? {
        return do_assoc(compiler, context, args);
    }

    do_normal(compiler, args)
}

pub(super) fn emit_single_normal(
    compiler: &mut Compiler,
    context: ArgsContext,
    arg: Expression,
) -> Result<(), CompileError> {
    emit_normal(compiler, context, vec![arg])
}

pub(super) fn emit_normal(
    compiler: &mut Compiler,
    context: ArgsContext,
    args: Vec<Expression>,
) -> Result<(), CompileError> {
    let result = emit(compiler, context, args)?;

    match result {
        ArgsResult::Normal => Ok(()),
        ArgsResult::Assoc => Err(CompileError::UnexpectedNamedArguments),
        ArgsResult::ArgList => Err(CompileError::UnexpectedArgList),
    }
}

fn do_normal(compiler: &mut Compiler, args: Vec<Expression>) -> Result<ArgsResult, CompileError> {
    let args_len = args.len();

    for arg in args {
        compiler.regroup_root = true;
        let expr = compiler.emit_expr(arg)?;

        if let EvalKind::ArgList = expr {
            if args_len == 1 {
                return Ok(ArgsResult::ArgList);
            }
        }

        compiler.emit_move_to_stack(expr)?;
    }

    Ok(ArgsResult::Normal)
}

fn emit_keyed_value(
    compiler: &mut Compiler,
    value: &Expression,
    key: String,
) -> Result<(), CompileError> {
    compiler.regroup_root = true;
    let outer = compiler.implicit_type.replace(super::Implied::Untyped(key));
    let kind = compiler.emit_expr(value.clone());
    compiler.implicit_type = outer;
    compiler.emit_move_to_stack(kind?)?;
    Ok(())
}

fn do_assoc(
    compiler: &mut Compiler,
    context: ArgsContext,
    args: Vec<Expression>,
) -> Result<ArgsResult, CompileError> {
    for (idx, arg) in args.into_iter().enumerate() {
        let idx = idx + 1;

        if let Expression::AssignOp {
            op: AssignOp::Assign,
            lhs,
            rhs,
        } = &arg
        {
            if let Expression::Base { term, follow } = lhs.as_ref() {
                if follow.is_empty() {
                    if let Term::Null = &term.elem {
                        compiler.emit_ins(Instruction::PushVal(Value::DMString(DMString(
                            b"null".to_vec(),
                        ))));
                        emit_keyed_value(compiler, rhs, "\"null\"".to_owned())?;
                        continue;
                    }

                    if let Term::Ident(ident) = &term.elem {
                        if context == ArgsContext::List
                            && super::procs::is_builtin_const(compiler, ident.as_str())
                        {
                            let value =
                                super::procs::const_value(compiler, ident.as_str()).unwrap();
                            compiler.emit_constant(value)?;
                        } else {
                            compiler.emit_ins(Instruction::PushVal(Value::DMString(DMString(
                                ident.as_str().as_bytes().to_vec(),
                            ))));
                        }

                        emit_keyed_value(compiler, rhs, format!("\"{}\"", ident))?;
                        continue;
                    }
                }
            }
        }

        let arg = unroll(&arg);

        match arg {
            Expression::AssignOp {
                op: AssignOp::Assign,
                lhs,
                rhs,
            } => {
                compiler.regroup_root = true;
                let kind = compiler.emit_expr((**lhs).to_owned())?;
                compiler.emit_move_to_stack(kind)?;

                compiler.regroup_root = true;
                let implicit = Some(compiler.destination(lhs));
                let outer = std::mem::replace(&mut compiler.implicit_type, implicit);
                let kind = compiler.emit_expr((**rhs).to_owned());
                compiler.implicit_type = outer;
                compiler.emit_move_to_stack(kind?)?;
            }

            other => {
                compiler.emit_ins(Instruction::PushInt(idx as i32));

                compiler.regroup_root = true;
                let kind = compiler.emit_expr(other.to_owned())?;
                compiler.emit_move_to_stack(kind)?;
            }
        }
    }

    Ok(ArgsResult::Assoc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ByondVersion;

    fn call_args(code: &str) -> Vec<Expression> {
        match super::super::parse_expr(code, ByondVersion::LATEST).unwrap() {
            Expression::Base { term, follow } if follow.is_empty() => match term.elem {
                Term::Call(_, args) => args.into_vec(),
                other => panic!("expected call, got {:?}", other),
            },
            other => panic!("expected call expression, got {:?}", other),
        }
    }

    #[test]
    fn safe_access_in_argument_lhs_does_not_make_call_or_list_associative() {
        for expr in [
            "a?.b = 1",
            "a?:b = 1",
            "a?[1] = 1",
            "a?.f() = 1",
            "a?:f() = 1",
            "(a?.b) = 1",
            "((a?[1])) = 1",
            "a?.b = c = 1",
            "(a?.b = c) = 1",
        ] {
            let args = call_args(&format!("f({expr})"));
            assert!(
                !has_assoc_argument(ArgsContext::Proc, &args).unwrap(),
                "proc call should not be associative for {}",
                expr
            );
            assert!(
                !has_assoc_argument(ArgsContext::List, &args).unwrap(),
                "list() should not be associative for {}",
                expr
            );
        }
    }

    #[test]
    fn parenthesized_and_mixed_named_arguments_follow_context_rules() {
        let paren_arg = call_args("f((a = 1))");
        assert!(!has_assoc_argument(ArgsContext::Proc, &paren_arg).unwrap());
        assert!(has_assoc_argument(ArgsContext::List, &paren_arg).unwrap());

        let paren_lhs = call_args("f((a) = 1)");
        assert!(!has_assoc_argument(ArgsContext::Proc, &paren_lhs).unwrap());
        assert!(has_assoc_argument(ArgsContext::List, &paren_lhs).unwrap());

        let paren_safe_arg = call_args("f((a?.b = 1))");
        assert!(!has_assoc_argument(ArgsContext::Proc, &paren_safe_arg).unwrap());
        assert!(!has_assoc_argument(ArgsContext::List, &paren_safe_arg).unwrap());

        for mixed in ["f(a?.b = 1, key = 2)", "f(key = 1, a?.b = 2)"] {
            let args = call_args(mixed);
            assert!(has_assoc_argument(ArgsContext::Proc, &args).unwrap());
            assert!(has_assoc_argument(ArgsContext::List, &args).unwrap());
        }

        for plain in ["f(a.b = 1)", "f(a:b = 1)", "f(a[1] = 1)"] {
            let args = call_args(plain);
            assert!(has_assoc_argument(ArgsContext::Proc, &args).unwrap());
            assert!(has_assoc_argument(ArgsContext::List, &args).unwrap());
        }
    }
}
