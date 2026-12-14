use std::collections::{HashMap, HashSet};

use dreammaker::ast::Block;
use dreammaker::objtree::{ObjectTree, ProcValue, TypeIndex, TypeRef};

use super::{CompileError, Compiler, EvalKind};
use crate::operands::{DMString, GlobalVar, StaticScope, Variable};
use crate::{Instruction, Node};

pub struct ProcSource<'a> {
    pub tree: &'a ObjectTree,
    pub order: &'a VisitingOrder,
    pub ty: TypeRef<'a>,
    pub name: &'a str,
    pub value: &'a ProcValue,
    pub file: &'a str,
    pub debug_info: bool,
    pub index: Option<usize>,
    pub byond: crate::ByondVersion,
    pub file_names: Option<&'a dyn Fn(dreammaker::FileId) -> String>,
}

#[derive(Debug)]
pub struct CompiledProc {
    pub nodes: Vec<Node>,
    pub locals: Vec<String>,
    pub params: Vec<String>,
    pub statics: Vec<StaticLocal>,
    pub warnings: Vec<crate::diagnostic::Diagnostic>,
    pub byond_bugs: Vec<ByondBug>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByondBug {
    pub id: crate::diagnostic::Id,
    pub line: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct StaticLocal {
    pub name: String,
    pub scope: StaticScope,
    pub value: Option<dreammaker::constants::Constant>,
    pub expression: Option<dreammaker::ast::Expression>,
    pub type_path: String,
    pub constant: bool,
}

const STATIC_LOCAL: u32 = 1 << 31;

#[derive(Clone)]
#[allow(dead_code)]
pub(super) struct ProcCtx<'a> {
    pub tree: &'a ObjectTree,
    pub order: &'a VisitingOrder,
    pub ty: TypeRef<'a>,
    pub next_lines: &'a [(dreammaker::Location, u32)],
    pub next_line: Option<u32>,
    pub end_lines: &'a [(dreammaker::Location, u32)],
    pub operator_lines: &'a [(dreammaker::Location, u32)],
    pub locals: Vec<String>,
    pub local_types: Vec<String>,
    pub param_types: Vec<String>,
    pub scopes: Vec<Vec<(String, u32)>>,
    pub loops: Vec<LoopLabels>,
    pub iterators: u32,
    pub pending_loop_name: Option<(String, String, usize)>,
    pub static_locals: Vec<String>,
    pub statics: Vec<StaticLocal>,
    pub static_local_types: std::collections::HashMap<(String, u32), String>,
    pub clear_new_vars: bool,
    pub try_depth: u32,
    pub label_iterators: std::collections::HashMap<String, u32>,
    pub bare_labels: std::collections::HashSet<String>,
    pub cleanups: Vec<Instruction>,
    pub local_consts: std::collections::HashMap<(String, u32), dreammaker::constants::Constant>,
    pub proc_path: String,
    pub file: String,
    pub file_id: dreammaker::FileId,
    pub file_names: Option<&'a dyn Fn(dreammaker::FileId) -> String>,
    pub header_line: u32,
    pub initializer_later_statics: Vec<String>,
    pub later_statics: Vec<LaterStatics>,
}

#[derive(Clone)]
pub(super) struct LaterStatics {
    pub declared: Vec<((usize, usize), String)>,
    pub at: Option<(usize, usize)>,
}

impl LaterStatics {
    pub fn of_block(block: &[dreammaker::ast::Spanned<dreammaker::ast::Statement>]) -> Self {
        use dreammaker::ast::Statement;
        let mut declared = vec![];
        for (at, statement) in block.iter().enumerate() {
            if let Statement::TryCatch { catch_params, .. } = &statement.elem {
                for var in crate::syntax::catch_declarations(catch_params) {
                    if var.var_type.flags.is_static() || var.var_type.flags.is_const() {
                        declared.push(((at, 0), var.name.to_string()));
                    }
                }
            }
            let vars = match &statement.elem {
                Statement::Var(var) => std::slice::from_ref(&**var),
                Statement::Vars(vars) => &vars[..],
                _ => &[],
            };
            for (nth, var) in vars.iter().enumerate() {
                if var.var_type.flags.is_static() || var.var_type.flags.is_const() {
                    declared.push(((at, nth), var.name.to_string()));
                }
            }
        }
        LaterStatics { declared, at: None }
    }

    fn declares(&self, name: &str) -> bool {
        self.declared
            .iter()
            .any(|(at, declared)| self.at.is_none_or(|here| *at > here) && declared == name)
    }
}

#[derive(Clone)]
pub(super) struct LoopLabels {
    pub name: Option<String>,
    pub cleanups: usize,
    pub break_cleanups: usize,
    pub continue_label: String,
    pub break_label: String,
    pub block: bool,
}

impl ProcCtx<'_> {
    fn find_declared(&self, name: &str) -> Option<u32> {
        self.scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev())
            .find(|(n, _)| n == name)
            .map(|(_, slot)| *slot)
    }

    pub fn find_local(&self, name: &str) -> Option<u32> {
        self.find_declared(name)
            .filter(|slot| slot & STATIC_LOCAL == 0)
    }

    pub fn find_static(&self, name: &str) -> Option<u32> {
        self.find_declared(name)
            .filter(|slot| slot & STATIC_LOCAL != 0)
            .map(|slot| slot & !STATIC_LOCAL)
    }

    pub fn declare_static(
        &mut self,
        name: &str,
        ty: String,
        value: Option<dreammaker::constants::Constant>,
        expression: Option<dreammaker::ast::Expression>,
        constant: bool,
    ) {
        let number = self.static_locals.iter().filter(|s| *s == name).count() as u32;
        self.static_locals.push(name.to_owned());
        self.statics.push(StaticLocal {
            name: name.to_owned(),
            scope: StaticScope::Proc {
                path: self.proc_path.clone(),
                nth: number,
            },
            value,
            expression,
            type_path: ty.clone(),
            constant,
        });
        self.static_local_types
            .insert((name.to_owned(), number), ty);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push((name.to_owned(), number | STATIC_LOCAL));
        }
    }

    pub fn fold_last_static(&mut self, name: &str, value: dreammaker::constants::Constant) {
        let number = self.static_locals.iter().filter(|s| *s == name).count() as u32 - 1;
        self.local_consts.insert((name.to_owned(), number), value);
    }

    pub fn declare_typed_local(&mut self, name: &str, ty: String) -> u32 {
        let slot = self.locals.len() as u32;
        self.locals.push(name.to_owned());
        self.local_types.push(ty);
        self.scopes
            .last_mut()
            .expect("a scope is open")
            .push((name.to_owned(), slot));
        slot
    }
}

pub fn compile_proc(source: &ProcSource) -> Result<CompiledProc, CompileError> {
    compile_proc_as(source, None, &[], None)
}

pub fn compile_proc_as(
    source: &ProcSource,
    proc_path: Option<&str>,
    statics: &[(String, u32, String)],
    value_type: Option<&str>,
) -> Result<CompiledProc, CompileError> {
    compile_static_value(source, proc_path, statics, &[], value_type)
}

pub fn compile_static_value(
    source: &ProcSource,
    proc_path: Option<&str>,
    statics: &[(String, u32, String)],
    later_statics: &[(String, String)],
    value_type: Option<&str>,
) -> Result<CompiledProc, CompileError> {
    if source.order.reparents_engine_type {
        return Err(CompileError::UnsupportedStatement(REPARENTED_ENGINE_TYPE));
    }
    let declared: Vec<&dreammaker::ast::Parameter> = source
        .value
        .parameters
        .iter()
        .filter(|p| !p.absolute && p.name.as_str() != "...")
        .collect();
    let params: Vec<String> = declared
        .iter()
        .map(|p| p.name.as_str().to_owned())
        .collect();
    let param_types = declared
        .iter()
        .map(|p| p.var_type.type_path.to_string())
        .collect();

    let mut ctx = proc_ctx(source, param_types);
    ctx.initializer_later_statics
        .extend(later_statics.iter().map(|(name, _)| name.clone()));
    if let Some(path) = proc_path {
        ctx.proc_path = path.to_owned();
    }
    for (name, number, ty) in statics {
        ctx.scopes[0].push((name.clone(), number | STATIC_LOCAL));
        ctx.static_local_types
            .insert((name.clone(), *number), ty.clone());
    }
    let mut compiler = Compiler::new(params.clone(), ctx);
    compiler.debug_info = source.debug_info;
    compiler.byond = source.byond;
    compiler.emit_ins(Instruction::DbgFile(DMString(
        source.file.as_bytes().to_vec(),
    )));
    compiler.implicit_type =
        value_type.and_then(|ty| super::statements::implied_for(&compiler, ty, ""));

    let empty: Block = Box::new([]);
    let code = source.value.code.as_ref().unwrap_or(&empty);
    super::statements::emit_proc_body(&mut compiler, source, code)?;

    compiler.emit_ins(Instruction::End);
    let ctx = compiler.proc;
    Ok(CompiledProc {
        warnings: compiler.warnings.into_inner(),
        byond_bugs: compiler.byond_bugs.into_inner(),
        nodes: compiler.nodes,
        locals: ctx.locals,
        params,
        statics: ctx.statics,
    })
}

pub fn proc_path(ty: TypeRef, name: &str, first: bool) -> String {
    let ty_path = if ty.is_root() {
        ""
    } else {
        ty.get().path.as_str()
    };
    let declared_here = ty
        .get()
        .procs
        .get(name)
        .and_then(|p| p.declaration.as_ref());
    match declared_here {
        Some(decl) if first => format!("{}/{}/{}", ty_path, decl.kind.name(), name),
        _ => format!("{}/{}", ty_path, name),
    }
}

pub(super) fn proc_ctx<'a>(source: &ProcSource<'a>, param_types: Vec<String>) -> ProcCtx<'a> {
    ProcCtx {
        tree: source.tree,
        order: source.order,
        ty: source.ty,
        next_lines: &source.value.next_lines,
        next_line: None,
        end_lines: &source.value.end_lines,
        operator_lines: &source.value.operator_lines,
        locals: vec![],
        local_types: vec![],
        param_types,
        scopes: vec![vec![]],
        loops: vec![],
        iterators: 0,
        pending_loop_name: None,
        static_locals: vec![],
        statics: vec![],
        static_local_types: Default::default(),
        clear_new_vars: false,
        try_depth: 0,
        label_iterators: Default::default(),
        bare_labels: Default::default(),
        cleanups: vec![],
        local_consts: Default::default(),
        proc_path: {
            let first = source
                .ty
                .get()
                .procs
                .get(source.name)
                .map(|p| match source.index {
                    Some(index) => index == 0,
                    None => std::ptr::eq(&p.value[0], source.value),
                });
            proc_path(source.ty, source.name, first.unwrap_or(false))
        },
        file: source.file.to_owned(),
        file_id: source.value.location.file,
        file_names: source.file_names,
        header_line: source.value.location.line,
        initializer_later_statics: vec![],
        later_statics: vec![],
    }
}

fn later_static(compiler: &Compiler, name: &str) -> bool {
    let ctx = &compiler.proc;
    ctx.later_statics.iter().any(|block| block.declares(name))
        || ctx
            .initializer_later_statics
            .iter()
            .any(|declared| declared == name)
}

pub(super) fn is_later_local(compiler: &Compiler, name: &str) -> bool {
    let ctx = &compiler.proc;
    !compiler.debugger
        && ctx.find_local(name).is_none()
        && !compiler.params.iter().any(|p| p == name)
        && ctx.find_static(name).is_none()
        && later_static(compiler, name)
}

pub(super) fn find_var(compiler: &Compiler, name: &str) -> Option<EvalKind> {
    let ctx = &compiler.proc;
    if let Some(slot) = ctx.find_local(name) {
        return Some(EvalKind::Var(Variable::Local(slot)));
    }
    if let Some(index) = compiler.params.iter().rposition(|x| x == name) {
        return Some(EvalKind::Var(Variable::Arg(index as u32)));
    }
    if let Some(number) = ctx.find_static(name) {
        let scope = StaticScope::Proc {
            path: ctx.proc_path.clone(),
            nth: number,
        };
        return Some(EvalKind::Var(Variable::Global(GlobalVar::named(
            name.as_bytes(),
            Some(scope),
        ))));
    }
    match name {
        "." | "usr" | "src" | "args" | "world" | "caller" | "callee" | "global" => return None,
        _ => {}
    }
    if compiler.debugger {
        return None;
    }
    let mut scope = String::new();
    if !ctx.ty.is_root() {
        if let Some(decl) = member_var(ctx.ty, name) {
            if !is_global_member(&decl) {
                return Some(EvalKind::Field(
                    super::chain_builder::ChainBuilder::begin(Variable::Src),
                    field_of(compiler, (Some(ctx.ty), After::Typed), name.to_owned()),
                ));
            }
            scope = decl.ty().get().path.clone();
        }
    }
    if scope.is_empty() && !is_root_global(compiler, name) {
        return None;
    }
    Some(EvalKind::Var(Variable::Global(GlobalVar::named(
        name.as_bytes(),
        Some(StaticScope::of_type(&scope)),
    ))))
}

pub(super) fn call_var(ty: Option<TypeRef>, name: &str) -> Variable {
    let is_verb = ty
        .and_then(|t| t.get_proc_declaration(name))
        .is_some_and(|d| d.kind == dreammaker::ast::ProcDeclKind::Verb);
    let name = call_name(ty, name);
    if is_verb {
        Variable::DynamicVerb(name)
    } else {
        Variable::DynamicProc(name)
    }
}

pub fn call_name(ty: Option<TypeRef>, name: &str) -> DMString {
    let mut current = ty;
    while let Some(t) = current {
        if let Some(proc) = t.get().procs.get(name) {
            for value in &proc.value {
                for stmt in value.code.iter().flat_map(|c| c.iter()) {
                    if let dreammaker::ast::Statement::Setting {
                        name: setting,
                        value,
                        ..
                    } = &stmt.elem
                    {
                        if setting.as_str() == "name" {
                            if let Some(s) = value.as_term().and_then(|t| match t {
                                dreammaker::ast::Term::String(s) => Some(s.clone()),
                                _ => None,
                            }) {
                                return super::strings::parse(s.as_str())
                                    .unwrap_or_else(|_| DMString(s.as_str().as_bytes().to_vec()));
                            }
                        }
                    }
                }
            }
            if proc.declaration.is_some() {
                break;
            }
        }
        current = t.parent_type();
    }
    super::dynamic_name(name)
}

pub(super) fn emit_bare_call(
    compiler: &mut Compiler,
    ident: &str,
    args: Vec<dreammaker::ast::Expression>,
    value_discarded: bool,
) -> Result<Option<EvalKind>, CompileError> {
    let ctx = &compiler.proc;
    if compiler.debugger {
        return Ok(None);
    }
    let ty = ctx.ty;
    let tree = ctx.tree;
    if !ty.is_root() && ty.get_proc(ident).is_some_and(|p| !p.ty().is_root()) {
        let count = compiler.emit_call_args(args)?;
        let var = Variable::SetCache(Box::new(Variable::Src), Box::new(call_var(Some(ty), ident)));
        compiler.emit_ins(match value_discarded {
            true => Instruction::CallStatement(var, count),
            false => Instruction::Call(var, count),
        });
        return Ok(Some(EvalKind::Stack));
    }
    if tree.root().get_proc(ident).is_some() {
        let path = crate::operands::Proc(format!("/proc/{}", ident));
        let count = args.len() as u32;
        match super::args::emit(compiler, super::args::ArgsContext::Proc, args)? {
            super::args::ArgsResult::Normal => {
                compiler.emit_ins(Instruction::CallGlob(count, path))
            }
            super::args::ArgsResult::Assoc => {
                compiler.emit_ins(Instruction::NewAssocList(count));
                compiler.emit_ins(Instruction::CallGlobalArgList(path));
            }
            super::args::ArgsResult::ArgList => {
                compiler.emit_ins(Instruction::CallGlobalArgList(path))
            }
        }
        return Ok(Some(EvalKind::Stack));
    }
    Ok(None)
}

pub(super) fn member_var<'a>(
    ty: TypeRef<'a>,
    name: &str,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    ty.get_var_declaration(name).filter(|d| !d.ty().is_root())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum After {
    Typed,
    Index,
    Call,
    Loose,
}

impl After {
    pub(super) fn of(follow: &dreammaker::ast::Follow) -> After {
        match follow {
            dreammaker::ast::Follow::Index(..) => After::Index,
            _ => After::Typed,
        }
    }

    pub(super) fn after_field(self, ty: Option<TypeRef>) -> After {
        match self {
            After::Index | After::Loose => After::Loose,
            After::Call if ty.is_none() => After::Loose,
            After::Typed | After::Call => After::Typed,
        }
    }
}

pub(super) fn field_var<'a>(
    compiler: &Compiler<'a>,
    ty: Option<TypeRef<'a>>,
    kind: dreammaker::ast::PropertyAccessKind,
    name: &str,
    after: After,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    use dreammaker::ast::PropertyAccessKind;
    match (kind, after) {
        (PropertyAccessKind::Scope, _) => ty.and_then(|t| member_var(t, name)),
        (_, After::Index) | (PropertyAccessKind::SafeColon, _) => colon_var(compiler, None, name),
        (PropertyAccessKind::Colon, After::Call) => colon_var(compiler, None, name),
        (PropertyAccessKind::Colon, After::Typed | After::Loose) => colon_var(compiler, ty, name),
        (PropertyAccessKind::Dot | PropertyAccessKind::SafeDot, After::Call | After::Loose) => {
            match ty {
                Some(t) => member_var(t, name),
                None => colon_var(compiler, None, name),
            }
        }
        (PropertyAccessKind::Dot | PropertyAccessKind::SafeDot, After::Typed) => {
            ty.and_then(|t| member_var(t, name))
        }
    }
}

pub(super) fn names_variable(compiler: &Compiler, kind: &EvalKind) -> bool {
    use super::chain_builder::Field;
    if let EvalKind::Field(_, Field::Named(name) | Field::Constant(name)) = kind {
        return member_var(compiler.proc.ty, name).is_none_or(|decl| fixes_type(&decl));
    }
    matches!(
        kind,
        EvalKind::Global
            | EvalKind::Field(..)
            | EvalKind::Var(
                Variable::Local(_)
                    | Variable::Arg(_)
                    | Variable::Global(_)
                    | Variable::Src
                    | Variable::Usr
                    | Variable::World
                    | Variable::Args
                    | Variable::Caller
                    | Variable::Callee
            )
    )
}

pub(super) fn check_field(
    compiler: &Compiler,
    after: After,
    named: bool,
    kind: dreammaker::ast::PropertyAccessKind,
    name: &str,
    found: bool,
) -> Result<(), CompileError> {
    use dreammaker::ast::PropertyAccessKind;
    if found || compiler.debugger {
        return Ok(());
    }
    let undefined = match kind {
        PropertyAccessKind::Scope => false,
        PropertyAccessKind::Dot | PropertyAccessKind::SafeDot
            if matches!(after, After::Typed | After::Loose) && !named =>
        {
            colon_var(compiler, None, name).is_none()
        }
        _ => true,
    };
    let access = match kind {
        PropertyAccessKind::Colon | PropertyAccessKind::SafeColon => ":",
        _ => ".",
    };
    match undefined {
        true => Err(CompileError::UndefinedVar(format!("{access}{name}"))),
        false => Ok(()),
    }
}

pub(super) fn declared_on<'a>(
    (ty, after): (Option<TypeRef<'a>>, After),
    name: &str,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    ty.filter(|_| after != After::Index)
        .and_then(|t| member_var(t, name))
}

pub(super) fn names_declared(receiver: (Option<TypeRef>, After), name: &str) -> bool {
    declared_on(receiver, name).is_some_and(|decl| fixes_type(&decl))
}

fn fixes_type(decl: &dreammaker::objtree::VarDeclarationRef) -> bool {
    decl.get().location.file != dreammaker::FileId::BUILTINS
        || !decl.get().var_type.type_path.is_empty()
}

pub(super) fn field_of(
    compiler: &Compiler,
    receiver: (Option<TypeRef>, After),
    name: String,
) -> super::chain_builder::Field {
    let constant = declared_on(receiver, &name).is_some_and(|decl| {
        is_builtin_const_decl(decl.get())
            && (!compiler.debugger || receiver.0.is_some_and(|ty| constant_below(ty, &name)))
    });
    match constant {
        true => super::chain_builder::Field::Constant(name),
        false => super::chain_builder::Field::Named(name),
    }
}

fn constant_below(ty: TypeRef, name: &str) -> bool {
    ty.tree()
        .iter_types()
        .filter(|t| std::iter::successors(Some(*t), |t| t.parent_type()).any(|p| p == ty))
        .filter_map(|t| t.get().vars.get(name)?.declaration.as_ref())
        .all(is_builtin_const_decl)
}

pub(super) fn is_builtin_const_decl(decl: &dreammaker::objtree::VarDeclaration) -> bool {
    decl.var_type.flags.is_const() && decl.location.file == dreammaker::FileId::BUILTINS
}

pub(super) fn call_result<'a>(
    compiler: &Compiler<'a>,
    receiver: Option<TypeRef<'a>>,
    access: dreammaker::ast::PropertyAccessKind,
    name: &str,
) -> (Option<TypeRef<'a>>, After) {
    use dreammaker::ast::ProcReturnType;
    let ty = callee_type(compiler, receiver, access, name);
    let Some(declaration) = ty.and_then(|t| t.get_proc_declaration(name)) else {
        return (None, After::Typed);
    };
    if declaration.location.file == dreammaker::FileId::BUILTINS {
        return (None, After::Typed);
    }
    let returned = match &declaration.return_type {
        ProcReturnType::TypePath(path) => find_type(compiler, &path.to_string()),
        ProcReturnType::InputType(_) => None,
    };
    (returned, After::Call)
}

pub(super) fn start_type<'a>(
    compiler: &Compiler<'a>,
    term: &dreammaker::ast::Term,
) -> (Option<TypeRef<'a>>, After) {
    use dreammaker::ast::{PropertyAccessKind, Term};
    let term = unparenthesised(term);
    match term {
        Term::Call(name, _) => {
            let ctx = &compiler.proc;
            let receiver = match ctx.ty.get_proc(name.as_str()) {
                Some(_) => ctx.ty,
                None => ctx.tree.root(),
            };
            call_result(compiler, Some(receiver), PropertyAccessKind::Dot, name)
        }
        Term::GlobalCall(name, _) => call_result(
            compiler,
            Some(compiler.proc.tree.root()),
            PropertyAccessKind::Dot,
            name,
        ),
        Term::Ident(name) if name.as_str() == "." => (None, After::Loose),
        Term::Ident(_) | Term::GlobalIdent(_) => (term_type(compiler, term), After::Typed),
        Term::List(_) | Term::SizedList(_) => (compiler.proc.tree.find("/list"), After::Typed),
        Term::Alist(_) => (compiler.proc.tree.find("/alist"), After::Typed),
        _ => (None, After::Loose),
    }
}

pub(super) fn colon_var<'a>(
    compiler: &Compiler<'a>,
    ty: Option<TypeRef<'a>>,
    name: &str,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    if let Some(decl) = ty.and_then(|t| member_var(t, name)) {
        return Some(decl);
    }
    ty.and_then(|t| last_declaring(compiler, Some(t), Declared::Var, name))
        .or_else(|| last_declaring(compiler, None, Declared::Var, name))
        .and_then(|t| member_var(t, name))
}

pub(super) fn falls_back_to_another_types_global(
    compiler: &Compiler,
    ty: Option<TypeRef>,
    name: &str,
) -> bool {
    let Some(t) = ty.filter(|t| t.get().path != "/list") else {
        return false;
    };
    member_var(t, name).is_none()
        && last_declaring(compiler, Some(t), Declared::Var, name).is_none()
        && last_declaring(compiler, None, Declared::Var, name)
            .and_then(|t| member_var(t, name))
            .is_some_and(|decl| is_global_member(&decl))
}

pub(super) fn callee_type<'a>(
    compiler: &Compiler<'a>,
    receiver: Option<TypeRef<'a>>,
    access: dreammaker::ast::PropertyAccessKind,
    name: &str,
) -> Option<TypeRef<'a>> {
    use dreammaker::ast::PropertyAccessKind;
    match (receiver, access) {
        (Some(t), PropertyAccessKind::Colon) => {
            Some(colon_proc_type(compiler, Some(t), name).unwrap_or(t))
        }
        (None, _) | (_, PropertyAccessKind::SafeColon) => colon_proc_type(compiler, None, name),
        (Some(t), _) => Some(t),
    }
}

pub(super) fn colon_proc_type<'a>(
    compiler: &Compiler<'a>,
    ty: Option<TypeRef<'a>>,
    name: &str,
) -> Option<TypeRef<'a>> {
    match ty.filter(|t| t.get().path != "/list") {
        Some(t) if t.get_proc(name).is_some_and(|p| !p.ty().is_root()) => Some(t),
        below => last_declaring(compiler, below, Declared::Proc, name),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Declared {
    Var,
    Proc,
}

fn last_declaring<'a>(
    compiler: &Compiler<'a>,
    below: Option<TypeRef<'a>>,
    kind: Declared,
    name: &str,
) -> Option<TypeRef<'a>> {
    let (tree, order) = (compiler.proc.tree, compiler.proc.order);
    let declared_at = |ty: TypeIndex| match kind {
        Declared::Var => tree[ty]
            .vars
            .get(name)
            .and_then(|v| v.declaration.as_ref())
            .map(|d| d.location),
        Declared::Proc => tree[ty]
            .procs
            .get(name)
            .and_then(|p| p.declaration.as_ref())
            .map(|d| d.location),
    };
    let found = match (below, kind) {
        (None, Declared::Var) => order.last_var.get(name).copied(),
        (None, Declared::Proc) => order.last_proc.get(name).copied(),
        (Some(t), _) => {
            let (start, end) = order.span[t.index().index()];
            let declaring = || {
                order.types[start + 1..end]
                    .iter()
                    .rev()
                    .filter_map(|&i| Some((i, declared_at(i)?)))
            };
            declaring()
                .find(|&(i, at)| order.declared_in_code(tree, i, name, at))
                .or_else(|| declaring().next())
                .map(|(i, _)| i)
        }
    }?;
    tree.find(&tree[found].path)
}

pub struct VisitingOrder {
    types: Vec<TypeIndex>,
    span: Vec<(usize, usize)>,
    stddef: Vec<bool>,
    last_var: HashMap<String, TypeIndex>,
    last_proc: HashMap<String, TypeIndex>,
    constant_everywhere: HashSet<String>,
    constant_unless_in_code: HashSet<String>,
    reparents_engine_type: bool,
}

impl VisitingOrder {
    pub fn new(tree: &ObjectTree) -> VisitingOrder {
        Self::for_build(tree, crate::ByondVersion::LATEST)
    }

    pub fn for_build(tree: &ObjectTree, byond: crate::ByondVersion) -> VisitingOrder {
        let kinds = BuiltinKinds::for_build(byond);
        let count = tree.node_indices().count();
        let mut children = vec![vec![]; count];
        for ty in tree.iter_types().filter(|ty| !ty.is_root()) {
            children[lookup_parent(&kinds, ty).index().index()].push(ty);
        }
        let created = Created::new(tree, &kinds);
        for (parent, kids) in children.iter_mut().enumerate() {
            kids.sort_by_key(|&child| child_place(&kinds, &created, TypeIndex::new(parent), child));
        }
        fn visit(ty: TypeRef, children: &[Vec<TypeRef>], order: &mut VisitingOrder) {
            let start = order.types.len();
            order.types.push(ty.index());
            for &child in &children[ty.index().index()] {
                visit(child, children, order);
            }
            order.span[ty.index().index()] = (start, order.types.len());
        }
        let mut order = VisitingOrder {
            types: vec![],
            span: vec![(0, 0); count],
            stddef: vec![false; count],
            last_var: HashMap::new(),
            last_proc: HashMap::new(),
            constant_everywhere: HashSet::new(),
            constant_unless_in_code: HashSet::new(),
            reparents_engine_type: tree
                .iter_types()
                .any(|ty| kinds.engine_parent(ty).is_some() && sets_parent_type(ty)),
        };
        for ty in tree.iter_types() {
            order.stddef[ty.index().index()] = kinds.defined_in_stddef(ty);
        }
        visit(tree.root(), &children, &mut order);
        let mut builtin_var = HashMap::new();
        let mut builtin_proc = HashMap::new();
        let mut writable_somewhere = HashSet::new();
        let mut writable_builtin = HashSet::new();
        for &i in &order.types[1..] {
            for (name, var) in tree[i].vars.iter() {
                let Some(declaration) = &var.declaration else {
                    continue;
                };
                match order.declared_in_code(tree, i, name, declaration.location) {
                    true => order.last_var.insert(name.to_string(), i),
                    false => builtin_var.insert(name.to_string(), i),
                };
                if dreammaker::objtree::ispath(&tree[i].path, "/callee") {
                    continue;
                }
                if is_builtin_const_decl(declaration) {
                    order.constant_everywhere.insert(name.to_string());
                } else if !declaration.var_type.flags.is_const() {
                    writable_somewhere.insert(name.to_string());
                    if declaration.location.file == dreammaker::FileId::BUILTINS {
                        writable_builtin.insert(name.to_string());
                    }
                }
            }
            for (name, proc) in tree[i].procs.iter() {
                if let Some(declaration) = &proc.declaration {
                    match order.declared_in_code(tree, i, name, declaration.location) {
                        true => order.last_proc.insert(name.to_string(), i),
                        false => builtin_proc.insert(name.to_string(), i),
                    };
                }
            }
        }
        for (name, i) in builtin_var {
            order.last_var.entry(name).or_insert(i);
        }
        for (name, i) in builtin_proc {
            order.last_proc.entry(name).or_insert(i);
        }
        order.constant_unless_in_code = order
            .constant_everywhere
            .iter()
            .filter(|name| writable_somewhere.contains(*name) && !writable_builtin.contains(*name))
            .cloned()
            .collect();
        order
            .constant_everywhere
            .retain(|name| !writable_somewhere.contains(name));
        order
    }

    pub fn declarations(
        &self,
        tree: &ObjectTree,
    ) -> HashMap<(Declared, String), Vec<(String, bool)>> {
        let mut parents = vec![None; self.span.len()];
        for &i in &self.types {
            let (start, end) = self.span[i.index()];
            for &child in &self.types[start + 1..end] {
                parents[child.index()] = Some(i);
            }
        }
        let lineage = |mut at: TypeIndex| {
            let mut line = tree[at].path.clone();
            while let Some(parent) = parents[at.index()] {
                line.push('<');
                line.push_str(&tree[parent].path);
                at = parent;
            }
            line
        };
        let mut found: HashMap<(Declared, String), Vec<(String, bool)>> = HashMap::new();
        for &i in &self.types[1..] {
            let vars = tree[i].vars.iter().filter_map(|(name, var)| {
                Some((Declared::Var, name, var.declaration.as_ref()?.location))
            });
            let procs = tree[i].procs.iter().filter_map(|(name, proc)| {
                Some((Declared::Proc, name, proc.declaration.as_ref()?.location))
            });
            for (kind, name, at) in vars.chain(procs) {
                let declared_in_code = self.declared_in_code(tree, i, name.as_str(), at);
                found
                    .entry((kind, name.to_string()))
                    .or_default()
                    .push((lineage(i), declared_in_code));
            }
        }
        found
    }

    fn declared_in_code(
        &self,
        tree: &ObjectTree,
        ty: TypeIndex,
        name: &str,
        declared_at: dreammaker::Location,
    ) -> bool {
        let in_stddef = match tree[ty].path.as_str() {
            "/dm_filter" => STDDEF_FILTER_VARS.contains(&name),
            _ => true,
        };
        !declared_at.is_builtins() || (self.stddef[ty.index()] && in_stddef)
    }
}

const REPARENTED_ENGINE_TYPE: &str = "setting `parent_type` on `/atom`, `/mob`, `/obj`, `/turf`, `/area`, or `/image`: DreamMaker builds a different type tree from the one dmasm compiles against";

const ENGINE_PARENTS: &[(&str, &str)] = &[
    ("/atom", "/datum"),
    ("/mob", "/atom/movable"),
    ("/obj", "/atom/movable"),
    ("/image", "/datum"),
    ("/turf", "/atom"),
    ("/area", "/atom"),
];

const ENGINE_TYPES: &[&str] = &[
    "/datum",
    "/atom/movable",
    "/atom",
    "/mob",
    "/obj",
    "/image",
    "/mutable_appearance",
    "/turf",
    "/area",
    "/client",
    "/alist",
    "/pixloc",
    "/vector",
    "/callee",
];

const STDDEF_TYPES: &[&str] = &[
    "/sound",
    "/icon",
    "/matrix",
    "/database",
    "/database/query",
    "/exception",
    "/regex",
    "/dm_filter",
    "/generator",
    "/particles",
];

const STDDEF_FILTER_VARS: &[&str] = &[
    "x",
    "y",
    "size",
    "offset",
    "color",
    "alpha",
    "flags",
    "repeat",
    "falloff",
    "radius",
    "space",
    "icon",
    "render_source",
];

const MUTABLE_APPEARANCE: (&str, &str) = ("/mutable_appearance", "/image");

struct BuiltinKinds {
    engine_parents: Vec<(&'static str, &'static str)>,
    stddef_types: Vec<&'static str>,
    stddef_relinked: Option<(&'static str, &'static str)>,
}

impl BuiltinKinds {
    fn for_build(byond: crate::ByondVersion) -> BuiltinKinds {
        let mut engine_parents = ENGINE_PARENTS.to_vec();
        let mut stddef_types = STDDEF_TYPES.to_vec();
        let mut stddef_relinked = None;
        match byond.visits_mutable_appearance_at_root() {
            true => engine_parents.push(MUTABLE_APPEARANCE),
            false => {
                let after_regex = stddef_types.iter().position(|t| *t == "/regex").unwrap() + 1;
                stddef_types.insert(after_regex, MUTABLE_APPEARANCE.0);
                stddef_relinked = Some(MUTABLE_APPEARANCE);
            }
        }
        BuiltinKinds {
            engine_parents,
            stddef_types,
            stddef_relinked,
        }
    }

    fn engine_parent(&self, ty: TypeRef) -> Option<&'static str> {
        let path = ty.get().path.as_str();
        self.engine_parents
            .iter()
            .find(|(child, _)| *child == path)
            .map(|(_, parent)| *parent)
    }

    fn stddef_parent(&self, ty: TypeRef) -> Option<&'static str> {
        self.stddef_relinked
            .filter(|(child, _)| *child == ty.get().path)
            .map(|(_, parent)| parent)
    }

    fn stddef_position(&self, ty: TypeRef) -> Option<usize> {
        let path = ty.get().path.as_str();
        self.stddef_types.iter().position(|t| *t == path)
    }

    fn defined_in_stddef(&self, ty: TypeRef) -> bool {
        let mut at = Some(ty);
        while let Some(t) = at.filter(|t| !t.is_root()) {
            if self.stddef_position(t).is_some() {
                return true;
            }
            at = t.parent_path();
        }
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Creation {
    InStddef(usize),
    Named(u32),
    EngineUnnamed(usize),
    Unnamed(TypeIndex),
}

struct Created {
    preorder: Vec<usize>,
}

impl Created {
    fn new(tree: &ObjectTree, kinds: &BuiltinKinds) -> Created {
        fn visit(ty: TypeRef, kinds: &BuiltinKinds, next: &mut usize, preorder: &mut [usize]) {
            preorder[ty.index().index()] = *next;
            *next += 1;
            let mut children: Vec<TypeRef> = ty.children().collect();
            children.sort_by_key(|&child| creation(kinds, child));
            for child in children {
                visit(child, kinds, next, preorder);
            }
        }
        let mut preorder = vec![0; tree.node_indices().count()];
        visit(tree.root(), kinds, &mut 0, &mut preorder);
        Created { preorder }
    }

    fn reverse_preorder(&self, ty: TypeRef) -> std::cmp::Reverse<usize> {
        std::cmp::Reverse(self.preorder[ty.index().index()])
    }
}

fn creation(kinds: &BuiltinKinds, ty: TypeRef) -> Creation {
    let path = ty.get().path.as_str();
    if let Some(position) = kinds.stddef_position(ty) {
        Creation::InStddef(position)
    } else if let Some(named) = ty.get().first_named {
        Creation::Named(named)
    } else if let Some(position) = ENGINE_TYPES.iter().position(|t| *t == path) {
        Creation::EngineUnnamed(position)
    } else {
        Creation::Unnamed(ty.index())
    }
}

fn lookup_parent<'a>(kinds: &BuiltinKinds, ty: TypeRef<'a>) -> TypeRef<'a> {
    kinds
        .engine_parent(ty)
        .or_else(|| kinds.stddef_parent(ty))
        .and_then(|parent| ty.tree().find(parent))
        .or_else(|| ty.parent_type())
        .unwrap_or_else(|| ty.tree().root())
}

fn sets_parent_type(ty: TypeRef) -> bool {
    ty.get()
        .vars
        .get("parent_type")
        .is_some_and(|var| !var.value.location.is_builtins() && var.value.expression.is_some())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ChildPlace {
    UnderPathParent(Creation),
    Relinked(std::cmp::Reverse<usize>),
    DefaultParent(std::cmp::Reverse<usize>),
}

fn child_place(
    kinds: &BuiltinKinds,
    created: &Created,
    parent: TypeIndex,
    child: TypeRef,
) -> ChildPlace {
    let relinked = kinds.stddef_parent(child).is_some()
        || kinds.engine_parent(child).is_some()
        || sets_parent_type(child);
    if relinked {
        ChildPlace::Relinked(created.reverse_preorder(child))
    } else if child.parent_path().is_some_and(|p| p.index() == parent) {
        ChildPlace::UnderPathParent(creation(kinds, child))
    } else {
        ChildPlace::DefaultParent(created.reverse_preorder(child))
    }
}

pub(super) fn is_const_global(compiler: &Compiler, global: &GlobalVar) -> bool {
    let Ok(name) = std::str::from_utf8(&global.name.0) else {
        return false;
    };
    let declared_const = |ty: Option<TypeRef>| {
        ty.and_then(|t| t.get_var_declaration(name))
            .is_some_and(|d| d.var_type.flags.is_const())
    };
    match &global.scope {
        Some(StaticScope::Global) => declared_const(Some(compiler.proc.tree.root())),
        Some(StaticScope::Type(path)) => declared_const(compiler.proc.tree.find(path)),
        Some(scope @ StaticScope::Proc { .. }) => compiler
            .proc
            .statics
            .iter()
            .any(|s| s.constant && s.name == name && s.scope == *scope),
        None => false,
    }
}

pub(super) fn is_root_global(compiler: &Compiler, name: &str) -> bool {
    (compiler.proc.tree.root().get().vars.get(name)).is_some_and(|var| var.declaration.is_some())
}

pub(super) fn is_builtin_const_var(compiler: &Compiler, name: &str) -> bool {
    match compiler.debugger {
        true => compiler
            .proc
            .tree
            .find("/datum")
            .and_then(|datum| member_var(datum, name))
            .is_some_and(|decl| is_builtin_const_decl(decl.get())),
        false => compiler.proc.order.constant_everywhere.contains(name),
    }
}

pub(super) fn is_builtin_const_unless_in_code(compiler: &Compiler, name: &str) -> bool {
    compiler.proc.order.constant_unless_in_code.contains(name)
}

pub(super) fn list_elem_type<'a>(compiler: &Compiler<'a>, path: &str) -> Option<TypeRef<'a>> {
    let rest = path.strip_prefix("/list/")?;
    compiler.proc.tree.find(&format!("/{rest}"))
}

pub(super) fn is_global_member(decl: &dreammaker::objtree::VarDeclarationRef) -> bool {
    let flags = decl.get().var_type.flags;
    flags.is_static()
        || (flags.is_const() && decl.get().location.file != dreammaker::FileId::BUILTINS)
}

pub(super) fn scope_var<'a>(
    compiler: &Compiler<'a>,
    ty: Option<TypeRef<'a>>,
    name: &str,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    match ty {
        Some(t) => member_var(t, name),
        None => colon_var(compiler, None, name),
    }
}

pub(super) fn static_chain<'a>(
    compiler: &Compiler<'a>,
    mut ty: Option<TypeRef<'a>>,
    names: &[&str],
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    let (last, path) = names.split_last()?;
    for name in path {
        let decl = scope_var(compiler, ty, name)?;
        ty = declared_type(compiler, &decl.get().var_type);
    }
    scope_var(compiler, ty, last)
}

pub(super) fn last_scoped_static<'a>(
    compiler: &Compiler<'a>,
    expr: &dreammaker::ast::Expression,
) -> Option<(usize, dreammaker::objtree::VarDeclarationRef<'a>)> {
    let dreammaker::ast::Expression::Base { follow, .. } = expr else {
        return None;
    };
    let (_, targets) = chain_parts(compiler, expr);
    last_static_of(compiler, targets, follow.iter().map(|f| &f.elem))
}

pub(super) fn last_scoped_static_after<'a>(
    compiler: &Compiler<'a>,
    (ty, after): (Option<TypeRef<'a>>, After),
    follow: &[dreammaker::ast::Follow],
) -> Option<(usize, dreammaker::objtree::VarDeclarationRef<'a>)> {
    let targets = follow_parts(compiler, (ty, after), false, follow.iter());
    last_static_of(compiler, targets, follow.iter())
}

fn last_static_of<'a, 'f>(
    compiler: &Compiler<'a>,
    targets: Vec<Option<String>>,
    follow: impl Iterator<Item = &'f dreammaker::ast::Follow>,
) -> Option<(usize, dreammaker::objtree::VarDeclarationRef<'a>)> {
    use dreammaker::ast::{Follow, ListAccessKind, PropertyAccessKind};
    targets
        .into_iter()
        .zip(follow)
        .take_while(|(_, f)| {
            !matches!(
                f,
                Follow::Field(
                    PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
                    _
                ) | Follow::Call(
                    PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
                    ..
                ) | Follow::Index(ListAccessKind::Safe, _)
            )
        })
        .enumerate()
        .filter_map(|(at, (target, f))| {
            let (Some(path), Follow::StaticField(name)) = (target, f) else {
                return None;
            };
            Some((
                at,
                compiler.proc.tree.find(&path)?.get_var_declaration(name)?,
            ))
        })
        .last()
}

pub(super) fn declared_type<'a>(
    compiler: &Compiler<'a>,
    var_type: &dreammaker::ast::VarType,
) -> Option<TypeRef<'a>> {
    let path = var_type.type_path.to_string();
    find_type(compiler, &path)
}

fn find_type<'a>(compiler: &Compiler<'a>, path: &str) -> Option<TypeRef<'a>> {
    if path.is_empty() || path == "/" {
        return None;
    }
    let named = match path.strip_prefix("/list/") {
        Some(element) => format!("/{element}"),
        None => path.to_owned(),
    };
    if !compiler.debugger && compiler.proc.tree.find(&named).is_none() {
        compiler.warn(
            crate::diagnostic::Id::UndefinedDeclaredType,
            UNDEFINED_DECLARED_TYPE,
        );
    }
    let path = if path.starts_with("/list/") {
        "/list"
    } else {
        path
    };
    compiler.proc.tree.find(path)
}

const UNDEFINED_DECLARED_TYPE: &str = "use of a variable whose declared type does not exist (such as `var/nothere/x`): DreamMaker refuses it with \"undefined type\"";

pub(super) fn term_type<'a>(
    compiler: &Compiler<'a>,
    term: &dreammaker::ast::Term,
) -> Option<TypeRef<'a>> {
    use dreammaker::ast::Term;
    let ctx = &compiler.proc;
    let name = match term {
        Term::Ident(name) => name.as_str(),
        Term::GlobalIdent(name) => {
            let decl = ctx.tree.root().get_var_declaration(name.as_str())?;
            return declared_type(compiler, &decl.get().var_type);
        }
        _ => return None,
    };
    if let Some(slot) = ctx.find_local(name) {
        return find_type(compiler, &ctx.local_types[slot as usize]);
    }
    if let Some(index) = compiler.params.iter().rposition(|x| x == name) {
        return find_type(compiler, &ctx.param_types[index]);
    }
    if let Some(ty) = ctx
        .find_static(name)
        .and_then(|n| ctx.static_local_types.get(&(name.to_owned(), n)))
    {
        return find_type(compiler, ty);
    }
    match name {
        "src" => return if ctx.ty.is_root() { None } else { Some(ctx.ty) },
        "usr" => return ctx.tree.find("/mob"),
        "world" => return ctx.tree.find("/world"),
        "args" => return ctx.tree.find("/list"),
        "callee" | "caller" => return ctx.tree.find("/callee"),
        "global" => return None,
        _ => {}
    }
    if !ctx.ty.is_root() {
        if let Some(decl) = member_var(ctx.ty, name) {
            return declared_type(compiler, &decl.get().var_type);
        }
    }
    let decl = ctx.tree.root().get_var_declaration(name)?;
    declared_type(compiler, &decl.get().var_type)
}

pub(super) fn expr_type<'a>(
    compiler: &Compiler<'a>,
    expr: &dreammaker::ast::Expression,
) -> Option<TypeRef<'a>> {
    use dreammaker::ast::{Expression, Follow, Term};
    let Expression::Base { term, follow } = expr else {
        return None;
    };
    if let Term::Expr(inner) = &term.elem {
        if follow.is_empty() {
            return expr_type(compiler, inner);
        }
    }
    let global = matches!(&term.elem, Term::Ident(i) if i.as_str() == "global");
    let mut follow = follow.iter();
    let (mut ty, mut after) = match (global, follow.as_slice().first().map(|f| &f.elem)) {
        (false, Some(Follow::StaticField(_))) if matches!(unparenthesised(&term.elem), Term::Prefab(p) if p.vars.is_empty()) =>
        {
            let Term::Prefab(prefab) = unparenthesised(&term.elem) else {
                unreachable!()
            };
            (Some(scope_head_type(compiler, prefab)?), After::Typed)
        }
        (true, Some(Follow::Field(_, name))) => {
            follow.next();
            let decl = compiler
                .proc
                .tree
                .root()
                .get_var_declaration(name.as_str())?;
            (declared_type(compiler, &decl.get().var_type), After::Typed)
        }
        (true, Some(Follow::Call(..))) => (Some(compiler.proc.tree.root()), After::Typed),
        _ => start_type(compiler, &term.elem),
    };
    for f in follow {
        match &f.elem {
            Follow::Field(kind, name) => {
                let decl = field_var(compiler, ty, *kind, name.as_str(), after)?;
                after = after.after_field(ty);
                ty = declared_type(compiler, &decl.get().var_type);
            }
            Follow::Call(access, name, _) => {
                (ty, after) = call_result(compiler, ty, *access, name.as_str());
            }
            Follow::StaticField(name) => {
                let decl = scope_var(compiler, ty, name.as_str())?;
                ty = declared_type(compiler, &decl.get().var_type);
                after = After::Typed;
            }
            _ => return None,
        }
    }
    ty.filter(|_| after != After::Call)
}

pub(super) fn place_typed(place: &dreammaker::ast::Expression) -> bool {
    use dreammaker::ast::{Expression, Follow, ListAccessKind, PropertyAccessKind, Term};
    let Expression::Base { term, follow } = place else {
        return true;
    };
    let safe = follow.iter().rposition(|f| {
        matches!(
            f.elem,
            Follow::Field(
                PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
                _
            ) | Follow::Call(
                PropertyAccessKind::SafeDot | PropertyAccessKind::SafeColon,
                _,
                _
            ) | Follow::Index(ListAccessKind::Safe, _)
        )
    });
    let call = |f: &dreammaker::ast::Spanned<Follow>| matches!(f.elem, Follow::Call(..));
    match safe {
        Some(at) => !follow[at..].iter().any(call),
        None => !matches!(term.elem, Term::Call(..)) && !follow.iter().any(call),
    }
}

pub(super) fn chain_targets(
    compiler: &Compiler,
    expr: &dreammaker::ast::Expression,
) -> Vec<Option<String>> {
    use dreammaker::ast::{Expression, Follow};
    let (head, follows) = chain_parts(compiler, expr);
    let scoped = match expr {
        Expression::Base { follow, .. } => follow
            .iter()
            .position(|f| matches!(f.elem, Follow::StaticField(_))),
        _ => None,
    };
    let follows = follows.into_iter().take(scoped.unwrap_or(usize::MAX));
    head.map(Some).into_iter().chain(follows).collect()
}

fn chain_parts(
    compiler: &Compiler,
    expr: &dreammaker::ast::Expression,
) -> (Option<String>, Vec<Option<String>>) {
    use dreammaker::ast::{Expression, Follow, Term};
    let Expression::Base { term, follow } = expr else {
        return (None, vec![]);
    };
    let start = unparenthesised(&term.elem);
    let global = matches!(start, Term::Ident(i) if i.as_str() == "global");
    let scoped = matches!(
        follow.first().map(|f| &f.elem),
        Some(Follow::StaticField(_))
    );
    let (ty, after) = match start {
        _ if global => (None, After::Typed),
        Term::Prefab(prefab) if scoped && prefab.vars.is_empty() => {
            match scope_head_type(compiler, prefab) {
                Some(ty) => (Some(ty), After::Typed),
                None => return (None, vec![]),
            }
        }
        term => start_type(compiler, term),
    };
    let mut head = None;
    if let Term::Call(name, _) = start {
        let ty = compiler.proc.ty;
        if !ty.is_root()
            && ty
                .get_proc(name.as_str())
                .is_some_and(|p| !p.ty().is_root())
        {
            head = Some(format!("{:?}", call_var(Some(ty), name.as_str())));
        }
    }
    let found = follow_parts(
        compiler,
        (ty, after),
        global,
        follow.iter().map(|f| &f.elem),
    );
    (head, found)
}

fn follow_parts<'f>(
    compiler: &Compiler,
    (mut ty, mut after): (Option<TypeRef>, After),
    global: bool,
    follow: impl Iterator<Item = &'f dreammaker::ast::Follow>,
) -> Vec<Option<String>> {
    use dreammaker::ast::Follow;
    let mut found = vec![];
    for (i, f) in follow.enumerate() {
        let before = std::mem::replace(&mut after, After::of(f));
        let (kind, name) = match f {
            Follow::Field(kind, name) => (kind, name),
            Follow::Index(..) => {
                found.push(None);
                ty = None;
                continue;
            }
            Follow::StaticField(name) => {
                let decl = scope_var(compiler, ty, name.as_str());
                found.push(
                    decl.filter(is_global_member)
                        .map(|d| d.ty().get().path.clone()),
                );
                ty = decl.and_then(|d| declared_type(compiler, &d.get().var_type));
                continue;
            }
            Follow::Call(access, name, _) => {
                let receiver = match global && i == 0 {
                    true => Some(compiler.proc.tree.root()),
                    false => ty,
                };
                let callee = callee_type(compiler, receiver, *access, name.as_str());
                found.push(Some(format!("{:?}", call_var(callee, name.as_str()))));
                (ty, after) = call_result(compiler, receiver, *access, name.as_str());
                continue;
            }
            _ => break,
        };
        let decl = match kind {
            _ if global && i == 0 => compiler.proc.tree.root().get_var_declaration(name),
            _ => field_var(compiler, ty, *kind, name.as_str(), before),
        };
        if !(global && i == 0) {
            after = before.after_field(ty);
        }
        found.push(
            decl.filter(|d| !d.ty().is_root() && is_global_member(d))
                .map(|d| d.ty().get().path.clone()),
        );
        ty = decl.and_then(|d| declared_type(compiler, &d.get().var_type));
    }
    found
}

pub(super) fn resolve_proc_path(compiler: &Compiler, path: &str) -> Option<String> {
    let ctx = &compiler.proc;
    let (type_part, sep, kind, name) = ["proc", "verb"].iter().find_map(|kind| {
        for sep in ['.', '/', ':'] {
            for end in ['/', '.'] {
                let marker = format!("{}{}{}", sep, kind, end);
                if let Some(i) = path.find(&marker) {
                    return Some((&path[..i], sep, *kind, &path[i + marker.len()..]));
                }
            }
        }
        None
    })?;
    let written_on_type = sep == '/' && !type_part.is_empty();
    let warn_elsewhere = |found: &str| {
        if written_on_type {
            compiler.warn(crate::diagnostic::Id::ProcPathNotDeclared, &format!(
                "`{path}`: DreamMaker refuses this path because `{name}` is not declared on `{type_part}` (using `{found}` instead)"
            ));
        }
    };
    let ty = if type_part.is_empty() {
        if path.starts_with('/') {
            ctx.tree.root()
        } else {
            ctx.ty
        }
    } else {
        ctx.tree.find(type_part)?
    };
    let mut current = Some(ty);
    let mut hide_builtin = false;
    while let Some(t) = current {
        if let Some(proc) = t.get().procs.get(name) {
            if let Some(decl) = &proc.declaration {
                if !(hide_builtin && decl.location.is_builtins()) {
                    let prefix = if t.is_root() {
                        ""
                    } else {
                        t.get().path.as_str()
                    };
                    let found = format!("{}/{}/{}", prefix, kind, name);
                    if t != ty {
                        warn_elsewhere(&found);
                    }
                    return Some(found);
                }
            }
        }
        if t.hides_builtin_procs() {
            hide_builtin = true;
        }
        current = t.parent_type();
    }
    if ctx.tree.root().get().procs.contains_key(name) {
        let found = format!("/{}/{}", kind, name);
        if ty != ctx.tree.root() {
            warn_elsewhere(&found);
        }
        return Some(found);
    }
    None
}

pub(super) fn declared_type_path(
    compiler: &Compiler,
    expr: &dreammaker::ast::Expression,
) -> Option<String> {
    use dreammaker::ast::{Expression, Follow, Term};
    let Expression::Base { term, follow } = expr else {
        return None;
    };
    let ctx = &compiler.proc;
    let global_var = |name: &str| {
        let decl = ctx.tree.root().get_var_declaration(name)?;
        Some(decl.get().var_type.type_path.to_string())
    };
    match (&term.elem, &follow[..]) {
        (Term::GlobalIdent(name), []) => return global_var(name.as_str()),
        (Term::Ident(global), [field]) if global.as_str() == "global" => {
            return match &field.elem {
                Follow::Field(_, name) => global_var(name.as_str()),
                _ => None,
            };
        }
        _ => {}
    }
    if let (Term::Ident(name), []) = (&term.elem, &follow[..]) {
        let name = name.as_str();
        if let Some(slot) = ctx.find_local(name) {
            return Some(ctx.local_types[slot as usize].clone());
        }
        if let Some(i) = compiler.params.iter().rposition(|x| x == name) {
            return Some(ctx.param_types[i].clone());
        }
        if let Some(ty) = ctx
            .find_static(name)
            .and_then(|n| ctx.static_local_types.get(&(name.to_owned(), n)))
        {
            return Some(ty.clone());
        }
    }
    let decl = declared_member(compiler, expr)?;
    Some(decl.get().var_type.type_path.to_string())
}

pub(super) fn declared_member<'a>(
    compiler: &Compiler<'a>,
    expr: &dreammaker::ast::Expression,
) -> Option<dreammaker::objtree::VarDeclarationRef<'a>> {
    use dreammaker::ast::{Expression, Follow, Term};
    let Expression::Base { term, follow } = expr else {
        return None;
    };
    let ctx = &compiler.proc;
    match follow.last().map(|f| &f.elem) {
        None => {
            let Term::Ident(name) = &term.elem else {
                return None;
            };
            let name = name.as_str();
            if ctx.find_local(name).is_some() || compiler.params.iter().any(|x| x == name) {
                return None;
            }
            if ctx.ty.is_root() {
                None
            } else {
                member_var(ctx.ty, name)
            }
            .or_else(|| ctx.tree.root().get_var_declaration(name))
        }
        Some(Follow::Field(_, name)) => {
            let base = Expression::Base {
                term: term.clone(),
                follow: follow[..follow.len() - 1].to_vec().into_boxed_slice(),
            };
            member_var(expr_type(compiler, &base)?, name.as_str())
        }
        _ => None,
    }
}

pub(super) fn label_targets(ins: &Instruction) -> Vec<String> {
    use crate::operands::Label;
    use Instruction::*;
    let named = |l: &Label| match l {
        Label::Named(n) => Some(n.clone()),
        Label::Offset(_) => None,
    };
    match ins {
        Jmp(l)
        | Jz(l)
        | Jnz(l)
        | JmpLoop(l)
        | JzLoop(l)
        | JnzLoop(l)
        | JmpOr(l)
        | JmpAnd(l)
        | SetCacheJmpIfNull(l)
        | SetCachePopJmpIfNull(l)
        | Spawn(l)
        | Try(l)
        | Catch(l)
        | TryJmp(l)
        | ForRange(l, _)
        | ForRangeStep(l, _) => named(l).into_iter().collect(),
        Switch(p) => p
            .cases
            .iter()
            .map(|c| &c.1)
            .chain([&p.default])
            .filter_map(named)
            .collect(),
        SwitchRange(p) => p
            .cases
            .iter()
            .map(|c| &c.1)
            .chain(p.range_cases.iter().map(|c| &c.2))
            .chain([&p.default])
            .filter_map(named)
            .collect(),
        PickSwitch(p) => p
            .cases
            .iter()
            .map(|c| &c.1)
            .chain([&p.default])
            .filter_map(named)
            .collect(),
        PickProb(p) => p.cases.iter().filter_map(named).collect(),
        _ => vec![],
    }
}

pub fn labels_mut(ins: &mut Instruction) -> Vec<&mut crate::operands::Label> {
    use Instruction::*;
    match ins {
        Jmp(l)
        | Jz(l)
        | Jnz(l)
        | JmpLoop(l)
        | JzLoop(l)
        | JnzLoop(l)
        | JmpOr(l)
        | JmpAnd(l)
        | SetCacheJmpIfNull(l)
        | SetCachePopJmpIfNull(l)
        | Spawn(l)
        | Try(l)
        | Catch(l)
        | TryJmp(l)
        | ForRange(l, _)
        | ForRangeStep(l, _) => vec![l],
        Switch(p) => p
            .cases
            .iter_mut()
            .map(|c| &mut c.1)
            .chain([&mut p.default])
            .collect(),
        SwitchRange(p) => p
            .cases
            .iter_mut()
            .map(|c| &mut c.1)
            .chain(p.range_cases.iter_mut().map(|c| &mut c.2))
            .chain([&mut p.default])
            .collect(),
        PickSwitch(p) => p
            .cases
            .iter_mut()
            .map(|c| &mut c.1)
            .chain([&mut p.default])
            .collect(),
        PickProb(p) => p.cases.iter_mut().collect(),
        _ => vec![],
    }
}

pub(super) fn local_const_value(
    folded: super::fold::Constant,
) -> Option<dreammaker::constants::Constant> {
    use dreammaker::constants::Constant as C;
    match folded {
        super::fold::Constant::Number(n) => Some(C::Float(n)),
        super::fold::Constant::Text(t) if !t.iter().any(|b| matches!(b, 0xFF | b'\\' | b'[')) => {
            String::from_utf8(t).ok().map(|t| C::String(t.into()))
        }
        _ => None,
    }
}

pub(super) fn const_value(
    compiler: &Compiler,
    name: &str,
) -> Option<dreammaker::constants::Constant> {
    const_lookup(compiler, name).map(|(value, _)| value)
}

pub(super) fn global_const_value(
    compiler: &Compiler,
    name: &str,
) -> Option<dreammaker::constants::Constant> {
    let root = compiler.proc.tree.root();
    let decl = root.get_var_declaration(name)?;
    if !decl.get().var_type.flags.is_const()
        || decl.get().location.file == dreammaker::FileId::BUILTINS
    {
        return None;
    }
    root.get_value(name)?.constant.clone()
}

pub(super) fn is_builtin_const(compiler: &Compiler, name: &str) -> bool {
    const_lookup(compiler, name).is_some_and(|(_, builtin)| builtin)
}

fn const_lookup(
    compiler: &Compiler,
    name: &str,
) -> Option<(dreammaker::constants::Constant, bool)> {
    let ctx = &compiler.proc;
    if ctx.find_local(name).is_some()
        || compiler.params.iter().any(|p| p == name)
        || is_later_local(compiler, name)
    {
        return None;
    }
    if name == "vars" {
        return None;
    }
    if let Some(number) = ctx.find_static(name) {
        let folded = ctx.local_consts.get(&(name.to_owned(), number));
        return folded.map(|c| (c.clone(), false));
    }
    let ty = if !ctx.ty.is_root() && member_var(ctx.ty, name).is_some() {
        ctx.ty
    } else {
        ctx.tree.root()
    };
    let decl = ty.get_var_declaration(name)?;
    if !decl.get().var_type.flags.is_const() {
        return None;
    }
    let builtin = decl.get().location.file == dreammaker::FileId::BUILTINS;
    if !ty.is_root() && builtin {
        return None;
    }
    Some((ty.get_value(name)?.constant.clone()?, builtin))
}

pub(super) fn unparenthesised(term: &dreammaker::ast::Term) -> &dreammaker::ast::Term {
    use dreammaker::ast::{Expression, Term};
    let mut term = term;
    while let Term::Expr(inner) = term {
        match &**inner {
            Expression::Base {
                term: inner,
                follow,
            } if follow.is_empty() => term = &inner.elem,
            _ => break,
        }
    }
    term
}

pub(super) fn scope_head_type<'a>(
    compiler: &Compiler<'a>,
    prefab: &dreammaker::ast::Prefab,
) -> Option<TypeRef<'a>> {
    if !prefab.vars.is_empty() {
        return None;
    }
    match compiler.proc.ty.navigate_path(prefab.path.as_slice())? {
        dreammaker::objtree::NavigatePathResult::Type(ty) => Some(ty),
        _ => None,
    }
}

pub(super) fn updates_type_scope_variable(
    compiler: &Compiler,
    ty: Option<TypeRef>,
    follows: &[dreammaker::ast::Follow],
    place: bool,
) -> bool {
    use dreammaker::ast::Follow;
    let (Some(ty), Some((Follow::StaticField(name), rest))) = (ty, follows.split_first()) else {
        return false;
    };
    !["type", "parent_type"].contains(&name.as_str())
        && member_var(ty, name.as_str()).is_some_and(|decl| !is_global_member(&decl))
        && super::follow::updates_scoped_variable(compiler, place, rest)
}

pub(super) fn emit_type_scope(
    compiler: &mut Compiler,
    ty: Option<TypeRef>,
    follow: &dreammaker::ast::Follow,
) -> Result<EvalKind, CompileError> {
    use dreammaker::ast::Follow;
    let ty = ty.ok_or(CompileError::UnsupportedStatement(
        "`::` with an unknown type or member",
    ))?;
    match follow {
        Follow::StaticField(name) if name.as_str() == "type" || name.as_str() == "parent_type" => {
            let path = if name.as_str() == "type" {
                ty.get().path.clone()
            } else {
                ty.parent_type()
                    .map(|p| p.get().path.clone())
                    .unwrap_or_default()
            };
            compiler.emit_ins(Instruction::PushVal(crate::operands::Value::Path(path)));
            Ok(EvalKind::Stack)
        }
        Follow::StaticField(name) => {
            let decl = member_var(ty, name.as_str()).ok_or(CompileError::UnsupportedStatement(
                "`::` with an unknown type or member",
            ))?;
            if is_global_member(&decl) {
                let scope = decl.ty().get().path.clone();
                return Ok(EvalKind::Var(Variable::Global(GlobalVar::named(
                    name.as_str().as_bytes(),
                    Some(StaticScope::of_type(&scope)),
                ))));
            }
            let value = ty.get_value(name.as_str());
            if let Some(at) = value.filter(|v| v.expression.is_some()).map(|v| v.location) {
                let ctx = &compiler.proc;
                if at.file == ctx.file_id {
                    compiler.emit_ins(Instruction::DbgLine(at.line));
                    compiler.line_pending = true;
                } else if let Some(names) = ctx.file_names {
                    let file = names(at.file);
                    compiler.emit_ins(Instruction::DbgFile(DMString(file.into_bytes())));
                    compiler.last_line = None;
                    compiler.emit_ins(Instruction::DbgLine(at.line));
                    compiler.other_file = true;
                    compiler.line_pending = true;
                }
            }
            use dreammaker::constants::Constant as C;
            match value.and_then(|v| v.constant.clone()) {
                Some(
                    constant @ (C::Null(_)
                    | C::Float(_)
                    | C::String(_)
                    | C::Resource(_)
                    | C::Prefab(_)),
                ) => compiler.emit_constant(constant)?,
                _ => match value.and_then(|v| v.expression.clone()) {
                    Some(expr) => {
                        let kind = compiler.emit_expr(expr)?;
                        compiler.emit_move_to_stack(kind)?;
                    }
                    None => compiler.emit_constant(dreammaker::constants::Constant::Null(None))?,
                },
            }
            Ok(EvalKind::Stack)
        }
        Follow::ProcReference(name) => {
            let proc_path = type_proc_path(ty, name.as_str())?;
            compiler.emit_ins(Instruction::PushVal(crate::operands::Value::Path(
                proc_path,
            )));
            Ok(EvalKind::Stack)
        }
        _ => unreachable!(),
    }
}

pub fn type_proc_path(ty: TypeRef, name: &str) -> Result<String, CompileError> {
    if let Some(proc_ref) = ty.get_proc(name) {
        let t = proc_ref.ty();
        if !t.is_root() {
            if let Some(found) = last_definition(t, name)? {
                return Ok(found);
            }
        }
    }
    let mut current = Some(ty);
    let mut hide_builtin = false;
    while let Some(t) = current {
        if let Some(decl) = t.get().procs.get(name).and_then(|p| p.declaration.as_ref()) {
            if !(hide_builtin && decl.location.is_builtins()) {
                let prefix = if t.is_root() {
                    ""
                } else {
                    t.get().path.as_str()
                };
                return Ok(format!("{}/proc/{}", prefix, name));
            }
        }
        if t.hides_builtin_procs() {
            hide_builtin = true;
        }
        current = t.parent_type();
    }
    match ty.tree().root().get().procs.contains_key(name) {
        true => Ok(format!("/proc/{}", name)),
        false => Err(CompileError::UnsupportedStatement(
            "`::` with an unknown type or member",
        )),
    }
}

fn last_definition(t: TypeRef, name: &str) -> Result<Option<String>, CompileError> {
    let Some(proc) = t.get().procs.get(name) else {
        return Ok(None);
    };
    let is_declaration = |v: &ProcValue| {
        proc.declaration
            .as_ref()
            .is_some_and(|d| d.location == v.location)
    };
    let mut order = definition_order(t, name);
    if proc
        .declaration
        .as_ref()
        .is_some_and(|d| d.kind == dreammaker::ast::ProcDeclKind::Verb)
    {
        order.retain(|&i| !is_declaration(&proc.value[i]));
        if order.is_empty() {
            return Err(CompileError::BadProcReference(format!(
                "`{}` is a verb with no override on `{}`",
                name,
                t.get().path
            )));
        }
    }
    let overrides = order
        .iter()
        .filter(|&&i| !is_declaration(&proc.value[i]))
        .count();
    match order.last().map(|&i| &proc.value[i]) {
        Some(last) if !is_declaration(last) => match overrides {
            1 => Ok(Some(format!("{}/{}", t.get().path, name))),
            _ => Err(CompileError::UnsupportedStatement(
                "`type::proc()` targeting a type's second or later override",
            )),
        },
        _ => Ok(None),
    }
}

const STDDEF_PROC_BLOCKS: &[&str] = &[
    "/sound",
    "/icon",
    "/matrix",
    "/database",
    "/database/query",
    "/regex",
    "/generator",
];

pub fn definition_order(ty: TypeRef, name: &str) -> Vec<usize> {
    definition_order_at(ty, name, |location| location)
}

pub fn definition_order_at(
    ty: TypeRef,
    name: &str,
    at: impl Fn(dreammaker::Location) -> dreammaker::Location,
) -> Vec<usize> {
    let Some(proc) = ty.get().procs.get(name) else {
        return vec![];
    };
    let declaration = proc
        .declaration
        .as_ref()
        .filter(|d| d.location.file != dreammaker::FileId::BUILTINS);
    let place = |v: &ProcValue| match declaration {
        Some(d) if v.location == d.location => {
            if d.kind == dreammaker::ast::ProcDeclKind::Proc
                && STDDEF_PROC_BLOCKS.contains(&ty.get().path.as_str())
            {
                return None;
            }
            ty.get()
                .procs
                .values()
                .filter_map(|p| p.declaration.as_ref())
                .filter(|other| {
                    other.kind == d.kind && other.location.file != dreammaker::FileId::BUILTINS
                })
                .map(|other| at(other.location))
                .min()
        }
        _ => Some(at(v.location)),
    };
    let mut order: Vec<usize> = (0..proc.value.len())
        .filter(|&i| proc.value[i].location.file != dreammaker::FileId::BUILTINS)
        .collect();
    order.sort_by_key(|&i| place(&proc.value[i]));
    order
}

pub(super) fn touches_cache(ins: &Instruction) -> bool {
    use Instruction::*;
    if matches!(
        ins,
        PushCache
            | PopCache
            | PushCacheKey
            | PopCacheKey
            | SetCacheJmpIfNull(_)
            | SetCachePopJmpIfNull(_)
    ) {
        return true;
    }
    fn uses(var: &Variable) -> bool {
        match var {
            Variable::Null
            | Variable::World
            | Variable::Usr
            | Variable::Src
            | Variable::Args
            | Variable::Dot
            | Variable::Caller
            | Variable::Callee
            | Variable::Arg(_)
            | Variable::Local(_)
            | Variable::Global(_)
            | Variable::StaticProc(_)
            | Variable::StaticVerb(_) => false,
            Variable::Initial(v)
            | Variable::IsSaved(v)
            | Variable::PtrRef(v)
            | Variable::PtrDeref(v) => uses(v),
            _ => true,
        }
    }
    let mut ins = ins.clone();
    var_operand(&mut ins).is_some_and(|v| uses(v))
}

pub(super) fn var_operand(ins: &mut Instruction) -> Option<&mut Variable> {
    use Instruction::*;
    match ins {
        GetVar(v)
        | SetVar(v)
        | SetVarExpr(v)
        | AugAdd(v)
        | AugSub(v)
        | AugMul(v)
        | AugDiv(v)
        | AugMod(v)
        | AugBand(v)
        | AugBor(v)
        | AugXor(v)
        | AugLShift(v)
        | AugRShift(v)
        | AugFloatMod(v)
        | AssignInto(v)
        | PreInc(v)
        | PostInc(v)
        | PreDec(v)
        | PostDec(v)
        | Inc(v)
        | Dec(v)
        | Call(v, _)
        | CallStatement(v, _)
        | KeyValueIter(v) => Some(v),
        ForRange(_, v) | ForRangeStep(_, v) => Some(v),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CacheBase {
    Var(Variable),
    ExplicitSrc,
}

pub(super) fn track_cache(
    cache: &mut Option<Vec<CacheBase>>,
    ins: &mut Instruction,
    explicit_src: &mut bool,
) {
    track_cache_inner(cache, ins, explicit_src);
    *explicit_src = false;
    use Instruction::*;
    let call = matches!(
        ins,
        CallGlob(..)
            | CallGlobalArgList(_)
            | CallPath(_)
            | CallName(_)
            | CallNameArgList
            | CallPathArgList
            | CallSelf
            | CallSelfArgs(_)
            | CallSelfArgList
            | Del
            | Sleep
    ) || matches!(ins, Call(v, _) | CallStatement(v, _) if !uses_cache(v))
        || matches!(
            ins,
            PreInc(_) | PostInc(_) | PreDec(_) | PostDec(_) | PushEval
        );
    if call && cache.as_ref().is_some_and(|held| held.len() > 1) {
        *cache = None;
    }
}

pub(super) fn uses_cache(var: &Variable) -> bool {
    matches!(
        var,
        Variable::Cache
            | Variable::CacheKey
            | Variable::CacheIndex
            | Variable::SetCache(..)
            | Variable::Field(_)
            | Variable::DynamicProc(_)
            | Variable::DynamicVerb(_)
            | Variable::StaticProc(_)
            | Variable::StaticVerb(_)
    )
}

fn track_cache_inner(
    cache: &mut Option<Vec<CacheBase>>,
    ins: &mut Instruction,
    explicit_src: &mut bool,
) {
    match ins {
        Instruction::SetVar(Variable::Cache)
        | Instruction::PopCache
        | Instruction::SetCacheJmpIfNull(_)
        | Instruction::SetCachePopJmpIfNull(_) => {
            *cache = None;
            return;
        }
        _ => {}
    }

    let writes = !matches!(
        ins,
        Instruction::GetVar(_) | Instruction::Call(..) | Instruction::CallStatement(..)
    );
    let Some(var) = var_operand(ins) else {
        return;
    };

    if writes
        && cache
            .as_ref()
            .is_some_and(|held| matches!(held.first(), Some(CacheBase::Var(base)) if base == var))
    {
        *cache = None;
    }

    let mut bases: Vec<CacheBase> = vec![];
    let mut cursor = &*var;
    while let Variable::SetCache(base, rest) = cursor {
        bases.push(CacheBase::Var((**base).clone()));
        cursor = rest;
    }
    let forgets_cache = matches!(cursor, Variable::PtrDeref(_))
        && (bases.len() > 1 || matches!(bases.first(), Some(CacheBase::Var(Variable::Field(_)))));

    if bases.is_empty() {
        return;
    }

    if bases[0] == CacheBase::Var(Variable::Src) && *explicit_src {
        bases[0] = CacheBase::ExplicitSrc;
        *explicit_src = false;
    }
    if let Some(held) = cache.as_ref() {
        if *held == bases {
            for _ in 0..held.len() {
                let Variable::SetCache(_, rest) = std::mem::replace(var, Variable::Null) else {
                    unreachable!()
                };
                *var = *rest;
            }
        }
    }

    *cache = match forgets_cache {
        true => None,
        false => Some(bases),
    };
}
