use dreammaker::ast::{
    Case, Expression, ForListVar, Parameter, Spanned, Statement, VarStatement, VarType,
};
use dreammaker::objtree::{ObjectTree, TypeRef};
use dreammaker::{FileId, Location};

use crate::compiler::{fold_condition_in_scope, fold_in_scope, Folded, InScope, VisitingOrder};
use crate::syntax::{catch_declarations, walk_expression, Node};
use crate::ByondVersion;

pub struct Declared<'a> {
    pub name: &'a str,
    pub nth_of_name: u32,
    pub constant: bool,
    pub type_path: String,
    place: Vec<Step<'a>>,
    blocks: Vec<u32>,
    pub line: u32,
}

#[derive(Clone, PartialEq)]
enum Step<'a> {
    If(&'a Expression),
    Else(Vec<&'a Expression>),
    While(&'a Expression),
    DoWhile(&'a Expression),
    ForInfinite,
    ForLoop(
        Option<&'a Statement>,
        Option<&'a Expression>,
        Option<&'a Statement>,
    ),
    ForList(&'a ForListVar, Option<&'a Expression>),
    ForKeyValue(&'a ForListVar, &'a ForListVar, Option<&'a Expression>),
    ForRange(
        &'a ForListVar,
        &'a Expression,
        &'a Expression,
        Option<&'a Expression>,
    ),
    Spawn(Option<&'a Expression>),
    Case(&'a Expression, &'a [Case]),
    Default(&'a Expression),
    Try,
    Catch,
    Label(&'a str),
}

pub fn declared(block: &[Spanned<Statement>]) -> Vec<Declared<'_>> {
    let mut walk = Walk::default();
    walk.block(block);
    walk.out
}

pub fn visible_at(declared: &[Declared], at: usize) -> Vec<(String, u32, String)> {
    let here = &declared[at].blocks;
    declared[..at]
        .iter()
        .filter(|local| here.starts_with(&local.blocks))
        .map(|local| {
            (
                local.name.to_owned(),
                local.nth_of_name,
                local.type_path.clone(),
            )
        })
        .collect()
}

pub fn later_at(declared: &[Declared], at: usize) -> Vec<(String, String)> {
    let here = &declared[at].blocks;
    declared[at + 1..]
        .iter()
        .filter(|local| here.starts_with(&local.blocks))
        .map(|local| (local.name.to_owned(), local.type_path.clone()))
        .collect()
}

#[derive(Default)]
struct Walk<'a> {
    place: Vec<Step<'a>>,
    blocks: Vec<u32>,
    opened: u32,
    out: Vec<Declared<'a>>,
}

impl<'a> Walk<'a> {
    fn block(&mut self, block: &'a [Spanned<Statement>]) {
        for statement in block {
            self.statement(&statement.elem, statement.location.line);
        }
    }

    fn open(&mut self) {
        self.blocks.push(self.opened);
        self.opened += 1;
    }

    fn nested(&mut self, step: Step<'a>, block: &'a [Spanned<Statement>]) {
        self.place.push(step);
        self.open();
        self.block(block);
        self.blocks.pop();
        self.place.pop();
    }

    fn var(&mut self, name: &'a str, var_type: &VarType, line: u32) {
        if var_type.flags.is_static() || var_type.flags.is_const() {
            self.out.push(Declared {
                name,
                nth_of_name: self.out.iter().filter(|had| had.name == name).count() as u32,
                constant: var_type.flags.is_const(),
                type_path: var_type.type_path.to_string(),
                place: self.place.clone(),
                blocks: self.blocks.clone(),
                line,
            });
        }
    }

    fn statement(&mut self, statement: &'a Statement, line: u32) {
        match statement {
            Statement::Var(one) => self.var(&one.name, &one.var_type, line),
            Statement::Vars(all) => all
                .iter()
                .for_each(|one| self.var(&one.name, &one.var_type, line)),
            Statement::While { condition, block } => {
                self.nested(Step::While(&condition.elem), block)
            }
            Statement::DoWhile { block, condition } => {
                self.nested(Step::DoWhile(&condition.elem), block)
            }
            Statement::ForInfinite { block } => self.nested(Step::ForInfinite, block),
            Statement::Spawn { delay, block } => self.nested(Step::Spawn(delay.as_ref()), block),
            Statement::Label { name, block } => self.nested(Step::Label(name.as_str()), block),
            Statement::ForList(each) => {
                self.nested(Step::ForList(&each.var, each.in_list.as_ref()), &each.block)
            }
            Statement::ForKeyValue(each) => self.nested(
                Step::ForKeyValue(&each.key, &each.value, each.in_list.as_ref()),
                &each.block,
            ),
            Statement::ForRange(each) => self.nested(
                Step::ForRange(&each.var, &each.start, &each.end, each.step.as_ref()),
                &each.block,
            ),
            Statement::ForLoop {
                init,
                test,
                inc,
                block,
            } => {
                self.place.push(Step::ForLoop(
                    init.as_deref(),
                    test.as_deref(),
                    inc.as_deref(),
                ));
                self.open();
                for part in init.iter().chain(inc) {
                    self.statement(part, line);
                }
                self.open();
                self.block(block);
                self.blocks.pop();
                self.blocks.pop();
                self.place.pop();
            }
            Statement::If { arms, else_arm } => {
                for (condition, block) in arms {
                    self.nested(Step::If(&condition.elem), block);
                }
                if let Some(block) = else_arm {
                    self.nested(
                        Step::Else(arms.iter().map(|(condition, _)| &condition.elem).collect()),
                        block,
                    );
                }
            }
            Statement::Switch {
                input,
                cases,
                default,
            } => {
                for (values, block) in cases.iter() {
                    self.nested(Step::Case(input, &values.elem), block);
                }
                if let Some(block) = default {
                    self.nested(Step::Default(input), block);
                }
            }
            Statement::TryCatch {
                try_block,
                catch_params,
                catch_block,
            } => {
                self.nested(Step::Try, try_block);
                for var in catch_declarations(catch_params) {
                    self.var(&var.name, &var.var_type, line);
                }
                self.nested(Step::Catch, catch_block);
            }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Unmatched {
    pub name: String,
    pub line: u32,
    pub old: usize,
    pub new: usize,
}

pub fn matched<'a>(
    old: &[Declared<'a>],
    new: &[Declared<'a>],
) -> (Vec<(&'a str, u32, u32)>, Vec<Unmatched>) {
    let mut names: Vec<&str> = new.iter().map(|local| local.name).collect();
    names.sort_unstable();
    names.dedup();
    let mut pairs = vec![];
    let mut unmatched = vec![];
    for name in names {
        let mut olds: Vec<&Declared> = old.iter().filter(|local| local.name == name).collect();
        let mut news: Vec<&Declared> = new.iter().filter(|local| local.name == name).collect();
        let mut at = 0;
        while let Some(first) = news.get(at) {
            let place = first.place.clone();
            let new_here: Vec<u32> = news
                .iter()
                .filter(|local| local.place == place)
                .map(|local| local.nth_of_name)
                .collect();
            let old_here: Vec<u32> = olds
                .iter()
                .filter(|local| local.place == place)
                .map(|local| local.nth_of_name)
                .collect();
            if new_here.len() != old_here.len() || old_here.is_empty() {
                at += 1;
                continue;
            }
            pairs.extend(
                new_here
                    .into_iter()
                    .zip(old_here)
                    .map(|(new, old)| (name, new, old)),
            );
            news.retain(|local| local.place != place);
            olds.retain(|local| local.place != place);
        }
        let kinds = |local: &Declared<'a>| -> Vec<std::mem::Discriminant<Step<'a>>> {
            local.place.iter().map(std::mem::discriminant).collect()
        };
        while let Some(first) = news.first() {
            let these = kinds(first);
            let new_here: Vec<&Declared> = news
                .iter()
                .copied()
                .filter(|local| kinds(local) == these)
                .collect();
            let old_here: Vec<&Declared> = olds
                .iter()
                .copied()
                .filter(|local| kinds(local) == these)
                .collect();
            match (&old_here[..], &new_here[..]) {
                ([], _) => {}
                ([old], [new]) => pairs.push((name, new.nth_of_name, old.nth_of_name)),
                _ => unmatched.push(Unmatched {
                    name: name.to_owned(),
                    line: new_here[0].line,
                    old: old_here.len(),
                    new: new_here.len(),
                }),
            }
            news.retain(|local| kinds(local) != these);
            olds.retain(|local| kinds(local) != these);
        }
    }
    (pairs, unmatched)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDeclaration {
    pub name: String,
    pub block: u32,
    pub statement: u32,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalBlock {
    pub parent: Option<u32>,
    pub first_statement: u32,
    pub end_statement: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalStatement {
    pub block: u32,
    pub file: Option<FileId>,
    pub first_line: u32,
    pub last_line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalScopes {
    pub declarations: Vec<LocalDeclaration>,
    pub blocks: Vec<LocalBlock>,
    pub statements: Vec<LocalStatement>,
}

impl LocalScopes {
    pub fn has_duplicate_names(&self) -> bool {
        self.declarations.iter().enumerate().any(|(i, decl)| {
            self.declarations[i + 1..]
                .iter()
                .any(|other| other.name == decl.name)
        })
    }
}

pub(super) struct FoldContext<'a> {
    pub tree: &'a ObjectTree,
    pub order: &'a VisitingOrder,
    pub ty: TypeRef<'a>,
    pub byond: ByondVersion,
}

enum ScopedVar {
    Param(String, String),
    Local(String, String),
    Static(String, String, Option<Folded>),
}

impl ScopedVar {
    fn name(&self) -> &str {
        match self {
            Self::Param(name, _) | Self::Local(name, _) | Self::Static(name, _, _) => name,
        }
    }

    fn as_in_scope(&self) -> InScope<'_> {
        match self {
            Self::Param(name, path) => InScope::Param(name, path),
            Self::Local(name, path) => InScope::Local(name, path),
            Self::Static(name, path, folded) => InScope::Static(name, path, folded.clone()),
        }
    }
}

pub fn has_repeated_ordinary_locals(block: &[Spanned<Statement>]) -> bool {
    let mut seen: Vec<&str> = vec![];
    scan_repeated_block(block, &mut seen)
}

fn scan_repeated_block<'a>(block: &'a [Spanned<Statement>], seen: &mut Vec<&'a str>) -> bool {
    for statement in block {
        if scan_repeated_statement(&statement.elem, seen) {
            return true;
        }
    }
    false
}

fn record_ordinary<'a>(name: &'a str, var_type: &VarType, seen: &mut Vec<&'a str>) -> bool {
    if var_type.flags.is_static() || var_type.flags.is_const() {
        return false;
    }
    if seen.contains(&name) {
        return true;
    }
    seen.push(name);
    false
}

fn record_loop_var<'a>(
    var: &'a ForListVar,
    var_type: &Option<VarType>,
    seen: &mut Vec<&'a str>,
) -> bool {
    let Some(var_type) = var_type else {
        return false;
    };
    match var {
        ForListVar::Name(name) => record_ordinary(name.as_str(), var_type, seen),
        ForListVar::Place(_) => var
            .declared_name()
            .is_some_and(|name| record_ordinary(name.as_str(), var_type, seen)),
    }
}

fn scan_repeated_statement<'a>(statement: &'a Statement, seen: &mut Vec<&'a str>) -> bool {
    match statement {
        Statement::Var(one) => record_ordinary(one.name.as_str(), &one.var_type, seen),
        Statement::Vars(all) => all
            .iter()
            .any(|one| record_ordinary(one.name.as_str(), &one.var_type, seen)),
        Statement::Expr(_)
        | Statement::Return(_)
        | Statement::Throw(_)
        | Statement::Continue(_)
        | Statement::Break(_)
        | Statement::Goto(_)
        | Statement::Del(_)
        | Statement::Crash(_)
        | Statement::Setting { .. } => false,
        Statement::While { block, .. }
        | Statement::DoWhile { block, .. }
        | Statement::ForInfinite { block }
        | Statement::Label { block, .. }
        | Statement::Spawn { block, .. } => scan_repeated_block(block, seen),
        Statement::ForLoop {
            init, inc, block, ..
        } => {
            init.as_deref()
                .is_some_and(|stmt| scan_repeated_statement(stmt, seen))
                || scan_repeated_block(block, seen)
                || inc
                    .as_deref()
                    .is_some_and(|stmt| scan_repeated_statement(stmt, seen))
        }
        Statement::ForList(each) => {
            record_loop_var(&each.var, &each.var_type, seen)
                || scan_repeated_block(&each.block, seen)
        }
        Statement::ForKeyValue(each) => {
            record_loop_var(&each.key, &each.var_type, seen)
                || match (&each.value, &each.var_type) {
                    (ForListVar::Name(value), Some(var_type)) => {
                        record_ordinary(value.as_str(), var_type, seen)
                    }
                    _ => false,
                }
                || scan_repeated_block(&each.block, seen)
        }
        Statement::ForRange(each) => {
            record_loop_var(&each.var, &each.var_type, seen)
                || scan_repeated_block(&each.block, seen)
        }
        Statement::If { arms, else_arm } => {
            arms.iter()
                .any(|(_, block)| scan_repeated_block(block, seen))
                || else_arm
                    .as_deref()
                    .is_some_and(|block| scan_repeated_block(block, seen))
        }
        Statement::Switch { cases, default, .. } => {
            cases
                .iter()
                .any(|(_, block)| scan_repeated_block(block, seen))
                || default
                    .as_deref()
                    .is_some_and(|block| scan_repeated_block(block, seen))
        }
        Statement::TryCatch {
            try_block,
            catch_params,
            catch_block,
        } => {
            scan_repeated_block(try_block, seen)
                || catch_declarations(catch_params)
                    .into_iter()
                    .any(|var| record_ordinary(var.name.as_str(), &var.var_type, seen))
                || scan_repeated_block(catch_block, seen)
        }
    }
}

pub fn scopes(block: &[Spanned<Statement>], default_file: Option<FileId>) -> LocalScopes {
    scopes_in_proc(block, default_file, &[], &[], None)
}

pub(super) fn scopes_in_proc<'a>(
    block: &[Spanned<Statement>],
    default_file: Option<FileId>,
    end_lines: &'a [(Location, u32)],
    parameters: &[Parameter],
    fold: Option<FoldContext<'a>>,
) -> LocalScopes {
    let default_file = default_file.filter(|&file| is_source_file(file));
    let params = parameters
        .iter()
        .map(|param| ScopedVar::Param(param.name.to_string(), param.var_type.type_path.to_string()))
        .collect();
    let mut walk = ScopeWalk {
        default_file,
        end_lines,
        fold,
        open: vec![],
        scopes: vec![params],
        declarations: vec![],
        blocks: vec![],
        statements: vec![],
    };
    walk.nested(block);
    LocalScopes {
        declarations: walk.declarations,
        blocks: walk.blocks,
        statements: walk.statements,
    }
}

fn is_source_file(file: FileId) -> bool {
    file != FileId::UNKNOWN && file != FileId::BUILTINS
}

struct ScopeWalk<'a> {
    default_file: Option<FileId>,
    end_lines: &'a [(Location, u32)],
    fold: Option<FoldContext<'a>>,
    open: Vec<u32>,
    scopes: Vec<Vec<ScopedVar>>,
    declarations: Vec<LocalDeclaration>,
    blocks: Vec<LocalBlock>,
    statements: Vec<LocalStatement>,
}

impl ScopeWalk<'_> {
    fn current_block(&self) -> u32 {
        *self.open.last().expect("a block is open")
    }

    fn resolve_file(&self, file: FileId) -> Option<FileId> {
        if is_source_file(file) {
            Some(file)
        } else {
            self.default_file
        }
    }

    fn visible_scope(&self) -> Vec<InScope<'_>> {
        let mut seen: Vec<&str> = vec![];
        let mut visible: Vec<InScope<'_>> = vec![];
        for frame in self.scopes.iter().rev() {
            for var in frame.iter().rev() {
                let name = var.name();
                if !seen.contains(&name) {
                    seen.push(name);
                    visible.push(var.as_in_scope());
                }
            }
        }
        visible
    }

    fn eval_condition(&self, expr: &Expression) -> Option<bool> {
        let fold = self.fold.as_ref()?;
        let scope = self.visible_scope();
        fold_condition_in_scope(fold.tree, fold.order, fold.ty, expr, &scope, fold.byond)
    }

    fn fold_const_value(&self, expr: &Expression) -> Option<Folded> {
        let fold = self.fold.as_ref()?;
        let scope = self.visible_scope();
        fold_in_scope(fold.tree, fold.order, fold.ty, expr, &scope, fold.byond)
    }

    fn in_block(&mut self, work: impl FnOnce(&mut Self)) {
        let parent = self.open.last().copied();
        let id = self.blocks.len() as u32;
        let first_statement = self.statements.len() as u32;
        self.blocks.push(LocalBlock {
            parent,
            first_statement,
            end_statement: first_statement,
        });
        self.open.push(id);
        self.scopes.push(vec![]);
        work(self);
        self.scopes.pop();
        self.open.pop();
        self.blocks[id as usize].end_statement = self.statements.len() as u32;
    }

    fn nested(&mut self, block: &[Spanned<Statement>]) {
        self.in_block(|walk| walk.block(block));
    }

    fn block(&mut self, block: &[Spanned<Statement>]) {
        let mut skip_next = false;
        for (i, statement) in block.iter().enumerate() {
            if skip_next {
                skip_next = false;
                continue;
            }
            if let Statement::Spawn { delay, block: body } = &statement.elem {
                if body.is_empty() && i + 1 < block.len() {
                    self.spawn(delay.as_ref(), &block[i + 1..i + 2], statement.location);
                    skip_next = true;
                    continue;
                }
            }
            self.statement(&statement.elem, statement.location);
        }
    }

    fn push_statement(&mut self, location: Location, last_line: u32) -> u32 {
        let id = self.statements.len() as u32;
        let file = self.resolve_file(location.file);
        self.statements.push(LocalStatement {
            block: self.current_block(),
            file,
            first_line: location.line,
            last_line: location.line.max(last_line),
        });
        id
    }

    fn declare_var(&mut self, var: &VarStatement, statement: u32, line: u32) {
        if var.var_type.flags.is_const() {
            let folded = var
                .value
                .as_ref()
                .and_then(|expr| self.fold_const_value(expr));
            if let Some(frame) = self.scopes.last_mut() {
                frame.push(ScopedVar::Static(
                    var.name.to_string(),
                    var.var_type.type_path.to_string(),
                    folded,
                ));
            }
        } else if var.var_type.flags.is_static() {
            if let Some(frame) = self.scopes.last_mut() {
                frame.push(ScopedVar::Static(
                    var.name.to_string(),
                    var.var_type.type_path.to_string(),
                    None,
                ));
            }
        } else {
            self.declare_ordinary(var.name.as_str(), &var.var_type, statement, line);
        }
    }

    fn declare_ordinary(&mut self, name: &str, var_type: &VarType, statement: u32, line: u32) {
        if !var_type.flags.is_static() && !var_type.flags.is_const() {
            self.declarations.push(LocalDeclaration {
                name: name.to_owned(),
                block: self.current_block(),
                statement,
                line,
            });
            if let Some(frame) = self.scopes.last_mut() {
                frame.push(ScopedVar::Local(
                    name.to_owned(),
                    var_type.type_path.to_string(),
                ));
            }
        }
    }

    fn declare_loop_var(
        &mut self,
        var: &ForListVar,
        var_type: &Option<VarType>,
        statement: u32,
        line: u32,
    ) {
        let Some(var_type) = var_type else {
            return;
        };
        match var {
            ForListVar::Name(name) => {
                self.declare_ordinary(name.as_str(), var_type, statement, line)
            }
            ForListVar::Place(_) => {
                if let Some(name) = var.declared_name() {
                    self.declare_ordinary(name.as_str(), var_type, statement, line);
                }
            }
        }
    }

    fn spawn(
        &mut self,
        delay: Option<&Expression>,
        block: &[Spanned<Statement>],
        location: Location,
    ) {
        let file = self.resolve_file(location.file);
        let last =
            end_line_at(self.end_lines, location, file).max(delay.map_or(location.line, |expr| {
                expr_last_line(expr, file, location.line, self.end_lines)
            }));
        self.push_statement(location, last);
        self.nested(block);
    }

    fn statement(&mut self, statement: &Statement, location: Location) {
        self.statement_with_last(statement, location, location.line);
    }

    fn statement_with_last(&mut self, statement: &Statement, location: Location, min_last: u32) {
        let file = self.resolve_file(location.file);
        let ends = self.end_lines;
        let min_last = min_last.max(end_line_at(ends, location, file));
        match statement {
            Statement::Var(one) => {
                let last = min_last.max(var_last_line(one, file, location.line, ends));
                let stmt = self.push_statement(location, last);
                self.declare_var(one, stmt, location.line);
            }
            Statement::Vars(all) => {
                let last = all.iter().fold(min_last, |acc, one| {
                    acc.max(var_last_line(one, file, location.line, ends))
                });
                let stmt = self.push_statement(location, last);
                for one in all {
                    self.declare_var(one, stmt, location.line);
                }
            }
            Statement::Expr(expr)
            | Statement::Throw(expr)
            | Statement::Del(expr)
            | Statement::Setting { value: expr, .. } => {
                let last = min_last.max(expr_last_line(expr, file, location.line, ends));
                self.push_statement(location, last);
            }
            Statement::Return(expr) | Statement::Crash(expr) => {
                let last = expr.as_ref().map_or(min_last, |expr| {
                    min_last.max(expr_last_line(expr, file, location.line, ends))
                });
                self.push_statement(location, last);
            }
            Statement::Continue(_) | Statement::Break(_) | Statement::Goto(_) => {
                self.push_statement(location, min_last);
            }
            Statement::While { condition, block } => {
                let last = min_last
                    .max(condition.location.line)
                    .max(end_line_at(ends, condition.location, file))
                    .max(expr_last_line(&condition.elem, file, location.line, ends));
                self.push_statement(location, last);
                if self.eval_condition(&condition.elem) != Some(false) {
                    self.nested(block);
                }
            }
            Statement::DoWhile { block, condition } => {
                self.push_statement(location, min_last);
                self.nested(block);
                let cond_file = self.resolve_file(condition.location.file);
                let cond_last = end_line_at(ends, condition.location, cond_file).max(
                    expr_last_line(&condition.elem, cond_file, condition.location.line, ends),
                );
                self.push_statement(condition.location, cond_last);
            }
            Statement::ForInfinite { block } | Statement::Label { block, .. } => {
                self.push_statement(location, min_last);
                self.nested(block);
            }
            Statement::Spawn { delay, block } => self.spawn(delay.as_ref(), block, location),
            Statement::ForLoop {
                init,
                test,
                inc,
                block,
            } => {
                self.in_block(|walk| {
                    let mut last = min_last;
                    if let Some(test) = test {
                        last = last.max(expr_last_line(test, file, location.line, ends));
                    }
                    if let Some(init) = init {
                        walk.statement_with_last(init, location, last);
                    } else {
                        walk.push_statement(location, last);
                    }
                    walk.nested(block);
                    if let Some(inc) = inc {
                        walk.statement(inc, location);
                    }
                });
            }
            Statement::ForList(each) => {
                self.in_block(|walk| {
                    let mut last = min_last;
                    if let ForListVar::Place(place) = &each.var {
                        last = last.max(expr_last_line(place, file, location.line, ends));
                    }
                    if let Some(in_list) = &each.in_list {
                        last = last.max(expr_last_line(in_list, file, location.line, ends));
                    }
                    let stmt = walk.push_statement(location, last);
                    walk.declare_loop_var(&each.var, &each.var_type, stmt, location.line);
                    walk.nested(&each.block);
                });
            }
            Statement::ForKeyValue(each) => {
                self.in_block(|walk| {
                    let mut last = min_last;
                    if let ForListVar::Place(place) = &each.key {
                        last = last.max(expr_last_line(place, file, location.line, ends));
                    }
                    if let ForListVar::Place(place) = &each.value {
                        last = last.max(expr_last_line(place, file, location.line, ends));
                    }
                    if let Some(in_list) = &each.in_list {
                        last = last.max(expr_last_line(in_list, file, location.line, ends));
                    }
                    let stmt = walk.push_statement(location, last);
                    walk.declare_loop_var(&each.key, &each.var_type, stmt, location.line);
                    if let (ForListVar::Name(value), Some(var_type)) = (&each.value, &each.var_type)
                    {
                        walk.declare_ordinary(value.as_str(), var_type, stmt, location.line);
                    }
                    walk.nested(&each.block);
                });
            }
            Statement::ForRange(each) => {
                self.in_block(|walk| {
                    let mut last = min_last;
                    if let ForListVar::Place(place) = &each.var {
                        last = last.max(expr_last_line(place, file, location.line, ends));
                    }
                    last = last.max(expr_last_line(&each.start, file, location.line, ends));
                    last = last.max(expr_last_line(&each.end, file, location.line, ends));
                    if let Some(step) = &each.step {
                        last = last.max(expr_last_line(step, file, location.line, ends));
                    }
                    let stmt = walk.push_statement(location, last);
                    walk.declare_loop_var(&each.var, &each.var_type, stmt, location.line);
                    walk.nested(&each.block);
                });
            }
            Statement::If { arms, else_arm } => {
                let mut live = Vec::with_capacity(arms.len());
                let mut else_block = else_arm.as_deref();
                for (condition, block) in arms.iter() {
                    match self.eval_condition(&condition.elem) {
                        Some(false) => {}
                        Some(true) => {
                            else_block = Some(&block[..]);
                            break;
                        }
                        None => live.push((condition, block)),
                    }
                }
                if live.is_empty() {
                    let last = arms.first().map_or(min_last, |(condition, _)| {
                        min_last
                            .max(condition.location.line)
                            .max(end_line_at(ends, condition.location, file))
                            .max(expr_last_line(&condition.elem, file, location.line, ends))
                    });
                    self.push_statement(location, last);
                    if let Some(block) = else_block {
                        self.nested(block);
                    }
                    return;
                }
                for (i, (condition, block)) in live.into_iter().enumerate() {
                    let cond_loc = if i == 0 { location } else { condition.location };
                    let cond_file = self.resolve_file(cond_loc.file);
                    let last = cond_loc
                        .line
                        .max(condition.location.line)
                        .max(end_line_at(ends, condition.location, cond_file))
                        .max(expr_last_line(
                            &condition.elem,
                            cond_file,
                            cond_loc.line,
                            ends,
                        ));
                    self.push_statement(cond_loc, last);
                    self.nested(block);
                }
                if let Some(block) = else_block {
                    self.nested(block);
                }
            }
            Statement::Switch {
                input,
                cases,
                default,
            } => {
                let last = min_last.max(expr_last_line(input, file, location.line, ends));
                self.push_statement(location, last);
                for (values, block) in cases.iter() {
                    let case_file = self.resolve_file(values.location.file);
                    let case_last = values.elem.iter().fold(
                        values
                            .location
                            .line
                            .max(end_line_at(ends, values.location, case_file)),
                        |acc, case| match case {
                            Case::Exact(expr) => {
                                acc.max(expr_last_line(expr, case_file, values.location.line, ends))
                            }
                            Case::Range(from, to) => acc
                                .max(expr_last_line(from, case_file, values.location.line, ends))
                                .max(expr_last_line(to, case_file, values.location.line, ends)),
                        },
                    );
                    self.push_statement(values.location, case_last);
                    self.nested(block);
                }
                if let Some(block) = default {
                    self.nested(block);
                }
            }
            Statement::TryCatch {
                try_block,
                catch_params,
                catch_block,
            } => {
                self.push_statement(location, min_last);
                self.nested(try_block);
                if !catch_params.is_empty() {
                    let catch_loc = first_expr_location(&catch_params[0]).unwrap_or(location);
                    let catch_file = self.resolve_file(catch_loc.file);
                    let catch_last = catch_params.iter().fold(catch_loc.line, |acc, expr| {
                        acc.max(expr_last_line(expr, catch_file, catch_loc.line, ends))
                    });
                    let stmt = self.push_statement(catch_loc, catch_last);
                    for var in catch_declarations(catch_params) {
                        self.declare_ordinary(
                            var.name.as_str(),
                            &var.var_type,
                            stmt,
                            catch_loc.line,
                        );
                    }
                }
                self.nested(catch_block);
            }
        }
    }
}

fn end_line_at(ends: &[(Location, u32)], at: Location, file: Option<FileId>) -> u32 {
    if !file.is_none_or(|wanted| !is_source_file(at.file) || at.file == wanted) {
        return 0;
    }
    ends.binary_search_by_key(&at, |(loc, _)| *loc)
        .ok()
        .map_or(0, |index| ends[index].1)
}

fn var_last_line(
    var: &VarStatement,
    file: Option<FileId>,
    start: u32,
    ends: &[(Location, u32)],
) -> u32 {
    let mut last = var
        .value
        .as_ref()
        .map_or(start, |expr| expr_last_line(expr, file, start, ends));
    for size in &var.list_sizes {
        last = last.max(expr_last_line(size, file, start, ends));
    }
    last
}

fn expr_last_line(
    expr: &Expression,
    file: Option<FileId>,
    start: u32,
    ends: &[(Location, u32)],
) -> u32 {
    let mut last = start;
    walk_expression(expr, &mut |node| {
        if let Node::Expression(Expression::Base { term, follow }) = node {
            if file.is_none_or(|wanted| {
                !is_source_file(term.location.file) || term.location.file == wanted
            }) {
                last = last
                    .max(term.location.line)
                    .max(end_line_at(ends, term.location, file));
            }
            for each in follow.iter() {
                if file.is_none_or(|wanted| {
                    !is_source_file(each.location.file) || each.location.file == wanted
                }) {
                    last = last
                        .max(each.location.line)
                        .max(end_line_at(ends, each.location, file));
                }
            }
        }
    });
    last
}

fn first_expr_location(expr: &Expression) -> Option<Location> {
    let mut found = None;
    walk_expression(expr, &mut |node| {
        if found.is_none() {
            if let Node::Expression(Expression::Base { term, .. }) = node {
                if term.location.line != 0 {
                    found = Some(term.location);
                }
            }
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use crate::reload::{ParseOptions, ProcKey, Snapshot};

    use super::{declared, scopes};

    fn parse_files(files: &[(&str, &str)]) -> Snapshot {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "dmasm-locals-scopes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, text) in files {
            let full = dir.join(path);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(full, text).unwrap();
        }
        let snapshot = Snapshot::parse(
            &dir.join("world.dme"),
            &ParseOptions {
                byond: Some((516, 1689)),
                ..Default::default()
            },
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        snapshot
    }

    fn parse_code(code: &str) -> Snapshot {
        parse_files(&[("world.dme", "#include \"code.dm\"\n"), ("code.dm", code)])
    }

    fn proc_key(snapshot: &Snapshot, path: &str) -> ProcKey {
        snapshot
            .procs()
            .find(|key| key.path == path)
            .unwrap_or_else(|| panic!("missing proc {}", path))
            .clone()
    }

    #[test]
    fn ordinary_declaration_order_matches_compiler_across_statement_forms() {
        let code = "\
/proc/all_forms(a, b, list/L)
\tvar/first = 1
\tvar/second = 2
\tvar/const/FIXED = 20
\tvar/global/shared = 30
\tvar/m1 = 1, m2 = 2
\tif (a)
\t\tvar/x = 1
\t\tvar/static/kept = 10
\telse if (b)
\t\tvar/x = 2
\t\tvar/static/kept = 11
\telse
\t\tvar/x = 3
\twhile (a)
\t\tvar/w = 1
\t\tbreak
\tdo
\t\tvar/d = 1
\twhile (0)
\tfor ()
\t\tvar/inf = 1
\t\tbreak
\tfor (var/i = 0; i < 2; i++)
\t\tvar/body_a = i
\tfor (var/i = 10; i < 12; i++)
\t\tvar/body_b = i
\tfor (var/item in L)
\t\tvar/seen = item
\tfor (first in L)
\t\tvar/reused = first
\tfor (var/n = 1 to 3)
\t\tvar/ranged = n
\tfor (first = 1 to 3)
\t\tvar/reused_range = first
\tfor (var/n = 1 to 5 step 2)
\t\tvar/stepped = n
\tfor (var/k, v in L)
\t\tvar/pair = v
\tfor (first, second in L)
\t\tvar/reused_pair = second
\tswitch (a)
\t\tif (1)
\t\t\tvar/arm = \"one\"
\t\tif (2)
\t\t\tvar/arm = \"two\"
\t\telse
\t\t\tvar/arm = \"other\"
\ttry
\t\tvar/inside_try = 1
\t\tthrow EXCEPTION(\"boom\")
\tcatch (var/exception/err)
\t\tvar/inside_catch = err
\tspawn (0)
\t\tvar/spawned = 1
\tspawn (0)
\tvar/spawned_next = 2
\tmy_label:
\t\tvar/labeled = 1
\t\tgoto after
\tafter:
\t\tvar/after_label = 2
\treturn first + second + FIXED + shared + m1 + m2 + err
";
        let snapshot = parse_code(code);
        let key = proc_key(&snapshot, "/all_forms");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert!(extracted.has_duplicate_names());
        assert!(!names.contains(&"kept"));
        assert!(!names.contains(&"FIXED"));
        assert!(!names.contains(&"shared"));

        let statics: Vec<(&str, u32)> = declared(snapshot.proc_code(&key).unwrap())
            .into_iter()
            .map(|local| (local.name, local.nth_of_name))
            .collect();
        assert_eq!(
            statics,
            [("FIXED", 0), ("shared", 0), ("kept", 0), ("kept", 1)]
        );
    }

    #[test]
    fn three_part_for_header_and_increment_follow_compiler_order() {
        let code = "\
/proc/for_parts()
\tfor (var/i = 0; i < 1; var/inc = 1)
\t\tvar/body = i
\treturn 0
";
        let snapshot = parse_code(code);
        let key = proc_key(&snapshot, "/for_parts");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert_eq!(names, ["i", "body", "inc"]);
        let i_decl = &extracted.declarations[0];
        let body_decl = &extracted.declarations[1];
        let inc_decl = &extracted.declarations[2];
        assert_eq!(i_decl.block, inc_decl.block);
        assert_eq!(
            extracted.blocks[body_decl.block as usize].parent,
            Some(i_decl.block)
        );
        assert!(i_decl.statement < body_decl.statement);
        assert!(body_decl.statement < inc_decl.statement);
    }

    #[test]
    fn catch_declaration_enters_enclosing_block_after_try() {
        let code = "\
/proc/catching(a)
\tif (a)
\t\ttry
\t\t\tvar/e = 1
\t\t\tthrow EXCEPTION(\"x\")
\t\tcatch (var/e)
\t\t\tvar/inside = e
\t\treturn e
\treturn 0
";
        let snapshot = parse_code(code);
        let key = proc_key(&snapshot, "/catching");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert_eq!(names, ["e", "e", "inside"]);
        let try_e = &extracted.declarations[0];
        let catch_e = &extracted.declarations[1];
        let inside = &extracted.declarations[2];
        assert_eq!(
            extracted.blocks[try_e.block as usize].parent,
            Some(catch_e.block)
        );
        assert_eq!(
            extracted.blocks[inside.block as usize].parent,
            Some(catch_e.block)
        );
        assert_eq!(
            extracted.blocks[try_e.block as usize].end_statement,
            catch_e.statement
        );
        assert!(catch_e.statement < inside.statement);
    }

    #[test]
    fn empty_body_spawn_consumes_following_statement_into_child_block() {
        let code = "\
/proc/spawning()
\tspawn (0)
\tvar/x = 1
\tvar/x = 2
\treturn x
";
        let snapshot = parse_code(code);
        let key = proc_key(&snapshot, "/spawning");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert_eq!(names, ["x", "x"]);
        assert_ne!(
            extracted.declarations[0].block,
            extracted.declarations[1].block
        );
        assert_eq!(
            extracted.blocks[extracted.declarations[0].block as usize].parent,
            Some(extracted.declarations[1].block)
        );
    }

    #[test]
    fn multiline_expressions_and_included_files_keep_spans_and_file_identities() {
        let snapshot = parse_files(&[
            ("world.dme", "#include \"code/main.dm\"\n"),
            (
                "code/main.dm",
                "\
/proc/helper(a, b)
\treturn a + b
/proc/included_body(a)
\tif (a)
\t\tvar/x = helper(
\t\t\t1,
\t\t\t2)
#include \"part.dm\"
\treturn 0
",
            ),
            (
                "code/part.dm",
                "\
\tif (!a)
\t\tvar/x = 3
\t\treturn x
",
            ),
        ]);
        let key = proc_key(&snapshot, "/included_body");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert_eq!(names, ["x", "x"]);

        let first_stmt = extracted.statements[extracted.declarations[0].statement as usize];
        assert_eq!((first_stmt.first_line, first_stmt.last_line), (5, 7));
        assert_eq!(
            first_stmt.file.map(|file| snapshot.debug_file_name(file)),
            Some("code/main.dm".to_owned())
        );

        let second_stmt = extracted.statements[extracted.declarations[1].statement as usize];
        assert_eq!((second_stmt.first_line, second_stmt.last_line), (2, 2));
        assert_eq!(
            second_stmt.file.map(|file| snapshot.debug_file_name(file)),
            Some("code/part.dm".to_owned())
        );

        let unique = proc_key(&snapshot, "/helper");
        let unique_scopes = scopes(
            snapshot.proc_code(&unique).unwrap(),
            snapshot.proc_file_id(&unique),
        );
        assert!(!unique_scopes.has_duplicate_names());
    }

    #[test]
    fn constant_folded_branches_match_compiler_locals() {
        let snapshot = parse_code(
            "\
var/const/GLOBAL_OFF = 0
var/const/GLOBAL_ON = 1

/proc/folded_dead_branches(cond, GLOBAL_OFF)
\tif (0)
\t\tvar/dead_if = 1
\twhile (0)
\t\tvar/dead_while = 2
\tif (1)
\t\tvar/kept_true = 3
\telse
\t\tvar/dead_else = 4
\tif (cond)
\t\tvar/twin = 1
\telse if (0)
\t\tvar/dead_elseif = 5
\telse if (GLOBAL_ON)
\t\tvar/twin = 2
\telse
\t\tvar/dead_tail = 6
\tvar/const/LOCAL_OFF = 0
\tif (LOCAL_OFF)
\t\tvar/dead_local_const = 7
\tif (GLOBAL_OFF)
\t\tvar/shadowed_param = 8
\tdo
\t\tvar/kept_do = 9
\twhile (0)
\treturn 0

/proc/folded_only_one_dup(cond)
\tif (0)
\t\tvar/only_dead = 1
\tif (cond)
\t\tvar/only_dead = 2
\treturn 0
",
        );

        let key = proc_key(&snapshot, "/folded_dead_branches");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);
        assert_eq!(
            names,
            ["kept_true", "twin", "twin", "shadowed_param", "kept_do"]
        );

        let single = proc_key(&snapshot, "/folded_only_one_dup");
        assert!(snapshot.proc_duplicate_local_scopes(&single).is_none());
    }

    #[test]
    fn multiline_conditions_include_closing_paren_line() {
        let snapshot = parse_code(
            "\
/proc/helper(a, b)
\treturn a + b

/proc/multiline_cond(cond)
\tvar/flag = 1
\tif (cond)
\t\tvar/twin = 1
\t\tif ( \\
\t\t\ttwin \\
\t\t\t&& flag \\
\t\t)
\t\t\tflag = helper(
\t\t\t\ta = twin,
\t\t\t\tb = flag
\t\t\t)
\t\twhile ( \\
\t\t\ttwin \\
\t\t\t&& flag \\
\t\t)
\t\t\ttwin = 0
\tif (cond)
\t\tvar/twin = 2
\t\tflag += twin
\treturn flag
",
        );

        let key = proc_key(&snapshot, "/multiline_cond");
        let compiled = snapshot.compile(&key).unwrap();
        let extracted = snapshot.proc_local_scopes(&key).unwrap();
        let names: Vec<&str> = extracted
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();
        assert_eq!(names, compiled.locals);

        let has_if_closing_paren = extracted
            .statements
            .iter()
            .any(|stmt| stmt.first_line <= 8 && stmt.last_line >= 11);
        assert!(
            has_if_closing_paren,
            "expected multiline if condition statement to cover closing paren line 11, got {:?}",
            extracted.statements
        );

        let has_call_closing_paren = extracted
            .statements
            .iter()
            .any(|stmt| stmt.first_line <= 12 && stmt.last_line >= 15);
        assert!(
            has_call_closing_paren,
            "expected multiline named-arg call to cover closing paren line 15, got {:?}",
            extracted.statements
        );

        let has_while_closing_paren = extracted
            .statements
            .iter()
            .any(|stmt| stmt.first_line <= 16 && stmt.last_line >= 19);
        assert!(
            has_while_closing_paren,
            "expected multiline while condition statement to cover closing paren line 19, got {:?}",
            extracted.statements
        );

        for node in &compiled.nodes {
            if let crate::Node::Instruction(crate::Instruction::DbgLine(line), _) = node {
                assert!(
                    extracted
                        .statements
                        .iter()
                        .any(|stmt| stmt.first_line <= *line && *line <= stmt.last_line),
                    "compiled DbgLine {} has no matching statement in {:?}",
                    line,
                    extracted.statements
                );
            }
        }
    }
}
