use dreammaker::ast::{Follow, ListAccessKind, PropertyAccessKind, UnaryOp};

use crate::{
    compiler::{
        args,
        chain_builder::{ChainBuilder, Field},
        operands,
        procs::After,
        unary, CompileError, Compiler, EvalKind,
    },
    operands::{DMString, GlobalVar, Label, StaticScope, Variable},
    Instruction,
};

pub(super) fn emit(
    compiler: &mut Compiler,
    follow: Vec<Follow>,
    kind: EvalKind,
) -> Result<EvalKind, CompileError> {
    emit_typed(compiler, follow, kind, None)
}

fn callee_var<'a>(
    compiler: &Compiler<'a>,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
    access: PropertyAccessKind,
    name: &str,
) -> Variable {
    super::procs::call_var(super::procs::callee_type(compiler, ty, access, name), name)
}

fn proc_known(
    compiler: &Compiler,
    ty: Option<dreammaker::objtree::TypeRef>,
    access: PropertyAccessKind,
    name: &str,
) -> bool {
    match (ty, access) {
        (Some(t), PropertyAccessKind::Dot) => t.get_proc(name).is_some(),
        _ => super::procs::colon_proc_type(compiler, ty, name).is_some(),
    }
}

pub(super) fn emit_typed<'a>(
    compiler: &mut Compiler<'a>,
    follow: Vec<Follow>,
    kind: EvalKind,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
) -> Result<EvalKind, CompileError> {
    emit_after(compiler, follow, kind, ty, After::Typed)
}

pub(super) fn emit_after<'a>(
    compiler: &mut Compiler<'a>,
    follow: Vec<Follow>,
    kind: EvalKind,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
    after: After,
) -> Result<EvalKind, CompileError> {
    let mut kind = match kind {
        EvalKind::Flag { .. } if !follow.is_empty() => compiler.emit_move_to_stack(kind)?,
        kind => kind,
    };
    let mut ty = ty;
    let mut elem_ty = compiler.list_elem_type.take();
    let safe_place = std::mem::take(&mut compiler.safe_place);
    let value_discarded = std::mem::take(&mut compiler.value_discarded);
    let place = std::mem::take(&mut compiler.place);

    let mut field_buffer = vec![];

    let mut after = after;
    let mut named =
        super::procs::names_variable(compiler, &kind) || (after == After::Call && ty.is_some());
    let mut follow = follow.into_iter();
    while let Some(sub_expr) = follow.next() {
        let before = std::mem::replace(&mut after, After::of(&sub_expr));
        let receiver_named = std::mem::replace(&mut named, false);
        let more_fields = matches!(
            follow.as_slice().first(),
            Some(
                Follow::Field(PropertyAccessKind::Dot | PropertyAccessKind::Colon, _)
                    | Follow::Call(PropertyAccessKind::Dot | PropertyAccessKind::Colon, _, _)
            )
        );
        if is_safe(&sub_expr) && !safe_place {
            kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
            compiler.emit_move_to_stack(kind)?;
            return emit_safe(compiler, sub_expr, follow.collect(), ty, before);
        }
        let global_field = compiler.global_field;
        if matches!(
            sub_expr,
            Follow::Field(..) | Follow::Call(..) | Follow::StaticField(_)
        ) && !(matches!(kind, EvalKind::Global) && matches!(sub_expr, Follow::Field(..)))
        {
            compiler.global_field = true;
        }
        if !matches!(sub_expr, Follow::Field(..) | Follow::Index(..)) {
            elem_ty = None;
        }
        match sub_expr {
            Follow::Field(access_kind, ident) => {
                let global_head = matches!(kind, EvalKind::Global) && field_buffer.is_empty();
                if global_head
                    && !compiler.debugger
                    && !super::procs::is_root_global(compiler, ident.as_str())
                {
                    return Err(CompileError::UndefinedVar(format!(
                        "global{access_kind}{ident}"
                    )));
                }
                if access_kind == PropertyAccessKind::Colon
                    && matches!(before, After::Typed | After::Loose)
                    && !compiler.debugger
                    && super::procs::falls_back_to_another_types_global(
                        compiler,
                        ty,
                        ident.as_str(),
                    )
                {
                    return Err(CompileError::UnsupportedStatement(TYPED_COLON_FALLBACK));
                }
                let field_ty =
                    super::procs::field_var(compiler, ty, access_kind, ident.as_str(), before);
                let receiver = (ty, before);
                if !global_head {
                    super::procs::check_field(
                        compiler,
                        before,
                        receiver_named,
                        access_kind,
                        ident.as_str(),
                        field_ty.is_some(),
                    )?;
                    after = before.after_field(ty);
                }
                named = global_head
                    || (receiver_named && super::procs::names_declared(receiver, ident.as_str()));
                ty =
                    field_ty.and_then(|d| super::procs::declared_type(compiler, &d.get().var_type));
                elem_ty = field_ty.and_then(|d| {
                    super::procs::list_elem_type(compiler, &d.get().var_type.type_path.to_string())
                });
                if matches!(kind, EvalKind::Global) && field_buffer.is_empty() && field_ty.is_none()
                {
                    ty = compiler
                        .proc
                        .tree
                        .root()
                        .get_var_declaration(ident.as_str())
                        .and_then(|d| super::procs::declared_type(compiler, &d.get().var_type));
                }
                if let Some(decl) = field_ty {
                    let is_static = super::procs::is_global_member(&decl)
                        && matches!(
                            access_kind,
                            PropertyAccessKind::Dot | PropertyAccessKind::Colon
                        );
                    let scope = decl.ty().get().path.clone();
                    if is_static && more_fields {
                        field_buffer.push(Field::Static(GlobalVar::named(
                            ident.as_str().as_bytes(),
                            Some(StaticScope::of_type(&scope)),
                        )));
                        continue;
                    }
                    if is_static
                        && matches!(
                            kind,
                            EvalKind::Var(_) | EvalKind::Field(..) | EvalKind::Global
                        )
                    {
                        compiler.global_field = global_field;
                        field_buffer.clear();
                        kind = EvalKind::Var(Variable::Global(GlobalVar::named(
                            ident.as_str().as_bytes(),
                            Some(StaticScope::of_type(&scope)),
                        )));
                        continue;
                    }
                    if is_static && matches!(kind, EvalKind::Stack | EvalKind::ListRef) {
                        compiler.emit_move_to_stack(kind)?;
                        compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                        field_buffer.clear();
                        kind = EvalKind::Var(Variable::Global(GlobalVar::named(
                            ident.as_str().as_bytes(),
                            Some(StaticScope::of_type(&scope)),
                        )));
                        continue;
                    }
                }
                match access_kind {
                    PropertyAccessKind::Dot
                    | PropertyAccessKind::Colon
                    | PropertyAccessKind::Scope => {
                        field_buffer.push(super::procs::field_of(
                            compiler,
                            receiver,
                            ident.into_owned(),
                        ));
                    }

                    PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon => {
                        kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                        compiler.emit_move_to_stack(kind)?;

                        let short_circuit = compiler.short_circuit();
                        compiler
                            .emit_ins(Instruction::SetCacheJmpIfNull(Label::Named(short_circuit)));

                        kind = EvalKind::Field(
                            ChainBuilder::begin(Variable::Cache),
                            super::procs::field_of(compiler, receiver, ident.into_owned()),
                        );
                    }
                }
            }

            Follow::Index(access_kind, expr) => {
                ty = elem_ty.take();
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;

                match access_kind {
                    ListAccessKind::Normal => {
                        compiler.emit_move_to_stack(kind)?;

                        let expr = compiler.emit_expr(*expr)?;
                        compiler.emit_move_to_stack(expr)?;

                        kind = EvalKind::ListRef;
                    }

                    ListAccessKind::Safe => {
                        compiler.emit_move_to_stack(kind)?;

                        let short_circuit = compiler.short_circuit();
                        compiler
                            .emit_ins(Instruction::SetCacheJmpIfNull(Label::Named(short_circuit)));
                        compiler.emit_ins(Instruction::GetVar(Variable::Cache));

                        let expr = compiler.emit_expr(*expr)?;
                        compiler.emit_move_to_stack(expr)?;

                        kind = EvalKind::ListRef;
                    }
                }
            }

            Follow::Call(index_kind, ident, args) => {
                let receiver_ty = ty.take();
                let arg_count = args.len() as u32;
                let global_call = matches!(kind, EvalKind::Global) && field_buffer.is_empty();
                (ty, after) = super::procs::call_result(
                    compiler,
                    match global_call {
                        true => Some(compiler.proc.tree.root()),
                        false => receiver_ty,
                    },
                    index_kind,
                    &ident,
                );
                named = ty.is_some();

                match index_kind {
                    PropertyAccessKind::Dot
                    | PropertyAccessKind::Colon
                    | PropertyAccessKind::Scope
                        if global_call =>
                    {
                        match args::emit(compiler, args::ArgsContext::Proc, args.into_vec())? {
                            args::ArgsResult::Normal => {
                                compiler.emit_ins(Instruction::CallGlob(
                                    arg_count,
                                    operands::Proc(format!("/proc/{}", ident)),
                                ));
                            }

                            args::ArgsResult::Assoc => {
                                compiler.emit_ins(Instruction::NewAssocList(arg_count));
                                compiler.emit_ins(Instruction::CallGlobalArgList(operands::Proc(
                                    format!("/proc/{}", ident),
                                )));
                            }

                            args::ArgsResult::ArgList => {
                                compiler.emit_ins(Instruction::CallGlobalArgList(operands::Proc(
                                    format!("/proc/{}", ident),
                                )));
                            }
                        }
                    }

                    access @ (PropertyAccessKind::Dot | PropertyAccessKind::Colon)
                        if compiler.debugger
                            && !proc_known(compiler, receiver_ty, access, &ident) =>
                    {
                        kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                        compiler.emit_move_to_stack(kind)?;
                        compiler.emit_ins(Instruction::PushVal(crate::Value::DMString(DMString(
                            ident.as_bytes().to_vec(),
                        ))));
                        match args::emit(compiler, args::ArgsContext::Proc, args.into_vec())? {
                            args::ArgsResult::Normal => {
                                compiler.emit_ins(Instruction::CallName(arg_count))
                            }
                            args::ArgsResult::Assoc => {
                                compiler.emit_ins(Instruction::NewAssocList(arg_count));
                                compiler.emit_ins(Instruction::CallNameArgList);
                            }
                            args::ArgsResult::ArgList => {
                                compiler.emit_ins(Instruction::CallNameArgList)
                            }
                        }
                    }

                    access @ (PropertyAccessKind::Dot
                    | PropertyAccessKind::Colon
                    | PropertyAccessKind::Scope)
                        if !field_buffer.is_empty()
                            || matches!(kind, EvalKind::Var(_) | EvalKind::Field(..)) =>
                    {
                        let callee = callee_var(compiler, receiver_ty, access, &ident);
                        let mut parked = matches!(kind, EvalKind::Stack | EvalKind::ListRef);
                        kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                        parked |= !matches!(kind, EvalKind::Var(_) | EvalKind::Field(..));
                        let builder = match kind {
                            EvalKind::Var(var) => ChainBuilder::begin(var),
                            EvalKind::Field(mut builder, field) => {
                                builder.append(field);
                                builder
                            }
                            other => {
                                compiler.emit_move_to_stack(other)?;
                                compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                                ChainBuilder::begin(Variable::Cache)
                            }
                        };
                        if parked {
                            compiler.emit_ins(Instruction::PushCache);
                        }
                        let args_start = compiler.nodes.len();
                        let explicit_src = std::mem::take(&mut compiler.explicit_src);
                        let count = compiler.emit_call_args(args.into_vec())?;
                        compiler.explicit_src = explicit_src;
                        if parked {
                            compiler.emit_ins(Instruction::PopCache);
                        }
                        let var = builder.get_leaf(callee);
                        let receiver_in_cache = !parked && receiver_in_cache(&var);
                        if value_discarded && !parked && follow.as_slice().is_empty() {
                            compiler.emit_ins(Instruction::CallStatement(var, count));
                        } else {
                            compiler.emit_ins(Instruction::Call(var, count));
                        }
                        compiler.record_call(args_start, receiver_in_cache);
                    }

                    access @ (PropertyAccessKind::Dot
                    | PropertyAccessKind::Colon
                    | PropertyAccessKind::Scope) => {
                        let callee = callee_var(compiler, receiver_ty, access, &ident);
                        kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                        compiler.emit_move_to_stack(kind)?;

                        compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                        compiler.emit_ins(Instruction::PushCache);

                        let args_start = compiler.nodes.len();
                        let count = compiler.emit_call_args(args.into_vec())?;
                        compiler.emit_ins(Instruction::PopCache);
                        compiler.emit_ins(Instruction::Call(callee, count));
                        compiler.record_call(args_start, false);
                    }

                    PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon => {
                        kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                        compiler.emit_move_to_stack(kind)?;

                        let short_circuit = compiler.short_circuit();
                        compiler
                            .emit_ins(Instruction::SetCacheJmpIfNull(Label::Named(short_circuit)));

                        compiler.emit_ins(Instruction::PushCache);

                        let args_start = compiler.nodes.len();
                        let count = compiler.emit_call_args(args.into_vec())?;
                        compiler.emit_ins(Instruction::PopCache);
                        compiler.emit_ins(Instruction::Call(
                            Variable::DynamicProc(super::dynamic_name(&ident)),
                            count,
                        ));
                        compiler.record_call(args_start, false);
                    }
                }

                kind = EvalKind::Stack;
            }

            Follow::Unary(op) => {
                ty = None;
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                kind = unary::emit(compiler, vec![op], kind)?;
            }

            Follow::StaticField(ident) => {
                if ty.is_none()
                    && receiver_named
                    && field_buffer.is_empty()
                    && matches!(kind, EvalKind::Var(_))
                    && !compiler.debugger
                {
                    compiler.warn(
                        crate::diagnostic::Id::ScopeOnUntypedVariable,
                        SCOPE_ON_UNTYPED_VARIABLE,
                    );
                }
                let decl = super::procs::scope_var(compiler, ty, ident.as_str());
                let static_scope = decl
                    .filter(super::procs::is_global_member)
                    .map(|d| d.ty().get().path.clone());
                let is_static = static_scope.is_some();
                let mut names = vec![ident.as_str()];
                for f in follow.as_slice() {
                    match f {
                        Follow::StaticField(name) => names.push(name.as_str()),
                        _ => break,
                    }
                }
                let leads_to_static = !is_static
                    && (2..=names.len()).any(|n| {
                        super::procs::static_chain(compiler, ty, &names[..n])
                            .is_some_and(|d| super::procs::is_global_member(&d))
                    });
                if leads_to_static {
                    ty =
                        decl.and_then(|d| super::procs::declared_type(compiler, &d.get().var_type));
                    continue;
                }
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                if is_static {
                    if kind == EvalKind::Stack {
                        compiler.emit_ins(Instruction::Pop);
                    }
                    kind = EvalKind::Var(Variable::Global(GlobalVar::named(
                        ident.as_str().as_bytes(),
                        static_scope.as_deref().map(StaticScope::of_type),
                    )));
                } else if decl.is_some()
                    && updates_scoped_variable(compiler, place, follow.as_slice())
                {
                    warn_scoped_variable_change(compiler, follow.as_slice());
                    compiler.emit_move_to_stack(kind)?;
                    compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                    kind = EvalKind::Field(
                        ChainBuilder::begin(Variable::Cache),
                        super::procs::field_of(
                            compiler,
                            (ty, After::Typed),
                            ident.as_str().to_owned(),
                        ),
                    );
                } else {
                    compiler.emit_move_to_stack(kind)?;
                    compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                    compiler.emit_ins(Instruction::GetVar(Variable::Initial(Box::new(
                        Variable::Field(DMString(ident.as_str().into())),
                    ))));
                    kind = EvalKind::Stack;
                }
                ty = decl.and_then(|d| super::procs::declared_type(compiler, &d.get().var_type));
            }

            Follow::ProcReference(_) => {
                return Err(CompileError::UnsupportedStatement(
                    "`type::proc()` without a constant type path",
                ))
            }
        }
    }

    kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
    Ok(kind)
}

pub(super) fn last_scoped_static_after<'a>(
    compiler: &Compiler<'a>,
    start: (Option<dreammaker::objtree::TypeRef<'a>>, After),
    follows: &[Follow],
) -> Option<(usize, Variable, Option<dreammaker::objtree::TypeRef<'a>>)> {
    let (at, decl) = super::procs::last_scoped_static_after(compiler, start, follows)?;
    let Follow::StaticField(name) = &follows[at] else {
        unreachable!()
    };
    let var = Variable::Global(GlobalVar::named(
        name.as_str().as_bytes(),
        Some(StaticScope::of_type(&decl.ty().get().path)),
    ));
    Some((
        at,
        var,
        super::procs::declared_type(compiler, &decl.get().var_type),
    ))
}

pub(super) fn emit_from_cache<'a>(
    compiler: &mut Compiler<'a>,
    mut follows: Vec<Follow>,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
    after: After,
) -> Result<EvalKind, CompileError> {
    let Some((at, var, ty)) = last_scoped_static_after(compiler, (ty, after), &follows) else {
        return emit_after(compiler, follows, EvalKind::Var(Variable::Cache), ty, after);
    };
    follows.drain(..=at);
    let kind = scoped_static_receiver(compiler, EvalKind::Var(var), &follows)?;
    emit_after(compiler, follows, kind, ty, After::Typed)
}

pub(super) fn holds_scoped_static(
    compiler: &Compiler,
    place: &dreammaker::ast::Expression,
) -> bool {
    let dreammaker::ast::Expression::Base { follow, .. } = place else {
        return false;
    };
    super::procs::last_scoped_static(compiler, place).is_some_and(|(at, _)| at + 1 == follow.len())
}

const SCOPED_DEREF_BUG: &str = "`*` on a non-static `::` variable (such as `*a::v`): before BYOND build 516.1668, DreamMaker dereferences the object's own variable even though `a::v` reads the default value";
const SCOPED_DEREF_OURS: &str = ", and dmasm reproduces this behavior";

pub(super) fn warn_scoped_variable_deref(compiler: &Compiler) {
    compiler.warn_bug(
        crate::diagnostic::Id::ByondScopedVariableDeref,
        SCOPED_DEREF_BUG,
        SCOPED_DEREF_OURS,
    );
}

pub(super) fn rewrites_scoped_static(compiler: &Compiler, place: bool, rest: &[Follow]) -> bool {
    use UnaryOp::{Dereference, PostDecr, PostIncr, PreDecr, PreIncr, Reference};
    match rest.first() {
        None => place,
        Some(Follow::Unary(Dereference)) => !compiler.byond.derefs_computed_place_value(),
        Some(Follow::Unary(op)) => {
            matches!(op, PreIncr | PostIncr | PreDecr | PostDecr | Reference)
        }
        Some(_) => false,
    }
}

const TYPED_COLON_FALLBACK: &str = "`:` on a typed value whose type and subtypes do not declare the name, when another type declares it as `static` or `const` (such as `x:CGI` with `var/atom/x`): DreamMaker reads a plain field if the name is built-in, or refuses it as undefined";

const SCOPED_UPDATE_BUG: &str =
    "in-place update of a non-static `::` variable (such as `a::v++`): DreamMaker modifies the object's own variable even though `a::v` reads the default value";
const SCOPED_UPDATE_OURS: &str = ", and dmasm reproduces this behavior";

pub(super) fn warn_scoped_variable_update(compiler: &Compiler) {
    compiler.warn_bug(
        crate::diagnostic::Id::ByondScopedVariableUpdate,
        SCOPED_UPDATE_BUG,
        SCOPED_UPDATE_OURS,
    );
}

pub(super) fn warn_scoped_variable_change(compiler: &Compiler, rest: &[Follow]) {
    match rest.first() {
        Some(Follow::Unary(UnaryOp::Dereference)) => warn_scoped_variable_deref(compiler),
        _ => warn_scoped_variable_update(compiler),
    }
}

pub(super) fn updates_scoped_variable(compiler: &Compiler, place: bool, rest: &[Follow]) -> bool {
    !matches!(rest.first(), Some(Follow::Unary(UnaryOp::Reference)))
        && rewrites_scoped_static(compiler, place, rest)
}

pub(super) fn scoped_static_receiver(
    compiler: &mut Compiler,
    kind: EvalKind,
    rest: &[Follow],
) -> Result<EvalKind, CompileError> {
    use PropertyAccessKind::{Colon, Dot};
    match rest.first() {
        Some(Follow::Field(Dot | Colon, _) | Follow::Call(Dot | Colon, ..)) => {
            compiler.emit_move_to_stack(kind)
        }
        Some(Follow::Unary(UnaryOp::Dereference))
            if compiler.byond.derefs_computed_place_value() =>
        {
            compiler.emit_move_to_stack(kind)
        }
        _ => Ok(kind),
    }
}

fn commit_field_buffer(
    compiler: &mut Compiler,
    kind: EvalKind,
    field_chain: &mut Vec<Field>,
) -> Result<EvalKind, CompileError> {
    if field_chain.is_empty() {
        return Ok(kind);
    }

    let mut builder = match kind {
        EvalKind::Stack => {
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));
            ChainBuilder::begin(Variable::Cache)
        }

        kind @ (EvalKind::ListRef | EvalKind::Flag { .. }) => {
            compiler.emit_move_to_stack(kind)?;
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));
            ChainBuilder::begin(Variable::Cache)
        }

        EvalKind::Range => return Err(CompileError::UnexpectedRange),
        EvalKind::ArgList => return Err(CompileError::UnexpectedArgList),

        EvalKind::Global => {
            let name = match field_chain.remove(0) {
                Field::Named(name) | Field::Constant(name) => name,
                Field::Static(global) => {
                    return commit_field_buffer(
                        compiler,
                        EvalKind::Var(Variable::Global(global)),
                        field_chain,
                    )
                }
            };
            if let Some(scope) = compiler.expr_scope {
                if name == "vars" && (scope.global)("vars").is_none() {
                    if let Some(index) = compiler.params.iter().rposition(|x| *x == scope.globals) {
                        compiler.emit_ins(Instruction::GetVar(Variable::Arg(index as u32)));
                        return commit_field_buffer(compiler, EvalKind::Stack, field_chain);
                    }
                }
                let kind = compiler.emit_global_by_name(&name)?;
                return commit_field_buffer(compiler, kind, field_chain);
            }
            let var =
                Variable::Global(GlobalVar::named(name.as_bytes(), Some(StaticScope::Global)));
            return commit_field_buffer(compiler, EvalKind::Var(var), field_chain);
        }

        EvalKind::Field(mut builder, field) => {
            builder.append(field);
            builder
        }

        EvalKind::Var(var) => ChainBuilder::begin(var),
    };

    let last_field = field_chain.pop().unwrap();

    for field in field_chain.drain(..) {
        builder.append(field);
    }

    Ok(EvalKind::Field(builder, last_field))
}

fn is_safe(follow: &Follow) -> bool {
    matches!(
        follow,
        Follow::Field(
            PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
            _
        ) | Follow::Call(
            PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
            _,
            _
        ) | Follow::Index(ListAccessKind::Safe, _)
    )
}

fn emit_safe<'a>(
    compiler: &mut Compiler<'a>,
    first: Follow,
    mut rest: Vec<Follow>,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
    after: After,
) -> Result<EvalKind, CompileError> {
    let mut unary = vec![];
    while let Some(Follow::Unary(_)) = rest.last() {
        unary.insert(0, rest.pop().unwrap());
    }
    if let [Follow::Unary(
        op @ (UnaryOp::PreIncr | UnaryOp::PostIncr | UnaryOp::PreDecr | UnaryOp::PostDecr),
    ), applied @ ..] = unary.as_slice()
    {
        if !matches!(applied.first(), Some(Follow::Unary(UnaryOp::Dereference))) {
            let op = *op;
            let applied = applied.to_vec();
            let mut follows = vec![first.clone()];
            follows.extend(rest.iter().cloned());
            let step = move |var: Variable| {
                vec![match op {
                    UnaryOp::PreIncr => Instruction::PreInc(var),
                    UnaryOp::PostIncr => Instruction::PostInc(var),
                    UnaryOp::PreDecr => Instruction::PreDec(var),
                    _ => Instruction::PostDec(var),
                }]
            };
            let write = super::statements::SafeWrite::Change(&step);
            if let Some(chain) = super::statements::safe_chain(&follows) {
                if chain.writable(&write) {
                    let static_var = super::statements::static_member(
                        compiler,
                        ty,
                        &follows,
                        matches!(follows.last(), Some(Follow::Index(..))),
                        after,
                    );
                    super::statements::emit_safe_chain_write(
                        compiler,
                        chain,
                        (ty, after),
                        static_var,
                        None,
                        write,
                        true,
                    )?;
                    if applied.is_empty() {
                        return Ok(EvalKind::Stack);
                    }
                    return emit(compiler, applied, EvalKind::Stack);
                }
            }
        }
    }
    let deref_prefix = {
        let mut i = 0;
        let inner_change = match unary.first() {
            Some(Follow::Unary(
                op @ (UnaryOp::PostIncr | UnaryOp::PostDecr | UnaryOp::PreIncr | UnaryOp::PreDecr),
            )) => {
                i = 1;
                Some(*op)
            }
            _ => None,
        };
        let deref_start = i;
        while matches!(unary.get(i), Some(Follow::Unary(UnaryOp::Dereference))) {
            i += 1;
        }
        (i > deref_start).then_some((inner_change, i - deref_start, &unary[i..]))
    };
    if let Some((inner_change, derefs, applied)) = deref_prefix {
        let (change, applied) = match applied {
            [Follow::Unary(
                outer @ (UnaryOp::PreIncr
                | UnaryOp::PostIncr
                | UnaryOp::PreDecr
                | UnaryOp::PostDecr),
            ), applied @ ..] => (Some(*outer), applied),
            _ => (None, applied),
        };
        let mut place = vec![first.clone()];
        place.extend(rest.iter().cloned());
        let static_var = super::statements::static_member(
            compiler,
            ty,
            &place,
            matches!(place.last(), Some(Follow::Index(..))),
            after,
        );
        if let Some(op) = inner_change {
            place.push(Follow::Unary(op));
        }
        for _ in 0..derefs {
            place.push(Follow::Unary(UnaryOp::Dereference));
        }
        let step = move |var: Variable| {
            vec![match change {
                None => Instruction::GetVar(var),
                Some(UnaryOp::PreIncr) => Instruction::PreInc(var),
                Some(UnaryOp::PostIncr) => Instruction::PostInc(var),
                Some(UnaryOp::PreDecr) => Instruction::PreDec(var),
                Some(_) => Instruction::PostDec(var),
            }]
        };
        let write = super::statements::SafeWrite::Change(&step);
        if let Some(chain) = super::statements::safe_chain(&place) {
            if chain.writable(&write) {
                let applied = applied.to_vec();
                super::statements::emit_safe_chain_write(
                    compiler,
                    chain,
                    (ty, after),
                    static_var,
                    None,
                    write,
                    true,
                )?;
                if applied.is_empty() {
                    return Ok(EvalKind::Stack);
                }
                return emit(compiler, applied, EvalKind::Stack);
            }
        }
    }
    let ends_in_call = matches!(rest.last().unwrap_or(&first), Follow::Call(..));
    let deref_len = match unary.as_slice() {
        [Follow::Unary(UnaryOp::Dereference), Follow::Unary(
            UnaryOp::PreIncr | UnaryOp::PostIncr | UnaryOp::PreDecr | UnaryOp::PostDecr,
        ), ..] => 2,
        [Follow::Unary(UnaryOp::Dereference), ..] => 1,
        _ => 0,
    };
    let deref: Vec<Follow> = match ends_in_call
        && deref_len > 0
        && compiler.byond.derefs_safe_chain_before_restoring_cache()
    {
        true => unary.drain(..deref_len).collect(),
        false => vec![],
    };
    let kind = emit_safe_inner(compiler, first, rest, ty, after, deref)?;
    if unary.is_empty() {
        return Ok(kind);
    }
    emit(compiler, unary, kind)
}

fn call_on_kept_receiver(
    compiler: &mut Compiler,
    kind: EvalKind,
    args: Vec<dreammaker::ast::Expression>,
    var: Variable,
) -> Result<EvalKind, CompileError> {
    let builder = match kind {
        EvalKind::Var(var) => ChainBuilder::begin(var),
        EvalKind::Field(mut builder, field) => {
            builder.append(field);
            builder
        }
        other => {
            compiler.emit_move_to_stack(other)?;
            compiler.emit_ins(Instruction::SetVar(Variable::Cache));
            ChainBuilder::begin(Variable::Cache)
        }
    };
    compiler.emit_ins(Instruction::PushCache);
    let args_start = compiler.nodes.len();
    let count = compiler.emit_call_args(args)?;
    compiler.emit_ins(Instruction::PopCache);
    compiler.emit_ins(Instruction::Call(builder.get_leaf(var), count));
    compiler.record_call(args_start, false);
    Ok(EvalKind::Stack)
}

fn emit_safe_inner<'a>(
    compiler: &mut Compiler<'a>,
    first: Follow,
    rest: Vec<Follow>,
    ty: Option<dreammaker::objtree::TypeRef<'a>>,
    after: After,
    mut deref: Vec<Follow>,
) -> Result<EvalKind, CompileError> {
    let end = compiler.new_label();
    compiler.emit_ins(Instruction::SetCacheJmpIfNull(Label::Named(end.clone())));

    let ty = match first {
        Follow::Field(PropertyAccessKind::SafeColon, _)
        | Follow::Call(PropertyAccessKind::SafeColon, ..) => None,
        _ => ty,
    };
    let mut follows = vec![match first {
        Follow::Field(PropertyAccessKind::SafeColon, ident) => {
            Follow::Field(PropertyAccessKind::Colon, ident)
        }
        Follow::Field(_, ident) => Follow::Field(PropertyAccessKind::Dot, ident),
        Follow::Call(PropertyAccessKind::SafeColon, ident, args) => {
            Follow::Call(PropertyAccessKind::Colon, ident, args)
        }
        Follow::Call(_, ident, args) => Follow::Call(PropertyAccessKind::Dot, ident, args),
        Follow::Index(_, expr) => Follow::Index(ListAccessKind::Normal, expr),
        other => other,
    }];
    follows.extend(rest);

    let plain = follows.iter().all(|f| {
        matches!(
            f,
            Follow::Field(PropertyAccessKind::Dot | PropertyAccessKind::Colon, _)
        )
    });
    if plain {
        let kind = emit_after(compiler, follows, EvalKind::Var(Variable::Cache), ty, after)?;
        compiler.emit_move_to_stack(kind)?;
        compiler.emit_label(end);
        return Ok(EvalKind::Stack);
    }

    compiler.emit_ins(Instruction::PushCache);
    let mut popped = false;
    let mut called = false;
    let mut kind = EvalKind::Var(Variable::Cache);
    let mut field_buffer: Vec<Field> = vec![];
    let mut ty = ty;
    let mut after = after;
    if let Some((at, var, static_ty)) = last_scoped_static_after(compiler, (ty, after), &follows) {
        ty = static_ty;
        after = After::Typed;
        follows.drain(..=at);
        kind = scoped_static_receiver(compiler, EvalKind::Var(var), &follows)?;
    }
    let mut named = super::procs::names_variable(compiler, &kind);
    let mut it = follows.into_iter();
    while let Some(f) = it.next() {
        let before = std::mem::replace(&mut after, After::of(&f));
        let receiver_named = std::mem::replace(&mut named, false);
        if is_safe(&f) {
            kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
            compiler.emit_move_to_stack(kind)?;
            let rest = it.by_ref().chain(std::mem::take(&mut deref)).collect();
            kind = emit_safe(compiler, f, rest, ty, before)?;
            break;
        }
        let receiver_ty = ty;
        ty = None;
        match f {
            Follow::Field(access_kind, ident) => {
                let decl = super::procs::field_var(
                    compiler,
                    receiver_ty,
                    access_kind,
                    ident.as_str(),
                    before,
                );
                named = receiver_named
                    && super::procs::names_declared((receiver_ty, before), ident.as_str());
                super::procs::check_field(
                    compiler,
                    before,
                    receiver_named,
                    access_kind,
                    ident.as_str(),
                    decl.is_some(),
                )?;
                after = before.after_field(receiver_ty);
                ty = decl.and_then(|d| super::procs::declared_type(compiler, &d.get().var_type));
                match decl {
                    Some(decl) if super::procs::is_global_member(&decl) => {
                        if matches!(kind, EvalKind::Stack | EvalKind::ListRef) {
                            compiler.emit_move_to_stack(kind)?;
                            compiler.emit_ins(Instruction::SetVar(Variable::Cache));
                        }
                        field_buffer.clear();
                        let scope = decl.ty().get().path.clone();
                        kind = EvalKind::Var(Variable::Global(GlobalVar::named(
                            ident.as_str().as_bytes(),
                            Some(StaticScope::of_type(&scope)),
                        )));
                    }
                    _ => field_buffer.push(Field::Named(ident.into_owned())),
                }
            }
            Follow::Call(access, ident, args) if !called => {
                called = true;
                (ty, after) = super::procs::call_result(compiler, receiver_ty, access, &ident);
                named = ty.is_some();
                let rooted_in_value =
                    !field_buffer.is_empty() && matches!(kind, EvalKind::Stack | EvalKind::ListRef);
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                let computed =
                    rooted_in_value || !matches!(kind, EvalKind::Var(_) | EvalKind::Field(..));
                if computed {
                    let var = callee_var(compiler, receiver_ty, access, &ident);
                    kind = call_on_kept_receiver(compiler, kind, args.into_vec(), var)?;
                    continue;
                }
                let builder = match kind {
                    EvalKind::Var(var) => ChainBuilder::begin(var),
                    EvalKind::Field(mut builder, field) => {
                        builder.append(field);
                        builder
                    }
                    _ => unreachable!("a computed receiver"),
                };
                let start = compiler.nodes.len();
                let count = compiler.emit_call_args(args.into_vec())?;
                let touched = compiler.nodes[start..].iter().any(|n| {
                    matches!(n, crate::Node::Instruction(i, _) if super::procs::touches_cache(i))
                });
                let pop = touched || it.as_slice().is_empty() && deref.is_empty();
                if touched && !it.as_slice().is_empty() {
                    compiler.warn_bug(
                        crate::diagnostic::Id::ByondSafeChainReceiver,
                        super::statements::SAFE_RECEIVER_BUG,
                        super::statements::SAFE_RECEIVER_OURS,
                    );
                }
                if pop {
                    compiler.emit_ins(Instruction::PopCache);
                    popped = true;
                }
                let var = callee_var(compiler, receiver_ty, access, &ident);
                compiler.emit_ins(Instruction::Call(builder.get_leaf(var), count));
                kind = EvalKind::Stack;
            }
            Follow::Call(access, ident, args) => {
                (ty, after) = super::procs::call_result(compiler, receiver_ty, access, &ident);
                named = ty.is_some();
                let rooted_in_value =
                    !field_buffer.is_empty() && matches!(kind, EvalKind::Stack | EvalKind::ListRef);
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                if rooted_in_value {
                    let var = callee_var(compiler, receiver_ty, access, &ident);
                    kind = call_on_kept_receiver(compiler, kind, args.into_vec(), var)?;
                    continue;
                }
                kind = emit_after(
                    compiler,
                    vec![Follow::Call(access, ident, args)],
                    kind,
                    receiver_ty,
                    before,
                )?;
            }
            Follow::StaticField(ident) => {
                let decl = super::procs::scope_var(compiler, receiver_ty, ident.as_str());
                if !decl.is_some_and(|decl| super::procs::is_global_member(&decl)) {
                    compiler.warn_bug(
                        crate::diagnostic::Id::ByondSafeScopeReceiver,
                        "`::` on a variable after `?.` (such as `a?.b::c`): DreamMaker reads the initial value of `a`'s variable instead of `b`'s",
                        ", whereas dmasm reads `b`'s",
                    );
                }
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                let rest = std::iter::once(Follow::StaticField(ident)).chain(it.by_ref());
                kind = emit_after(compiler, rest.collect(), kind, receiver_ty, before)?;
            }
            other => {
                kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
                kind = emit(compiler, vec![other], kind)?;
            }
        }
    }
    kind = commit_field_buffer(compiler, kind, &mut field_buffer)?;
    compiler.emit_move_to_stack(kind)?;
    if !popped {
        compiler.emit_ins(Instruction::PopCache);
    }
    if !deref.is_empty() {
        compiler.emit_ins(Instruction::SetVar(Variable::CacheKey));
        let place = Variable::PtrDeref(Box::new(Variable::CacheKey));
        compiler.emit_ins(match deref.get(1) {
            Some(Follow::Unary(UnaryOp::PreIncr)) => Instruction::PreInc(place),
            Some(Follow::Unary(UnaryOp::PostIncr)) => Instruction::PostInc(place),
            Some(Follow::Unary(UnaryOp::PreDecr)) => Instruction::PreDec(place),
            Some(Follow::Unary(UnaryOp::PostDecr)) => Instruction::PostDec(place),
            _ => Instruction::GetVar(place),
        });
    }
    compiler.emit_label(end);
    Ok(EvalKind::Stack)
}

pub(super) fn receiver_in_cache(var: &Variable) -> bool {
    match var {
        Variable::SetCache(base, _) => matches!(
            **base,
            Variable::Cache | Variable::CacheIndex | Variable::Field(_)
        ),
        _ => true,
    }
}

const SCOPE_ON_UNTYPED_VARIABLE: &str = "`::` on a variable with no declared type (such as `u::x` with `var/u`): DreamMaker refuses it as an undefined variable";
