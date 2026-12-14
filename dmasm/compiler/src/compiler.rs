use std::fmt;

use dreammaker::ast::Follow;
use dreammaker::{ast::Expression, Severity};

use crate::diagnostic::{Diagnostic, Id, Span};
use crate::operands::{self, DMString, GlobalVar, Label, StaticScope, Variable};
use crate::syntax;
use crate::Instruction;
use crate::{ByondVersion, Node};

mod assignment;
mod fold;
pub use fold::Constant as Folded;
mod known_bugs;
mod procs;
mod statements;

pub use procs::{
    call_name, compile_proc_as, compile_static_value, labels_mut, proc_path, Declared,
    VisitingOrder,
};
pub use procs::{compile_proc, ByondBug, CompiledProc, ProcSource, StaticLocal};
pub use procs::{definition_order, definition_order_at, type_proc_path};

mod args;
mod binary_ops;
mod builtin_procs;
mod builtins;
mod chain_builder;
mod follow;
mod strings;
mod term;
mod ternary;
mod unary;
mod versions;

pub fn text(raw: &str) -> Option<String> {
    String::from_utf8(text_bytes(raw)?).ok()
}

pub fn text_bytes(raw: &str) -> Option<Vec<u8>> {
    Some(strings::parse(raw).ok()?.0)
}

use chain_builder::{ChainBuilder, Field};

fn is_variable(var: &Variable) -> bool {
    matches!(
        var,
        Variable::Usr
            | Variable::Src
            | Variable::Args
            | Variable::Dot
            | Variable::CacheIndex
            | Variable::Arg { .. }
            | Variable::Local { .. }
            | Variable::Global { .. }
            | Variable::PtrDeref(_)
    ) || matches!(var, Variable::SetCache(..) if unary::is_dereference(var))
}

fn dynamic_name(ident: &str) -> DMString {
    DMString(ident.replace('_', " ").into_bytes())
}

#[derive(Clone)]
struct CallSite {
    args: usize,
    call: usize,
    receiver_in_cache: bool,
    depth: usize,
}

#[derive(Clone)]
enum Implied {
    Type(String),
    Untyped(String),
}

fn destination_name(place: &Expression) -> String {
    use dreammaker::ast::{ListAccessKind, PropertyAccessKind, Term};
    let Expression::Base { term, follow } = place else {
        return String::new();
    };
    let (follow, element) = match follow.split_last() {
        Some((last, rest)) if matches!(last.elem, Follow::Index(ListAccessKind::Normal, _)) => {
            (rest, true)
        }
        _ => (&follow[..], false),
    };
    if element && matches!(follow.last().map(|f| &f.elem), Some(Follow::Index(..))) {
        return String::new();
    }
    let mut name = match &term.elem {
        Term::Ident(name) => Some(name.to_string()),
        Term::String(text) => Some(format!("\"{}\"", text)),
        Term::Expr(inner) if follow.is_empty() => return destination_name(inner),
        _ => None,
    };
    for f in follow {
        name = match &f.elem {
            Follow::Field(kind, field) => {
                let (before, colon) = match kind {
                    PropertyAccessKind::SafeDot => (Some("<expression>".to_owned()), false),
                    PropertyAccessKind::SafeColon => (Some("<expression>".to_owned()), true),
                    PropertyAccessKind::Colon => (name, true),
                    _ => (name, false),
                };
                before.map(|before| format!("{before}{}{field}", if colon { ":" } else { "." }))
            }
            Follow::Index(ListAccessKind::Safe, _) => Some("<expression>".to_owned()),
            _ => None,
        };
    }
    name.unwrap_or_default()
}

#[derive(Debug)]
pub enum CompileError {
    ParseError(dreammaker::DMError),
    StringError(strings::StringError),

    ExpectedLValue,
    ExpectedFieldReference,

    ExpectedEnd,

    UnexpectedRange,
    UnexpectedGlobal,
    UnexpectedArgList,
    UnexpectedProbability,
    UnexpectedNamedArguments,

    UnsupportedPrefabWithVars,
    UnsupportedBuiltin { proc: String },
    UnsupportedImplicitNew,
    UnsupportedRelativeCall,
    UnsupportedImplicitLocate,
    UnsupportedStringInterpolation,
    UnsupportedInput,
    UnsupportedCompilerMacro { name: String },
    UnsupportedStatement(&'static str),
    UndefinedVar(String),
    ConstantWrite(String),
    AmbiguousGlobal { name: String, slots: usize },
    StaticNotFound(String),
    UntypedDestination(String),
    AtLine(u32, Box<CompileError>),

    AmbiguousListConstructor,
    NotInByond { what: String, byond: ByondVersion },
    InvalidLocateArgs,
    BadProcReference(String),

    IncorrectArgCount(String),
    MissingArgument { proc: String, index: u32 },
    TooManyArguments { proc: String, expected: u32 },
    TooManyCatchParameters,
    DuplicateDefinition(String),
    BuiltinVarRedefined(String),
}

impl CompileError {
    pub fn id(&self) -> Id {
        match self {
            CompileError::ParseError(_) => Id::ParseError,
            CompileError::StringError(_) => Id::StringError,
            CompileError::ExpectedLValue => Id::ExpectedLValue,
            CompileError::ExpectedFieldReference => Id::ExpectedFieldReference,
            CompileError::ExpectedEnd => Id::ExpectedEnd,
            CompileError::UnexpectedRange => Id::UnexpectedRange,
            CompileError::UnexpectedGlobal => Id::UnexpectedGlobal,
            CompileError::UnexpectedArgList => Id::UnexpectedArgList,
            CompileError::UnexpectedProbability => Id::UnexpectedProbability,
            CompileError::UnexpectedNamedArguments => Id::UnexpectedNamedArguments,
            CompileError::UnsupportedPrefabWithVars => Id::UnsupportedPrefabWithVars,
            CompileError::UnsupportedBuiltin { .. } => Id::UnsupportedBuiltin,
            CompileError::UnsupportedImplicitNew => Id::UnsupportedImplicitNew,
            CompileError::UnsupportedRelativeCall => Id::UnsupportedRelativeCall,
            CompileError::UnsupportedImplicitLocate => Id::UnsupportedImplicitLocate,
            CompileError::UnsupportedStringInterpolation => Id::UnsupportedStringInterpolation,
            CompileError::UnsupportedInput => Id::UnsupportedInput,
            CompileError::UnsupportedCompilerMacro { .. } => Id::UnsupportedCompilerMacro,
            CompileError::UnsupportedStatement(_) => Id::UnsupportedStatement,
            CompileError::UndefinedVar(_) => Id::UndefinedVar,
            CompileError::ConstantWrite(_) => Id::ConstantWrite,
            CompileError::AmbiguousGlobal { .. } => Id::AmbiguousGlobal,
            CompileError::StaticNotFound(_) => Id::StaticNotFound,
            CompileError::UntypedDestination(_) => Id::ImplicitNewUntyped,
            CompileError::AtLine(_, e) => e.id(),
            CompileError::AmbiguousListConstructor => Id::AmbiguousListConstructor,
            CompileError::NotInByond { .. } => Id::NotInByond,
            CompileError::InvalidLocateArgs => Id::InvalidLocateArgs,
            CompileError::BadProcReference(_) => Id::BadProcReference,
            CompileError::IncorrectArgCount(_) => Id::IncorrectArgCount,
            CompileError::MissingArgument { .. } => Id::MissingArgument,
            CompileError::TooManyArguments { .. } => Id::TooManyArguments,
            CompileError::TooManyCatchParameters => Id::TooManyCatchParameters,
            CompileError::DuplicateDefinition(_) | CompileError::BuiltinVarRedefined(_) => {
                Id::DuplicateDefinition
            }
        }
    }

    pub fn diagnostic(&self) -> Diagnostic {
        match self {
            CompileError::AtLine(line, e) => {
                Diagnostic::error(e.id(), e.to_string()).at(Some(Span::line(*line)))
            }
            e => Diagnostic::error(e.id(), e.to_string()),
        }
    }
}

impl From<CompileError> for Diagnostic {
    fn from(err: CompileError) -> Self {
        err.diagnostic()
    }
}

impl From<strings::StringError> for CompileError {
    fn from(err: strings::StringError) -> Self {
        match err {
            strings::StringError::MacroBeforeDigit => {
                Self::UnsupportedStatement(strings::MACRO_BEFORE_DIGIT)
            }
            err => Self::StringError(err),
        }
    }
}

impl From<dreammaker::DMError> for CompileError {
    fn from(err: dreammaker::DMError) -> Self {
        Self::ParseError(err)
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompileError::ParseError(err) => {
                write!(f, "parse error: {}", err)
            }

            CompileError::StringError(err) => {
                write!(f, "invalid string literal: {}", err)
            }

            CompileError::UndefinedVar(name) => write!(f, "undefined variable: {}", name),
            CompileError::ConstantWrite(name) => {
                write!(f, "cannot change constant variable: {}", name)
            }
            CompileError::AmbiguousGlobal { name, slots } => write!(
                f,
                "ambiguous global variable `{}`: cannot distinguish the global from static variables among {} candidates in the running world",
                name, slots
            ),
            CompileError::StaticNotFound(name) => write!(
                f,
                "cannot identify static variable `{}` of the paused proc in the running world",
                name
            ),
            CompileError::UntypedDestination(place) => {
                write!(f, "{}: unknown variable type", place)
            }
            CompileError::ExpectedLValue => write!(f, "expected an assignable expression"),
            CompileError::ExpectedFieldReference => {
                write!(f, "expected a variable, field, or list element")
            }
            CompileError::ExpectedEnd => {
                write!(f, "unexpected trailing code after expression")
            }
            CompileError::UnexpectedRange => write!(f, "unexpected range (`to`) expression"),
            CompileError::UnexpectedGlobal => write!(f, "`global` cannot be used as a value"),
            CompileError::UnexpectedArgList => write!(f, "`arglist()` cannot be used here"),
            CompileError::UnexpectedProbability => {
                write!(f, "`pick()` cannot take a single weighted argument")
            }
            CompileError::UnexpectedNamedArguments => {
                write!(f, "named arguments are not allowed here")
            }
            CompileError::UnsupportedPrefabWithVars => {
                write!(f, "prefabs with variable overrides are not supported")
            }
            CompileError::UnsupportedBuiltin { proc } => {
                write!(f, "unsupported built-in proc: {}", proc)
            }
            CompileError::UnsupportedImplicitNew => {
                write!(
                    f,
                    "`new()` without a type requires assignment to a typed variable"
                )
            }
            CompileError::UnsupportedRelativeCall => write!(
                f,
                "`.()` and `..()` calls are not supported in debugger expressions"
            ),
            CompileError::UnsupportedImplicitLocate => {
                write!(
                    f,
                    "`locate()` without arguments requires assignment to a typed variable"
                )
            }
            CompileError::UnsupportedStringInterpolation => {
                write!(f, "interpolated strings are not supported")
            }
            CompileError::UnsupportedInput => write!(f, "unsupported built-in proc: input"),
            CompileError::AmbiguousListConstructor => {
                write!(f, "`alist()` entry cannot be compiled as a key-value pair")
            }
            CompileError::InvalidLocateArgs => write!(f, "invalid arguments for `locate()`"),
            CompileError::IncorrectArgCount(proc) => {
                write!(f, "wrong number of arguments for `{}`", proc)
            }
            CompileError::MissingArgument { proc, index: _ } => {
                write!(f, "missing required argument for `{}`", proc)
            }
            CompileError::TooManyArguments { proc, expected } => write!(
                f,
                "too many arguments for `{}` (expected at most {})",
                proc, expected
            ),
            CompileError::TooManyCatchParameters => {
                write!(f, "`catch` takes at most one parameter")
            }
            CompileError::DuplicateDefinition(name) => {
                write!(f, "duplicate definition of `{}`", name)
            }
            CompileError::BuiltinVarRedefined(name) => {
                write!(f, "local variable `{}` conflicts with a built-in variable", name)
            }
            CompileError::AtLine(line, err) => write!(f, "line {}: {}", line, err),
            CompileError::UnsupportedStatement(what) => {
                write!(f, "unsupported: {}", what)
            }
            CompileError::NotInByond { what, byond } => {
                write!(f, "BYOND {} does not support `{}`", byond, what)
            }
            CompileError::UnsupportedCompilerMacro { name } => {
                write!(f, "`{}` cannot be used here", name)
            }
            CompileError::BadProcReference(why) => write!(f, "invalid proc reference: {}", why),
        }
    }
}

pub struct ExprScope<'a> {
    pub static_local: &'a dyn Fn(&str) -> Option<ExprGlobal>,
    pub has_src_var: &'a dyn Fn(&str) -> bool,
    pub has_src_proc: &'a dyn Fn(&str) -> bool,
    pub global: &'a dyn Fn(&str) -> Option<ExprGlobal>,
    pub globals: &'a str,
    pub proc_ref: &'a dyn Fn(&str, &str) -> Result<FoundProc, String>,
    pub proc_path: &'a dyn Fn(&str) -> Option<FoundProc>,
}

pub struct FoundProc {
    pub tag: u8,
    pub data: u32,
    pub warning: Option<String>,
}

pub enum ExprGlobal {
    Id(u32),
    Ambiguous { slots: usize },
    NotFound,
}

pub fn compile_expr(code: &str, params: &[&str]) -> Result<Vec<Node>, CompileError> {
    compile_expr_for(code, params, ByondVersion::LATEST)
}

pub fn compile_expr_for(
    code: &str,
    params: &[&str],
    byond: ByondVersion,
) -> Result<Vec<Node>, CompileError> {
    compile_expr_in(code, params, None, byond)
}

pub fn compile_expr_in(
    code: &str,
    params: &[&str],
    scope: Option<&ExprScope>,
    byond: ByondVersion,
) -> Result<Vec<Node>, CompileError> {
    compile_expr_warned(code, params, scope, byond).map(|(nodes, _)| nodes)
}

pub fn compile_expr_warned(
    code: &str,
    params: &[&str],
    scope: Option<&ExprScope>,
    byond: ByondVersion,
) -> Result<(Vec<Node>, Vec<Diagnostic>), CompileError> {
    use dreammaker::ast::{Spanned, Statement};
    let expr = parse_expr(code, byond)?;
    let value = proc_value(vec![Spanned::new(
        dreammaker::Location::BUILTINS,
        Statement::Return(Some(expr)),
    )]);
    let (tree, order) = builtins_tree(byond);
    let compiled = compile_statements(&value, tree, order, params, scope, byond, false).map_err(
        |e| match e {
            CompileError::AtLine(_, e) => *e,
            e => e,
        },
    )?;
    Ok((compiled.nodes, compiled.warnings))
}

fn proc_value(
    code: Vec<dreammaker::ast::Spanned<dreammaker::ast::Statement>>,
) -> dreammaker::objtree::ProcValue {
    dreammaker::objtree::ProcValue {
        location: dreammaker::Location::BUILTINS,
        parameters: Box::new([]),
        docs: Default::default(),
        code: Some(code.into_boxed_slice()),
        body_range: None,
        first_line: None,
        next_lines: Box::new([]),
        end_lines: Box::new([]),
        operator_lines: Box::new([]),
        parse_order: 0,
    }
}

pub fn parse_expr(code: &str, byond: ByondVersion) -> Result<Expression, CompileError> {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);

    let mut lexer =
        dreammaker::lexer::Lexer::new(&ctx, dreammaker::FileId::BUILTINS, code.as_bytes());
    let tokens: Vec<dreammaker::lexer::LocatedToken> =
        dreammaker::IndentProcessor::new(&ctx, &mut lexer).collect();
    let taken = std::cell::Cell::new(0usize);
    let expr = ctx.parse_expression(
        dreammaker::Location::BUILTINS,
        tokens
            .iter()
            .cloned()
            .inspect(|_| taken.set(taken.get() + 1)),
    )?;

    let rest = &tokens[taken.get().saturating_sub(1).min(tokens.len())..];
    let ends = |token: &dreammaker::lexer::LocatedToken| {
        use dreammaker::lexer::{Punctuation, Token};
        matches!(
            token.token,
            Token::Eof | Token::Punct(Punctuation::Newline | Punctuation::Semicolon)
        )
    };
    if taken.get() > 0 && !rest.iter().all(ends) {
        return Err(CompileError::ExpectedEnd);
    }

    for err in ctx.errors().iter() {
        if err.severity() == Severity::Error {
            return Err(err.clone().into());
        }
    }
    Ok(expr)
}

#[derive(Debug)]
pub struct CompiledBody {
    pub nodes: Vec<Node>,
    pub locals: Vec<String>,
    pub warnings: Vec<Diagnostic>,
}

const ARGS_FROM_LIST: u32 = 65535;

const BODY_PROC: &str = "dmasm_body";
const BODY_FILE: &str = "<dmasm expression>";

pub fn is_body(code: &str) -> bool {
    use dreammaker::ast::Statement;
    let Ok(tree) = parse_body(code, ByondVersion::LATEST) else {
        return false;
    };
    match body_statements(&tree) {
        [] => false,
        [only] => match &only.elem {
            Statement::Expr(expr) => is_statement_builtin(expr, ByondVersion::LATEST),
            _ => true,
        },
        _ => true,
    }
}

fn is_statement_builtin(expr: &Expression, byond: ByondVersion) -> bool {
    use dreammaker::ast::Term;
    let Expression::Base { term, follow } = expr else {
        return false;
    };
    let Term::Call(name, args) = &term.elem else {
        return false;
    };
    if !follow.is_empty() {
        return false;
    }
    let value = proc_value(vec![]);
    let (tree, order) = builtins_tree(byond);
    let source = stub_source(&value, tree, order, byond);
    let mut compiler = debugger_compiler(&source, &[], None);
    if !matches!(
        builtin_procs::emit(&mut compiler, name.as_str(), args),
        Ok(None)
    ) {
        return false;
    }
    !matches!(
        builtin_procs::emit_statement_builtin(&mut compiler, name.as_str(), args),
        Ok(false)
    )
}

pub fn compile_body_in(
    code: &str,
    params: &[&str],
    scope: Option<&ExprScope>,
    byond: ByondVersion,
) -> Result<CompiledBody, CompileError> {
    use dreammaker::ast::{BinaryOp, Statement};

    let parsed = parse_body(code, byond)?;
    let mut statements = body_statements(&parsed).to_vec();
    let ends_with_label = matches!(
        statements.last().map(|last| &last.elem),
        Some(Statement::Expr(expr)) if statements::is_bare_label(&statements, expr)
    );
    if let Some(last) = statements.last_mut().filter(|_| !ends_with_label) {
        if let Statement::Expr(expr) = &last.elem {
            let io = matches!(
                expr,
                Expression::BinaryOp {
                    op: BinaryOp::LShift | BinaryOp::RShift,
                    ..
                }
            );
            let assigns = match expr {
                Expression::AssignOp { .. } => true,
                Expression::Base { follow, .. } => matches!(
                    follow.last().map(|f| &f.elem),
                    Some(dreammaker::ast::Follow::Unary(
                        dreammaker::ast::UnaryOp::PreIncr
                            | dreammaker::ast::UnaryOp::PostIncr
                            | dreammaker::ast::UnaryOp::PreDecr
                            | dreammaker::ast::UnaryOp::PostDecr
                    ))
                ),
                _ => false,
            };
            if !io && !assigns && !is_statement_builtin(expr, byond) {
                last.elem = Statement::Return(Some(expr.clone()));
            }
        }
    }
    let value = dreammaker::objtree::ProcValue {
        code: Some(statements.into_boxed_slice()),
        ..parsed
            .root()
            .get()
            .procs
            .get(BODY_PROC)
            .expect("the body's proc")
            .value[0]
            .clone()
    };
    let order = VisitingOrder::for_build(&parsed, byond);
    compile_statements(&value, &parsed, &order, params, scope, byond, true)
}

fn compile_statements(
    value: &dreammaker::objtree::ProcValue,
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    params: &[&str],
    scope: Option<&ExprScope>,
    byond: ByondVersion,
    lines: bool,
) -> Result<CompiledBody, CompileError> {
    let source = stub_source(value, tree, order, byond);
    let mut compiler = debugger_compiler(&source, params, scope);
    compiler.emit_ins(Instruction::DbgFile(DMString(
        BODY_FILE.as_bytes().to_vec(),
    )));
    compiler.debug_info = lines;
    statements::emit_proc_body(&mut compiler, &source, value.code.as_ref().unwrap()).map_err(
        |e| match e {
            CompileError::AtLine(line, e) => CompileError::AtLine(line.saturating_sub(1), e),
            e => e,
        },
    )?;
    if lines {
        compiler.emit_ins(Instruction::End);
    }
    let locals = std::mem::take(&mut compiler.proc.locals);
    let mut warnings = compiler.warnings.take();
    for span in warnings
        .iter_mut()
        .filter_map(|warning| warning.span.as_mut())
    {
        span.line = span.line.saturating_sub(1);
    }

    let count = params.len() as u32;
    let dot = match params.iter().rposition(|p| *p == ".") {
        Some(index) => Variable::Arg(index as u32),
        None => Variable::Dot,
    };
    let mut nodes = vec![];
    for node in compiler.nodes {
        let ins = match node {
            Node::Instruction(ins, ()) => ins,
            other => {
                nodes.push(other);
                continue;
            }
        };
        match ins {
            Instruction::DbgLine(line) => nodes.push(Node::Instruction(
                Instruction::DbgLine(line.saturating_sub(1)),
                (),
            )),
            Instruction::Ret | Instruction::End => {
                if ins == Instruction::End {
                    nodes.push(Node::Instruction(Instruction::GetVar(dot.clone()), ()));
                }
                for arg in 0..count {
                    nodes.push(Node::Instruction(
                        Instruction::GetVar(Variable::Arg(arg)),
                        (),
                    ));
                }
                nodes.push(Node::Instruction(Instruction::NewList(count + 1), ()));
                nodes.push(Node::Instruction(Instruction::Ret, ()));
            }
            ins => nodes.push(Node::Instruction(ins, ())),
        }
    }
    Ok(CompiledBody {
        nodes,
        locals,
        warnings,
    })
}

fn stub_source<'a>(
    value: &'a dreammaker::objtree::ProcValue,
    tree: &'a dreammaker::objtree::ObjectTree,
    order: &'a VisitingOrder,
    byond: ByondVersion,
) -> procs::ProcSource<'a> {
    procs::ProcSource {
        tree,
        order,
        ty: tree.root(),
        name: BODY_PROC,
        value,
        file: BODY_FILE,
        debug_info: true,
        index: Some(0),
        byond,
        file_names: None,
    }
}

fn debugger_compiler<'a>(
    source: &procs::ProcSource<'a>,
    params: &[&str],
    scope: Option<&'a ExprScope<'a>>,
) -> Compiler<'a> {
    let ctx = procs::proc_ctx(source, vec![String::new(); params.len()]);
    let mut compiler = Compiler::new(params.iter().map(|x| x.to_string()).collect(), ctx);
    compiler.byond = source.byond;
    compiler.expr_scope = scope;
    compiler.debugger = true;
    compiler
}

fn parse_body(
    code: &str,
    byond: ByondVersion,
) -> Result<dreammaker::objtree::ObjectTree, CompileError> {
    let lines: Vec<&str> = code.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let common = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| &line[..indent(line)])
        .reduce(|a, b| {
            let same = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            &a[..same]
        })
        .unwrap_or("");
    let lines: Vec<&str> = lines
        .iter()
        .map(|line| line.strip_prefix(common).unwrap_or(line.trim_start()))
        .collect();
    let unit = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| &line[..indent(line)])
        .find(|prefix| !prefix.is_empty())
        .unwrap_or("\t");
    let mut text = format!("/proc/{}()\n", BODY_PROC);
    for line in &lines {
        text.push_str(unit);
        text.push_str(line);
        text.push('\n');
    }

    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, BODY_FILE.into(), text);
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    if let Some(err) = ctx
        .errors()
        .iter()
        .find(|e| e.severity() == Severity::Error)
    {
        let mut at = err.location();
        at.line = at
            .line
            .saturating_sub(1)
            .clamp(1, lines.len().max(1) as u32);
        at.column = (at.column.saturating_sub(unit.len() as u16) + common.len() as u16).max(1);
        return Err(CompileError::ParseError(dreammaker::DMError::new(
            at,
            err.description(),
        )));
    }
    if tree
        .root()
        .get()
        .procs
        .get(BODY_PROC)
        .is_none_or(|p| p.value.is_empty())
    {
        return Err(CompileError::UnsupportedStatement("code outside proc body"));
    }
    Ok(tree)
}

pub fn builtin_object_tree(byond: ByondVersion) -> &'static dreammaker::objtree::ObjectTree {
    &builtins_tree(byond).0
}

fn builtins_tree(byond: ByondVersion) -> &'static (dreammaker::objtree::ObjectTree, VisitingOrder) {
    type Tree = std::sync::OnceLock<(dreammaker::objtree::ObjectTree, VisitingOrder)>;
    static TREES: [Tree; ByondVersion::BUILTIN_CONFIG_COUNT] =
        [const { Tree::new() }; ByondVersion::BUILTIN_CONFIG_COUNT];
    TREES[byond.builtin_config_index()].get_or_init(|| {
        let ctx = dreammaker::Context::default();
        byond.read_as(&ctx);
        let pp = dreammaker::Preprocessor::from_buffer(&ctx, BODY_FILE.into(), "");
        let tree = dreammaker::Parser::new(&ctx, pp).parse_object_tree();
        let order = VisitingOrder::for_build(&tree, byond);
        (tree, order)
    })
}

fn body_statements(
    tree: &dreammaker::objtree::ObjectTree,
) -> &[dreammaker::ast::Spanned<dreammaker::ast::Statement>] {
    tree.root()
        .get()
        .procs
        .get(BODY_PROC)
        .and_then(|p| p.value[0].code.as_deref())
        .unwrap_or(&[])
}

fn src_member(member: Follow) -> Expression {
    let location = dreammaker::Location::BUILTINS;
    Expression::Base {
        term: Box::new(dreammaker::ast::Spanned::new(
            location,
            dreammaker::ast::Term::Ident("src".into()),
        )),
        follow: vec![dreammaker::ast::Spanned::new(location, member)].into(),
    }
}

#[derive(Debug, PartialEq)]
enum EvalKind {
    Stack,

    ListRef,

    Range,

    Global,

    ArgList,

    Var(Variable),

    Field(ChainBuilder, Field),

    Flag { after_pop: bool },
}

struct Place {
    kind: EvalKind,
    computed: bool,
}

impl fmt::Display for EvalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalKind::Stack => write!(f, "stack value"),
            EvalKind::ListRef => write!(f, "list access"),
            EvalKind::Range => write!(f, "range"),
            EvalKind::Global => write!(f, "global"),
            EvalKind::ArgList => write!(f, "arglist"),
            EvalKind::Var(_) => write!(f, "variable"),
            EvalKind::Field(_, _) => write!(f, "field access"),
            EvalKind::Flag { .. } => write!(f, "test flag"),
        }
    }
}

#[derive(Clone)]
struct Compiler<'a> {
    params: Vec<String>,
    nodes: Vec<Node>,
    label_count: u32,
    expression_depth: usize,
    short_circuit_labels: Vec<(String, bool)>,
    proc: procs::ProcCtx<'a>,
    expr_scope: Option<&'a ExprScope<'a>>,
    debugger: bool,
    cache: Option<Vec<procs::CacheBase>>,
    last_line: Option<u32>,
    implicit_type: Option<Implied>,
    explicit_src: bool,
    debug_info: bool,
    byond: ByondVersion,
    label_states: std::collections::HashMap<String, (u32, Option<Vec<procs::CacheBase>>)>,
    condition_chain: bool,
    mul_lhs: bool,
    regroup_root: bool,
    regroup_chain: bool,
    global_field: bool,
    parenthesized_postfix: bool,
    call_sites: Vec<CallSite>,
    cached_values: u32,
    value_discarded: bool,
    other_file: bool,
    line_pending: bool,
    pub(super) read_on_pending: bool,
    pub(super) read_to: Option<u32>,
    pub(super) skip_compound: bool,
    pub(super) place: bool,
    proc_macro_ok: bool,
    no_fold: bool,
    live_only: bool,
    warnings: std::cell::RefCell<Vec<Diagnostic>>,
    byond_bugs: std::cell::RefCell<Vec<ByondBug>>,
    list_elem_type: Option<dreammaker::objtree::TypeRef<'a>>,
    safe_place: bool,
}

impl<'a> Compiler<'a> {
    fn new(params: Vec<String>, proc: procs::ProcCtx<'a>) -> Self {
        Compiler {
            params,
            nodes: vec![],
            label_count: 0,
            expression_depth: 0,
            short_circuit_labels: vec![],
            proc,
            expr_scope: None,
            debugger: false,
            cache: None,
            last_line: None,
            implicit_type: None,

            explicit_src: false,
            debug_info: true,
            byond: ByondVersion::LATEST,
            label_states: Default::default(),
            condition_chain: false,
            mul_lhs: false,
            regroup_root: false,
            regroup_chain: false,
            global_field: false,
            parenthesized_postfix: false,
            call_sites: vec![],
            cached_values: 0,
            value_discarded: false,
            other_file: false,
            line_pending: false,
            read_on_pending: false,
            read_to: None,
            skip_compound: false,
            place: false,
            warnings: Default::default(),
            byond_bugs: Default::default(),
            proc_macro_ok: false,
            no_fold: false,
            live_only: false,
            list_elem_type: None,
            safe_place: false,
        }
    }

    fn emit_ins(&mut self, mut ins: Instruction) {
        if !self.debug_info && matches!(ins, Instruction::DbgLine(_) | Instruction::DbgFile(_)) {
            return;
        }
        if let (Instruction::DbgLine(_), true) = (&ins, self.other_file) {
            self.other_file = false;
            self.last_line = None;
            let file = self.proc.file.clone();
            self.emit_ins(Instruction::DbgFile(DMString(file.into_bytes())));
        }
        if let Instruction::DbgLine(line) = ins {
            self.line_pending = false;
            self.read_on_pending = false;
            if self.last_line == Some(line) {
                return;
            }
            self.last_line = Some(line);
        }
        if ins == Instruction::SetVar(Variable::Cache) {
            self.cached_values += 1;
        }
        procs::track_cache(&mut self.cache, &mut ins, &mut self.explicit_src);
        if matches!(
            ins,
            Instruction::Switch(_)
                | Instruction::SwitchRange(_)
                | Instruction::PickSwitch(_)
                | Instruction::PickProb(_)
        ) {
            self.proc.clear_new_vars = true;
        }
        let mut targets = procs::label_targets(&ins);
        targets.sort();
        targets.dedup();
        for target in targets {
            let state = if matches!(ins, Instruction::Spawn(_)) {
                None
            } else {
                self.cache.clone()
            };
            self.label_states
                .entry(target)
                .and_modify(|(n, s)| {
                    *n += 1;
                    if *s != state {
                        *s = None
                    }
                })
                .or_insert((1, state));
        }
        self.nodes.push(Node::Instruction(ins, ()));
    }

    fn emit_label(&mut self, label: String) {
        let falls_through = !matches!(
            self.nodes.last(),
            Some(Node::Instruction(
                Instruction::Jmp(_)
                    | Instruction::JmpLoop(_)
                    | Instruction::Switch(_)
                    | Instruction::SwitchRange(_)
                    | Instruction::PickSwitch(_)
                    | Instruction::PickProb(_),
                _
            ))
        );
        let jumped = self.label_states.remove(&label);
        self.cache = match (falls_through, jumped) {
            (false, Some((1, state))) => state,
            _ => None,
        };
        self.nodes.push(Node::Label(Label::Named(label)));
    }

    fn emit_loop_label(&mut self, label: String) {
        self.cache = None;
        self.nodes.push(Node::Label(Label::Named(label)));
    }

    fn emit_call_args(&mut self, args: Vec<Expression>) -> Result<u32, CompileError> {
        let count = args.len() as u32;
        Ok(match args::emit(self, args::ArgsContext::Proc, args)? {
            args::ArgsResult::Normal => count,
            args::ArgsResult::Assoc => {
                self.emit_ins(Instruction::NewAssocList(count));
                ARGS_FROM_LIST
            }
            args::ArgsResult::ArgList => ARGS_FROM_LIST,
        })
    }

    fn proc_macros_known(&self) -> bool {
        !self.debugger
    }

    fn static_type_name(&self, expr: &Expression) -> Option<String> {
        procs::expr_type(self, expr).map(|t| t.get().path.clone())
    }

    fn place_type_name(&self, place: &Expression) -> Option<String> {
        self.static_type_name(place)
            .filter(|_| procs::place_typed(place))
    }

    fn implied_type(&self) -> Result<Option<String>, CompileError> {
        match &self.implicit_type {
            Some(Implied::Type(path)) => Ok(Some(path.clone())),
            Some(Implied::Untyped(place)) if !self.debugger => {
                Err(CompileError::UntypedDestination(place.clone()))
            }
            _ => Ok(None),
        }
    }

    fn assignment_destination(&self, op: dreammaker::ast::AssignOp, place: &Expression) -> Implied {
        use dreammaker::ast::AssignOp;
        let safe = matches!(place, Expression::Base { follow, .. }
            if follow.iter().any(|f| statements::is_safe_follow(&f.elem)));
        if matches!(op, AssignOp::OrAssign | AssignOp::AndAssign)
            && safe
            && !self.byond.types_safe_logical_assignment()
        {
            return Implied::Untyped("?.".to_owned());
        }
        self.destination(place)
    }

    fn destination(&self, place: &Expression) -> Implied {
        match self.destination_type(place) {
            Some(path) => Implied::Type(path),
            None => Implied::Untyped(destination_name(place)),
        }
    }

    fn destination_type(&self, place: &Expression) -> Option<String> {
        let var_type = |place: &Expression| match place {
            Expression::Base { term, follow }
                if follow.is_empty()
                    && matches!(&term.elem, dreammaker::ast::Term::Ident(i) if i.as_str() == "args") =>
            {
                Some("/list".to_owned())
            }
            _ => self
                .place_type_name(place)
                .or_else(|| statements::list_type_of(self, place)),
        };
        let Expression::Base { term, follow } = place else {
            return var_type(place);
        };
        match follow.split_last().map(|(last, rest)| (&last.elem, rest)) {
            Some((Follow::Index(dreammaker::ast::ListAccessKind::Normal, _), rest))
                if !matches!(rest.last().map(|f| &f.elem), Some(Follow::Index(..))) =>
            {
                var_type(&Expression::Base {
                    term: term.clone(),
                    follow: rest.to_vec().into_boxed_slice(),
                })
            }
            Some((Follow::Index(..), _)) => None,
            _ => var_type(place),
        }
    }

    pub(crate) fn end_assignment_statement(&mut self) {
        if self.cache.as_ref().is_some_and(|h| h.len() > 1) {
            self.cache = None;
        }
    }

    fn new_label(&mut self) -> String {
        let label = format!("LAB_{:0>4X}", self.label_count);
        self.label_count += 1;
        label
    }

    fn emit_find_var(&mut self, ident: dreammaker::ast::Ident) -> Result<EvalKind, CompileError> {
        if procs::is_later_local(self, ident.as_str()) {
            return Err(CompileError::UnsupportedStatement(LATER_LOCAL));
        }
        if let Some(kind) = procs::find_var(self, ident.as_str()) {
            return Ok(kind);
        }

        if let Some(index) = self.params.iter().rposition(|x| *x == ident.as_str()) {
            return Ok(EvalKind::Var(Variable::Arg(index as u32)));
        }

        Ok(match ident.as_str() {
            "." => EvalKind::Var(Variable::Dot),
            "usr" => EvalKind::Var(Variable::Usr),
            "src" => EvalKind::Var(Variable::Src),
            "args" => EvalKind::Var(Variable::Args),
            "world" => EvalKind::Var(Variable::World),
            "caller" | "callee" if !self.byond.has_caller_and_callee() && !self.debugger => {
                self.warn(Id::CallerOrCalleeBefore516, CALLER_OR_CALLEE_BEFORE_516);
                match ident.as_str() {
                    "caller" => EvalKind::Var(Variable::Caller),
                    _ => EvalKind::Var(Variable::Callee),
                }
            }
            "caller" => EvalKind::Var(Variable::Caller),
            "callee" => EvalKind::Var(Variable::Callee),
            "global" => EvalKind::Global,

            name => match self.expr_scope {
                Some(scope) => {
                    if let Some(found) = (scope.static_local)(name) {
                        return Self::global_kind(name, found);
                    }
                    if (scope.has_src_var)(name) {
                        return self.emit_expr(src_member(Follow::Field(
                            dreammaker::ast::PropertyAccessKind::Dot,
                            ident.clone(),
                        )));
                    }
                    return self.emit_global_by_name(name);
                }

                None if self.debugger => {
                    EvalKind::Var(Variable::Global(GlobalVar::named(name.as_bytes(), None)))
                }
                None => return Err(CompileError::UndefinedVar(name.to_owned())),
            },
        })
    }

    fn emit_global_by_name(&mut self, name: &str) -> Result<EvalKind, CompileError> {
        let scope = self
            .expr_scope
            .expect("a global by name outside a debugger's expression");
        match (scope.global)(name) {
            None => Err(CompileError::UndefinedVar(name.to_owned())),
            Some(found) => Self::global_kind(name, found),
        }
    }

    fn global_kind(name: &str, found: ExprGlobal) -> Result<EvalKind, CompileError> {
        match found {
            ExprGlobal::Ambiguous { slots } => Err(CompileError::AmbiguousGlobal {
                name: name.to_owned(),
                slots,
            }),
            ExprGlobal::NotFound => Err(CompileError::StaticNotFound(name.to_owned())),
            ExprGlobal::Id(id) => {
                let mut global = GlobalVar::named(name.as_bytes(), Some(StaticScope::Global));
                global.id = Some(id);
                Ok(EvalKind::Var(Variable::Global(global)))
            }
        }
    }

    fn emit_move_to_stack(&mut self, kind: EvalKind) -> Result<EvalKind, CompileError> {
        match kind {
            EvalKind::Stack => {}

            EvalKind::ListRef => {
                self.emit_ins(Instruction::ListGet);
            }

            EvalKind::Range => return Err(CompileError::UnexpectedRange),
            EvalKind::Global => return Err(CompileError::UnexpectedGlobal),
            EvalKind::ArgList => return Err(CompileError::UnexpectedArgList),

            EvalKind::Var(var) => {
                self.emit_ins(Instruction::GetVar(var));
            }

            EvalKind::Field(builder, field) => {
                let var = builder.get_field(field);
                self.emit_ins(Instruction::GetVar(var));
            }

            EvalKind::Flag { .. } => self.emit_ins(Instruction::GetFlag),
        }

        Ok(EvalKind::Stack)
    }

    fn is_writable(&self, var: &Variable) -> bool {
        is_variable(var)
            && !matches!(var, Variable::Global(global) if procs::is_const_global(self, global))
    }

    fn written_field(&self, builder: ChainBuilder, field: Field) -> Result<Variable, CompileError> {
        let field = self.refuse_constant(field)?;
        Ok(builder.get_field(field))
    }

    fn refuse_constant(&self, field: Field) -> Result<Field, CompileError> {
        if !self.is_constant_field(&field) {
            return Ok(field);
        }
        match field {
            Field::Named(name) | Field::Constant(name) => Err(CompileError::ConstantWrite(name)),
            field => Ok(field),
        }
    }

    fn is_constant_field(&self, field: &Field) -> bool {
        match field {
            Field::Constant(_) => true,
            Field::Named(name) => procs::is_builtin_const_var(self, name),
            Field::Static(_) => false,
        }
    }

    fn emit_move_to_stack_or_flag(&mut self, kind: EvalKind) -> Result<EvalKind, CompileError> {
        match kind {
            EvalKind::Flag { .. } => Ok(kind),
            kind => self.emit_move_to_stack(kind),
        }
    }

    fn short_circuit(&mut self) -> String {
        let label = self.short_circuit_labels.last_mut().unwrap();
        label.1 = true;
        label.0.to_owned()
    }

    fn emit_constant(
        &mut self,
        value: dreammaker::constants::Constant,
    ) -> Result<(), CompileError> {
        use dreammaker::constants::Constant;
        match value {
            Constant::Float(n) => self.emit_number(n),
            Constant::Null(_) => self.emit_ins(Instruction::PushVal(operands::Value::Null)),
            Constant::String(s) => self.emit_ins(Instruction::PushVal(operands::Value::DMString(
                strings::parse(s.as_str())?,
            ))),
            Constant::Resource(r) => self.emit_ins(Instruction::PushVal(
                operands::Value::Resource(r.as_str().to_owned()),
            )),
            Constant::Prefab(pop) if pop.vars.is_empty() => self.emit_ins(Instruction::PushVal(
                operands::Value::Path(pop.path.to_string()),
            )),
            _ => {
                return Err(CompileError::UnsupportedStatement(
                    "`const` variable with a complex value",
                ))
            }
        }
        Ok(())
    }

    fn emit_number(&mut self, value: f32) {
        if value.fract() == 0.0 && (0.0..=65535.0).contains(&value) {
            self.emit_ins(Instruction::PushInt(value as i32));
        } else {
            self.emit_ins(Instruction::PushVal(operands::Value::Number(value)));
        }
    }

    fn emit_folded(&mut self, folded: Option<fold::Constant>) -> bool {
        match folded {
            Some(fold::Constant::Number(value)) => self.emit_number(value),
            Some(fold::Constant::Text(text)) => self.emit_ins(Instruction::PushVal(
                operands::Value::DMString(DMString(text)),
            )),
            Some(fold::Constant::Null) => {
                self.emit_ins(Instruction::PushVal(operands::Value::Null))
            }
            Some(fold::Constant::Path(path)) => {
                self.emit_ins(Instruction::PushVal(operands::Value::Path(path)))
            }
            Some(fold::Constant::New) | None => return false,
        }
        true
    }

    fn emit_inner_expr(&mut self, expr: Expression) -> Result<EvalKind, CompileError> {
        let root = std::mem::take(&mut self.regroup_root);
        let place = std::mem::take(&mut self.place);
        let safe_place = std::mem::take(&mut self.safe_place);
        let value_discarded = std::mem::take(&mut self.value_discarded);
        if let Some(line) = self.read_on_line(&expr).filter(|_| !place) {
            if self.read_to.is_some_and(|r| line < r) && self.last_line == self.read_to {
                self.emit_ins(Instruction::DbgLine(line));
                self.read_on_pending = true;
            } else {
                self.read_on(line);
            }
        }
        let ends = self.proc.end_lines;
        let skip = std::mem::take(&mut self.skip_compound);
        if let Some(line) = compound_line(&expr, ends).filter(|_| !place && !skip) {
            let term = matches!(expr, Expression::Base { .. });
            if self.line_pending
                || (term && self.read_on_pending)
                || self.last_line.is_some_and(|l| line > l)
            {
                self.emit_ins(Instruction::DbgLine(line));
            }
        }
        if let Some(line) = self.named_call_end(&expr).filter(|_| !place) {
            self.read_on(line);
        }
        let folded = fold::constant(self, &expr);
        if folded.as_ref().is_some_and(|c| *c != fold::Constant::New) && fold::has_logic(&expr) {
            self.cache = None;
        }
        if folded.as_ref().is_some_and(|c| *c != fold::Constant::New)
            && self.debug_info
            && !self.other_file
            && syntax::has_static_field(&expr)
            && self.names_other_file(&expr)
        {
            self.other_file = true;
        }
        if self.emit_folded(folded) {
            return Ok(EvalKind::Stack);
        }
        let expr = match expr {
            Expression::Base { term, follow } => {
                let (term, follow) = unary::as_dreammaker_dereferences(self, term, follow);
                unary::refuse_unsupported_deref(self, &follow)?;
                Expression::Base { term, follow }
            }
            expr => expr,
        };
        match expr {
            Expression::TernaryOp { cond, if_, else_ } if fold::value(self, &cond).is_some() => {
                let chosen = if fold::value(self, &cond).unwrap().truthy() {
                    if_
                } else {
                    else_
                };
                if self.debug_info
                    && !self.other_file
                    && syntax::has_static_field(&cond)
                    && self.names_other_file(&cond)
                {
                    if let Some(line) = self.last_line {
                        self.other_file = true;
                        self.emit_ins(Instruction::DbgLine(line));
                    }
                }
                self.value_discarded = value_discarded;
                let kind = self.emit_expr_or_flag(*chosen)?;
                self.emit_move_to_stack_or_flag(kind)
            }
            Expression::TernaryOp { cond, if_, else_ } => ternary::emit(self, *cond, *if_, *else_),
            Expression::BinaryOp { op, lhs, rhs } => {
                self.regroup_chain = root;
                self.value_discarded = value_discarded;
                binary_ops::emit(self, op, *lhs, *rhs)
            }
            Expression::AssignOp { op, lhs, rhs } => assignment::emit(self, op, *lhs, *rhs),

            Expression::Base { term, follow }
                if follow.is_empty()
                    && matches!(&term.elem, dreammaker::ast::Term::Locate { in_list: Some(list), .. }
                        if matches!(**list, Expression::BinaryOp { op: dreammaker::ast::BinaryOp::In, .. })) =>
            {
                let dreammaker::ast::Term::Locate {
                    args,
                    in_list: Some(list),
                } = term.elem
                else {
                    unreachable!()
                };
                let Expression::BinaryOp { lhs, rhs, .. } = *list else {
                    unreachable!()
                };
                let locate = Expression::Base {
                    term: Box::new(dreammaker::ast::Spanned::new(
                        term.location,
                        dreammaker::ast::Term::Locate {
                            args,
                            in_list: Some(lhs),
                        },
                    )),
                    follow,
                };
                self.value_discarded = value_discarded;
                self.emit_expr_or_flag(Expression::BinaryOp {
                    op: dreammaker::ast::BinaryOp::In,
                    lhs: Box::new(locate),
                    rhs,
                })
            }
            Expression::Base { term, follow }
                if match follow.first().map(|f| &f.elem) {
                    Some(Follow::Unary(
                        dreammaker::ast::UnaryOp::Reference
                        | dreammaker::ast::UnaryOp::PreIncr
                        | dreammaker::ast::UnaryOp::PostIncr
                        | dreammaker::ast::UnaryOp::PreDecr
                        | dreammaker::ast::UnaryOp::PostDecr,
                    )) => true,
                    Some(Follow::Unary(dreammaker::ast::UnaryOp::Dereference)) => matches!(
                        &term.elem,
                        dreammaker::ast::Term::Expr(inner)
                            if unary::is_flattenable_deref_operand(inner)
                    ),
                    _ => false,
                } && matches!(&term.elem, dreammaker::ast::Term::Expr(inner)
                        if matches!(**inner, Expression::Base { .. })) =>
            {
                let dreammaker::ast::Term::Expr(inner) = term.elem else {
                    unreachable!()
                };
                let Expression::Base {
                    term: inner_term,
                    follow: inner_follow,
                } = *inner
                else {
                    unreachable!()
                };
                let follow: Box<[_]> = inner_follow.iter().chain(follow.iter()).cloned().collect();
                self.parenthesized_postfix = unary::has_postfix_under_deref(&follow);
                self.value_discarded = value_discarded;
                self.emit_expr_or_flag(Expression::Base {
                    term: inner_term,
                    follow,
                })
            }
            Expression::Base { term, follow } => {
                let unspanned_follows: Vec<Follow> =
                    follow.iter().map(|f| f.elem.clone()).collect();
                unary::warn_made_pointer(self, &term.elem, &unspanned_follows);
                if !follow.is_empty()
                    && matches!(&term.elem, dreammaker::ast::Term::Ident(i) if i.as_str() == "src")
                {
                    self.explicit_src = true;
                }
                if unspanned_follows
                    .iter()
                    .any(|f| matches!(f, Follow::StaticField(_)))
                {
                    let chain = Expression::Base {
                        term: term.clone(),
                        follow: follow.clone(),
                    };
                    if let Some((at, decl)) = procs::last_scoped_static(self, &chain) {
                        let Follow::StaticField(name) = &unspanned_follows[at] else {
                            unreachable!()
                        };
                        let scope = decl.ty().get().path.clone();
                        let kind = EvalKind::Var(Variable::Global(GlobalVar::named(
                            name.as_str().as_bytes(),
                            Some(StaticScope::of_type(&scope)),
                        )));
                        let ty = procs::declared_type(self, &decl.get().var_type);
                        let rest = unspanned_follows[at + 1..].to_vec();
                        if follow::rewrites_scoped_static(self, place, &rest) {
                            let holder = Expression::Base {
                                term,
                                follow: follow[..at].to_vec().into_boxed_slice(),
                            };
                            let holder = self.emit_expr(holder)?;
                            self.emit_move_to_stack(holder)?;
                            self.emit_ins(Instruction::SetVar(Variable::Cache));
                        }
                        self.global_field = true;
                        let kind = follow::scoped_static_receiver(self, kind, &rest)?;
                        self.value_discarded = value_discarded;
                        self.place = place;
                        return follow::emit_typed(self, rest, kind, ty);
                    }
                }
                let mut type_term = &term.elem;
                while let dreammaker::ast::Term::Expr(inner) = type_term {
                    match &**inner {
                        Expression::Base { term, follow } if follow.is_empty() => {
                            type_term = &term.elem
                        }
                        _ => break,
                    }
                }
                if let (
                    dreammaker::ast::Term::Prefab(prefab),
                    Some(Follow::StaticField(_) | Follow::ProcReference(_)),
                ) = (type_term, unspanned_follows.first())
                {
                    if prefab.vars.is_empty() && !self.debugger {
                        self.global_field = true;
                        let ty = procs::scope_head_type(self, prefab);
                        let names: Vec<&str> = unspanned_follows
                            .iter()
                            .map_while(|f| match f {
                                Follow::StaticField(name) => Some(name.as_str()),
                                _ => None,
                            })
                            .collect();
                        let leads_to_static = ty.is_some()
                            && (2..=names.len()).any(|n| {
                                procs::static_chain(self, ty, &names[..n])
                                    .is_some_and(|d| procs::is_global_member(&d))
                            })
                            && !names.first().is_some_and(|name| {
                                ty.and_then(|t| procs::member_var(t, name))
                                    .is_some_and(|d| procs::is_global_member(&d))
                            });
                        let kind = match leads_to_static {
                            true => EvalKind::Global,
                            false
                                if procs::updates_type_scope_variable(
                                    self,
                                    ty,
                                    &unspanned_follows,
                                    place,
                                ) =>
                            {
                                follow::warn_scoped_variable_change(self, &unspanned_follows[1..]);
                                let path = ty.map(|t| t.get().path.clone()).unwrap_or_default();
                                self.emit_ins(Instruction::PushVal(operands::Value::Path(path)));
                                self.emit_ins(Instruction::SetVar(Variable::Cache));
                                let Follow::StaticField(name) = &unspanned_follows[0] else {
                                    unreachable!()
                                };
                                EvalKind::Field(
                                    ChainBuilder::begin(Variable::Cache),
                                    Field::Named(name.as_str().to_owned()),
                                )
                            }
                            false => procs::emit_type_scope(self, ty, &unspanned_follows[0])?,
                        };
                        let ty = match &unspanned_follows[0] {
                            Follow::StaticField(name)
                                if !["type", "parent_type"].contains(&name.as_str()) =>
                            {
                                ty.and_then(|t| procs::member_var(t, name.as_str()))
                                    .and_then(|d| procs::declared_type(self, &d.get().var_type))
                            }
                            _ => ty,
                        };
                        self.value_discarded = value_discarded;
                        return follow::emit_typed(self, unspanned_follows[1..].to_vec(), kind, ty);
                    }
                    if let (Some(scope), Follow::ProcReference(name)) =
                        (self.expr_scope, &unspanned_follows[0])
                    {
                        if prefab.vars.is_empty() {
                            let path = prefab.path.to_string();
                            let found = (scope.proc_ref)(&path, name.as_str())
                                .map_err(CompileError::BadProcReference)?;
                            self.emit_found_proc(found);
                            self.value_discarded = value_discarded;
                            return follow::emit(
                                self,
                                unspanned_follows[1..].to_vec(),
                                EvalKind::Stack,
                            );
                        }
                    }
                }
                let (ty, after) = procs::start_type(self, &term.elem);
                let elem_ty = match &term.elem {
                    dreammaker::ast::Term::Ident(_) | dreammaker::ast::Term::GlobalIdent(_) => {
                        procs::declared_type_path(
                            self,
                            &dreammaker::ast::Expression::Base {
                                term: term.clone(),
                                follow: Default::default(),
                            },
                        )
                        .and_then(|path| procs::list_elem_type(self, &path))
                    }
                    _ => None,
                };
                let is_ident = matches!(term.elem, dreammaker::ast::Term::Ident(_));
                self.value_discarded = value_discarded && unspanned_follows.is_empty();
                let mut kind = term::emit(self, term.elem)?;
                if is_ident
                    && !self.proc.ty.is_root()
                    && matches!(
                        unspanned_follows.first(),
                        Some(
                            Follow::Field(
                                dreammaker::ast::PropertyAccessKind::Dot
                                    | dreammaker::ast::PropertyAccessKind::Colon,
                                _
                            ) | Follow::Call(
                                dreammaker::ast::PropertyAccessKind::Dot
                                    | dreammaker::ast::PropertyAccessKind::Colon,
                                _,
                                _
                            )
                        )
                    )
                {
                    if let EvalKind::Var(Variable::Global(g)) = &kind {
                        if let Some(StaticScope::Type(scope)) = &g.scope {
                            kind = EvalKind::Field(
                                ChainBuilder::begin(Variable::Src),
                                Field::Static(GlobalVar::named(
                                    &g.name.0,
                                    Some(StaticScope::of_type(scope)),
                                )),
                            );
                        }
                    }
                }
                self.list_elem_type = elem_ty;
                self.safe_place = safe_place;
                self.place = place;
                self.value_discarded = value_discarded;
                let kind = follow::emit_after(self, unspanned_follows, kind, ty, after)?;
                Ok(kind)
            }
        }
    }

    fn record_call(&mut self, args: usize, receiver_in_cache: bool) {
        self.call_sites.push(CallSite {
            args,
            call: self.nodes.len() - 1,
            receiver_in_cache,
            depth: self.expression_depth(),
        });
    }

    fn expression_depth(&self) -> usize {
        self.expression_depth
    }

    fn speculate<T>(&mut self, look: impl FnOnce(&mut Self, usize) -> T) -> T {
        let nodes = std::mem::take(&mut self.nodes);
        let saved = self.clone();
        self.nodes = nodes;
        let start = self.nodes.len();
        let found = look(self, start);
        let mut nodes = std::mem::replace(self, saved).nodes;
        nodes.truncate(start);
        self.nodes = nodes;
        found
    }

    fn names_other_file(&mut self, expr: &Expression) -> bool {
        self.speculate(|c, _| {
            c.no_fold = true;
            c.live_only = true;
            c.emit_expr(expr.clone()).is_ok() && c.other_file
        })
    }

    fn emit_found_proc(&mut self, found: FoundProc) {
        if let Some(warning) = &found.warning {
            self.warn(Id::ProcPathNotDeclared, warning);
        }
        self.emit_ins(Instruction::PushVal(operands::Value::Raw {
            tag: found.tag,
            data: found.data,
        }));
    }

    fn warn(&self, id: Id, text: &str) {
        self.warn_with(Diagnostic::warning(id, text));
    }

    fn warn_with(&self, warning: Diagnostic) {
        self.record(warning, self.last_line, None);
    }

    fn warn_bug(&self, id: Id, bug: &str, ours: &str) {
        self.record(
            Diagnostic::warning(id, format!("{bug}{ours}")),
            self.last_line,
            Some(bug),
        );
    }

    fn warn_at(&self, id: Id, line: u32, text: &str) {
        self.record(Diagnostic::warning(id, text), Some(line), Some(text));
    }

    fn record(&self, warning: Diagnostic, line: Option<u32>, byond_bug: Option<&str>) {
        if let Some(bug) = byond_bug {
            let bug = ByondBug {
                id: warning.id,
                line,
                text: bug.to_owned(),
            };
            let mut bugs = self.byond_bugs.borrow_mut();
            if !bugs.contains(&bug) {
                bugs.push(bug);
            }
        }
        let warning = warning.at(line.map(Span::line));
        let mut warnings = self.warnings.borrow_mut();
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }

    fn emit_place(
        &mut self,
        op: dreammaker::ast::AssignOp,
        expr: Expression,
    ) -> Result<Place, CompileError> {
        self.place = op != dreammaker::ast::AssignOp::Assign;
        let cached_values = self.cached_values;
        let kind = self.emit_expr(expr)?;
        let computed = self.cached_values != cached_values
            || matches!(&kind, EvalKind::Var(var) if unary::is_dereference(var));
        Ok(Place { kind, computed })
    }

    fn emit_expr(&mut self, expr: Expression) -> Result<EvalKind, CompileError> {
        match self.emit_expr_or_flag(expr)? {
            flag @ EvalKind::Flag { .. } => self.emit_move_to_stack(flag),
            kind => Ok(kind),
        }
    }

    fn emit_expr_or_flag(&mut self, expr: Expression) -> Result<EvalKind, CompileError> {
        let label = format!("LAB_{:0>4X}", self.label_count);
        self.label_count += 1;
        self.expression_depth += 1;
        self.short_circuit_labels.push((label, false));

        let result = self.emit_inner_expr(expr);

        self.expression_depth -= 1;
        let (label, used) = self.short_circuit_labels.pop().unwrap();
        let kind = result?;

        if used {
            self.emit_move_to_stack(kind)?;
            self.emit_label(label);
            return Ok(EvalKind::Stack);
        }

        Ok(kind)
    }
}

#[test]
fn compiles_safe_field_increment() {
    let nodes = compile_expr("a?.b++", &["a"]).unwrap();
    let bytecode = crate::assembler::assemble(&nodes, &mut crate::TestAssembleEnv).unwrap();

    assert_eq!(
        bytecode,
        vec![
            0x84, 1337, 0x33, 0xFFD9, 0, 0x13D, 11, 0x142, 0x143, 0x63, 1337, 0x33, 0xFFD9, 0,
            0x1A, 2, 0x12,
        ]
    );
}

pub(super) fn line_at(
    lines: &[(dreammaker::Location, u32)],
    at: dreammaker::Location,
) -> Option<u32> {
    lines
        .binary_search_by_key(&at, |(l, _)| *l)
        .ok()
        .map(|i| lines[i].1)
}

fn first_token(expr: &Expression) -> dreammaker::Location {
    match expr {
        Expression::Base { term, follow } => follow
            .iter()
            .map(|f| f.location)
            .chain(std::iter::once(term.location))
            .min()
            .unwrap(),
        Expression::BinaryOp { lhs, .. } | Expression::AssignOp { lhs, .. } => first_token(lhs),
        Expression::TernaryOp { cond, .. } => first_token(cond),
    }
}

impl Compiler<'_> {
    pub(super) fn read_on(&mut self, line: u32) {
        if self.last_line.is_some_and(|l| line > l) && self.read_to.is_none_or(|r| line > r) {
            self.emit_ins(Instruction::DbgLine(line));
            self.read_on_pending = true;
            self.read_to = Some(line);
        }
    }

    pub(super) fn named_call_end(&self, expr: &Expression) -> Option<u32> {
        use dreammaker::ast::Term;
        let ctx = &self.proc;
        let named = |args: &[Expression]| {
            args.iter().any(|a| {
                matches!(
                    a,
                    Expression::AssignOp {
                        op: dreammaker::ast::AssignOp::Assign,
                        ..
                    }
                )
            })
        };
        let Expression::Base { term, follow } = expr else {
            return None;
        };
        let call = match &term.elem {
            Term::Call(_, args) | Term::ParentCall(args) | Term::SelfCall(args) => named(args),
            Term::NewImplicit { args: Some(args) }
            | Term::NewPrefab {
                args: Some(args), ..
            }
            | Term::NewMiniExpr {
                args: Some(args), ..
            } => named(args),
            _ => false,
        };
        let mut line = call
            .then(|| line_at(ctx.end_lines, term.location))
            .flatten();
        for f in follow.iter() {
            if let Follow::Call(_, _, args) = &f.elem {
                if named(args) {
                    line = line.max(line_at(ctx.end_lines, f.location));
                }
            }
        }
        line
    }

    pub(super) fn read_on_line(&self, expr: &Expression) -> Option<u32> {
        let ctx = &self.proc;
        let operator = |after: &Expression| {
            let at = first_token(after);
            line_at(ctx.operator_lines, at).unwrap_or(at.line)
        };
        match expr {
            Expression::BinaryOp { rhs, .. } => Some(operator(rhs)),
            Expression::TernaryOp { if_, .. } => Some(operator(if_)),
            Expression::AssignOp { .. } => None,
            Expression::Base { term, follow } => follow
                .iter()
                .filter(|f| f.location > term.location)
                .map(|f| f.location.line)
                .find(|l| *l > term.location.line),
        }
    }
}

fn compound_line(expr: &Expression, ends: &[(dreammaker::Location, u32)]) -> Option<u32> {
    use dreammaker::ast::{PropertyAccessKind, Term, UnaryOp};
    match expr {
        Expression::Base { term, follow } => {
            let number = matches!(term.elem, Term::Int(_) | Term::Float(_));
            let leaf_term = match &term.elem {
                Term::Null
                | Term::Omitted
                | Term::Int(_)
                | Term::Float(_)
                | Term::Ident(_)
                | Term::String(_)
                | Term::Resource(_)
                | Term::Prefab(_)
                | Term::GlobalIdent(_) => true,
                Term::Expr(inner) => compound_line(inner, ends).is_none(),
                _ => false,
            };
            let leaf_follow = follow.iter().all(|f| match &f.elem {
                Follow::Field(PropertyAccessKind::Dot | PropertyAccessKind::Colon, _) => true,
                Follow::Unary(UnaryOp::Neg) => number && follow.len() == 1,
                _ => false,
            });
            let line = match term.elem {
                Term::InterpString(..) => {
                    line_at(ends, term.location).unwrap_or(term.location.line)
                }
                _ => term.location.line,
            };
            (!(leaf_term && leaf_follow)).then_some(line)
        }
        Expression::BinaryOp { lhs, .. } | Expression::AssignOp { lhs, .. } => {
            Some(first_line(lhs))
        }
        Expression::TernaryOp { cond, .. } => Some(first_line(cond)),
    }
}

pub(super) fn first_line(expr: &Expression) -> u32 {
    match expr {
        Expression::Base { term, .. } => term.location.line,
        Expression::BinaryOp { lhs, .. } | Expression::AssignOp { lhs, .. } => first_line(lhs),
        Expression::TernaryOp { cond, .. } => first_line(cond),
    }
}

pub fn fold_initializer(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    byond: ByondVersion,
) -> Option<dreammaker::constants::Constant> {
    use dreammaker::constants::Constant as C;
    let value = proc_value(vec![]);
    let source = procs::ProcSource {
        tree,
        order,
        ty,
        name: "(init)",
        value: &value,
        file: "",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    let ctx = procs::proc_ctx(&source, vec![]);
    let mut compiler = Compiler::new(vec![], ctx);
    compiler.byond = byond;
    if let Expression::BinaryOp {
        op: dreammaker::ast::BinaryOp::In,
        lhs,
        rhs,
    } = expr
    {
        let item = fold::value(&compiler, lhs)?;
        let Expression::Base { term, follow } = &**rhs else {
            return None;
        };
        let dreammaker::ast::Term::List(args) = &term.elem else {
            return None;
        };
        if !follow.is_empty() {
            return None;
        }
        let mut found = false;
        for arg in args.iter() {
            let key = match arg {
                Expression::AssignOp { lhs, .. } => &**lhs,
                arg => arg,
            };
            found |= fold::value(&compiler, key)? == item;
        }
        return Some(C::Float(found as i32 as f32));
    }
    Some(match fold::value(&compiler, expr)? {
        fold::Constant::Null => C::Null(None),
        fold::Constant::Number(n) => C::Float(n),
        fold::Constant::Text(text) => {
            let text = String::from_utf8(text).ok()?;
            if text.contains(['\\', '"', '[', ']']) {
                return None;
            }
            C::String(text.into())
        }
        fold::Constant::Path(_) | fold::Constant::New => return None,
    })
}

pub fn fold_in_proc(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    locals: &[(&str, &str)],
    byond: ByondVersion,
) -> Option<Folded> {
    let scope: Vec<InScope> = locals
        .iter()
        .map(|(name, path)| InScope::Local(name, path))
        .collect();
    fold_in_scope(tree, order, ty, expr, &scope, byond)
}

pub enum InScope<'a> {
    Param(&'a str, &'a str),
    Local(&'a str, &'a str),
    Static(&'a str, &'a str, Option<Folded>),
}

pub fn fold_in_scope(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    scope: &[InScope],
    byond: ByondVersion,
) -> Option<Folded> {
    in_scope(tree, order, ty, scope, byond, |compiler| {
        fold::value(compiler, expr).filter(|v| *v != Folded::New)
    })
}

pub fn fold_condition_in_scope(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    scope: &[InScope],
    byond: ByondVersion,
) -> Option<bool> {
    in_scope(tree, order, ty, scope, byond, |compiler| {
        fold::value(compiler, expr).map(|value| value.truthy())
    })
}

pub fn chain_targets_in_proc(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    locals: &[(&str, &str)],
    byond: ByondVersion,
) -> Vec<Option<String>> {
    let scope: Vec<InScope> = locals
        .iter()
        .map(|(name, path)| InScope::Local(name, path))
        .collect();
    in_scope(tree, order, ty, &scope, byond, |compiler| {
        procs::chain_targets(compiler, expr)
    })
}

pub fn place_type_in_proc(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    place: &Expression,
    locals: &[(&str, &str)],
    byond: ByondVersion,
) -> Option<String> {
    let scope: Vec<InScope> = locals
        .iter()
        .map(|(name, path)| InScope::Local(name, path))
        .collect();
    in_scope(tree, order, ty, &scope, byond, |compiler| {
        compiler.place_type_name(place)
    })
}

pub fn value_type_in_proc(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    expr: &Expression,
    locals: &[(&str, &str)],
    byond: ByondVersion,
) -> Option<String> {
    let scope: Vec<InScope> = locals
        .iter()
        .map(|(name, path)| InScope::Local(name, path))
        .collect();
    in_scope(tree, order, ty, &scope, byond, |compiler| {
        compiler.static_type_name(expr)
    })
}

fn in_scope<R>(
    tree: &dreammaker::objtree::ObjectTree,
    order: &VisitingOrder,
    ty: dreammaker::objtree::TypeRef,
    scope: &[InScope],
    byond: ByondVersion,
    f: impl FnOnce(&Compiler) -> R,
) -> R {
    let value = proc_value(vec![]);
    let source = procs::ProcSource {
        tree,
        order,
        ty,
        name: "(fold)",
        value: &value,
        file: "",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    let (mut params, mut param_types) = (vec![], vec![]);
    for name in scope {
        if let InScope::Param(name, path) = name {
            params.push(name.to_string());
            param_types.push(path.to_string());
        }
    }
    let mut ctx = procs::proc_ctx(&source, param_types);
    for name in scope {
        match name {
            InScope::Param(..) => {}
            InScope::Local(name, path) => {
                ctx.declare_typed_local(name, path.to_string());
            }
            InScope::Static(name, path, folded) => {
                ctx.declare_static(name, path.to_string(), None, None, false);
                if let Some(value) = folded.clone().and_then(procs::local_const_value) {
                    ctx.fold_last_static(name, value);
                }
            }
        }
    }
    let mut compiler = Compiler::new(params, ctx);
    compiler.byond = byond;
    f(&compiler)
}

const LATER_LOCAL: &str = "`static` or `const` local variable used before its declaration (such as `S = 1` before `var/static/S`): DreamMaker binds the name to the later declaration";

const CALLER_OR_CALLEE_BEFORE_516: &str = "`caller` or `callee` when targeting a BYOND version before 516: DreamMaker refuses them as undefined variables";
