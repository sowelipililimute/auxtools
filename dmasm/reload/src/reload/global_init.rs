use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use dreammaker::ast::{
    Expression, Follow, PropertyAccessKind, Spanned, Statement, Term, VarStatement, VarType,
};
use dreammaker::objtree::TypeRef;
use std::path::{Path, PathBuf};

use dreammaker::{FileId, Location};

use super::retargeted::Retargeted;
use super::{const_value, value_location, var_constant, ConstValue, ProcReload, Refusal, Snapshot};
use crate::diagnostic::{Diagnostic, Id};
use crate::operands::{DMString, GlobalVar, Label, StaticScope, Value, Variable};
use crate::{syntax, Instruction, Node};

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GlobalInit {
    pub code: ProcReload,
    #[cfg_attr(feature = "serde", serde(default))]
    pub table: usize,
    #[cfg_attr(feature = "serde", serde(default))]
    pub owners: Vec<Option<StaticOwner>>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StaticOwner {
    pub proc: super::ProcKey,
    #[cfg_attr(feature = "serde", serde(default))]
    pub new: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltStatic {
    pub name: String,
    pub kind: BuiltStaticKind,
    pub constant: bool,
    pub computed: bool,
    pub literal: Option<BuiltStaticValue>,
    pub init_hash: Option<u64>,
    pub init_reads: Vec<(String, Option<u32>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BuiltStaticValue {
    Null,
    Number(u32),
    String(String),
    Path(String),
    Resource(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BuiltStaticKind {
    Global,
    Type(String),
    Proc { proc: super::ProcKey, nth: u32 },
}

fn number_bits(n: f32) -> u32 {
    if n == 0.0 {
        0.0f32.to_bits()
    } else {
        n.to_bits()
    }
}

fn literal_from_const(value: &ConstValue) -> BuiltStaticValue {
    match value {
        ConstValue::Null => BuiltStaticValue::Null,
        ConstValue::Number(n) => BuiltStaticValue::Number(number_bits(*n)),
        ConstValue::String(s) => BuiltStaticValue::String(s.clone()),
        ConstValue::Path(p) => BuiltStaticValue::Path(p.clone()),
        ConstValue::Resource(r) => BuiltStaticValue::Resource(r.clone()),
    }
}

fn literal_from_node(node: &Node) -> Option<BuiltStaticValue> {
    match node {
        Node::Instruction(Instruction::PushInt(n), _) => {
            Some(BuiltStaticValue::Number(number_bits(*n as f32)))
        }
        Node::Instruction(Instruction::PushVal(Value::Null), _) => Some(BuiltStaticValue::Null),
        Node::Instruction(Instruction::PushVal(Value::Number(n)), _) => {
            Some(BuiltStaticValue::Number(number_bits(*n)))
        }
        Node::Instruction(Instruction::PushVal(Value::DMString(s)), _) => Some(
            BuiltStaticValue::String(String::from_utf8_lossy(&s.0).into_owned()),
        ),
        Node::Instruction(Instruction::PushVal(Value::Path(p)), _) => {
            Some(BuiltStaticValue::Path(p.clone()))
        }
        Node::Instruction(Instruction::PushVal(Value::Resource(r)), _) => {
            Some(BuiltStaticValue::Resource(r.clone()))
        }
        _ => None,
    }
}

fn compiled_value_nodes(snapshot: &Snapshot, init: &Initializer<'_>) -> Option<Vec<Node>> {
    let code = compiled(snapshot, init)?;
    let mut value: Vec<Node> = code
        .nodes
        .into_iter()
        .filter(|node| {
            !matches!(
                node,
                Node::Comment(_)
                    | Node::Instruction(Instruction::DbgFile(_) | Instruction::DbgLine(_), _)
            )
        })
        .collect();
    if matches!(
        value[..],
        [
            ..,
            Node::Instruction(Instruction::Ret, _),
            Node::Instruction(Instruction::End, _)
        ]
    ) {
        value.truncate(value.len() - 2);
        Some(value)
    } else {
        None
    }
}

pub fn init_fingerprint<D>(
    nodes: &[Node<D>],
    resolve_raw: impl Fn(u8, u32) -> Option<String>,
) -> u64 {
    fn feed(hash: &mut u64, bytes: &[u8]) {
        for &byte in bytes {
            *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
        }
    }

    let mut label_ids: HashMap<String, u32> = HashMap::new();
    for node in nodes {
        if let Node::Label(label) = node {
            let next = label_ids.len() as u32;
            label_ids.entry(label.to_string()).or_insert(next);
        }
    }

    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for node in nodes {
        match node {
            Node::Comment(_) => {}
            Node::Label(label) => {
                if let Some(&id) = label_ids.get(&label.to_string()) {
                    feed(&mut hash, b"L:");
                    feed(&mut hash, &id.to_le_bytes());
                    feed(&mut hash, &[0]);
                }
            }
            Node::Instruction(Instruction::DbgFile(_) | Instruction::DbgLine(_), _) => {}
            Node::Instruction(Instruction::PushInt(n), _) => {
                feed(&mut hash, b"Num:");
                feed(&mut hash, &f64::from(*n).to_bits().to_le_bytes());
                feed(&mut hash, &[0]);
            }
            Node::Instruction(Instruction::PushVal(Value::Number(x)), _) => {
                let value = if *x == 0.0 { 0.0f64 } else { f64::from(*x) };
                feed(&mut hash, b"Num:");
                feed(&mut hash, &value.to_bits().to_le_bytes());
                feed(&mut hash, &[0]);
            }
            Node::Instruction(Instruction::PushVal(Value::Path(path)), _) => {
                feed(&mut hash, b"Path:");
                feed(&mut hash, path.as_bytes());
                feed(&mut hash, &[0]);
            }
            Node::Instruction(Instruction::PushVal(Value::Raw { tag: 0x20, data }), _) => {
                if let Some(path) = resolve_raw(0x20, *data) {
                    feed(&mut hash, b"Path:");
                    feed(&mut hash, path.as_bytes());
                } else {
                    feed(&mut hash, b"Raw20:");
                    feed(&mut hash, &data.to_le_bytes());
                }
                feed(&mut hash, &[0]);
            }
            Node::Instruction(
                Instruction::PushVal(Value::Raw { tag: 0x29, .. } | Value::Prefab { .. }),
                _,
            ) => {
                feed(&mut hash, b"Prefab");
                feed(&mut hash, &[0]);
            }
            Node::Instruction(Instruction::PushVal(Value::Resource(path)), _) => {
                let base = path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(path)
                    .to_ascii_lowercase();
                feed(&mut hash, b"Res:");
                feed(&mut hash, base.as_bytes());
                feed(&mut hash, &[0]);
            }
            Node::Instruction(ins, _) => {
                let mut normalized = ins.clone();
                for label in crate::compiler::labels_mut(&mut normalized) {
                    let mapped = match label_ids.get(&label.to_string()) {
                        Some(&id) => format!("L{id}"),
                        None => "L?".to_owned(),
                    };
                    *label = Label::Named(mapped);
                }
                feed(&mut hash, normalized.to_string().as_bytes());
                feed(&mut hash, &[0]);
            }
        }
    }
    hash
}

fn owners<'a>(
    set: impl Iterator<Item = &'a Initializer<'a>>,
    world_key: impl Fn(&super::ProcKey) -> Option<super::ProcKey>,
) -> Vec<Option<StaticOwner>> {
    set.map(|init| {
        let key = init.proc.as_ref()?;
        match world_key(key) {
            Some(proc) => Some(StaticOwner { proc, new: false }),
            None => Some(StaticOwner {
                proc: key.clone(),
                new: true,
            }),
        }
    })
    .collect()
}

struct Initializer<'a> {
    scope: StaticScope,
    name: String,
    proc: Option<super::ProcKey>,
    location: Location,
    ty: TypeRef<'a>,
    declared: String,
    expression: Option<&'a Expression>,
    constant: Option<ConstValue>,
    proc_path: Option<String>,
    proc_static_names: Vec<String>,
    visible: Vec<(String, u32, String)>,
    later: Vec<(String, String)>,
    params: Vec<(String, String)>,
    scoped_late: bool,
    absolute: bool,
    is_const: bool,
}

impl Initializer<'_> {
    fn key(&self) -> (Option<&super::ProcKey>, &StaticScope, &str) {
        (self.proc.as_ref(), &self.scope, &self.name)
    }

    fn constructed(&self) -> Option<&str> {
        super::constructed_type(&self.declared, self.expression?)
    }

    fn bound(&self) -> Vec<Binding<'_>> {
        bound_statics(self.expression, &self.visible)
    }

    #[allow(clippy::type_complexity)]
    fn computed(
        &self,
    ) -> Option<(
        &StaticScope,
        &str,
        &str,
        Option<&Expression>,
        Vec<Binding<'_>>,
    )> {
        if self.constant.is_some() {
            return None;
        }
        Some((
            &self.scope,
            &self.name,
            &self.declared,
            self.expression,
            self.bound(),
        ))
    }
}

type Binding<'a> = (&'a str, u32, &'a str);

fn bound_statics<'v>(
    expression: Option<&Expression>,
    visible: &'v [(String, u32, String)],
) -> Vec<Binding<'v>> {
    let mut bound = vec![];
    if let Some(expression) = expression {
        syntax::walk_expression(expression, &mut |node| {
            let name = match node {
                syntax::Node::Term(Term::Ident(name)) => name,
                syntax::Node::Term(Term::NewMiniExpr { expr, .. }) => &expr.ident,
                _ => return,
            };
            let found = visible.iter().rev().find(|(had, ..)| had == name.as_str());
            if let Some((had, nth, declared)) = found {
                bound.push((had.as_str(), *nth, declared.as_str()));
            }
        });
    }
    bound.sort_unstable();
    bound.dedup();
    bound
}

impl Snapshot {
    fn initializers(&self, procs: bool, include_consts: bool) -> Vec<Initializer<'_>> {
        let mut statics: Statics<'_> = HashMap::new();
        for (key, (_, name, index)) in self.procs.iter().filter(|_| procs) {
            let Some((ty, value)) = self.find(key) else {
                continue;
            };
            let Some(code) = &value.code else {
                continue;
            };
            let mut found = vec![];
            static_statements(code, None, &mut found);
            if found.is_empty() {
                continue;
            }
            let proc_path = crate::compiler::proc_path(ty, name, *index == 0);
            let params: Vec<(String, String)> = value
                .parameters
                .iter()
                .map(|p| (p.name.to_string(), p.var_type.type_path.to_string()))
                .collect();
            let proc_static_names: Vec<String> =
                found.iter().map(|(_, var)| var.name.to_owned()).collect();
            let declared = super::locals::declared(code);
            let mut seen: Vec<&str> = vec![];
            let proc_name = name;
            for (location, var) in found {
                let name = var.name;
                let number = seen.iter().filter(|n| **n == name).count();
                seen.push(name);
                let is_const = var.var_type.flags.is_const();
                if is_const && !include_consts {
                    continue;
                }
                let nowhere = Location {
                    file: FileId::UNKNOWN,
                    line: 0,
                    column: 0,
                };
                let constant = if is_const {
                    Some(ConstValue::Null)
                } else {
                    match var.value {
                        None => Some(ConstValue::Null),
                        Some(value) => value
                            .simple_evaluate(nowhere)
                            .ok()
                            .as_ref()
                            .and_then(const_value),
                    }
                };
                statics
                    .entry((ty.index().index(), proc_name.to_owned(), *index))
                    .or_default()
                    .push(Initializer {
                        scope: StaticScope::Proc {
                            path: proc_path.clone(),
                            nth: number as u32,
                        },
                        name: name.to_owned(),
                        proc: Some(key.clone()),
                        location,
                        ty,
                        declared: var.var_type.type_path.to_string(),
                        expression: var.value,
                        constant,
                        proc_path: Some(proc_path.clone()),
                        proc_static_names: proc_static_names.clone(),
                        visible: super::visible_statics(&declared, name, number as u32),
                        later: super::later_statics(&declared, name, number as u32),
                        params: params.clone(),
                        scoped_late: false,
                        absolute: false,
                        is_const,
                    });
            }
        }
        let mut computed = HashSet::new();
        for t in self.tree.iter_types() {
            for (name, var) in t.get().vars.iter() {
                let Some(declaration) = &var.declaration else {
                    continue;
                };
                let flags = declaration.var_type.flags;
                if declaration.location.file != FileId::BUILTINS
                    && !flags.is_const()
                    && (t.is_root() || flags.is_static())
                    && var_constant(var).is_none()
                {
                    let scope = if t.is_root() {
                        StaticScope::Global
                    } else {
                        StaticScope::Type(t.get().path.clone())
                    };
                    computed.insert((scope, name.to_string()));
                }
            }
        }
        for init in statics.values().flatten() {
            if init.constant.is_none() {
                computed.insert((init.scope.clone(), init.name.clone()));
            }
        }
        let mut walk = Walk {
            chains: self.include_chains(procs),
            computed,
            track_defaults: procs,
            include_consts,
            ..Walk::default()
        };
        walk.ty(self, self.tree.root(), &mut statics);
        walk.finish(self, &mut statics)
    }

    fn include_chains(&self, read: bool) -> HashMap<FileId, Vec<u32>> {
        let mut paths = vec![];
        self.ctx
            .files()
            .for_each(|path| paths.push(path.to_owned()));
        let unfound = |paths: &[PathBuf]| -> HashMap<FileId, Vec<u32>> {
            paths
                .iter()
                .enumerate()
                .filter_map(|(n, path)| {
                    Some((self.ctx.files().get_id(path)?, vec![u32::MAX, n as u32]))
                })
                .collect()
        };
        let Some(root) = self.root.as_ref().filter(|_| read) else {
            return unfound(&paths);
        };
        let by_path: HashMap<String, FileId> = paths
            .iter()
            .filter_map(|path| Some((normal(path), self.ctx.files().get_id(path)?)))
            .collect();
        let mut parents: HashMap<FileId, (FileId, u32)> = HashMap::new();
        let mut dme = None;
        for path in &paths {
            let name = normal(path);
            if !(name.ends_with(".dm") || name.ends_with(".dme")) {
                continue;
            }
            let Some(&id) = by_path.get(&name) else {
                continue;
            };
            if name.ends_with(".dme") && dme.is_none() {
                dme = Some(id);
            }
            let Ok(text) = std::fs::read(root.join(path)) else {
                continue;
            };
            let dir = path.parent().unwrap_or(Path::new(""));
            for (n, line) in String::from_utf8_lossy(&text).lines().enumerate() {
                let Some(included) = line
                    .trim_start()
                    .strip_prefix("#include")
                    .and_then(|rest| rest.trim_start().strip_prefix('"'))
                    .and_then(|rest| rest.split('"').next())
                else {
                    continue;
                };
                let included = included.replace('\\', "/");
                for candidate in [dir.join(&included), PathBuf::from(&included)] {
                    if let Some(&child) = by_path.get(&normal(&candidate)) {
                        if child != id && Some(child) != dme {
                            parents.entry(child).or_insert((id, n as u32 + 1));
                        }
                        break;
                    }
                }
            }
        }
        let mut chains = unfound(&paths);
        for &id in by_path.values() {
            let mut chain = vec![];
            let mut at = id;
            let mut seen = HashSet::new();
            while let Some(&(parent, line)) = parents.get(&at) {
                if !seen.insert(at) {
                    break;
                }
                chain.push(line);
                at = parent;
            }
            if Some(at) == dme {
                chain.reverse();
                chains.insert(id, chain);
            }
        }
        chains
    }

    pub fn built_statics(&self) -> Vec<BuiltStatic> {
        let mut proc_names: HashSet<&str> = HashSet::new();
        for key in self.procs() {
            if let Some(code) = self.proc_code(key) {
                for local in super::locals::declared(code) {
                    proc_names.insert(local.name);
                }
            }
        }
        if proc_names.is_empty() {
            return vec![];
        }
        let all = self.initializers(true, true);
        let mut out = vec![];
        for init in all {
            if !proc_names.contains(init.name.as_str()) {
                continue;
            }
            let kind = match &init.scope {
                StaticScope::Global => BuiltStaticKind::Global,
                StaticScope::Type(path) => BuiltStaticKind::Type(path.clone()),
                StaticScope::Proc { nth, .. } => {
                    let Some(proc) = init.proc.clone() else {
                        continue;
                    };
                    BuiltStaticKind::Proc { proc, nth: *nth }
                }
            };
            let mut computed = !init.is_const && init.constant.is_none();
            let mut literal = None;
            let (init_hash, init_reads) = if computed {
                match compiled_value_nodes(self, &init) {
                    Some(value) => {
                        let folded = matches!(
                            value.as_slice(),
                            [Node::Instruction(
                                Instruction::PushInt(_)
                                    | Instruction::PushVal(
                                        Value::Null
                                            | Value::Number(_)
                                            | Value::DMString(_)
                                            | Value::Path(_)
                                            | Value::Resource(_)
                                            | Value::File
                                    ),
                                _
                            )]
                        );
                        if folded {
                            computed = false;
                            literal = literal_from_node(&value[0]);
                            (None, vec![])
                        } else {
                            let mut reads = vec![];
                            for node in &value {
                                let Node::Instruction(ins, _) = node else {
                                    continue;
                                };
                                for var in ins.variables() {
                                    for global in var.globals() {
                                        let name =
                                            String::from_utf8_lossy(&global.name.0).into_owned();
                                        let own = match &global.scope {
                                            Some(StaticScope::Proc { nth, .. }) => Some(*nth),
                                            _ => None,
                                        };
                                        reads.push((name, own));
                                    }
                                }
                            }
                            (Some(init_fingerprint(&value, |_, _| None)), reads)
                        }
                    }
                    None => (None, vec![]),
                }
            } else {
                literal = if init.expression.is_none() {
                    Some(BuiltStaticValue::Null)
                } else if !init.is_const {
                    init.constant.as_ref().map(literal_from_const)
                } else {
                    compiled_value_nodes(self, &init)
                        .and_then(|nodes| {
                            (nodes.len() == 1)
                                .then(|| literal_from_node(&nodes[0]))
                                .flatten()
                        })
                        .or_else(|| {
                            init.ty
                                .get()
                                .vars
                                .get(init.name.as_str())
                                .and_then(var_constant)
                                .as_ref()
                                .map(literal_from_const)
                        })
                        .or_else(|| {
                            let nowhere = Location {
                                file: FileId::UNKNOWN,
                                line: 0,
                                column: 0,
                            };
                            init.expression?
                                .simple_evaluate(nowhere)
                                .ok()
                                .as_ref()
                                .and_then(const_value)
                                .as_ref()
                                .map(literal_from_const)
                        })
                };
                (None, vec![])
            };
            out.push(BuiltStatic {
                name: init.name,
                kind,
                constant: init.is_const,
                computed,
                literal,
                init_hash,
                init_reads,
            });
        }
        out
    }

    pub fn global_init_proc(&self) -> Result<GlobalInit, String> {
        let all = self.initializers(true, false);
        let (nodes, locals) = build(
            self,
            all.iter()
                .filter(|i| i.constant.is_none())
                .map(|i| (i, i.expression)),
        )?;
        Ok(GlobalInit {
            code: ProcReload {
                proc: super::ProcKey {
                    path: "(global init)".to_owned(),
                    override_id: 0,
                },
                nodes,
                locals,
                params: vec![],
                settings: None,
                statics: vec![],
                warnings: vec![],
            },
            table: 0,
            owners: owners(all.iter().filter(|i| i.constant.is_none()), |key| {
                Some(key.clone())
            }),
        })
    }

    fn statics_read(&self, reads: impl Fn(syntax::Node) -> bool) -> bool {
        self.procs.keys().any(|key| {
            let Some(code) = self.find(key).and_then(|(_, value)| value.code.as_ref()) else {
                return false;
            };
            let mut statics = vec![];
            static_statements(code, None, &mut statics);
            statics.iter().any(|(_, var)| {
                var.value.is_some_and(|value| {
                    let mut found = false;
                    syntax::walk_expression(value, &mut |node| found |= reads(node));
                    found
                })
            })
        })
    }

    fn has_statics(&self, key: &super::ProcKey) -> bool {
        let Some(code) = self.find(key).and_then(|(_, value)| value.code.as_ref()) else {
            return false;
        };
        let mut statics = vec![];
        static_statements(code, None, &mut statics);
        !statics.is_empty()
    }
}

fn retargeted(
    (old, was): (&Snapshot, &Initializer<'_>),
    (new, init): (&Snapshot, &Initializer<'_>),
    r: &Retargeted,
) -> bool {
    if r.is_empty() {
        return false;
    }
    match (&was.constant, &init.constant) {
        (Some(ConstValue::Path(path)), Some(_)) => r.retargets(path),
        (None, None) => {
            let Some(expression) = init.expression else {
                return false;
            };
            if !r.expression_might_name(expression, &init.ty.get().path) {
                return false;
            }
            match (compiled(old, was), compiled(new, init)) {
                (Some(before), Some(after)) => !r.same_code(&before, &after),
                (None, None) => false,
                _ => true,
            }
        }
        _ => false,
    }
}

fn compiled(s: &Snapshot, init: &Initializer<'_>) -> Option<ProcReload> {
    let expression = init.expression?;
    s.compile_value(
        init.ty,
        expression,
        &init.declared,
        value_location(expression, init.location),
        init.proc_path.as_deref(),
        &init.visible,
        &init.later,
    )
    .ok()
}

#[allow(clippy::type_complexity)]
fn differences<'a, 'b>(
    (old, before): (&Snapshot, &'b [Initializer<'a>]),
    (new, after): (&Snapshot, &'b [Initializer<'a>]),
    r: &Retargeted,
) -> Option<Vec<(&'b Initializer<'a>, Option<&'a Expression>)>> {
    let was: std::collections::HashMap<_, _> = before.iter().map(|i| (i.key(), i)).collect();
    let mut table = vec![];
    let mut recompiled = false;
    for init in after {
        let Some(was) = was.get(&init.key()) else {
            continue;
        };
        let same_expression = was.expression == init.expression;
        match (&was.constant, &init.constant) {
            (Some(was_value), Some(now)) if was_value == now => {
                if same_expression && retargeted((old, was), (new, init), r) {
                    table.push((init, init.expression));
                }
            }
            (_, Some(_)) => table.push((init, init.expression)),
            (Some(ConstValue::Null), None) => {}
            (Some(_), None) => table.push((init, None)),
            (None, None) => {
                recompiled |= same_expression && retargeted((old, was), (new, init), r);
            }
        }
    }
    let computed = |list: &'b [Initializer<'a>]| {
        list.iter()
            .filter_map(Initializer::computed)
            .collect::<Vec<_>>()
    };
    if table.is_empty() && !recompiled && computed(before) == computed(after) {
        return None;
    }
    Some(table)
}

fn renumber_old_statics(
    old: &Snapshot,
    new: &Snapshot,
    r: &Retargeted,
    before: &mut [Initializer<'_>],
) {
    let mut numbers: HashMap<super::ProcKey, Vec<(String, u32, u32)>> = HashMap::new();
    let mut new_keys: HashMap<super::ProcKey, super::ProcKey> = HashMap::new();
    for key in new.procs() {
        let Some(old_key) = r.old_key(key) else {
            continue;
        };
        new_keys.insert(old_key.clone(), key.clone());
        let (Some(was), Some(now)) = (old.proc_code(&old_key), new.proc_code(key)) else {
            continue;
        };
        let declared = super::locals::declared(was);
        if declared.is_empty() || was == now {
            continue;
        }
        let (pairs, _) = super::locals::matched(&declared, &super::locals::declared(now));
        let pairs = pairs
            .into_iter()
            .map(|(name, new, old)| (name.to_owned(), new, old))
            .collect();
        numbers.insert(old_key, pairs);
    }
    for Initializer {
        proc,
        scope,
        name,
        visible,
        ..
    } in before
    {
        let Some(old_key) = proc.take() else {
            continue;
        };
        *proc = new_keys.get(&old_key).cloned();
        let Some(pairs) = numbers.get(&old_key) else {
            continue;
        };
        let renumbered = |name: &str, nth: u32| {
            pairs
                .iter()
                .find(|(had, _, old)| had == name && *old == nth)
                .map_or(u32::MAX - nth, |(_, new, _)| *new)
        };
        for (name, nth, _) in visible.iter_mut() {
            *nth = renumbered(name, *nth);
        }
        let StaticScope::Proc { nth, .. } = scope else {
            continue;
        };
        *nth = renumbered(name, *nth);
    }
}

fn changed(
    (old, before): (&Snapshot, &[Initializer<'_>]),
    (new, after): (&Snapshot, &[Initializer<'_>]),
    r: &Retargeted,
) -> Vec<Refusal> {
    let was: HashMap<_, _> = before.iter().map(|i| (i.key(), i)).collect();
    let rebound = |was: &Initializer<'_>, init: &Initializer<'_>| {
        let (before, after) = (was.bound(), init.bound());
        let same_slots = before.len() == after.len()
            && before
                .iter()
                .zip(&after)
                .all(|(b, a)| (b.0, b.1) == (a.0, a.1));
        before != after
            && (!same_slots
                || match (compiled(old, was), compiled(new, init)) {
                    (Some(before), Some(after)) => !r.same_code(&before, &after),
                    _ => true,
                })
    };
    after
        .iter()
        .filter(|init| {
            was.get(&init.key()).is_some_and(|was| {
                was.constant != init.constant
                    || was.expression != init.expression
                    || was.constructed() != init.constructed()
                    || rebound(was, init)
            })
        })
        .map(|init| {
            let shown = match &init.scope {
                StaticScope::Proc { path, .. } => path,
                StaticScope::Global => "(global)",
                StaticScope::Type(path) => path,
            };
            Refusal::new(Id::ChangedInitializer, shown, "changed initializer")
                .named(init.name.clone())
                .until(super::Until::Reboot)
                .at(new, init.location)
        })
        .collect()
}

type Statics<'a> = HashMap<(usize, String, usize), Vec<Initializer<'a>>>;

enum Waiting<'a> {
    Initializer(Initializer<'a>),
    Type(TypeRef<'a>),
    Default(Initializer<'a>),
}

const LIST_PROCS: &[&str] = &[
    "Add",
    "Copy",
    "Cut",
    "Find",
    "Insert",
    "Join",
    "Remove",
    "RemoveAll",
    "Splice",
    "Swap",
];

const CORE_TYPES: &[&str] = &[
    "/datum", "/atom", "/area", "/turf", "/obj", "/mob", "/image", "/client", "/world",
];

const LATE_TYPES: &[&str] = &[
    "/sound",
    "/icon",
    "/matrix",
    "/database",
    "/exception",
    "/regex",
    "/mutable_appearance",
    "/dm_filter",
    "/generator",
    "/particles",
];

fn visited_late(byond: crate::ByondVersion, t: TypeRef) -> bool {
    let path = t.get().path.as_str();
    if CORE_TYPES.contains(&path)
        || super::reparent::builtin_base(byond, t).as_deref() != Some(path)
    {
        return false;
    }
    if path == "/mutable_appearance" {
        return !byond.visits_mutable_appearance_at_root();
    }
    t.parent_type()
        .filter(|p| !p.is_root())
        .is_none_or(|p| p.get().path == "/datum")
}

#[derive(Default)]
struct Walk<'a> {
    now: Vec<Initializer<'a>>,
    later: Vec<Waiting<'a>>,
    finishing: bool,
    last_pass: bool,
    track_defaults: bool,
    include_consts: bool,
    defaults_waiting: HashMap<usize, usize>,
    computed: HashSet<(StaticScope, String)>,
    set: HashSet<(StaticScope, String)>,
    passed: HashSet<(StaticScope, String)>,
    types: HashSet<usize>,
    procs: HashSet<(usize, String)>,
    first: HashMap<usize, Option<Vec<u32>>>,
    chains: HashMap<FileId, Vec<u32>>,
}

impl<'a> Walk<'a> {
    fn at(&self, location: Location) -> Vec<u32> {
        let mut at = match self.chains.get(&location.file) {
            Some(chain) => chain.clone(),
            None => vec![u32::MAX],
        };
        at.extend([location.line, location.column as u32]);
        at
    }

    fn at_ordered(&self, location: Location, order: u32) -> Vec<u32> {
        let mut at = self.at(location);
        at.push(order);
        at
    }

    fn block_prefixes<'b>(
        &self,
        t: TypeRef<'b>,
    ) -> HashMap<(dreammaker::objtree::VarBlock, Vec<&'b str>), Vec<u32>> {
        let mut first: HashMap<(dreammaker::objtree::VarBlock, Vec<&'b str>), Vec<u32>> =
            HashMap::new();
        for var in t.get().vars.values() {
            let Some(declaration) = &var.declaration else {
                continue;
            };
            if declaration.location.file == FileId::BUILTINS
                || (t.is_root() && declaration.syntax.absolute)
            {
                continue;
            }
            let Some(block) = declaration.syntax.block else {
                continue;
            };
            let path = &declaration.syntax.path;
            for n in 0..path.len() {
                let prefix: Vec<&'b str> =
                    path[..=n].iter().map(|(part, _)| part.as_str()).collect();
                let at = self.at_ordered(path[n].1, declaration.syntax.parse_order);
                first
                    .entry((block, prefix))
                    .and_modify(|seen| {
                        if at < *seen {
                            *seen = at.clone();
                        }
                    })
                    .or_insert(at);
            }
        }
        first
    }

    fn var_at(
        &self,
        declaration: &dreammaker::objtree::VarDeclaration,
        block_prefixes: &HashMap<(dreammaker::objtree::VarBlock, Vec<&str>), Vec<u32>>,
    ) -> Vec<u32> {
        let Some(block) = declaration.syntax.block else {
            return self.at_ordered(declaration.location, declaration.syntax.parse_order);
        };
        let mut at = self.at_ordered(block.location, block.parse_order);
        let path = &declaration.syntax.path;
        for n in 0..path.len() {
            let prefix: Vec<&str> = path[..=n].iter().map(|(part, _)| part.as_str()).collect();
            if let Some(first) = block_prefixes.get(&(block, prefix)) {
                at.extend_from_slice(first);
            }
        }
        at.extend(self.at_ordered(declaration.location, declaration.syntax.parse_order));
        at
    }

    fn absolute_order(&self, root: TypeRef<'a>) -> HashMap<&'a str, u32> {
        enum Entry<'n> {
            Node(&'n str, Vec<Entry<'n>>),
            Var(&'n str),
        }
        fn number<'n>(entries: &[Entry<'n>], order: &mut HashMap<&'n str, u32>) {
            for entry in entries {
                match entry {
                    Entry::Node(_, below) => number(below, order),
                    Entry::Var(name) => {
                        let place = order.len() as u32;
                        order.insert(*name, place);
                    }
                }
            }
        }
        let mut declared: Vec<(Vec<u32>, Vec<&'a str>, &'a str)> = vec![];
        for (name, var) in root.get().vars.iter() {
            let Some(declaration) = &var.declaration else {
                continue;
            };
            if declaration.location.file == FileId::BUILTINS || !declaration.syntax.absolute {
                continue;
            }
            let parts = declaration
                .syntax
                .path
                .iter()
                .map(|(part, _)| part.as_str())
                .collect();
            declared.push((
                self.at_ordered(declaration.location, declaration.syntax.parse_order),
                parts,
                name.as_str(),
            ));
        }
        declared.sort();
        let mut tree: Vec<Entry<'a>> = vec![];
        for (_, parts, name) in declared {
            let mut level = &mut tree;
            for part in parts {
                let found = level
                    .iter()
                    .position(|entry| matches!(entry, Entry::Node(name, _) if *name == part));
                let at = found.unwrap_or_else(|| {
                    level.push(Entry::Node(part, vec![]));
                    level.len() - 1
                });
                level = match &mut level[at] {
                    Entry::Node(_, below) => below,
                    Entry::Var(_) => unreachable!(),
                };
            }
            level.push(Entry::Var(name));
        }
        let mut order = HashMap::new();
        number(&tree, &mut order);
        order
    }

    fn ty(&mut self, snapshot: &'a Snapshot, t: TypeRef<'a>, statics: &mut Statics<'a>) {
        enum Item<'a> {
            Var(&'a str, &'a dreammaker::objtree::TypeVar),
            Default(&'a str, &'a dreammaker::objtree::TypeVar),
            Proc(&'a str),
            Statics(&'a str, usize),
            Declared(dreammaker::ast::ProcDeclKind),
            Type(TypeRef<'a>),
        }
        let mut items: Vec<(Vec<u32>, Item<'a>)> = vec![];
        let absolute = if t.is_root() {
            self.absolute_order(t)
        } else {
            HashMap::new()
        };
        let block_prefixes = self.block_prefixes(t);
        for (name, var) in t.get().vars.iter() {
            if let Some(declaration) = &var.declaration {
                if declaration.location.file != FileId::BUILTINS {
                    let at = match absolute.get(name.as_str()) {
                        Some(place) => vec![0, *place],
                        None => self.var_at(declaration, &block_prefixes),
                    };
                    items.push((at, Item::Var(name.as_str(), var)));
                }
            } else if self.track_defaults
                && var.value.location.file != FileId::BUILTINS
                && var.value.expression.as_ref().is_some_and(|e| !literal(e))
            {
                let at = self.at(var.value.location);
                items.push((at, Item::Default(name.as_str(), var)));
            }
        }
        let mut declared: HashMap<dreammaker::ast::ProcDeclKind, Vec<u32>> = HashMap::new();
        for (name, p) in t.get().procs.iter() {
            for (index, value) in p
                .value
                .iter()
                .enumerate()
                .filter(|(_, v)| v.location.file != FileId::BUILTINS)
            {
                let at = self.at(value.location);
                match &p.declaration {
                    Some(declaration) if index == 0 => {
                        let first = declared.entry(declaration.kind).or_insert(at.clone());
                        if at < *first {
                            *first = at;
                        }
                    }
                    _ => {
                        items.push((at.clone(), Item::Proc(name.as_str())));
                        items.push((at, Item::Statics(name.as_str(), index)));
                    }
                }
            }
        }
        for (kind, at) in declared {
            items.push((at, Item::Declared(kind)));
        }
        for child in t.children() {
            if let Some(at) = self.first(child) {
                items.push((at, Item::Type(child)));
            }
        }
        items.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (_, item) in items {
            match item {
                Item::Var(name, var) => {
                    let declaration = var.declaration.as_ref().unwrap();
                    let flags = declaration.var_type.flags;
                    let scope = if t.is_root() {
                        StaticScope::Global
                    } else {
                        StaticScope::Type(t.get().path.clone())
                    };
                    self.passed.insert((scope.clone(), name.to_owned()));
                    let allocate = if self.include_consts {
                        t.is_root() || flags.is_static() || flags.is_const()
                    } else {
                        !flags.is_const() && (t.is_root() || flags.is_static())
                    };
                    if allocate {
                        let init = Initializer {
                            scope,
                            name: name.to_owned(),
                            proc: None,
                            location: var.value.location,
                            ty: t,
                            declared: declaration.var_type.type_path.to_string(),
                            expression: var.value.expression.as_ref(),
                            constant: if flags.is_const() {
                                Some(ConstValue::Null)
                            } else {
                                var_constant(var)
                            },
                            proc_path: None,
                            proc_static_names: vec![],
                            visible: vec![],
                            later: vec![],
                            params: vec![],
                            scoped_late: false,
                            absolute: t.is_root() && declaration.syntax.absolute,
                            is_const: flags.is_const(),
                        };
                        self.add(snapshot, init);
                    } else {
                        self.var_default(snapshot, t, name, var);
                    }
                }
                Item::Default(name, var) => self.var_default(snapshot, t, name, var),
                Item::Proc(name) => {
                    self.procs.insert((t.index().index(), name.to_owned()));
                }
                Item::Statics(name, index) => {
                    let mut own = statics
                        .remove(&(t.index().index(), name.to_owned(), index))
                        .unwrap_or_default();
                    own.sort_by_cached_key(|init| self.at(init.location));
                    for init in own {
                        self.add(snapshot, init);
                    }
                }
                Item::Declared(kind) => {
                    let mut procs: Vec<(Vec<u32>, &str)> = t
                        .get()
                        .procs
                        .iter()
                        .filter(|(_, p)| p.declaration.as_ref().is_some_and(|d| d.kind == kind))
                        .filter_map(|(name, p)| {
                            let first = p.value.first()?;
                            (first.location.file != FileId::BUILTINS)
                                .then(|| (self.at(first.location), name.as_str()))
                        })
                        .collect();
                    procs.sort();
                    for (_, name) in procs {
                        self.procs.insert((t.index().index(), name.to_owned()));
                        let mut own = statics
                            .remove(&(t.index().index(), name.to_owned(), 0))
                            .unwrap_or_default();
                        own.sort_by_cached_key(|init| self.at(init.location));
                        for init in own {
                            self.add(snapshot, init);
                        }
                    }
                }
                Item::Type(child) => self.enter(snapshot, child, statics),
            }
        }
        self.types.insert(t.index().index());
    }

    fn enter(&mut self, snapshot: &'a Snapshot, t: TypeRef<'a>, statics: &mut Statics<'a>) {
        let path = t.get().path.as_str();
        let at_root = t.parent_path().is_some_and(|p| p.is_root());
        if self.finishing || !at_root || CORE_TYPES.contains(&path) {
            return self.ty(snapshot, t, statics);
        }
        if visited_late(snapshot.byond, t) {
            return;
        }
        match t.parent_type().filter(|p| !p.is_root()) {
            Some(parent) if !self.types.contains(&parent.index().index()) => {
                self.later.push(Waiting::Type(t));
            }
            _ => self.ty(snapshot, t, statics),
        }
    }

    fn add(&mut self, snapshot: &'a Snapshot, mut init: Initializer<'a>) {
        let ready = if self.include_consts {
            init.expression.is_none_or(literal) || self.is_ready(snapshot, &init)
        } else {
            init.constant.is_some() || self.is_ready(snapshot, &init)
        };
        if ready {
            self.run(init);
        } else {
            if let Some(expression) = init.expression {
                let mut scoped = vec![];
                terms(expression, &mut |seen| {
                    if let Seen::StaticFieldOf(Term::Prefab(prefab)) = seen {
                        scoped.extend(snapshot.tree.find(&prefab.path.to_string()));
                    }
                });
                for found in scoped
                    .into_iter()
                    .filter(|_| snapshot.byond.runs_scoped_reads_last())
                {
                    let mut above = found.parent_type();
                    while let Some(t) = above.filter(|t| !t.is_root()) {
                        init.scoped_late |= self.first(t).is_none();
                        above = t.parent_type();
                    }
                }
            }
            self.later.push(Waiting::Initializer(init));
        }
    }

    fn is_ready(&self, snapshot: &Snapshot, init: &Initializer) -> bool {
        if init.scoped_late && !self.last_pass {
            return false;
        }
        let sized = init.expression.is_some_and(|e| {
            matches!(
                e,
                Expression::Base { term, follow }
                    if follow.is_empty() && matches!(term.elem, Term::SizedList(_))
            )
        });
        (sized || self.declared_ready(snapshot, &init.declared))
            && init
                .expression
                .is_none_or(|e| self.ready(snapshot, init, e))
    }

    fn var_default(
        &mut self,
        snapshot: &'a Snapshot,
        t: TypeRef<'a>,
        name: &str,
        var: &'a dreammaker::objtree::TypeVar,
    ) {
        let Some(expression) = var.value.expression.as_ref().filter(|e| !literal(e)) else {
            return;
        };
        if !self.track_defaults {
            return;
        }
        let mut scoped = false;
        terms(expression, &mut |seen| {
            scoped |= matches!(seen, Seen::StaticFieldOf(_))
        });
        if scoped {
            return;
        }
        let init = Initializer {
            scope: StaticScope::Type(t.get().path.clone()),
            name: name.to_owned(),
            proc: None,
            location: var.value.location,
            ty: t,
            declared: String::new(),
            expression: Some(expression),
            constant: None,
            proc_path: None,
            proc_static_names: vec![],
            visible: vec![],
            later: vec![],
            params: vec![],
            scoped_late: false,
            absolute: false,
            is_const: false,
        };
        if !self.is_ready(snapshot, &init) {
            *self.defaults_waiting.entry(t.index().index()).or_default() += 1;
            self.later.push(Waiting::Default(init));
        }
    }

    fn defaults_wait(&self, t: TypeRef) -> bool {
        let mut at = Some(t);
        while let Some(t) = at.filter(|t| !t.is_root()) {
            if self
                .defaults_waiting
                .get(&t.index().index())
                .is_some_and(|n| *n > 0)
            {
                return true;
            }
            at = t.parent_type();
        }
        false
    }

    fn run(&mut self, init: Initializer<'a>) {
        self.set.insert((init.scope.clone(), init.name.clone()));
        self.now.push(init);
    }

    fn finish(mut self, snapshot: &'a Snapshot, statics: &mut Statics<'a>) -> Vec<Initializer<'a>> {
        self.finishing = true;
        let unnamed: Vec<TypeRef<'a>> = snapshot.tree.iter_types().collect();
        for t in unnamed {
            if self.first(t).is_none() {
                self.types.insert(t.index().index());
            }
        }
        let mut waiting = std::mem::take(&mut self.later);
        let lead = waiting
            .iter()
            .take_while(|entry| matches!(entry, Waiting::Initializer(init) if init.absolute))
            .count();
        let rest = waiting.split_off(lead);
        let mut progress = false;
        for entry in waiting {
            progress |= self.turn(snapshot, statics, entry);
        }
        let root = snapshot.tree.root();
        let mut late: Vec<(usize, Vec<u32>, TypeRef<'a>)> = vec![];
        let children: Vec<TypeRef<'a>> = root.children().collect();
        for child in children {
            let path = child.get().path.as_str();
            if !visited_late(snapshot.byond, child) {
                continue;
            }
            if let Some(at) = self.first(child) {
                let rank = LATE_TYPES
                    .iter()
                    .position(|late| *late == path)
                    .unwrap_or(LATE_TYPES.len());
                late.push((rank, at, child));
            }
        }
        late.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        for (_, _, t) in late {
            self.ty(snapshot, t, statics);
        }
        for entry in rest {
            progress |= self.turn(snapshot, statics, entry);
        }

        loop {
            let waiting = std::mem::take(&mut self.later);
            if waiting.is_empty() {
                break;
            }
            if !progress && !self.last_pass {
                self.last_pass = true;
            } else if !progress {
                for entry in waiting {
                    if let Waiting::Initializer(init) = entry {
                        self.run(init);
                    }
                }
                break;
            }
            progress = false;
            for entry in waiting {
                progress |= self.turn(snapshot, statics, entry);
            }
        }
        self.now
    }

    fn turn(
        &mut self,
        snapshot: &'a Snapshot,
        statics: &mut Statics<'a>,
        entry: Waiting<'a>,
    ) -> bool {
        match entry {
            Waiting::Initializer(init) if self.is_ready(snapshot, &init) => self.run(init),
            Waiting::Default(init) if self.is_ready(snapshot, &init) => {
                if let Some(n) = self.defaults_waiting.get_mut(&init.ty.index().index()) {
                    *n -= 1;
                }
            }
            Waiting::Type(t) => self.ty(snapshot, t, statics),
            entry => {
                self.later.push(entry);
                return false;
            }
        }
        true
    }

    fn static_set(&self, scope: StaticScope, name: &str, finishing: bool) -> bool {
        let key = (scope, name.to_owned());
        (finishing || self.passed.contains(&key))
            && if self.include_consts {
                self.set.contains(&key)
            } else {
                !self.computed.contains(&key) || self.set.contains(&key)
            }
    }

    fn chain_statics_set<'f>(
        &self,
        snapshot: &Snapshot,
        init: &Initializer,
        name: &str,
        fields: impl IntoIterator<Item = (PropertyAccessKind, &'f str)>,
        finishing: bool,
    ) -> bool {
        let mut path = declared_type(snapshot, init, name);
        for (kind, field) in fields {
            if !matches!(kind, PropertyAccessKind::Dot | PropertyAccessKind::SafeDot) {
                return true;
            }
            let Some(ty) = path
                .and_then(|path| {
                    snapshot
                        .tree
                        .find(&format!("/{}", path.trim_start_matches('/')))
                })
                .filter(|ty| !ty.is_root())
            else {
                return true;
            };
            let Some(declaration) = ty.get_var_declaration(field) else {
                return true;
            };
            let flags = declaration.get().var_type.flags;
            if flags.is_static()
                && !flags.is_const()
                && !self.static_set(
                    StaticScope::Type(declaration.ty().get().path.clone()),
                    field,
                    finishing,
                )
            {
                return false;
            }
            path = Some(declaration.get().var_type.type_path.to_string());
        }
        true
    }

    fn value_set(&self, init: &Initializer, name: &str, global: bool, finishing: bool) -> bool {
        let set = |scope: StaticScope| self.static_set(scope, name, finishing);
        let t = init.ty;
        if !global {
            if let Some(proc_path) = &init.proc_path {
                if let Some((_, number, _)) = init.visible.iter().rev().find(|(n, ..)| n == name) {
                    let scope = StaticScope::Proc {
                        path: proc_path.clone(),
                        nth: *number,
                    };
                    let key = (scope, name.to_owned());
                    return if self.include_consts {
                        self.set.contains(&key)
                    } else {
                        !self.computed.contains(&key) || self.set.contains(&key)
                    };
                }
                if init.proc_static_names.iter().any(|s| s == name) {
                    return finishing && !self.computed.iter().any(|(scope, n)| {
                        n == name
                            && matches!(scope, StaticScope::Proc { path, .. } if path == proc_path)
                            && !self.set.contains(&(scope.clone(), n.clone()))
                    });
                }
            }
            if let Some(declaration) = t
                .get_var_declaration(name)
                .filter(|d| !t.is_root() && !d.ty().is_root())
            {
                let flags = declaration.get().var_type.flags;
                return if self.include_consts {
                    !(flags.is_static() || flags.is_const())
                        || set(StaticScope::Type(declaration.ty().get().path.clone()))
                } else {
                    !flags.is_static()
                        || flags.is_const()
                        || set(StaticScope::Type(declaration.ty().get().path.clone()))
                };
            }
        }
        match t.tree().root().get().vars.get(name) {
            Some(var)
                if var
                    .declaration
                    .as_ref()
                    .is_some_and(|d| d.location.file != FileId::BUILTINS)
                    && var.value.location.file != FileId::BUILTINS =>
            {
                set(StaticScope::Global)
            }
            _ => true,
        }
    }

    fn first(&mut self, t: TypeRef<'a>) -> Option<Vec<u32>> {
        if let Some(at) = self.first.get(&t.index().index()) {
            return at.clone();
        }
        let own = std::iter::once(t.get().location)
            .chain(t.get().vars.values().map(|v| v.value.location))
            .chain(
                t.get()
                    .procs
                    .values()
                    .flat_map(|p| p.value.iter())
                    .map(|v| v.location),
            )
            .filter(|at| at.file != FileId::BUILTINS)
            .map(|at| self.at(at))
            .min();
        let children: Vec<_> = t.children().collect();
        let at = children
            .into_iter()
            .filter_map(|c| self.first(c))
            .chain(own)
            .min();
        self.first.insert(t.index().index(), at.clone());
        at
    }

    fn declared_ready(&self, snapshot: &Snapshot, declared: &str) -> bool {
        let mut path = format!("/{}", declared.trim_start_matches('/'));
        while let Some(of) = path.strip_prefix("/list/") {
            path = format!("/{of}");
        }
        if path == "/" || path == "/list" {
            return true;
        }
        snapshot
            .tree
            .find(&path)
            .is_some_and(|t| self.types.contains(&t.index().index()))
    }

    fn ready(&self, snapshot: &Snapshot, init: &Initializer, expression: &Expression) -> bool {
        let finishing = self.finishing;
        let (t, declared) = (init.ty, init.declared.as_str());
        let before =
            |ty: TypeRef, name: &str| self.procs.contains(&(ty.index().index(), name.to_owned()));
        let mut ready = true;
        let root = snapshot.tree.root();
        let path = |path: &str| {
            let proc_at = ["/proc/", ".proc/", "/verb/", ".verb/"]
                .iter()
                .filter_map(|p| path.find(p))
                .min();
            let (ty, proc) = match proc_at {
                Some(at) => (&path[..at], true),
                None => (path, false),
            };
            if ty.is_empty() && path.starts_with('.') {
                let name = path.rsplit('/').next().unwrap_or_default();
                let mut at = Some(t);
                while let Some(ty) = at {
                    if ty.get().procs.get(name).is_some_and(|p| {
                        p.value.iter().any(|v| v.location.file != FileId::BUILTINS)
                    }) {
                        return before(ty, name);
                    }
                    at = ty.parent_type();
                }
                return true;
            }
            match snapshot.tree.find(ty.trim_end_matches('/')) {
                Some(found) if proc => {
                    let name = path.rsplit('/').next().unwrap_or_default();
                    before(found, name)
                }
                Some(found) => self.types.contains(&found.index().index()),
                None => false,
            }
        };
        let call = |name: &str, global: bool| {
            let mut at = if global { Some(root) } else { Some(t) };
            while let Some(ty) = at {
                if let Some(p) = ty.get().procs.get(name) {
                    if p.value.iter().any(|v| v.location.file != FileId::BUILTINS) {
                        return before(ty, name);
                    }
                }
                at = if ty.is_root() {
                    None
                } else {
                    ty.parent_type().or(Some(root))
                };
            }
            true
        };
        terms(expression, &mut |seen| {
            let term = match seen {
                Seen::Term(term) => term,
                Seen::GlobalCall(name) => {
                    ready &= call(name, true);
                    return;
                }
                Seen::GlobalVar(name) => {
                    ready &= self.value_set(init, name, true, finishing);
                    return;
                }
                Seen::StaticFieldOf(Term::Ident(name))
                    if ["type", "src"].contains(&name.as_str()) =>
                {
                    ready &= self.types.contains(&t.index().index()) && !self.defaults_wait(t);
                    return;
                }
                Seen::StaticFieldOf(Term::Prefab(prefab)) => {
                    let found = snapshot.tree.find(&prefab.path.to_string());
                    ready &= found.is_none_or(|found| {
                        self.types.contains(&found.index().index()) && !self.defaults_wait(found)
                    });
                    return;
                }
                Seen::StaticFieldOf(Term::Ident(name)) => {
                    let declared = |ty: TypeRef| {
                        ty.get_var_declaration(name)
                            .map(|d| d.get().var_type.type_path.to_string())
                    };
                    let found = declared(t)
                        .or_else(|| declared(root))
                        .and_then(|path| {
                            snapshot
                                .tree
                                .find(&format!("/{}", path.trim_start_matches('/')))
                        })
                        .filter(|found| !found.is_root());
                    ready &= found.is_none_or(|found| {
                        self.types.contains(&found.index().index()) && !self.defaults_wait(found)
                    });
                    return;
                }
                Seen::StaticFieldOf(_) => return,
                Seen::MemberOf(name, proc, follow) => {
                    let fields = follow.iter().map_while(|f| match &f.elem {
                        Follow::Field(kind, field) => Some((*kind, field.as_str())),
                        _ => None,
                    });
                    ready &= self.chain_statics_set(snapshot, init, name, fields, finishing);
                    let path = match declared_type(snapshot, init, name) {
                        Some(path) => path,
                        None if name == "world" => "world".to_owned(),
                        None => String::new(),
                    };
                    let path = format!("/{}", path.trim_start_matches('/'));
                    let list = path == "/list" || path.starts_with("/list/");
                    if proc.is_some_and(|proc| LIST_PROCS.contains(&proc))
                        && (list || path == "/")
                        && snapshot.byond.defers_list_proc_initializers()
                    {
                        ready &= finishing;
                    } else if path != "/" && !list {
                        ready &= snapshot
                            .tree
                            .find(&path)
                            .is_none_or(|found| self.types.contains(&found.index().index()));
                    }
                    return;
                }
            };
            ready &= match term {
                Term::__TYPE__ => self.types.contains(&t.index().index()),
                Term::Ident(name) => self.value_set(init, name, false, finishing),
                Term::GlobalIdent(name) => self.value_set(init, name, true, finishing),
                Term::NewMiniExpr { expr, .. }
                    if expr.ident.as_str() == "__IMPLIED_TYPE__" && expr.fields.is_empty() =>
                {
                    self.declared_ready(snapshot, declared)
                }
                Term::NewMiniExpr { expr, .. } => {
                    self.value_set(init, &expr.ident, false, finishing)
                        && self.chain_statics_set(
                            snapshot,
                            init,
                            &expr.ident,
                            expr.fields.iter().map(|f| (f.kind, f.ident.as_str())),
                            finishing,
                        )
                }
                Term::Call(name, _) => call(name, false),
                Term::GlobalCall(name, _) => call(name, true),
                Term::Prefab(prefab) | Term::NewPrefab { prefab, .. } => {
                    let text = prefab.path.to_string();
                    let changed = !prefab.vars.is_empty()
                        && snapshot
                            .tree
                            .find(&text)
                            .is_some_and(|found| self.defaults_wait(found));
                    !changed
                        && (!(text.starts_with('/')
                            || text.starts_with(".proc/")
                            || text.starts_with(".verb/"))
                            || path(&text))
                }
                Term::NewImplicit { .. } => self.declared_ready(snapshot, declared),
                _ => true,
            };
        });
        ready
    }
}

fn literal(expression: &Expression) -> bool {
    match expression {
        Expression::Base { term, follow } => {
            follow.is_empty()
                && matches!(
                    term.elem,
                    Term::Null
                        | Term::Int(_)
                        | Term::Float(_)
                        | Term::String(_)
                        | Term::Resource(_)
                )
        }
        _ => false,
    }
}

fn declared_type(snapshot: &Snapshot, init: &Initializer, name: &str) -> Option<String> {
    let declared = |ty: TypeRef, name: &str| {
        ty.get_var_declaration(name)
            .map(|d| d.get().var_type.type_path.to_string())
    };
    init.visible
        .iter()
        .rev()
        .find(|(n, ..)| n == name)
        .map(|(.., ty)| ty.clone())
        .or_else(|| {
            let param = init.params.iter().find(|(param, _)| param == name);
            param.map(|(_, ty)| ty.clone())
        })
        .or_else(|| declared(init.ty, name))
        .or_else(|| declared(snapshot.tree.root(), name))
}

enum Seen<'e> {
    Term(&'e Term),
    GlobalCall(&'e str),
    GlobalVar(&'e str),
    StaticFieldOf(&'e Term),
    MemberOf(&'e str, Option<&'e str>, &'e [Spanned<Follow>]),
}

fn terms<'e>(expression: &'e Expression, each: &mut dyn FnMut(Seen<'e>)) {
    syntax::walk_expression(expression, &mut |node| match node {
        syntax::Node::Expression(Expression::Base { term, follow }) => {
            let (name, first) = match &term.elem {
                Term::Ident(name) => (Some(name.as_str()), follow.first().map(|f| &f.elem)),
                _ => (None, None),
            };
            match first {
                Some(Follow::Call(_, proc, _)) if name == Some("global") => {
                    each(Seen::GlobalCall(proc.as_str()))
                }
                Some(Follow::Field(_, field)) if name == Some("global") => {
                    each(Seen::GlobalVar(field.as_str()))
                }
                _ => {}
            }
            if follow
                .iter()
                .any(|f| matches!(f.elem, Follow::StaticField(_) | Follow::ProcReference(_)))
            {
                each(Seen::StaticFieldOf(&term.elem));
            }
            match (name, first) {
                (Some(name), Some(Follow::Field(..))) => each(Seen::MemberOf(name, None, follow)),
                (Some(name), Some(Follow::Call(_, proc, _))) => {
                    each(Seen::MemberOf(name, Some(proc.as_str()), follow))
                }
                _ => {}
            }
        }
        syntax::Node::Term(term) => each(Seen::Term(term)),
        _ => {}
    });
}

fn normal(path: &Path) -> String {
    let mut parts: Vec<&str> = vec![];
    let text = path.to_string_lossy().replace('\\', "/");
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/").to_ascii_lowercase()
}

#[allow(clippy::type_complexity)]
pub(super) fn static_initializers(
    code: &[Spanned<Statement>],
) -> Vec<(
    &str,
    Option<String>,
    Option<&Expression>,
    Vec<(String, u32, String)>,
)> {
    let mut found = vec![];
    static_statements(code, None, &mut found);
    let declared = super::locals::declared(code);
    let mut seen: Vec<&str> = vec![];
    found
        .into_iter()
        .map(|(_, var)| {
            let name = var.name;
            let nth = seen.iter().filter(|had| **had == name).count() as u32;
            seen.push(name);
            let declared_type = var.var_type.type_path.to_string();
            let made = var
                .value
                .and_then(|value| super::constructed_type(&declared_type, value))
                .map(str::to_owned);
            let visible = super::visible_statics(&declared, name, nth);
            let bound = bound_statics(var.value, &visible)
                .into_iter()
                .map(|(name, nth, ty)| (name.to_owned(), nth, ty.to_owned()))
                .collect();
            (name, made, var.value, bound)
        })
        .collect()
}

pub(super) struct StaticStatement<'a> {
    name: &'a str,
    var_type: Cow<'a, VarType>,
    value: Option<&'a Expression>,
}

impl<'a> From<&'a VarStatement> for StaticStatement<'a> {
    fn from(var: &'a VarStatement) -> Self {
        StaticStatement {
            name: var.name.as_str(),
            var_type: Cow::Borrowed(&var.var_type),
            value: var.value.as_ref(),
        }
    }
}

pub(super) fn static_statements<'a>(
    block: &'a [Spanned<Statement>],
    at: Option<Location>,
    out: &mut Vec<(Location, StaticStatement<'a>)>,
) {
    for statement in block {
        one_statement(&statement.elem, at.unwrap_or(statement.location), out);
    }
}

fn one_statement<'a>(
    statement: &'a Statement,
    location: Location,
    out: &mut Vec<(Location, StaticStatement<'a>)>,
) {
    let is_static = |var_type: &VarType| var_type.flags.is_static() || var_type.flags.is_const();
    match statement {
        Statement::Var(var) if is_static(&var.var_type) => out.push((location, (&**var).into())),
        Statement::Vars(vars) => out.extend(
            vars.iter()
                .filter(|v| is_static(&v.var_type))
                .map(|v| (location, v.into())),
        ),
        Statement::While { block, .. }
        | Statement::DoWhile { block, .. }
        | Statement::ForInfinite { block }
        | Statement::Spawn { block, .. }
        | Statement::Label { block, .. } => static_statements(block, None, out),
        Statement::If { arms, else_arm } => {
            for (_, block) in arms {
                static_statements(block, None, out);
            }
            if let Some(block) = else_arm {
                static_statements(block, None, out);
            }
        }
        Statement::ForLoop {
            init, inc, block, ..
        } => {
            if let Some(init) = init {
                one_statement(init, location, out);
            }
            static_statements(block, None, out);
            if let Some(inc) = inc {
                one_statement(inc, location, out);
            }
        }
        Statement::ForList(each) => static_statements(&each.block, None, out),
        Statement::ForKeyValue(each) => static_statements(&each.block, None, out),
        Statement::ForRange(each) => static_statements(&each.block, None, out),
        Statement::Switch { cases, default, .. } => {
            for (_, block) in cases.iter() {
                static_statements(block, None, out);
            }
            if let Some(block) = default {
                static_statements(block, None, out);
            }
        }
        Statement::TryCatch {
            try_block,
            catch_params,
            catch_block,
        } => {
            static_statements(try_block, None, out);
            for var in syntax::catch_declarations(catch_params) {
                if is_static(&var.var_type) {
                    out.push((
                        location,
                        StaticStatement {
                            name: var.name.as_str(),
                            var_type: Cow::Borrowed(&var.var_type),
                            value: None,
                        },
                    ));
                }
            }
            static_statements(catch_block, None, out);
        }
        _ => {}
    }
}

#[allow(clippy::type_complexity)]
fn build<'a, 'b>(
    new: &'a Snapshot,
    runs: impl Iterator<Item = (&'b Initializer<'a>, Option<&'a Expression>)>,
) -> Result<(Vec<Node>, Vec<String>), String>
where
    'a: 'b,
{
    let mut nodes = vec![];
    let mut locals: Vec<String> = vec![];
    let mut file = None;
    for (n, (init, expression)) in runs.enumerate() {
        let shown = match &init.scope {
            StaticScope::Global => format!("(global): {}", init.name),
            StaticScope::Type(path) => format!("{}: {}", path, init.name),
            StaticScope::Proc { path, nth } => format!("{}#{}: {}", path, nth, init.name),
        };
        let null;
        let expression = match expression {
            Some(expression) => expression,
            None => {
                null = Expression::Base {
                    term: Box::new(Spanned::new(init.location, Term::Null)),
                    follow: Box::new([]),
                };
                &null
            }
        };
        let location = value_location(expression, init.location);
        let code = match new.compile_value(
            init.ty,
            expression,
            &init.declared,
            location,
            init.proc_path.as_deref(),
            &init.visible,
            &init.later,
        ) {
            Ok(code) => code,
            Err(e) => {
                return Err(format!("{shown}: failed to compile initializer: {e}"));
            }
        };
        let mut value: Vec<Node> = code
            .nodes
            .into_iter()
            .filter(|node| {
                !matches!(
                    node,
                    Node::Instruction(Instruction::DbgFile(_) | Instruction::DbgLine(_), _)
                )
            })
            .collect();
        if !matches!(
            value[..],
            [
                ..,
                Node::Instruction(Instruction::Ret, _),
                Node::Instruction(Instruction::End, _)
            ]
        ) {
            return Err(format!("{shown}: failed to compile initializer"));
        }
        value.truncate(value.len() - 2);
        let own = |label: &mut Label| {
            if let Label::Named(name) = label {
                *name = format!("{name}_{n}");
            }
        };
        for node in &mut value {
            match node {
                Node::Label(label) => own(label),
                Node::Instruction(ins, _) => {
                    crate::compiler::labels_mut(ins).into_iter().for_each(own)
                }
                Node::Comment(_) => {}
            }
        }
        let places = [location, init.location];
        let place = places
            .iter()
            .copied()
            .find(|at| at.file != FileId::UNKNOWN && at.file != FileId::BUILTINS);
        if let Some(place) = place {
            if file != Some(place.file) {
                file = Some(place.file);
                nodes.push(Node::Instruction(
                    Instruction::DbgFile(DMString(new.debug_file_name(place.file).into_bytes())),
                    (),
                ));
            }
            nodes.push(Node::Instruction(Instruction::DbgLine(place.line), ()));
        }
        nodes.extend(value);
        nodes.push(Node::Instruction(
            Instruction::SetVar(Variable::Global(GlobalVar::named(
                init.name.as_bytes(),
                Some(init.scope.clone()),
            ))),
            (),
        ));
        if code.locals.len() > locals.len() {
            locals = code.locals;
        }
    }
    nodes.push(Node::Instruction(Instruction::End, ()));
    Ok((nodes, locals))
}

pub(super) fn compare(
    old: &Snapshot,
    new: &Snapshot,
    r: &Retargeted,
    changes: &mut super::Changes,
) {
    let defaults: HashSet<&str> = changes
        .defaults_changed
        .iter()
        .map(String::as_str)
        .collect();
    let colon_names: HashSet<&str> = changes.colon_names.iter().map(String::as_str).collect();
    let retyped: HashSet<&str> = changes.retyped.iter().map(String::as_str).collect();
    let statics = !changes.consts.is_empty()
        || !defaults.is_empty()
            && new.statics_read(|node| {
                matches!(node, syntax::Node::Follow(Follow::StaticField(name))
                    if defaults.contains(name.as_str()))
            })
        || !colon_names.is_empty()
            && new.statics_read(|node| {
                matches!(node, syntax::Node::Expression(Expression::Base { term, follow })
                    if super::colon_names_of(&term.elem, follow).any(|(name, _)| colon_names.contains(name)))
            })
        || !retyped.is_empty()
            && new.statics_read(
                |node| matches!(node, syntax::Node::Name(name) if retyped.contains(name)),
            )
        || changes
            .plan
            .reloads
            .iter()
            .map(|r| &r.proc)
            .chain(changes.plan.new_procs.iter().map(|p| &p.code.proc))
            .chain(changes.plan.removed_procs.iter().map(|r| &r.proc))
            .any(|key| old.has_statics(key) || new.has_statics(key));
    if !statics
        && differences(
            (old, &old.initializers(false, false)),
            (new, &new.initializers(false, false)),
            r,
        )
        .is_none()
    {
        return;
    }
    let (mut before, after) = (old.initializers(true, false), new.initializers(true, false));
    renumber_old_statics(old, new, r, &mut before);
    let Some(table) = differences((old, &before), (new, &after), r) else {
        return;
    };
    let deferred = changed((old, &before), (new, &after), r);
    let table_vars = table.len();
    let without = |why: String| {
        Diagnostic::warning(
            Id::GlobalInitKept,
            format!("{why}: reboot will use the build's global and static initializers"),
        )
        .about("(global init)")
    };

    let owners = owners(
        table
            .iter()
            .map(|(init, _)| *init)
            .chain(after.iter().filter(|i| i.constant.is_none())),
        |key| r.old_key(key),
    );
    let runs = table.into_iter().chain(
        after
            .iter()
            .filter(|i| i.constant.is_none())
            .map(|i| (i, i.expression)),
    );
    let (nodes, locals) = match build(new, runs) {
        Ok(code) => code,
        Err(why) => {
            changes.warnings.push(without(why));
            changes
                .deferred
                .extend(deferred.into_iter().map(|d| d.until(super::Until::Rebuild)));
            return;
        }
    };
    changes.deferred.extend(deferred);
    changes.global_init = Some(GlobalInit {
        code: ProcReload {
            proc: super::ProcKey {
                path: "(global init)".to_owned(),
                override_id: 0,
            },
            nodes,
            locals,
            params: vec![],
            settings: None,
            statics: vec![],
            warnings: vec![],
        },
        table: table_vars,
        owners,
    });
}

impl GlobalInit {
    pub fn without(&self, mut leave: impl FnMut(&GlobalVar) -> bool) -> GlobalInit {
        let mut out = self.clone();
        out.code.nodes = vec![];
        out.table = 0;
        out.owners = vec![];
        let (mut span, mut sets) = (vec![], 0);
        for node in &self.code.nodes {
            span.push(node.clone());
            if let Node::Instruction(Instruction::SetVar(Variable::Global(var)), _) = node {
                if leave(var) {
                    span.retain(|n| matches!(n, Node::Instruction(Instruction::DbgFile(_), _)));
                } else {
                    out.table += usize::from(sets < self.table);
                    if !self.owners.is_empty() {
                        out.owners.push(self.owners.get(sets).cloned().flatten());
                    }
                }
                out.code.nodes.append(&mut span);
                sets += 1;
            }
        }
        out.code.nodes.append(&mut span);
        out
    }
}
