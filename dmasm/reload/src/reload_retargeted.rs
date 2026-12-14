use std::collections::BTreeSet;

use dreammaker::ast::{
    Case, Expression, Follow, ForListVar, Ident, PathOp, Prefab, Spanned, Statement, Term,
    VarStatement, VarType,
};

use super::*;
use crate::operands::{Proc, Value};

#[derive(Debug, PartialEq)]
enum Named<'a> {
    NoProc(&'a str),
    Old(ProcKey),
    Added(ProcKey),
}

pub(super) struct Retargeted<'s> {
    old: &'s Snapshot,
    new: &'s Snapshot,
    realigned: &'s Realigned,
    paths: HashSet<String>,
    names: HashSet<String>,
    global_names: HashSet<String>,
    defaults: HashSet<String>,
    consts: HashSet<String>,
    member_vars: HashMap<String, Vec<String>>,
    member_procs: HashMap<String, Vec<String>>,
    changed_defaults: HashSet<String>,
    changed_consts: HashSet<String>,
    retyped: HashSet<String>,
    colon_names: HashSet<String>,
    renamed_calls: HashSet<String>,
}

fn resolve(s: &Snapshot, path: &str) -> Option<ProcKey> {
    if let Some((ty, name)) = path.split_once("::") {
        return last_definition(s, ty, name);
    }
    if s.tree.find(path).is_some() {
        return None;
    }
    let (ty, name) = path.rsplit_once('/')?;
    let (ty, declared) = match ty.rsplit_once('/') {
        Some((ty, "proc" | "verb")) => (ty, true),
        _ => (ty, false),
    };
    let t = s.find_type(ty)?;
    let values = real(t, name);
    let declaration = declaration_index(t, name, &values);
    let index = match declared {
        true => declaration?,
        false => (0..values.len()).find(|&i| Some(i) != declaration)?,
    };
    Some(ProcKey {
        path: proc_path(t, name),
        override_id: index as u32,
    })
}

fn last_definition(s: &Snapshot, ty: &str, name: &str) -> Option<ProcKey> {
    let t = s.find_type(ty)?;
    let values = real(t, name);
    let declaration = declaration_index(t, name, &values);
    let verb = t
        .get()
        .procs
        .get(name)?
        .declaration
        .as_ref()
        .is_some_and(|d| d.kind == dreammaker::ast::ProcDeclKind::Verb);
    let index = (0..values.len())
        .rev()
        .find(|&i| !verb || Some(i) != declaration)?;
    Some(ProcKey {
        path: proc_path(t, name),
        override_id: index as u32,
    })
}

fn type_call(s: &Snapshot, ty: &str, name: &str) -> Option<ProcKey> {
    let at = s.find_type(ty)?.get_proc(name)?.ty();
    match at.is_root() {
        true => resolve(s, &format!("/proc/{name}")),
        false => last_definition(s, &at.get().path, name),
    }
}

fn declared_from(s: &Snapshot, ty: &str, kind: &str, name: &str) -> Option<String> {
    let mut at = s.find_type(ty)?;
    let mut hide_builtin = false;
    loop {
        if at
            .get()
            .procs
            .get(name)
            .and_then(|p| p.declaration.as_ref())
            .is_some_and(|d| !(hide_builtin && d.location.is_builtins()))
        {
            let ty = if at.is_root() { "" } else { &at.get().path };
            return Some(format!("{ty}/{kind}/{name}"));
        }
        hide_builtin |= at.hides_builtin_procs();
        match at.parent_type() {
            Some(parent) => at = parent,
            None => break,
        }
    }
    s.tree
        .root()
        .get()
        .procs
        .contains_key(name)
        .then(|| format!("/{kind}/{name}"))
}

fn forms(ty: &str, name: &str) -> Vec<String> {
    let mut forms = vec![
        format!("{ty}/{name}"),
        format!("{ty}/proc/{name}"),
        format!("{ty}/verb/{name}"),
    ];
    if !ty.is_empty() {
        forms.push(format!("{ty}::{name}"));
    }
    forms
}

pub(super) fn retargeted<'s>(
    old: &'s Snapshot,
    new: &'s Snapshot,
    realigned: &'s Realigned,
    changes: &Changes,
) -> Retargeted<'s> {
    let mut r = Retargeted {
        old,
        new,
        realigned,
        paths: HashSet::new(),
        names: HashSet::new(),
        global_names: HashSet::new(),
        defaults: HashSet::new(),
        consts: HashSet::new(),
        member_vars: HashMap::new(),
        member_procs: HashMap::new(),
        changed_defaults: changes.defaults_changed.iter().cloned().collect(),
        changed_consts: changes.consts.iter().cloned().collect(),
        retyped: changes.retyped.iter().cloned().collect(),
        colon_names: changes.colon_names.iter().cloned().collect(),
        renamed_calls: changes.renamed_calls.iter().cloned().collect(),
    };
    let touched: BTreeSet<&str> = realigned
        .keys()
        .map(String::as_str)
        .chain(
            changes
                .plan
                .removed_procs
                .iter()
                .map(|r| r.proc.path.as_str()),
        )
        .collect();
    let has_member_proc = |s: &Snapshot, ty: &str, name: &str| {
        s.find_type(ty)
            .and_then(|t| t.get_proc(name))
            .is_some_and(|p| !p.ty().is_root())
    };
    let is_global_proc = |name: &str| {
        [old, new]
            .iter()
            .any(|s| s.tree.root().get().procs.contains_key(name))
    };
    for path in touched {
        let Some((ty, name)) = path.rsplit_once('/') else {
            continue;
        };
        if !ty.is_empty()
            && is_global_proc(name)
            && has_member_proc(old, ty, name) != has_member_proc(new, ty, name)
        {
            r.member_procs
                .entry(name.to_owned())
                .or_default()
                .push(ty.to_owned());
        }
        for form in forms(ty, name) {
            if r.before(&form) != r.after(&form) {
                r.names.insert(name.to_owned());
                if ty.is_empty() {
                    r.global_names.insert(name.to_owned());
                }
                r.paths.insert(form);
            }
        }
    }
    let is_global = |name: &str| {
        [old, new]
            .iter()
            .any(|s| s.tree.root().get().vars.contains_key(name))
    };
    let declares = |t: TypeRef, name: &str| {
        t.get()
            .vars
            .get(name)
            .is_some_and(|v| v.declaration.is_some())
    };
    for n in new.tree.iter_types().filter(|n| !n.is_root()) {
        let Some(o) = old.find_type(&n.get().path) else {
            continue;
        };
        let names: BTreeSet<&str> = n
            .get()
            .vars
            .keys()
            .chain(o.get().vars.keys())
            .map(|name| name.as_str())
            .filter(|name| is_global(name))
            .collect();
        for name in names {
            if declares(n, name) != declares(o, name) {
                r.member_vars
                    .entry(name.to_owned())
                    .or_default()
                    .push(n.get().path.clone());
            }
        }
    }
    if !r.paths.is_empty() {
        r.find_defaults();
    }
    r
}

impl Retargeted<'_> {
    pub(super) fn old_key(&self, key: &ProcKey) -> Option<ProcKey> {
        super::old_key(self.realigned, key)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.leaves_bodies()
            && self.changed_defaults.is_empty()
            && self.changed_consts.is_empty()
            && self.retyped.is_empty()
            && self.colon_names.is_empty()
            && self.renamed_calls.is_empty()
    }

    fn leaves_bodies(&self) -> bool {
        self.paths.is_empty() && self.member_vars.is_empty() && self.member_procs.is_empty()
    }

    fn rebinds(&self, members: &HashMap<String, Vec<String>>, ty: &str, name: &str) -> bool {
        let Some(types) = members.get(name) else {
            return false;
        };
        [self.old, self.new].iter().any(|s| {
            let mut at = s.find_type(ty);
            while let Some(t) = at {
                if types.contains(&t.get().path) {
                    return true;
                }
                at = t.parent_type();
            }
            false
        })
    }

    fn before<'a>(&self, path: &'a str) -> Named<'a> {
        resolve(self.old, path).map_or(Named::NoProc(path), Named::Old)
    }

    fn after<'a>(&self, path: &'a str) -> Named<'a> {
        resolve(self.new, path).map_or(Named::NoProc(path), |key| self.in_old(key))
    }

    fn in_old<'a>(&self, key: ProcKey) -> Named<'a> {
        match old_key(self.realigned, &key).filter(|old| self.old.procs.contains_key(old)) {
            Some(old) => Named::Old(old),
            None => Named::Added(key),
        }
    }

    fn type_call_changes(&self, ty: &str, name: &str) -> bool {
        let before = type_call(self.old, ty, name).map(Named::Old);
        let after = type_call(self.new, ty, name).map(|key| self.in_old(key));
        before != after
    }

    fn find_defaults(&mut self) {
        loop {
            let mut found = vec![];
            for s in [self.old, self.new] {
                for t in s.tree.iter_types() {
                    for (name, var) in t.get().vars.iter() {
                        let Some(expression) = &var.value.expression else {
                            continue;
                        };
                        let is_const = t
                            .get_var_declaration(name.as_str())
                            .is_some_and(|d| d.get().var_type.flags.is_const());
                        let known = self.defaults.contains(name.as_str())
                            && (!is_const || self.consts.contains(name.as_str()));
                        if !known && self.expressions_might_name([expression], None) {
                            found.push((name.as_str().to_owned(), is_const));
                        }
                    }
                }
            }
            if found.is_empty() {
                return;
            }
            for (name, is_const) in found {
                if is_const {
                    self.consts.insert(name.clone());
                }
                self.defaults.insert(name);
            }
        }
    }

    fn reaches(&self, ty: &str, name: &str) -> bool {
        if !self.names.contains(name) {
            return false;
        }
        for s in [self.old, self.new] {
            let Some(mut at) = s.find_type(ty) else {
                return true;
            };
            loop {
                let path = if at.is_root() { "" } else { &at.get().path };
                if forms(path, name)
                    .iter()
                    .any(|form| self.paths.contains(form))
                {
                    return true;
                }
                match at.parent_type() {
                    Some(parent) => at = parent,
                    None => break,
                }
            }
        }
        forms("", name).iter().any(|form| self.paths.contains(form))
    }

    fn prefab_might_name(&self, prefab: &Prefab, ty: Option<&str>) -> bool {
        let parts: Vec<(PathOp, &str)> = prefab
            .path
            .iter()
            .map(|(op, part)| (*op, part.as_str()))
            .collect();
        let Some(&(_, name)) = parts.last() else {
            return false;
        };
        if !prefab.vars.is_empty() || !self.names.contains(name) {
            return false;
        }
        let joined = |parts: &[(PathOp, &str)]| -> String {
            parts.iter().map(|(_, part)| format!("/{part}")).collect()
        };
        if let [types @ .., (op, kind @ ("proc" | "verb")), _] = &parts[..] {
            if *op != PathOp::Slash && types.iter().all(|(op, _)| *op == PathOp::Slash) {
                let from = match (types, ty) {
                    ([], Some(ty)) => ty.to_owned(),
                    ([], None) => return true,
                    (types, _) => joined(types),
                };
                let found = |s: &Snapshot| declared_from(s, &from, kind, name);
                return match (found(self.old), found(self.new)) {
                    (Some(before), Some(after)) => self.before(&before) != self.after(&after),
                    (before, after) => before != after,
                };
            }
        }
        if parts.iter().any(|(op, _)| *op != PathOp::Slash) {
            return true;
        }
        match parts
            .iter()
            .position(|(_, part)| *part == "proc" || *part == "verb")
        {
            Some(at) if at + 2 == parts.len() => {
                let path = joined(&parts);
                self.before(&path) != self.after(&path)
            }
            Some(at) => self.reaches(&joined(&parts[..at]), name),
            None => self.paths.contains(&joined(&parts)),
        }
    }

    fn proc_might_name(&self, value: &ProcValue, own: &str, ty: &str) -> bool {
        let mut scan = Scan::new(self, Some(own), Some(ty));
        scan.value = Some(value);
        for parameter in value.parameters.iter() {
            if let Some(default) = &parameter.default {
                syntax::walk_expression(default, &mut |node| scan.visit(node));
            }
        }
        if let Some(code) = &value.code {
            syntax::walk_block(code, &mut |node| scan.visit(node));
        }
        scan.found
    }

    fn expressions_might_name<'e>(
        &self,
        expressions: impl IntoIterator<Item = &'e Expression>,
        ty: Option<&str>,
    ) -> bool {
        let mut scan = Scan::new(self, None, ty);
        for expression in expressions {
            syntax::walk_expression(expression, &mut |node| scan.visit(node));
        }
        scan.found
    }

    pub(super) fn expression_might_name(&self, expression: &Expression, ty: &str) -> bool {
        self.expressions_might_name([expression], Some(ty))
    }

    pub(super) fn retargets(&self, path: &str) -> bool {
        self.before(path) != self.after(path)
    }

    pub(super) fn inits_might_name(&self, inits: &[Init], ty: &str) -> bool {
        !self.is_empty()
            && self.expressions_might_name(inits.iter().map(|init| &init.value), Some(ty))
    }

    pub(super) fn same_code(&self, before: &ProcReload, after: &ProcReload) -> bool {
        let same_statics = before.statics.len() == after.statics.len()
            && before.statics.iter().zip(&after.statics).all(|(b, a)| {
                b.name == a.name
                    && b.scope == a.scope
                    && match (&b.value, &a.value) {
                        (Some(ConstValue::Path(b)), Some(ConstValue::Path(a))) => {
                            self.before(b) == self.after(a)
                        }
                        (b, a) => b == a,
                    }
                    && match (&b.init, &a.init) {
                        (Some(b), Some(a)) => same_instructions(&b.nodes, &a.nodes),
                        (b, a) => b.is_none() && a.is_none(),
                    }
            });
        same_instructions(&before.nodes, &after.nodes)
            && before.locals == after.locals
            && same_statics
            && self.same_targets(before, after)
    }

    fn same_targets(&self, before: &ProcReload, after: &ProcReload) -> bool {
        let (mut old, mut new) = (vec![], vec![]);
        code_paths(before, &mut old);
        code_paths(after, &mut new);
        old.len() == new.len()
            && old
                .iter()
                .zip(&new)
                .all(|(old, new)| self.before(old) == self.after(new))
    }

    fn changes_code(&self, before: Result<ProcReload, Diagnostic>, after: &ProcReload) -> bool {
        before.map_or(true, |before| !self.same_code(&before, after))
    }
}

fn same_instructions(before: &[Node], after: &[Node]) -> bool {
    fn code(nodes: &[Node]) -> impl Iterator<Item = &Node> {
        nodes.iter().filter(|n| {
            !matches!(
                n,
                Node::Instruction(Instruction::DbgLine(_) | Instruction::DbgFile(_), _)
            )
        })
    }
    code(before).eq(code(after))
}

struct Scan<'r, 's> {
    r: &'r Retargeted<'s>,
    own: Option<&'r str>,
    ty: Option<&'r str>,
    value: Option<&'r ProcValue>,
    locals: Option<HashSet<(NodeId, String)>>,
    resolved: HashSet<*const Follow>,
    found: bool,
}

impl<'r, 's> Scan<'r, 's> {
    fn rebinds_var(&mut self, at: NodeId, name: &str) -> bool {
        if !self
            .ty
            .is_some_and(|ty| self.r.rebinds(&self.r.member_vars, ty, name))
        {
            return false;
        }
        let value = self.value;
        let locals = self
            .locals
            .get_or_insert_with(|| value.map_or_else(HashSet::new, local_reads));
        !locals.contains(&(at, name.to_owned()))
    }

    fn new(r: &'r Retargeted<'s>, own: Option<&'r str>, ty: Option<&'r str>) -> Self {
        Scan {
            r,
            own,
            ty,
            value: None,
            locals: None,
            resolved: HashSet::new(),
            found: false,
        }
    }

    fn visit(&mut self, node: syntax::Node) {
        if self.found {
            return;
        }
        let r = self.r;
        self.found = match node {
            syntax::Node::Expression(Expression::Base { term, follow }) => {
                (self.own.is_none()
                    && colon_names_of(&term.elem, follow)
                        .any(|(name, _)| r.colon_names.contains(name)))
                    || match (&term.elem, follow.first().map(|f| &f.elem)) {
                        (Term::Prefab(prefab), Some(first @ Follow::ProcReference(name)))
                            if prefab.vars.is_empty()
                                && prefab.path.iter().all(|(op, _)| *op == PathOp::Slash) =>
                        {
                            self.resolved.insert(first);
                            let ty: String =
                                prefab.path.iter().map(|(_, p)| format!("/{p}")).collect();
                            r.names.contains(name.as_str())
                                && r.type_call_changes(&ty, name.as_str())
                        }
                        _ => false,
                    }
            }
            syntax::Node::Follow(follow @ Follow::ProcReference(name)) => {
                !self.resolved.contains(&(follow as *const Follow))
                    && r.names.contains(name.as_str())
            }
            syntax::Node::Follow(Follow::StaticField(name)) => {
                r.defaults.contains(name.as_str())
                    || (self.own.is_none() && r.changed_defaults.contains(name.as_str()))
            }
            syntax::Node::Term(Term::Prefab(prefab)) => r.prefab_might_name(prefab, self.ty),
            syntax::Node::Term(term @ Term::Ident(name)) => {
                self.rebinds_var(NodeId::term(term), name)
            }
            syntax::Node::Term(term @ Term::NewMiniExpr { expr, .. }) => {
                self.rebinds_var(NodeId::term(term), &expr.ident)
            }
            syntax::Node::Statement(statement) => assigned_names(statement)
                .any(|name| self.rebinds_var(NodeId::statement(statement), name)),
            syntax::Node::Term(Term::Call(name, _)) => self
                .ty
                .is_some_and(|ty| r.rebinds(&r.member_procs, ty, name.as_str())),
            syntax::Node::Term(Term::__PROC__) => self.own.is_some_and(|own| r.names.contains(own)),
            syntax::Node::Name(name) => {
                r.consts.contains(name)
                    || r.global_names.contains(name)
                    || (self.own.is_none()
                        && (r.changed_consts.contains(name)
                            || r.retyped.contains(name)
                            || r.renamed_calls.contains(name)))
            }
            _ => false,
        };
    }
}

pub(super) fn local_reads(value: &ProcValue) -> HashSet<(NodeId, String)> {
    local_read_types(value).into_keys().collect()
}

pub(super) fn local_read_types(value: &ProcValue) -> HashMap<(NodeId, String), String> {
    walk_scopes(value, &mut |_, _| {})
}

pub(super) struct InScope<'a> {
    pub name: &'a str,
    pub ty: String,
    pub var: Option<&'a VarStatement>,
}

pub(super) fn walk_scopes<'a>(
    value: &'a ProcValue,
    declared: &mut dyn FnMut(&'a VarStatement, &[Vec<InScope<'a>>]),
) -> HashMap<(NodeId, String), String> {
    struct Locals<'a, 'h> {
        scopes: Vec<Vec<InScope<'a>>>,
        reads: HashMap<(NodeId, String), String>,
        declared: &'h mut dyn FnMut(&'a VarStatement, &[Vec<InScope<'a>>]),
    }

    impl<'a> Locals<'a, '_> {
        fn read(&mut self, at: NodeId, name: &str) {
            let declared = self
                .scopes
                .iter()
                .rev()
                .find_map(|scope| scope.iter().rev().find(|d| d.name == name));
            if let Some(declared) = declared {
                self.reads
                    .insert((at, name.to_owned()), declared.ty.clone());
            }
        }

        fn declare(&mut self, name: &'a str, ty: Option<&VarType>, var: Option<&'a VarStatement>) {
            if let Some(scope) = self.scopes.last_mut() {
                let ty = ty.map(|t| t.type_path.to_string()).unwrap_or_default();
                scope.push(InScope { name, ty, var });
            }
        }

        fn var(&mut self, var: &'a VarStatement) {
            self.optional(&var.value);
            (self.declared)(var, &self.scopes);
            self.declare(&var.name, Some(&var.var_type), Some(var));
        }

        fn expression(&mut self, expression: &'a Expression) {
            syntax::walk_expression(expression, &mut |node| match node {
                syntax::Node::Term(term @ Term::Ident(name)) => self.read(NodeId::term(term), name),
                syntax::Node::Term(term @ Term::NewMiniExpr { expr, .. }) => {
                    self.read(NodeId::term(term), &expr.ident)
                }
                _ => {}
            });
        }

        fn optional(&mut self, expression: &'a Option<Expression>) {
            if let Some(expression) = expression {
                self.expression(expression);
            }
        }

        fn block(&mut self, block: &'a [Spanned<Statement>]) {
            self.scopes.push(vec![]);
            for statement in block {
                self.statement(&statement.elem);
            }
            self.scopes.pop();
        }

        fn target(&mut self, at: NodeId, declared: Option<&VarType>, name: &'a str) {
            match declared {
                Some(ty) => self.declare(name, Some(ty), None),
                None => self.read(at, name),
            }
        }

        fn loop_var(&mut self, at: NodeId, declared: Option<&VarType>, var: &'a ForListVar) {
            match var {
                ForListVar::Name(name) => self.target(at, declared, name),
                ForListVar::Place(place) => self.expression(place),
            }
        }

        fn statement(&mut self, statement: &'a Statement) {
            let at = NodeId::statement(statement);
            match statement {
                Statement::Expr(value) | Statement::Throw(value) | Statement::Del(value) => {
                    self.expression(value)
                }
                Statement::Return(value) | Statement::Crash(value) => self.optional(value),
                Statement::While { condition, block } => {
                    self.expression(&condition.elem);
                    self.block(block);
                }
                Statement::DoWhile { block, condition } => {
                    self.block(block);
                    self.expression(&condition.elem);
                }
                Statement::If { arms, else_arm } => {
                    for (condition, block) in arms {
                        self.expression(&condition.elem);
                        self.block(block);
                    }
                    if let Some(block) = else_arm {
                        self.block(block);
                    }
                }
                Statement::ForInfinite { block } => self.block(block),
                Statement::ForLoop {
                    init,
                    test,
                    inc,
                    block,
                } => {
                    self.scopes.push(vec![]);
                    if let Some(init) = init {
                        self.statement(init);
                    }
                    if let Some(test) = test {
                        self.expression(test);
                    }
                    self.block(block);
                    if let Some(inc) = inc {
                        self.statement(inc);
                    }
                    self.scopes.pop();
                }
                Statement::ForList(f) => {
                    self.scopes.push(vec![]);
                    self.optional(&f.in_list);
                    self.loop_var(at, f.var_type.as_ref(), &f.var);
                    self.block(&f.block);
                    self.scopes.pop();
                }
                Statement::ForKeyValue(f) => {
                    self.scopes.push(vec![]);
                    self.optional(&f.in_list);
                    self.loop_var(at, f.var_type.as_ref(), &f.key);
                    self.loop_var(at, f.var_type.as_ref(), &f.value);
                    self.block(&f.block);
                    self.scopes.pop();
                }
                Statement::ForRange(f) => {
                    self.scopes.push(vec![]);
                    self.expression(&f.start);
                    self.expression(&f.end);
                    self.optional(&f.step);
                    self.loop_var(at, f.var_type.as_ref(), &f.var);
                    self.block(&f.block);
                    self.scopes.pop();
                }
                Statement::Var(var) => self.var(var),
                Statement::Vars(vars) => vars.iter().for_each(|var| self.var(var)),
                Statement::Setting { value, .. } => self.expression(value),
                Statement::Spawn { delay, block } => {
                    self.optional(delay);
                    self.block(block);
                }
                Statement::Switch {
                    input,
                    cases,
                    default,
                } => {
                    self.expression(input);
                    for (values, block) in cases.iter() {
                        for case in &values.elem {
                            match case {
                                Case::Exact(value) => self.expression(value),
                                Case::Range(from, to) => {
                                    self.expression(from);
                                    self.expression(to);
                                }
                            }
                        }
                        self.block(block);
                    }
                    if let Some(block) = default {
                        self.block(block);
                    }
                }
                Statement::TryCatch {
                    try_block,
                    catch_params,
                    catch_block,
                } => {
                    self.block(try_block);
                    for var in syntax::catch_declarations(catch_params) {
                        self.declare(&var.name, Some(&var.var_type), None);
                    }
                    for param in catch_params.iter() {
                        if let Some(name) = syntax::catch_stored_name(param) {
                            self.read(at, name);
                        }
                        self.expression(param);
                    }
                    self.block(catch_block);
                }
                Statement::Continue(_) | Statement::Break(_) | Statement::Goto(_) => {}
                Statement::Label { block, .. } => self.block(block),
            }
        }
    }

    let parameters = value
        .parameters
        .iter()
        .map(|p| InScope {
            name: p.name.as_str(),
            ty: p.var_type.type_path.to_string(),
            var: None,
        })
        .collect();
    let mut locals = Locals {
        scopes: vec![parameters],
        reads: HashMap::new(),
        declared,
    };
    for parameter in value.parameters.iter() {
        locals.optional(&parameter.default);
    }
    if let Some(code) = &value.code {
        locals.block(code);
    }
    locals.reads
}

fn assigned_names(statement: &Statement) -> impl Iterator<Item = &str> {
    let names: [Option<&Ident>; 2] = match statement {
        Statement::TryCatch { catch_params, .. } => match &catch_params[..] {
            [param] => [syntax::catch_stored_name(param), None],
            _ => [None, None],
        },
        Statement::ForList(f) if f.var_type.is_none() => [f.var.name(), None],
        Statement::ForRange(f) if f.var_type.is_none() => [f.var.name(), None],
        Statement::ForKeyValue(f) if f.var_type.is_none() => [f.key.name(), f.value.name()],
        _ => [None, None],
    };
    IntoIterator::into_iter(names)
        .flatten()
        .map(|name| name.as_str())
}

fn code_paths<'c>(code: &'c ProcReload, out: &mut Vec<&'c str>) {
    nodes_paths(&code.nodes, out);
    for init in code.statics.iter().filter_map(|s| s.init.as_deref()) {
        code_paths(init, out);
    }
}

fn nodes_paths<'c>(nodes: &'c [Node], out: &mut Vec<&'c str>) {
    let value = |value: &'c Value, out: &mut Vec<&'c str>| match value {
        Value::Path(path) => out.push(path),
        Value::Prefab { vars, .. } => vars.iter().for_each(|(_, nodes)| nodes_paths(nodes, out)),
        _ => {}
    };
    for node in nodes {
        match node {
            Node::Instruction(Instruction::PushVal(v), _) => value(v, out),
            Node::Instruction(Instruction::Switch(params), _) => {
                params.cases.iter().for_each(|(v, _)| value(v, out))
            }
            Node::Instruction(Instruction::SwitchRange(params), _) => {
                params.cases.iter().for_each(|(v, _)| value(v, out));
                for (low, high, _) in &params.range_cases {
                    value(low, out);
                    value(high, out);
                }
            }
            Node::Instruction(
                Instruction::CallGlob(_, Proc(path)) | Instruction::CallGlobalArgList(Proc(path)),
                _,
            ) => out.push(path),
            _ => {}
        }
    }
}

pub(super) fn path_users(r: &Retargeted, changes: &mut Changes) {
    if r.is_empty() {
        return;
    }
    let (old, new) = (r.old, r.new);
    let refuse = |changes: &mut Changes, key: &ProcKey, e: &Diagnostic| {
        let refusal = new.uncompiled(key, e);
        changes.refused.push(Refusal {
            why: format!(
                "references a proc whose definitions changed, so it must be recompiled, but it {}",
                refusal.why
            ),
            ..refusal
        });
    };
    'procs: for (key, (_, name, _)) in new.procs.iter() {
        let Some(old_key) = old_key(r.realigned, key) else {
            continue;
        };
        let (Some((old_ty, old_value)), Some((new_ty, value))) =
            (old.find(&old_key), new.find(key))
        else {
            continue;
        };
        let reloaded = changes
            .plan
            .reloads
            .iter()
            .position(|reload| reload.proc == old_key);

        let mut lists = HashSet::new();
        for parameter in value.parameters.iter() {
            let Some(after) = &parameter.in_list else {
                continue;
            };
            let Some(before) = old_value
                .parameters
                .iter()
                .find(|p| p.name == parameter.name)
                .and_then(|p| p.in_list.as_ref())
                .filter(|before| *before == after)
            else {
                continue;
            };
            if !r.expressions_might_name([after], Some(&new_ty.get().path)) {
                continue;
            }
            let after =
                match new.compile_in_list(new_ty, after, value_location(after, value.location)) {
                    Ok(after) => after,
                    Err(e) => {
                        let e = Diagnostic::error(
                            e.id,
                            format!("`in` list for parameter `{}`: {e}", parameter.name),
                        );
                        refuse(changes, key, &e);
                        continue 'procs;
                    }
                };
            let before =
                old.compile_in_list(old_ty, before, value_location(before, old_value.location));
            if r.changes_code(before, &after) {
                lists.insert(parameter.name.as_str());
            }
        }

        let body = if reloaded.is_none()
            && !r.leaves_bodies()
            && r.proc_might_name(value, name, &new_ty.get().path)
        {
            match new.compile_code(key) {
                Ok(after) => r
                    .changes_code(old.compile_code(&old_key), &after)
                    .then_some(after),
                Err(e) => {
                    refuse(changes, key, &e);
                    continue;
                }
            }
        } else {
            None
        };
        if body.is_none() && lists.is_empty() {
            continue;
        }
        let in_lists = |name: &str, _: &Expression| lists.contains(name);
        let reload = match reloaded {
            Some(at) => new
                .compile_in_lists(key, &mut changes.plan.reloads[at], in_lists)
                .map(|()| None),
            None => body
                .map_or_else(|| new.compile_code(key), Ok)
                .and_then(|mut reload| {
                    new.compile_in_lists(key, &mut reload, in_lists)?;
                    Ok(Some(reload))
                }),
        };
        match reload {
            Ok(Some(reload)) => {
                changes.plan.line_moves.retain(|m| m.proc != old_key);
                changes.plan.reloads.push(ProcReload {
                    proc: old_key,
                    ..reload
                });
            }
            Ok(None) => {}
            Err(e) => refuse(changes, key, &e),
        }
    }
}

pub(super) fn path_defaults(r: &Retargeted, changes: &mut Changes) {
    if r.paths.is_empty() {
        return;
    }
    let new = r.new;
    for n in new.tree.iter_types() {
        if n.is_root() {
            continue;
        }
        let path = &n.get().path;
        for (name, var) in n.get().vars.iter() {
            let Some(declaration) = n.get_var_declaration(name.as_str()) else {
                continue;
            };
            let flags = declaration.get().var_type.flags;
            if var.value.location.file == FileId::BUILTINS
                || declaration.get().location.file == FileId::BUILTINS
                || flags.is_static()
                || flags.is_const()
            {
                continue;
            }
            let Some(ConstValue::Path(value)) = var_constant(var) else {
                continue;
            };
            if !r.paths.contains(&value) {
                continue;
            }
            if changes
                .plan
                .var_defaults
                .iter()
                .any(|d| d.var == name.as_str() && d.types.contains(path))
            {
                continue;
            }
            changes.plan.var_defaults.push(VarDefault {
                var: name.as_str().to_owned(),
                value: ConstValue::Path(value),
                types: default_types(new, n, name.as_str()),
            });
        }
    }
}
