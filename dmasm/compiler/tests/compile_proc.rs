use dmasm_bytecode::{Instruction, Node, Variable};
use dmasm_compiler::compiler::{compile_proc, ProcSource};

fn compile(code: &str, ty: &str, name: &str) -> String {
    compile_on(code, ty, name, dmasm_compiler::ByondVersion::LATEST)
}

fn compile_on(code: &str, ty: &str, name: &str, byond: dmasm_compiler::ByondVersion) -> String {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = if ty.is_empty() {
        tree.root()
    } else {
        tree.find(ty).expect("type")
    };
    let value = ty
        .get()
        .procs
        .get(name)
        .expect("proc")
        .value
        .last()
        .expect("proc value");
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty,
        name,
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    let compiled = compile_proc(&source).expect("compiles");
    dmasm_bytecode::format(&compiled.nodes)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[track_caller]
fn assert_has(code: &str, lines: &[&str]) {
    let want = lines.join("\n");
    assert!(code.contains(&want), "expected\n{}\nin\n{}", want, code);
}

#[test]
fn findlasttext_defaults() {
    let code = compile("/proc/f(a)\n\treturn findlasttext(a, \"/\")\n", "", "f");
    assert_has(
        &code,
        &["PushVal \"/\"", "PushInt 0", "PushInt 1", "FindLastText"],
    );
}

#[test]
fn empty_argument_is_pushed_null() {
    let code = compile("/proc/g(x, y, z)\n/proc/f(a, b)\n\tg(a, , b)\n", "", "f");
    assert_has(&code, &["GetVar arg(0)", "PushVal null", "GetVar arg(1)"]);
}

#[test]
fn const_alone_is_its_global_but_folds_in_expressions() {
    let src = "var/const/RC = 20\n/proc/f()\n\tworld << RC\n\tworld << RC + 1\n\tworld << NORTH\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["GetVar world", "GetVar global(\"RC\")", "Output"]);
    assert_has(&code, &["GetVar world", "PushInt 21", "Output"]);
    assert_has(&code, &["GetVar world", "PushInt 1", "Output"]);
}

#[test]
fn colon_reads_the_last_type_that_declares_its_var() {
    let src = "/datum/q\n/datum/p/a\n\tvar/const/LIMIT = 5\n/datum/p/b\n\tvar/const/LIMIT = 9\n/datum/p/b/c\n\
               /datum/q\n\tvar/const/LIMIT = 20\n\tvar/static/S = 4\n\
               /proc/f(x, datum/q/y, list/z)\n\treturn list(x:LIMIT + 1, y:LIMIT + 1, z:LIMIT + 1, x:LIMIT, -y:LIMIT, x:S, x?:S)\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &[
            "PushInt 10",
            "PushInt 21",
            "PushInt 10",
            "GetVar global(\"LIMIT\")",
            "PushVal -20",
            "GetVar global(\"S\")",
        ],
    );
    assert_eq!(code.matches("GetVar global(\"S\")").count(), 2, "{}", code);
}

#[test]
fn colon_chain_reads_the_type_of_each_var_it_goes_through() {
    let src = "/datum/config\n\tvar/const/LIMIT = 5\n/datum/holder\n\tvar/datum/config/config\n\
               /datum/other\n\tvar/const/LIMIT = 9\n\
               /proc/f(x)\n\treturn list(x:config:LIMIT + 1, x:config.LIMIT + 2)\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["PushInt 6", "PushInt 7", "NewList 2"]);
}

#[test]
fn a_safe_chain_finds_a_var_after_an_index_as_untyped_colon_finds_it() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/static/S = 1\n\tvar/datum/a/link\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/static/S = 2\n\tvar/datum/b/link\n\
                 /datum/holder\n\tvar/list/datum/a/items\n\tvar/list/plain\n";
    for (body, read) in [
        ("return holder?.items[1].LIMIT", "GetVar global(\"LIMIT\")"),
        ("return holder?.plain[1].LIMIT", "GetVar global(\"LIMIT\")"),
        ("return holder?.items[1]:LIMIT", "GetVar global(\"LIMIT\")"),
        ("return holder.items?[1].LIMIT", "GetVar global(\"LIMIT\")"),
        (
            "return holder?.plain[1].link.LIMIT",
            "GetVar global(\"LIMIT\")",
        ),
        ("return holder?.items[1]?.LIMIT", "GetVar global(\"LIMIT\")"),
        ("return holder.items[1]?.LIMIT", "GetVar global(\"LIMIT\")"),
        (
            "return holder?.items[1].link?.LIMIT",
            "GetVar global(\"LIMIT\")",
        ),
        ("return holder?.items[1].S", "GetVar global(\"S\")"),
        ("holder?.items[1].S = 3", "SetVar global(\"S\")"),
        ("holder?.items[1].S++", "Inc global(\"S\")"),
        ("holder.items[1]?.S = 3", "SetVar global(\"S\")"),
    ] {
        let src = format!("{types}/proc/f(datum/holder/holder)\n\t{body}\n");
        let ctx = dreammaker::Context::default();
        let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src);
        let mut parser = dreammaker::Parser::new(&ctx, pp);
        parser.enable_procs();
        let tree = parser.parse_object_tree();
        let value = tree
            .root()
            .get()
            .procs
            .get("f")
            .unwrap()
            .value
            .last()
            .unwrap();
        let source = ProcSource {
            tree: &tree,
            order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
            ty: tree.root(),
            name: "f",
            value,
            file: "test.dm",
            debug_info: false,
            index: None,
            byond: dmasm_compiler::ByondVersion::LATEST,
            file_names: None,
        };
        let nodes = compile_proc(&source).expect("compiles").nodes;
        let code = dmasm_bytecode::format(&nodes);
        let lines: Vec<&str> = code.lines().map(str::trim).collect();
        assert!(
            lines.contains(&"ListGet") && lines.contains(&read),
            "{}: no ListGet and {} in {:?}",
            body,
            read,
            lines
        );
        let scopes: Vec<String> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Instruction(
                    Instruction::GetVar(Variable::Global(g))
                    | Instruction::SetVar(Variable::Global(g))
                    | Instruction::Inc(Variable::Global(g)),
                    _,
                ) => Some(format!("{:?}", g.scope)),
                _ => None,
            })
            .collect();
        assert_eq!(
            scopes,
            ["Some(Type(\"/datum/b\"))"],
            "{}: {:?}",
            body,
            lines
        );
    }
}

#[test]
fn a_var_after_a_call_is_found_by_the_procs_return_type() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/static/S = 1\n\tvar/datum/a/link\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/static/S = 2\n\tvar/datum/b/link\n\
                 /datum/factory/proc/make()\n\treturn new /datum/a\n\
                 /datum/factory/proc/typed() as /datum/a\n\treturn new /datum/a\n\
                 /proc/gmake()\n\treturn new /datum/a\n\
                 /proc/gtyped() as /datum/a\n\treturn new /datum/a\n";
    for (body, scope) in [
        ("return factory.make().LIMIT", "/datum/b"),
        ("return factory.make():LIMIT", "/datum/b"),
        ("return factory.typed().LIMIT", "/datum/a"),
        ("return factory.typed():LIMIT", "/datum/b"),
        ("return factory.typed().link.LIMIT", "/datum/a"),
        ("return factory.make().link.LIMIT", "/datum/b"),
        ("return factory.make().S", "/datum/b"),
        ("return factory?.make().LIMIT", "/datum/b"),
        ("return factory?.typed().LIMIT", "/datum/a"),
        ("return factory.typed()?.LIMIT", "/datum/a"),
        ("return factory.make()?.LIMIT", "/datum/b"),
        ("return gmake().LIMIT", "/datum/b"),
        ("return gtyped().LIMIT", "/datum/a"),
    ] {
        let src = format!("{types}/proc/f(datum/factory/factory)\n\t{body}\n");
        let ctx = dreammaker::Context::default();
        let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src);
        let mut parser = dreammaker::Parser::new(&ctx, pp);
        parser.enable_procs();
        let tree = parser.parse_object_tree();
        let value = tree
            .root()
            .get()
            .procs
            .get("f")
            .unwrap()
            .value
            .last()
            .unwrap();
        let source = ProcSource {
            tree: &tree,
            order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
            ty: tree.root(),
            name: "f",
            value,
            file: "test.dm",
            debug_info: false,
            index: None,
            byond: dmasm_compiler::ByondVersion::LATEST,
            file_names: None,
        };
        let nodes = compile_proc(&source).expect("compiles").nodes;
        let scopes: Vec<String> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Instruction(Instruction::GetVar(Variable::Global(g)), _) => {
                    Some(format!("{:?}", g.scope))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            scopes,
            [format!("Some(Type(\"{}\"))", scope)],
            "{}: {}",
            body,
            dmasm_bytecode::format(&nodes)
        );
    }
}

fn global_scopes(src: &str) -> Vec<String> {
    global_scopes_in(src, "")
}

fn global_scopes_in(src: &str, ty: &str) -> Vec<String> {
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = match ty {
        "" => tree.root(),
        path => tree.find(path).expect("type"),
    };
    let value = ty.get().procs.get("f").unwrap().value.last().unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty,
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: None,
    };
    let nodes = compile_proc(&source).expect("compiles").nodes;
    let mut scopes = vec![];
    for node in &nodes {
        let Node::Instruction(ins, _) = node else {
            continue;
        };
        let mut vars = ins.variables();
        while let Some(var) = vars.pop() {
            match var {
                Variable::Global(g) => {
                    let scope = format!("{:?}", g.scope);
                    if !scopes.contains(&scope) {
                        scopes.push(scope);
                    }
                }
                Variable::SetCache(holder, field) => vars.extend([&**field, &**holder]),
                _ => {}
            }
        }
    }
    scopes
}

#[test]
fn a_safe_write_after_a_call_finds_its_static_as_a_read_does() {
    let types = "/datum/a\n\tvar/static/S = 1\n/datum/b\n\tvar/static/S = 2\n\
                 /datum/factory/proc/make()\n\treturn new /datum/a\n\
                 /datum/factory/proc/typed() as /datum/a\n\treturn new /datum/a\n\
                 /proc/gmake()\n\treturn new /datum/a\n\
                 /proc/gtyped() as /datum/a\n\treturn new /datum/a\n";
    for (body, scope) in [
        ("factory.make()?.S = 3", "/datum/b"),
        ("factory.typed()?.S = 3", "/datum/a"),
        ("gmake()?.S = 3", "/datum/b"),
        ("gtyped()?.S = 3", "/datum/a"),
        ("factory?.make().S = 3", "/datum/b"),
        ("factory?.typed().S = 3", "/datum/a"),
        ("factory.make()?.S += 3", "/datum/b"),
        ("factory.typed()?.S++", "/datum/a"),
        ("factory.make()?.S--", "/datum/b"),
        ("factory.make()?.S ||= 3", "/datum/b"),
        ("return (factory.typed()?.S = 4)", "/datum/a"),
        ("return factory.make()?.S++", "/datum/b"),
    ] {
        let src = format!("{types}/proc/f(datum/factory/factory)\n\t{body}\n");
        assert_eq!(
            global_scopes(&src),
            [format!("Some(Type(\"{}\"))", scope)],
            "{}",
            body
        );
    }
}

#[test]
fn a_global_call_calls_the_global_proc_and_reads_by_its_return_type() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/static/S = 1\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/static/S = 2\n\
                 /proc/make() as /datum/a\n\treturn new /datum/a\n\
                 /datum/thing/proc/make() as /datum/b\n\treturn new /datum/b\n";
    for (body, call) in [
        ("return ::make()", "CallGlob 0 /proc/make"),
        ("return ::make(1, 2)", "CallGlob 2 /proc/make"),
        (
            "return ::make(arglist(list(1)))",
            "CallGlobalArgList /proc/make",
        ),
        ("return ::make(a = 1)", "CallGlobalArgList /proc/make"),
        ("return ::make().LIMIT", "CallGlob 0 /proc/make"),
    ] {
        let code = compile(
            &format!("{types}/datum/thing/proc/f()\n\t{body}\n"),
            "/datum/thing",
            "f",
        );
        assert_has(&code, &[call]);
        assert!(!code.contains("dynamic_proc"), "{}: {}", body, code);
    }
    for (ty, body) in [
        ("/datum/thing", "return ::make().LIMIT"),
        ("/datum/thing", "return ::make().S"),
        ("/datum/thing", "return ::make()?.LIMIT"),
        ("/datum/thing", "::make()?.S = 3"),
        ("", "return ::make().LIMIT"),
    ] {
        let src = match ty {
            "" => format!("{types}/proc/f()\n\t{body}\n"),
            ty => format!("{types}{ty}/proc/f()\n\t{body}\n"),
        };
        assert_eq!(
            global_scopes_in(&src, ty),
            ["Some(Type(\"/datum/a\"))"],
            "{}",
            body
        );
    }
}

#[test]
fn a_safe_chain_finds_each_calls_proc_and_value_by_the_type_before_it() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/static/S = 1\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/static/S = 2\n\
                 /datum/decoy/proc/make() as /datum/b\n\treturn new /datum/b\n\
                 /datum/decoy/proc/named()\n\treturn new /datum/b\n\
                 /datum/decoy/verb/shown()\n\treturn new /datum/b\n\
                 /datum/builder/proc/make() as /datum/a\n\treturn new /datum/b\n\
                 /datum/builder/proc/named()\n\tset name = \"build it\"\n\treturn new /datum/b\n\
                 /datum/builder/proc/me() as /datum/builder\n\treturn src\n\
                 /datum/builder/proc/shown()\n\treturn new /datum/b\n\
                 /datum/factory/proc/builder() as /datum/builder\n\treturn new /datum/builder\n";
    for body in [
        "return factory?.builder().make().LIMIT",
        "return factory?.builder().make().S",
        "return factory?.builder().make()?.LIMIT",
        "return factory?.builder().me().make().LIMIT",
        "return factory?.builder():make().LIMIT",
        "return factory?.builder().make().LIMIT + 1",
    ] {
        let src = format!("{types}/proc/f(datum/factory/factory)\n\t{body}\n");
        assert_eq!(
            global_scopes(&src),
            ["Some(Type(\"/datum/a\"))"],
            "{}",
            body
        );
    }
    for (body, call) in [
        (
            "return factory?.builder().named()",
            "Call dynamic_proc(\"build it\") 0",
        ),
        (
            "return factory?.builder().me().named()",
            "Call dynamic_proc(\"build it\") 0",
        ),
        (
            "return factory?.builder().shown()",
            "Call dynamic_proc(\"shown\") 0",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/factory/factory)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &[call]);
    }
}

#[test]
fn a_safe_write_finds_the_statics_it_goes_through_as_a_read_does() {
    let types = "/datum/counter\n\tvar/count = 0\n\tvar/datum/counter/next\n\
                 \tvar/static/datum/counter/INNER\n\
                 /datum/a\n\tvar/static/datum/counter/SHARED = new\n\
                 \tvar/datum/counter/plain\n\tvar/static/S = 1\n\
                 /datum/b\n\tvar/static/datum/counter/SHARED = new\n\
                 \tvar/datum/counter/plain\n\tvar/static/S = 2\n\
                 /datum/holder\n\tvar/datum/a/a\n\
                 /proc/make()\n\treturn new /datum/a\n\
                 /proc/typed() as /datum/a\n\treturn new /datum/b\n";
    for (body, scopes) in [
        ("make()?.SHARED.count += 1", &["/datum/b"][..]),
        ("typed()?.SHARED.count += 1", &["/datum/a"]),
        ("make()?.SHARED.count = 1", &["/datum/b"]),
        ("make()?.SHARED?.count = 1", &["/datum/b"]),
        ("make()?.SHARED?.count += 1", &["/datum/b"]),
        ("make()?.SHARED.next.count++", &["/datum/b"]),
        ("make()?.SHARED.count ||= 2", &["/datum/b"]),
        ("return (make()?.SHARED.count ||= 2)", &["/datum/b"]),
        ("return (typed()?.S ||= 2)", &["/datum/a"]),
        ("x?.SHARED.count += 1", &["/datum/a"]),
        ("x?.SHARED.count++", &["/datum/a"]),
        ("return x?.SHARED.count++", &["/datum/a"]),
        ("return (x?.SHARED.count += 1)", &["/datum/a"]),
        ("x?.SHARED.next?.count = 3", &["/datum/a"]),
        ("h?.a.SHARED.count += 1", &["/datum/a"]),
        ("h?.a?.SHARED.count = 1", &["/datum/a"]),
        ("x?.plain.INNER.count = 3", &["/datum/counter"]),
        ("x?.SHARED.INNER.count = 3", &["/datum/a", "/datum/counter"]),
        ("y?:SHARED.count = 3", &["/datum/b"]),
    ] {
        let src = format!("{types}/proc/f(datum/a/x, datum/holder/h, y)\n\t{body}\n");
        let want: Vec<String> = scopes
            .iter()
            .map(|s| format!("Some(Type(\"{s}\"))"))
            .collect();
        assert_eq!(global_scopes(&src), want, "{}", body);
    }
}

#[test]
fn a_safe_colon_call_finds_its_proc_and_value_as_a_colon_call_does() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/static/S = 1\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/static/S = 2\n\
                 /datum/base\n\
                 /datum/base/sub/proc/make() as /datum/a\n\treturn new /datum/a\n\
                 /datum/base/sub/proc/plain()\n\treturn new /datum/a\n\
                 /datum/base/sub/proc/named()\n\tset name = \"build\"\n\treturn new /datum/a\n\
                 /datum/base/sub/verb/vmake()\n\treturn new /datum/a\n";
    for (body, scope) in [
        ("return base?:make().LIMIT", "/datum/a"),
        ("return base?:plain().LIMIT", "/datum/b"),
        ("return base?:make().S", "/datum/a"),
        ("return base?:make()?.LIMIT", "/datum/a"),
        ("base?:make().S = 3", "/datum/a"),
    ] {
        let src = format!("{types}/proc/f(datum/base/base)\n\t{body}\n");
        assert_eq!(
            global_scopes(&src),
            [format!("Some(Type(\"{}\"))", scope)],
            "{}",
            body
        );
    }
    for (body, call) in [
        ("return base?:named()", "Call dynamic_proc(\"build\") 0"),
        (
            "return base?:vmake().LIMIT",
            "Call dynamic_verb(\"vmake\") 0",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/base/base)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &[call]);
    }
}

#[test]
fn a_safe_colon_call_on_an_untyped_value_finds_its_proc_as_a_colon_call_does() {
    let types = "/mob/verb/show()\n\tset name = \"Display\"\n\
                 /datum/thing/proc/show_proc()\n\tset name = \"Show It\"\n\
                 /mob/verb/plain_verb()\n";
    for (body, call) in [
        ("target?:show()", "Call dynamic_verb(\"Display\") 0"),
        (
            "target:show()",
            "CallStatement cache = arg(0); dynamic_verb(\"Display\") 0",
        ),
        ("target?:show_proc()", "Call dynamic_proc(\"Show It\") 0"),
        (
            "return target?:show_proc()",
            "Call dynamic_proc(\"Show It\") 0",
        ),
        (
            "target?:plain_verb()",
            "Call dynamic_verb(\"plain verb\") 0",
        ),
        ("target?:show().x = 1", "Call dynamic_verb(\"Display\") 0"),
    ] {
        let code = compile(&format!("{types}/proc/f(target)\n\t{body}\n"), "", "f");
        assert_has(&code, &[call]);
    }
}

#[test]
fn a_colon_call_finds_its_proc_as_the_last_type_made_declares_it() {
    let types = "/datum/t1\n\tvar/const/LIMIT = 1\n\tvar/x\n\
                 /datum/t2\n\tvar/LIMIT = 2\n\tvar/x\n\
                 /datum/zz\n/datum/aa\n\
                 /datum/zz/proc/make() as /datum/t1\n\tset name = \"zz\"\n\
                 /datum/aa/proc/make() as /datum/t2\n\tset name = \"aa\"\n\
                 /datum/holder/proc/act()\n\tset name = \"holder act\"\n\
                 /mob/verb/act()\n\tset name = \"mob act\"\n\
                 /datum/base\n/datum/base/s2\n/datum/base/s1\n\
                 /datum/base/s1/proc/build()\n\tset name = \"s1\"\n\
                 /datum/base/s2/proc/build()\n\tset name = \"s2\"\n\
                 /datum/other/proc/build()\n\tset name = \"other\"\n\
                 /datum/base/proc/own()\n\tset name = \"base own\"\n\
                 /datum/other/proc/own()\n\tset name = \"other own\"\n";
    for (body, call) in [
        ("return x:make()", "dynamic_proc(\"aa\") 0"),
        ("return x?:make()", "dynamic_proc(\"aa\") 0"),
        ("return items[1].make()", "dynamic_proc(\"aa\") 0"),
        ("return x:act()", "dynamic_verb(\"mob act\") 0"),
        ("return base:build()", "dynamic_proc(\"s1\") 0"),
        ("return base?:build()", "dynamic_proc(\"other\") 0"),
        ("return base:own()", "dynamic_proc(\"base own\") 0"),
        ("return base?:own()", "dynamic_proc(\"other own\") 0"),
        ("return items:make()", "dynamic_proc(\"aa\") 0"),
        ("base?:own().x = 1", "dynamic_proc(\"other own\") 0"),
        ("x:make()?:own().x = 1", "dynamic_proc(\"other own\") 0"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(x, datum/base/base, list/items)\n\t{body}\n"),
            "",
            "f",
        );
        assert!(
            code.contains(call),
            "{}: expected {} in\n{}",
            body,
            call,
            code
        );
    }
    for body in ["return x:make().LIMIT", "return x?:make()?.LIMIT"] {
        let code = compile(&format!("{types}/proc/f(x)\n\t{body}\n"), "", "f");
        assert!(
            code.contains("cache[\"LIMIT\"]"),
            "{}: expected /datum/t2's LIMIT, a field, in\n{}",
            body,
            code
        );
    }
}

#[test]
fn a_safe_colon_field_finds_its_var_as_on_an_untyped_value() {
    let types = "/datum/base\n\tvar/LIMIT = 1\n\
                 /datum/later\n\tvar/static/LIMIT = 2\n\
                 /datum/base/sub\n";
    for (body, var) in [
        ("return base?:LIMIT", "GetVar global(\"LIMIT\""),
        ("base?:LIMIT = 5", "SetVar global(\"LIMIT\""),
        ("base?:LIMIT += 1", "global(\"LIMIT\""),
        ("return base:LIMIT", "cache[\"LIMIT\"]"),
        ("return base?.LIMIT", "GetVar cache[\"LIMIT\"]"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/base/sub/base)\n\t{body}\n"),
            "",
            "f",
        );
        assert!(
            code.contains(var),
            "{}: expected {} in\n{}",
            body,
            var,
            code
        );
    }
}

#[test]
fn a_call_after_a_safe_index_keeps_the_indexed_item_as_its_receiver() {
    let types = "/datum/item/proc/refresh(a)\n\treturn a\n";
    for (body, call) in [
        (
            "return items?[1]:refresh()",
            "Call dynamic_proc(\"refresh\") 0",
        ),
        (
            "items?[1]:refresh(x)",
            "GetVar arg(1)\nPopCache\nCall dynamic_proc(\"refresh\") 1",
        ),
        (
            "return items?[1].refresh(items.len)",
            "PopCache\nCall dynamic_proc(\"refresh\") 1",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/f(list/items, x)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &["ListGet", "SetVar cache", "PushCache"]);
        assert_has(&code, &[call, "PopCache"]);
    }
    let types = "/datum/item\n\tvar/datum/item/owner\n/datum/item/proc/refresh(a)\n\treturn a\n";
    for (body, args) in [
        ("return items?[1]:owner:refresh()", ""),
        ("return items?[1].owner.refresh()", ""),
        ("items?[1]:owner:refresh(x)", "GetVar arg(1)\n"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(list/items, x)\n\t{body}\n"),
            "",
            "f",
        );
        let count = if args.is_empty() { 0 } else { 1 };
        assert_has(
            &code,
            &[&format!(
                "ListGet\nSetVar cache\nPushCache\n{args}PopCache\n\
                 Call cache = cache[\"owner\"]; dynamic_proc(\"refresh\") {count}\nPopCache"
            )],
        );
    }
}

#[test]
fn every_implicit_cast_in_a_value_takes_the_destinations_type() {
    let types = "/datum/item\n/datum/other\n/datum/thing\n\tvar/datum/item/owner\n\
                 \tvar/datum/other/o\n/proc/g(x, y)\n\treturn x\n";
    for (body, casts) in [
        ("var/datum/item/r = flag ? astype(a) : astype(b)", 2),
        ("var/datum/item/r = astype(a) ? astype(b) : astype(a)", 3),
        ("var/datum/item/r\n\tr = flag ? astype(a) : astype(b)", 2),
        ("b.owner = flag ? astype(a) : astype(b)", 2),
        ("var/datum/item/r = astype(a) + astype(b)", 2),
        ("var/datum/item/r = g(astype(a), astype(b))", 2),
        ("var/datum/item/r = astype(astype(a))", 2),
        ("var/datum/item/r = new(astype(a))", 1),
        ("var/datum/item/r = (astype(a) || astype(b)) + astype(b)", 3),
        ("var/datum/item/r\n\tr ||= flag ? astype(a) : astype(b)", 2),
        ("var/datum/item/r = (b.o = astype(b)) + astype(a)", 1),
        ("var/datum/item/r = (b.o ||= astype(b)) + astype(a)", 1),
        ("var/datum/item/r = (b?.o = astype(b)) + astype(a)", 1),
        ("var/datum/item/r = (b?.o ||= astype(b)) + astype(a)", 1),
    ] {
        let code = compile(
            &format!("{types}/proc/f(flag, datum/other/a, datum/thing/b)\n\t{body}\n"),
            "",
            "f",
        );
        assert_eq!(
            code.matches("PushVal /datum/item\nAsType").count(),
            casts,
            "{body}\n{code}"
        );
    }
    let code = compile(
        &format!("{types}/proc/f(flag)\n\tvar/datum/item/r = flag ? locate() : locate()\n"),
        "",
        "f",
    );
    assert_eq!(
        code.matches("PushVal /datum/item\nLocateRef").count(),
        2,
        "{code}"
    );
    let code = compile(
        &format!("{types}/proc/f(datum/thing/b)\n\tvar/datum/item/r = (b.o = astype(b)) + 1\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushVal /datum/other", "AsType"]);
    let code = compile(
        &format!("{types}/proc/f(datum/other/a)\n\tvar/datum/item/r = 1\n\treturn astype(a)\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushVal /datum/other", "AsType"]);
}

#[test]
fn an_implicit_value_for_a_destination_without_a_type_is_refused() {
    let types = "/datum/item\n/datum/other\n/datum/thing\n\tvar/u\n\tvar/datum/other/o\n\
                 \tvar/list/l\nvar/gu\n/proc/f(x)\n\treturn x\n/proc/mk()\n\treturn 1\n";
    for (body, place) in [
        ("var/x = astype(a)", "x"),
        ("var/x\n\tx = astype(a)", "x"),
        ("q.u = astype(a)", "q.u"),
        ("var/x = new", "x"),
        ("var/x = locate()", "x"),
        ("var/x = f(astype(a))", "x"),
        ("var/x = q ? astype(a) : 1", "x"),
        ("var/x = __IMPLIED_TYPE__", "x"),
        ("var/x = 1\n\tx += astype(a)", "x"),
        ("var/x = 1\n\tx ||= astype(a)", "x"),
        ("var/x\n\tx ||= new", "x"),
        (". = astype(a)", "."),
        ("gu = astype(a)", "gu"),
        ("var/x = locate() in q.l", "x"),
        ("q?.u = astype(a)", "<expression>.u"),
        ("q?.u ||= astype(a)", "<expression>.u"),
        ("return f(q.u = astype(a))", "q.u"),
        ("return list(\"k\" = astype(a))", "\"k\""),
        ("return list(k = astype(a))", "\"k\""),
        ("return new /datum/item(x = astype(a))", "\"x\""),
        ("f(null = astype(a))", "\"null\""),
        ("var/l\n\tl[1] = astype(a)", "l"),
        ("q.u[1] = astype(a)", "q.u"),
        ("var/list/l\n\tl[1][2] = astype(a)", ""),
        ("q.l?[1] = astype(a)", "<expression>"),
        ("mk()[1] = astype(a)", ""),
        ("mk().o = new", ""),
        ("var/x\n\tx[astype(q)] = 1", "x"),
        ("for(var/x = astype(a); x; x = null)\n\t\treturn", "x"),
    ] {
        let lines =
            types.lines().count() + 1 + body.lines().filter(|l| !l.starts_with("\t\t")).count();
        assert_eq!(
            compile_error(&format!(
                "{types}/proc/g(datum/other/a, datum/thing/q)\n\t{body}\n"
            )),
            format!("line {lines}: {place}: unknown variable type"),
            "{body}"
        );
    }
    assert_eq!(
        compile_error(&format!("{types}/proc/g(datum/other/a, x = astype(a))\n")),
        "x: unknown variable type"
    );
    let src = format!("{types}/datum/item/var/datum/other/a\n/proc/g()\n\treturn astype(a)\n");
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src);
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let item = tree.find("/datum/item").unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: item,
        name: "g",
        value: &tree.root().get().procs["g"].value[0],
        file: "test.dm",
        debug_info: false,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: None,
    };
    let error = dmasm_compiler::compiler::compile_proc_as(&source, None, &[], Some(""));
    assert!(
        error
            .as_ref()
            .is_err_and(|e| e.to_string().ends_with(": unknown variable type")),
        "an initializer of a var without a type: {:?}",
        error
    );
    for body in [
        "var/x = (q.o = astype(a))",
        "return astype(a)",
        "f(astype(a))",
        "var/x = istype(a)",
        "q.l[1] = astype(a)",
        "var/list/datum/item/l = list()\n\tl[1] = astype(a)",
    ] {
        compile(
            &format!("{types}/proc/f2(datum/other/a, datum/thing/q)\n\t{body}\n"),
            "",
            "f2",
        );
    }
}

#[test]
fn an_augmented_assignments_implicit_cast_takes_the_destinations_type() {
    let types = "/datum/item\n/datum/other\n/datum/thing\n\tvar/datum/item/o\n\tvar/list/l\n";
    for (body, cast) in [
        ("var/datum/item/x\n\tx += astype(a)", "/datum/item"),
        ("q.o -= astype(a)", "/datum/item"),
        ("var/datum/item/x\n\tx |= astype(a)", "/datum/item"),
        ("return (q.o += astype(a))", "/datum/item"),
        ("var/datum/other/r = (q.o += astype(a))", "/datum/item"),
        ("var/list/l = list()\n\tl += astype(a)", "/list"),
        ("q.l[1] += astype(a)", "/list"),
        ("q?.o += astype(a)", "/datum/item"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/other/a, datum/thing/q)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &[&format!("PushVal {cast}"), "AsType"]);
    }
    let code = compile(
        &format!("{types}/proc/f()\n\tvar/datum/item/x = 1\n\tx += new\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushVal /datum/item", "New 0"]);
}

#[test]
fn a_named_arguments_place_key_types_its_value() {
    let types = "/datum/item\n/datum/other\n/datum/thing\n\tvar/datum/other/o\n\tvar/list/l\n\
                 \tvar/datum/item/i\n/proc/g(x, y)\n\treturn x\n";
    for (body, casts) in [
        ("return g(q.o = astype(q))", vec!["/datum/other"]),
        (
            "var/datum/item/r = list(q.o = astype(q))",
            vec!["/datum/other"],
        ),
        ("return g(q.l = astype(a))", vec!["/list"]),
        ("return g(q.o[1] = astype(q))", vec!["/datum/other"]),
        ("return g(q?.o = astype(q))", vec!["/datum/other"]),
        (
            "return g(q.i = astype(a), q.o = astype(q))",
            vec!["/datum/item", "/datum/other"],
        ),
        (
            "return new /datum/other(q.o = astype(q))",
            vec!["/datum/other"],
        ),
        (
            "return call(q, \"x\")(q.o = astype(q))",
            vec!["/datum/other"],
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/other/a, datum/thing/q)\n\t{body}\n"),
            "",
            "f",
        );
        let found: Vec<_> = code
            .lines()
            .zip(code.lines().skip(1))
            .filter(|(_, next)| *next == "AsType")
            .map(|(push, _)| push.trim_start_matches("PushVal "))
            .collect();
        assert_eq!(found, casts, "{body}\n{code}");
    }
    let code = compile(
        &format!("{types}/proc/f(datum/thing/q)\n\treturn list(q.o = new)\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushVal /datum/other", "New 0"]);
}

#[test]
fn an_elements_implicit_cast_takes_its_holders_type() {
    let types = "/datum/item\n/datum/other\n\tvar/list/l\n/datum/thing\n\tvar/datum/other/o\n\
                 \tvar/list/l\n\tvar/list/datum/item/li\nvar/list/gl\n";
    for (body, cast) in [
        ("q.o[1] = astype(q)", "/datum/other"),
        ("q.l[astype(q)] = 1", "/list"),
        ("q.o.l[1] = astype(a)", "/list"),
        ("q?.l[1] = astype(a)", "/list"),
        ("gl[1] = astype(a)", "/list"),
        ("args[1] = astype(a)", "/list"),
        ("q.l[1] ||= astype(a)", "/list"),
        ("return (q.o[1] = astype(q))", "/datum/other"),
        ("var/datum/item/r = (q.l[1] = astype(q))", "/list"),
        ("var/list/l = list()\n\tl[1] = astype(a)", "/list"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/other/a, datum/thing/q)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &[&format!("PushVal {cast}"), "AsType"]);
    }
    let code = compile(
        &format!("{types}/proc/f(datum/thing/q)\n\tq.li[1] = new\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushVal /list", "New 0"]);
}

#[test]
fn a_for_loops_var_types_only_its_initial_value() {
    let code = compile(
        "/datum/item\n/datum/other\n/proc/f(datum/other/a)\n\
         \tfor(var/datum/item/r = 1; astype(a); r = null)\n\t\treturn r\n",
        "",
        "f",
    );
    assert_has(&code, &["PushVal /datum/other", "AsType"]);
}

#[test]
fn new_of_a_field_chain_reads_it_by_the_declared_type() {
    let types = "/datum/item\n/datum/item/special\n\
                 /datum/config\n\tvar/static/item_type = /datum/item/special\n\
                 \tvar/const/CONST_TYPE = /datum/item/special\n\
                 \tvar/plain_type = /datum/item\n\tvar/datum/config/inner\n";
    for body in [
        "return new config.item_type()",
        "return new config.item_type(1)",
        "return new config.inner.item_type()",
        "return new config.CONST_TYPE()",
    ] {
        let src = format!("{types}/proc/f(datum/config/config)\n\t{body}\n");
        assert_eq!(
            global_scopes(&src),
            ["Some(Type(\"/datum/config\"))"],
            "{}",
            body
        );
    }
    let code = compile(
        &format!("{types}/datum/config/proc/f()\n\treturn new src.item_type()\n"),
        "/datum/config",
        "f",
    );
    assert_has(&code, &["GetVar global(\"item_type\")", "New 0"]);
    let code = compile(
        &format!("{types}/proc/f(datum/config/config)\n\treturn new config.plain_type()\n"),
        "",
        "f",
    );
    assert_has(
        &code,
        &["GetVar cache = arg(0); cache[\"plain_type\"]", "New 0"],
    );
}

#[test]
fn a_safe_place_after_a_call_is_typed_as_a_read_finds_it() {
    let types = "/datum/child\n/datum/child/special\n\
                 /datum/holder\n\tvar/datum/child/child\n\tvar/datum/holder/inner\n\
                 /datum/other\n\tvar/datum/child/special/child\n\
                 /datum/maker/proc/untyped_holder()\n\treturn new /datum/holder\n\
                 /proc/get_holder() as /datum/holder\n\treturn new /datum/holder\n";
    for (body, made) in [
        ("get_holder()?.child = new", "/datum/child"),
        (
            "maker.untyped_holder()?.child = new",
            "/datum/child/special",
        ),
        ("get_holder()?:child = new", "/datum/child/special"),
        ("get_holder().inner?.child = new", "/datum/child"),
        ("get_holder()?.child = astype(x)", "/datum/child"),
        ("return astype(get_holder().child)", "/datum/child"),
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/maker/maker, x)\n\t{body}\n"),
            "",
            "f",
        );
        assert_has(&code, &[&format!("PushVal {made}")]);
    }
    for body in [
        "get_holder().child = new",
        "get_holder().inner.child = new",
        "maker?.untyped_holder().child = new",
    ] {
        assert_eq!(
            compile_error(&format!("{types}/proc/g(datum/maker/maker)\n\t{body}\n")),
            "line 13: : unknown variable type",
            "{}",
            body
        );
    }
}

#[test]
fn a_var_after_an_index_is_found_as_untyped_colon_finds_it() {
    let types = "/datum/a\n\tvar/const/LIMIT = 5\n\tvar/datum/a/link\n\
                 /datum/b\n\tvar/const/LIMIT = 9\n\tvar/datum/b/link\n";
    for read in [
        "var/list/datum/a/items = list()\n\treturn items[1]:LIMIT",
        "var/list/datum/a/items = list()\n\treturn items[1].LIMIT",
        "var/list/items = list()\n\treturn items[1].LIMIT",
        "var/list/items = list()\n\treturn items[1]:link:LIMIT",
        "var/list/items = list()\n\treturn items[1].link.LIMIT",
    ] {
        let src = format!("{types}/proc/f()\n\t{read}\n");
        let ctx = dreammaker::Context::default();
        let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src);
        let mut parser = dreammaker::Parser::new(&ctx, pp);
        parser.enable_procs();
        let tree = parser.parse_object_tree();
        let value = tree
            .root()
            .get()
            .procs
            .get("f")
            .unwrap()
            .value
            .last()
            .unwrap();
        let source = ProcSource {
            tree: &tree,
            order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
            ty: tree.root(),
            name: "f",
            value,
            file: "test.dm",
            debug_info: false,
            index: None,
            byond: dmasm_compiler::ByondVersion::LATEST,
            file_names: None,
        };
        let nodes = compile_proc(&source).expect("compiles").nodes;
        let code = dmasm_bytecode::format(&nodes);
        let code: Vec<&str> = code.lines().map(str::trim).collect();
        assert!(
            code.ends_with(&[
                "ListGet",
                "SetVar cache",
                "GetVar global(\"LIMIT\")",
                "Ret",
                "End"
            ]),
            "{}: {:?}",
            read,
            code
        );
        let read_from: Vec<String> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Instruction(Instruction::GetVar(Variable::Global(g)), _) => {
                    Some(format!("{:?}", g.scope))
                }
                _ => None,
            })
            .collect();
        assert_eq!(read_from, ["Some(Type(\"/datum/b\"))"], "{}", read);
    }
}

#[test]
fn static_after_double_colon_chain() {
    let src = "/datum/a\n\tvar/datum/b/b\n/datum/b\n\tvar/const/C = 3\nvar/datum/a/A\n/proc/f()\n\treturn A::b::C\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["GetVar global(\"C\")", "Ret"]);
    assert!(!code.contains("global(\"A\")"), "{}", code);
}

#[test]
fn del_clears_its_target() {
    let src = "/datum/q/proc/f()\n\tvar/datum/x = new\n\tdel(x)\n\tdel src\n";
    let code = compile(src, "/datum/q", "f");
    assert_has(
        &code,
        &["GetVar local(0)", "PushVal null", "SetVar local(0)", "Del"],
    );
    assert_has(
        &code,
        &["GetVar src", "PushVal null", "SetVar src", "Del", "End"],
    );
}

#[test]
fn vars_after_a_switch_start_null() {
    let src =
        "/proc/f(a)\n\tvar/x\n\tswitch(a)\n\t\tif(1)\n\t\t\treturn\n\tvar/y\n\treturn list(x, y)\n";
    let code = compile(src, "", "f");
    assert_eq!(code.matches("PushVal null").count(), 1, "{}", code);
    assert_has(&code, &["PushVal null", "SetVar local(1)"]);
}

#[test]
fn alist_makes_an_alist() {
    let code = compile("/proc/f(a)\n\treturn alist(1 = a)\n", "", "f");
    assert_has(&code, &["PushInt 1", "GetVar arg(0)", "NewAlist 1"]);
}

#[test]
fn input_from_builtin_sources() {
    let src = "/proc/f(a, L)\n\t. = input(a) as num\n\t. = input(a) as mob in world\n\t. = input(a) in L\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["Input 8 0 0", "PromptCheck"]);
    assert_has(&code, &["Input 1 127 16", "PromptCheck"]);
    assert_has(
        &code,
        &[
            "GetVar arg(1)",
            "GetVar arg(0)",
            "PushVal null",
            "PushVal null",
            "PushVal null",
            "Input 0 0 64",
        ],
    );
}

#[test]
fn safe_access_assignment() {
    let src = "/datum/q\n\tvar/n\n/proc/f(datum/q/a, x)\n\ta?.n = x\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "SetCachePopJmpIfNull LAB_0001",
            "PushCache",
            "GetVar arg(1)",
            "PopCache",
            "SetVar cache[\"n\"]",
        ],
    );
}

#[test]
fn or_assign_field_saves_cache_around_value() {
    let src = "/datum/q\n\tvar/x\n\tvar/y\n/proc/f(datum/q/o)\n\to.y ||= o.x\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &[
            "Test",
            "Jnz LAB_0000",
            "PushCache",
            "GetVar cache[\"x\"]",
            "PopCache",
        ],
    );
}

#[test]
fn sized_list_var() {
    let code = compile("/proc/f(n)\n\tvar/list/L[n]\n\treturn L\n", "", "f");
    assert_has(&code, &["GetVar arg(0)", "EmptyList", "SetVar local(0)"]);
}

#[test]
fn verbs_are_called_by_display_name() {
    let src = "/mob/verb/stop_pulling()\n\tset name = \"Stop Pulling\"\n/proc/f(mob/m)\n\tm.stop_pulling()\n";
    let code = compile(src, "", "f");
    assert!(code.contains("dynamic_verb(\"Stop Pulling\")"), "{}", code);
}

#[test]
fn savefile_input_statement() {
    let code = compile("/proc/f(savefile/S, x)\n\tS[\"k\"] >> x\n", "", "f");
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "PushVal \"k\"",
            "Index",
            "Read",
            "SetVar arg(1)",
        ],
    );
}

#[test]
fn animate_takes_its_arguments_from_a_list() {
    let code = compile(
        "/proc/f(list/L)\n\tanimate(arglist(L))\n\treturn animate(arglist(L))\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "Animate",
            "Pop",
            "GetVar arg(0)",
            "Animate",
            "Ret",
        ],
    );
}

#[test]
fn a_savefile_is_read_into_a_parenthesised_place() {
    let plain = compile(
        "/datum/t/var/list/l\n/proc/f(savefile/S, x, datum/t/o)\n\tS >> x\n\tS[\"k\"] >> x\n\tS >> o.l\n\tS >> o.l[1]\n",
        "",
        "f",
    );
    let parenthesised = compile(
        "/datum/t/var/list/l\n/proc/f(savefile/S, x, datum/t/o)\n\tS >> (x)\n\tS[\"k\"] >> ((x))\n\tS >> (o.l)\n\tS >> (o.l[1])\n",
        "",
        "f",
    );
    assert_has(&plain, &["GetVar arg(0)", "Read", "SetVar arg(1)"]);
    assert_eq!(parenthesised, plain);
}

#[test]
fn a_block_local_const_is_folded_only_in_its_block() {
    let src = "var/const/LIMIT = 10\n/proc/f(x)\n\tif(x)\n\t\tvar/const/LIMIT = 2\n\t\tx = LIMIT + 1\n\treturn LIMIT + 1\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["PushInt 3", "SetVar arg(0)"]);
    assert_has(&code, &["PushInt 11", "Ret"]);
}

#[test]
fn same_named_static_locals_in_one_proc_are_different_globals() {
    let src = "/proc/f(a)\n\tif(a)\n\t\tvar/static/x = 1\n\t\tworld << x\n\telse\n\t\tvar/static/x = 2\n\t\tworld << x\n";
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .unwrap()
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: None,
    };
    let compiled = compile_proc(&source).unwrap();
    let scopes: Vec<Option<dmasm_bytecode::StaticScope>> = compiled
        .nodes
        .iter()
        .filter_map(|n| match n {
            dmasm_bytecode::Node::Instruction(
                dmasm_bytecode::Instruction::GetVar(dmasm_bytecode::Variable::Global(g)),
                _,
            ) => Some(g.scope.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        scopes,
        vec![
            Some(dmasm_bytecode::StaticScope::Proc {
                path: "/proc/f".to_owned(),
                nth: 0
            }),
            Some(dmasm_bytecode::StaticScope::Proc {
                path: "/proc/f".to_owned(),
                nth: 1
            })
        ]
    );
}

#[test]
fn chain_reloaded_after_call() {
    let code = compile(
        "/datum/var/datum/m\n/datum/var/list/L\n/datum/proc/g()\n/proc/f(datum/a)\n\ta.m.g()\n\tfor (var/x in a.m.L)\n\t\treturn x\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &["GetVar cache = arg(0); cache = cache[\"m\"]; cache[\"L\"]"],
    );
}

#[test]
fn type_proc_reference_override() {
    let code = compile(
        "/atom/proc/p()\n/obj/a/p()\n/obj/a/b\n/proc/f()\n\treturn /obj/a/b::p()\n",
        "",
        "f",
    );
    assert_has(&code, &["PushVal /obj/a/p"]);
}

#[test]
fn type_proc_reference_is_the_types_last_definition() {
    for (code, pushed) in [
        (
            "/datum/t/proc/f()\n/proc/g()\n\treturn /datum/t::f()\n",
            "PushVal /datum/t/proc/f",
        ),
        (
            "/datum/t/proc/f()\n/datum/t/f()\n/datum/t/c\n/proc/g()\n\treturn /datum/t/c::f()\n",
            "PushVal /datum/t/f",
        ),
        (
            "/datum/t/f()\n/datum/t/proc/f()\n/proc/g()\n\treturn /datum/t::f()\n",
            "PushVal /datum/t/proc/f",
        ),
        (
            "/datum/t/proc/h()\n/datum/t/f()\n/datum/t/proc/f()\n/proc/g()\n\treturn /datum/t::f()\n",
            "PushVal /datum/t/f",
        ),
        (
            "/icon/f()\n/icon/proc/f()\n/proc/g()\n\treturn /icon::f()\n",
            "PushVal /icon/f",
        ),
    ] {
        assert_has(&compile(code, "", "g"), &[pushed]);
    }
}

#[test]
fn type_proc_reference_to_a_verb_is_its_override() {
    for code in [
        "/mob/verb/choose()\n/mob/choose()\n/mob/m\n/proc/g()\n\treturn /mob/m::choose()\n",
        "/mob/choose()\n/mob/verb/choose()\n/proc/g()\n\treturn /mob::choose()\n",
    ] {
        assert_has(&compile(code, "", "g"), &["PushVal /mob/choose"]);
    }
}

#[test]
fn type_proc_reference_to_a_later_override_is_refused() {
    let code = "/datum/t/proc/f()\n/datum/t/f()\n/datum/t/f()\n/proc/g()\n\treturn /datum/t::f()\n";
    assert_eq!(
        compile_error(code),
        "line 5: unsupported: `type::proc()` targeting a type's second or later override"
    );
}

#[test]
fn type_proc_reference_to_a_verb_without_an_override_is_refused() {
    let code = "/mob/verb/choose()\n/mob/m\n/proc/g()\n\treturn /mob/m::choose()\n";
    assert_eq!(
        compile_error(code),
        "line 4: invalid proc reference: `choose` is a verb with no override on `/mob`"
    );
}

fn compile_error(code: &str) -> String {
    compile_error_in(code, "")
}

fn compile_error_in(code: &str, ty: &str) -> String {
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = if ty.is_empty() {
        tree.root()
    } else {
        tree.find(ty).expect("type")
    };
    let value = &ty.get().procs["g"].value[0];
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty,
        name: "g",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: None,
    };
    compile_proc(&source).unwrap_err().to_string()
}

#[test]
fn var_in_clause() {
    let code = compile(
        "/proc/f(a)\n\tvar/x = a in list(1, 2)\n\treturn x\n",
        "",
        "f",
    );
    assert_has(&code, &["GetVar arg(0)", "SetVar local(0)"]);
}

#[test]
fn bit_not_of_huge_number() {
    let code = compile("/proc/f()\n\treturn ~(65536 ** 2)\n", "", "f");
    assert_has(&code, &["PushVal 16777215"]);
}

#[test]
fn builtin_const_not_folded() {
    let code = compile(
        "/atom/proc/f()\n\treturn loc?.type || \"x\"\n",
        "/atom",
        "f",
    );
    assert!(code.contains("SetCacheJmpIfNull"), "{}", code);
}

#[test]
fn an_assignment_to_a_computed_target_keeps_its_value_with_push_top() {
    let head = "/datum/var/x\n/datum/proc/g()\n/proc/f(datum/a, list/l, c)\n";
    for (body, want) in [
        (
            "\treturn a.g().x = c\n",
            "GetVar arg(2);PushTop;Call cache = arg(0); dynamic_proc(\"g\") 0;SetVar cache;SetVar cache[\"x\"];Ret;End",
        ),
        (
            "\treturn l[1].x = c\n",
            "GetVar arg(2);PushTop;GetVar arg(1);PushInt 1;ListGet;SetVar cache;SetVar cache[\"x\"];Ret;End",
        ),
        (
            "\treturn a.x = c\n",
            "GetVar arg(2);SetVarExpr cache = arg(0); cache[\"x\"];Ret;End",
        ),
    ] {
        let code = compile(&format!("{head}{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn chain_kept_after_call() {
    let code = compile(
        "/datum/var/datum/m\n/datum/var/x\n/datum/proc/g()\n/proc/f(datum/a)\n\ta.m.g()\n\ta.m.g()\n\t. = a.m.x\n\t. = a.m.x\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "CallStatement cache = arg(0); cache = cache[\"m\"]; dynamic_proc(\"g\") 0",
            "Pop",
            "CallStatement dynamic_proc(\"g\") 0",
            "Pop",
            "GetVar cache[\"x\"]",
            "SetVar dot",
            "GetVar cache = arg(0); cache = cache[\"m\"]; cache[\"x\"]",
        ],
    );
}

#[test]
fn safe_src_is_not_an_explicit_src_chain() {
    let code = compile(
        "/mob/var/mob/m\n/mob/var/x\n/mob/var/y\n/mob/var/list/t\n/mob/proc/f()\n\tif(src?.t)\n\t\treturn 0\n\tvar/g = m.x\n\treturn m.y\n",
        "/mob",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar cache = src; cache = cache[\"m\"]; cache[\"x\"]",
            "SetVar local(0)",
            "GetVar cache[\"y\"]",
        ],
    );
}

#[test]
fn a_logical_operator_folded_to_its_first_value_forgets_the_cache() {
    let code = |value: &str| {
        compile(
            &format!("/datum/var/datum/m\n/datum/var/x\n/datum/var/y\n/proc/f(datum/a, b)\n\tif(a.m.x)\n\t\tvar/c = ({value})\n\t\treturn a.m.y\n"),
            "",
            "f",
        )
    };
    for kept in ["5", "\"s\"", "b"] {
        assert_has(&code(kept), &["GetVar cache[\"y\"]", "Ret"]);
    }
    for forgotten in [
        "1 || b",
        "\"s\" || b",
        "\"\" && b",
        "null && b",
        "/datum || 1",
    ] {
        assert_has(
            &code(forgotten),
            &[
                "GetVar cache = arg(0); cache = cache[\"m\"]; cache[\"y\"]",
                "Ret",
            ],
        );
    }
}

#[test]
fn a_for_with_an_empty_first_part_is_read_past_it() {
    let code = |head: &str| {
        compile(
            &format!("/proc/f(a, b)\n\tfor ({head})\n\t\tb++\n\treturn b\n"),
            "",
            "f",
        )
    };
    let shifted = code("; a < 5; a++");
    assert_has(&shifted, &["GetVar arg(0)", "PushInt 5", "Tl", "Pop"]);
    assert_has(&shifted, &["PostInc arg(0)", "Test", "Jz"]);
    let plain = code(", a < 5, a++");
    assert_has(&plain, &["GetVar arg(0)", "PushInt 5", "Tl", "Test", "Jz"]);
    assert!(plain.contains("\nInc arg(0)\nJmpLoop"), "{}", plain);
}

#[test]
fn a_global_const_named_through_global_folds() {
    let code = |body: &str| {
        compile(
            &format!(
                "var/const/gc = 7\n/datum/d\n\tvar/const/gc = 9\n/datum/d/proc/f(a)\n\t{body}\n"
            ),
            "/datum/d",
            "f",
        )
    };
    assert_has(&code("return global.gc + 1"), &["PushInt 8", "Ret"]);
    assert_has(&code("return ::gc + 1"), &["PushInt 8", "Ret"]);
    assert_has(&code("return gc + 1"), &["PushInt 10", "Ret"]);
    assert_has(&code("return global.gc ? a : 2"), &["GetVar arg(0)", "Ret"]);
    assert_has(&code("return global.gc"), &["GetVar global(\"gc\")", "Ret"]);
    assert!(code("switch (a)\n\t\tif (global.gc)\n\t\t\treturn 1").contains("Switch default => "));
}

#[test]
fn an_implicit_new_for_a_list_of_a_type() {
    let code = compile(
        "/datum/d/var/datum/d/list/dl\n/proc/f(datum/d/o)\n\tvar/datum/d/list/v = new\n\tvar/datum/d/list/w = new(3)\n\to.dl = new\n\treturn v\n",
        "",
        "f",
    );
    assert_has(&code, &["PushVal /list", "New 0", "SetVar local(0)"]);
    assert_has(
        &code,
        &["PushVal /list", "PushInt 3", "New 1", "SetVar local(1)"],
    );
    assert_has(
        &code,
        &[
            "PushVal /list",
            "New 0",
            "SetVar cache = arg(0); cache[\"dl\"]",
        ],
    );
}

#[test]
fn rarer_forms_of_builtins_on_their_own_line() {
    let code = |body: &str| {
        compile(
            &format!("/proc/f(a, b, c)\n\t{body}\n\treturn a\n"),
            "",
            "f",
        )
    };
    assert_has(
        &code("statpanel(a, b)"),
        &[
            "GetVar arg(0)",
            "PushVal null",
            "GetVar arg(1)",
            "StatPanel",
            "GetVar arg(0)",
            "Ret",
        ],
    );
    assert_has(
        &code("statpanel(a, b, c)"),
        &[
            "GetVar arg(0)",
            "GetVar arg(1)",
            "GetVar arg(2)",
            "StatPanel",
            "GetVar arg(0)",
            "Ret",
        ],
    );
    assert_has(
        &code("output(a, b)"),
        &[
            "GetVar arg(0)",
            "Pop",
            "GetVar arg(1)",
            "Pop",
            "GetVar arg(0)",
            "Ret",
        ],
    );
    assert_has(
        &code("animate(a, b, c)"),
        &[
            "GetVar arg(0)",
            "NullAnimate",
            "Pop",
            "GetVar arg(0)",
            "Ret",
        ],
    );
}

#[test]
fn a_line_that_does_nothing() {
    let code = |body: &str| {
        compile(
            &format!("/datum/var/x\n/proc/f(datum/a, b)\n\t{body}\n\treturn b\n"),
            "",
            "f",
        )
    };
    for nothing in ["a", "(a)", "a.x", "usr", "null"] {
        assert_eq!(code(nothing).trim(), "GetVar arg(1)\nRet\nEnd", "{nothing}");
    }
    assert_has(
        &code("isarea(a)"),
        &["GetVar arg(0)", "IsArea", "GetVar arg(1)", "Ret"],
    );
    assert_has(
        &code("a == b"),
        &["Teq", "Pop", "GetFlag", "Pop", "GetVar arg(1)", "Ret"],
    );
    assert_has(
        &code("isnull(a)"),
        &["GetVar arg(0)", "IsNull", "Pop", "GetVar arg(1)", "Ret"],
    );
}

#[test]
fn a_variable_times_itself_is_squared() {
    let code = |expr: &str| compile(&format!("var/g\n/proc/f(a)\n\treturn {expr}\n"), "", "f");
    assert_has(&code("a * (a)"), &["GetVar arg(0)", "PowSquare", "Ret"]);
    assert_has(
        &code("g * global.g"),
        &["GetVar global(\"g\")", "PowSquare", "Ret"],
    );
    assert_has(
        &code("global.g * g"),
        &["GetVar global(\"g\")", "PowSquare", "Ret"],
    );
    let shadowed = compile(
        "var/g\n/proc/f(a)\n\tvar/g = a\n\treturn g * global.g\n",
        "",
        "f",
    );
    assert!(!shadowed.contains("PowSquare"), "{}", shadowed);
}

#[test]
fn a_square_left_of_a_product() {
    let code = |expr: &str| {
        compile(
            &format!("/proc/g(x)\n/proc/f(a, b, list/L)\n\tvar/v = {expr}\n\treturn v\n"),
            "",
            "f",
        )
    };
    for expr in ["a * a * b", "(a * a) * b", "((a * a)) * b"] {
        let code = code(expr);
        assert!(!code.contains("PowSquare"), "{}:\n{}", expr, code);
    }
    for expr in [
        "g(a * a) * b",
        "L[a * a] * b",
        "list(a * a)[1] * b",
        "(b ? a * a : 1) * b",
        "-(a * a) * b",
    ] {
        let code = code(expr);
        assert!(
            code.contains("GetVar arg(0)\nPowSquare"),
            "{}: expected a square of a in\n{}",
            expr,
            code
        );
    }
}

#[test]
fn a_pick_of_weight_0_and_a_case_of_minus_0() {
    let v = |build| dmasm_compiler::ByondVersion::new(516, build);
    let middle = "/proc/f(a, b)\n\treturn pick(1; a, 0; b, 2; \"c\")\n";
    let last = "/proc/f(a, b)\n\treturn pick(1; a, 0; b)\n";
    let table = |code: &str| {
        code.lines()
            .find(|l| l.starts_with("PickSwitch"))
            .unwrap()
            .to_owned()
    };

    let code = compile_on(middle, "", "f", v(1689));
    let cases = table(&code);
    assert_eq!(cases.matches("=>").count(), 3, "{}", cases);
    assert_eq!(cases.matches("21845 =>").count(), 2, "{}", cases);
    let code = compile_on(last, "", "f", v(1689));
    let cases = table(&code);
    assert_eq!(cases.matches("=>").count(), 2, "{}", cases);
    assert!(cases.contains("65535 =>"), "{}", cases);
    let target = cases
        .split("default => ")
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .trim();
    assert_has(&code, &[&format!("{target}:"), "GetVar arg(1)"]);
    assert_eq!(warnings_for(last, v(1689)), [] as [String; 0]);
    for build in [1688, 1689] {
        let code = compile_on(
            "/proc/f(a, b)\n\treturn pick(\"x\"; a, 3; b)\n",
            "",
            "f",
            v(build),
        );
        assert!(table(&code).contains(" 0 =>"), "{}", code);
    }

    let code = compile_on(middle, "", "f", v(1688));
    let cases = table(&code);
    assert_eq!(cases.matches("=>").count(), 2, "{}", cases);
    assert!(cases.contains("21845 =>"), "{}", cases);
    assert!(code.contains("GetVar arg(1)"), "{}", code);
    let code = compile_on(last, "", "f", v(1688));
    let cases = table(&code);
    assert_eq!(cases.matches("=>").count(), 1, "{}", cases);
    let target = cases
        .split("default => ")
        .nth(1)
        .unwrap()
        .trim_end_matches([',', ' ']);
    assert_has(&code, &[&format!("{target}:"), "GetVar arg(0)"]);
    let warnings = warnings_for(last, v(1688));
    assert!(
        warnings.iter().any(|w| w.contains("zero-weight entry")),
        "{:?}",
        warnings
    );
    let code = compile(
        "/proc/f(a)\n\tswitch (a)\n\t\tif (-0)\n\t\t\treturn 1\n\treturn 2\n",
        "",
        "f",
    );
    let table = code.lines().find(|l| l.starts_with("Switch")).unwrap();
    assert!(
        table.contains(" 0 =>") && !table.contains("-0"),
        "{}",
        table
    );
}

#[test]
fn a_parameter_default_stops_at_in() {
    let code = compile(
        "/proc/f(a, b = a in list(1), c = (a in list(1)))\n\treturn b\n",
        "",
        "f",
    );
    assert_has(&code, &["GetVar arg(0)", "SetVar arg(1)"]);
    assert!(code.contains("IsIn"), "{}", code);
}

#[test]
fn a_chain_through_fields_isnt_reused_after_a_change_as_a_value() {
    let code = |body: &str| {
        compile(
            &format!("/datum/var/datum/m\n/datum/var/x\n/proc/f(datum/a, b)\n\t{body}\n"),
            "",
            "f",
        )
    };
    let whole = "cache = arg(0); cache = cache[\"m\"]; cache[\"x\"]";
    assert_has(
        &code("return a.m.x++ + a.m.x"),
        &[
            &format!("PostInc {whole}"),
            &format!("GetVar {whole}"),
            "Add",
        ],
    );
    assert_has(
        &code("return (a.m.x += b) + a.m.x"),
        &["PushEval", &format!("GetVar {whole}"), "Add"],
    );
    assert_has(
        &code("return (a.m.x ||= b)"),
        &[
            &format!("GetVar {whole}"),
            "JmpOr LAB_0002",
            "GetVar arg(1)",
            &format!("SetVarExpr {whole}"),
        ],
    );
    assert_has(
        &code("return a.m.x + (a.m.x = b)"),
        &["GetVar arg(1)", "SetVarExpr cache[\"x\"]", "Add"],
    );
}

#[test]
fn a_logical_assignment_writes_its_field_as_it_read_it() {
    let code = |body: &str| {
        compile(
            &format!("/datum/d\n\tvar/x\n\tvar/y\n/datum/d/proc/f(b)\n\t{body}\n"),
            "/datum/d",
            "f",
        )
    };
    assert_has(
        &code("src.y = 1\n\tsrc.x &&= b"),
        &[
            "GetVar cache[\"x\"]",
            "Test",
            "Jz LAB_0001",
            "GetVar arg(0)",
            "SetVar cache[\"x\"]",
        ],
    );
    assert_has(
        &code("y = 1\n\tsrc.x &&= b"),
        &[
            "GetVar cache = src; cache[\"x\"]",
            "Test",
            "Jz LAB_0001",
            "GetVar arg(0)",
            "SetVar cache = src; cache[\"x\"]",
        ],
    );
    assert_has(
        &code("src.y = 1\n\tx ||= b"),
        &[
            "GetVar cache = src; cache[\"x\"]",
            "Test",
            "Jnz LAB_0001",
            "GetVar arg(0)",
            "SetVar cache = src; cache[\"x\"]",
        ],
    );
}

#[test]
fn dropped_constant_forgets_cache() {
    let code = compile(
        "/datum/var/datum/m\n/datum/var/x\n/datum/var/y\n/proc/f(datum/a)\n\tif(a.m.x)\n\t\treturn (0 || a.m.y)\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar cache = arg(0); cache = cache[\"m\"]; cache[\"y\"]",
            "Ret",
        ],
    );
}

#[test]
fn datum_loop_in_world_goes_over_atoms() {
    let code = compile(
        "/datum/foo\n/proc/f()\n\tfor (var/datum/foo/x in world)\n\t\tworld.log << x\n\tfor (var/datum/foo/y)\n\t\tworld.log << y\n",
        "",
        "f",
    );
    assert_has(&code, &["GetVar world", "IterLoad 5 ()"]);
    assert_has(
        &code,
        &["PushVal /datum/foo", "IterLoad 5 (datum_instances | )"],
    );
}

#[test]
fn text_squared_is_pow_square() {
    let code = compile(
        "/proc/f(x)\n\t. = \"a\" * \"a\"\n\treturn \"[x]\" * \"[x]\"\n",
        "",
        "f",
    );
    assert_has(&code, &["PushVal \"a\"", "PowSquare"]);
    assert_has(&code, &["Format \"[]\" 1", "Mul"]);
}

#[test]
fn bit_ops_fold_like_dreammaker() {
    let code = compile(
        "/proc/f()\n\t. = ~(65536**3)\n\t. = ~(2**31+256)\n\t. = ~(-1)\n\t. = (2**33) & 16777215\n\t. = (-5) | 0\n\treturn (2**31+256) >> 8\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "PushInt 0",
            "SetVar dot",
            "PushVal 16776959",
            "SetVar dot",
            "PushVal 16777215",
            "SetVar dot",
            "PushVal 16777215",
            "SetVar dot",
            "PushVal 16777211",
            "SetVar dot",
            "PushInt 65535",
        ],
    );
}

#[test]
fn cmptext_with_more_than_two() {
    let code = compile(
        "/proc/f()\n\treturn cmptextEx(\"a\", \"A\", \"b\")\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "PushVal \"a\"",
            "PushVal \"A\"",
            "Teq",
            "Jz LAB_0001",
            "PushVal \"b\"",
            "Teq",
            "LAB_0001:",
            "Pop",
            "GetFlag",
        ],
    );
    let code = compile("/proc/f(a)\n\treturn cmptext(a, \"A\", \"b\")\n", "", "f");
    assert_has(
        &code,
        &["CmpText", "Jz LAB_0001", "PushVal \"b\"", "CmpText"],
    );
}

#[test]
fn call_ext_of_a_loaded_function() {
    let src = "/proc/f()\n\tvar/h = load_ext(\"lib.so\", \"func\")\n\treturn call_ext(h)(1, 2)\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &["PushVal \"lib.so\"", "PushVal \"func\"", "LoadExt"],
    );
    assert_has(
        &code,
        &[
            "GetVar local(0)",
            "PushInt 1",
            "PushInt 2",
            "CallExtLoaded 2",
        ],
    );
}

#[test]
fn type_macro_in_a_global_proc_is_null() {
    let code = compile("/proc/f()\n\treturn __TYPE__\n", "", "f");
    assert_has(&code, &["PushVal null", "Ret"]);
}

#[test]
fn missile_leaves_nothing() {
    let code = compile("/proc/f()\n\tvar/atom/a\n\tmissile(/obj, a, a)\n", "", "f");
    assert_has(&code, &["GetVar local(0)", "Missile", "End"]);
}

#[test]
fn proc_argument_keys_worked_out() {
    let src = "/proc/g(...)\n/proc/f()\n\tvar/a = 0\n\treturn g(a + 1 = 2, 7)\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &[
            "Add",
            "PushInt 2",
            "PushInt 2",
            "PushInt 7",
            "NewAssocList 2",
            "CallGlobalArgList /proc/g",
        ],
    );
    let src =
        "/datum/t\n\tvar/b\n/proc/g(...)\n/proc/f()\n\tvar/datum/t/a = new\n\treturn g(a?.b = 1)\n";
    let code = compile(src, "", "f");
    assert_has(
        &code,
        &["SetVarExpr cache[\"b\"]", "LAB_0004:", "CallGlob 1 /proc/g"],
    );
}

#[test]
fn switch_with_no_cases() {
    let code = compile("/proc/f(a)\n\tswitch(a)\n\treturn 1\n", "", "f");
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "Switch default => LAB_0001,",
            "LAB_0001:",
            "PushInt 1",
            "Ret",
        ],
    );
}

#[test]
fn parenthesised_assignment_is_a_list_key() {
    let code = compile("/proc/f(a, b, c)\n\treturn list(a, (b = 1), c)\n", "", "f");
    assert_has(
        &code,
        &[
            "PushInt 1",
            "GetVar arg(0)",
            "GetVar arg(1)",
            "PushInt 1",
            "PushInt 3",
            "GetVar arg(2)",
            "NewAssocList 3",
        ],
    );
    let code = compile("/proc/f(a, b, c)\n\treturn list((\"x\" = 1))\n", "", "f");
    assert_has(&code, &["PushVal \"x\"", "PushInt 1", "NewAssocList 1"]);
    let code = compile(
        "/proc/g(a, b)\n\treturn b\n/proc/f(a, b, c)\n\treturn g(a, (b = 1))\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "PushInt 1",
            "SetVarExpr arg(1)",
            "CallGlob 2 /proc/g",
        ],
    );
}

#[test]
fn writing_through_a_pointer() {
    let code = compile("/proc/f(a)\n\tvar/p = &a\n\t*p = 2\n\treturn a\n", "", "f");
    assert_has(&code, &["PushInt 2", "SetVar *local(0)", "GetVar arg(0)"]);
    let code = compile("/proc/f(a)\n\tvar/p = &a\n\t*p += 2\n\treturn a\n", "", "f");
    assert_has(&code, &["PushInt 2", "AugAdd *local(0)", "GetVar arg(0)"]);
    let code = compile("/proc/f(a)\n\tvar/p = &a\n\treturn (*p = 3)\n", "", "f");
    assert_has(&code, &["PushInt 3", "PushTop", "SetVar *local(0)", "Ret"]);
    let code = compile(
        "/proc/f(a)\n\tvar/p = &a\n\t(*p)++\n\t(*p) = 6\n\treturn a\n",
        "",
        "f",
    );
    assert_has(&code, &["Inc *local(0)", "PushInt 6", "SetVar *local(0)"]);
}

#[test]
fn pointer_to_a_field() {
    let src =
        "/datum/t\n\tvar/v = 1\n/proc/f()\n\tvar/datum/t/T = new\n\tvar/p = &T.v\n\treturn *p\n";
    assert_has(
        &compile(src, "", "f"),
        &["GetVar cache = local(0); &cache[\"v\"]", "SetVar local(1)"],
    );
    let src = "/datum/t\n\tvar/v = 1\n\tproc/m()\n\t\tvar/p = &src.v\n\t\treturn *p\n";
    assert_has(
        &compile(src, "/datum/t", "m"),
        &["GetVar cache = src; &cache[\"v\"]", "SetVar local(0)"],
    );
    let src = "/datum/t\n\tvar/v = 1\n/proc/f()\n\tvar/datum/t/T = new\n\tvar/p = &(T.v)\n\treturn *(&T.v)\n";
    assert_has(
        &compile(src, "", "f"),
        &[
            "GetVar cache = local(0); &cache[\"v\"]",
            "SetVar local(1)",
            "GetVar &cache[\"v\"]",
            "SetVar cache_key",
            "GetVar *cache_key",
        ],
    );
    assert_has(
        &compile("/proc/f(a)\n\tvar/p = &a\n\treturn *(p)\n", "", "f"),
        &["GetVar *local(0)", "Ret"],
    );
}

#[test]
fn reading_a_pointer_it_makes_warns_before_516_1668() {
    let src = "/datum/t\n\tvar/v = 1\n\tvar/datum/t/w\nvar/g = 1\n\
               /datum/t/proc/m()\n\treturn *(&src.v)\n\
               /proc/f(list/L)\n\tvar/datum/t/T = new\n\tvar/l = 1\n\
               \tT.v = *&T.w.v\n\treturn list(*(&l), *(&L[1]), *(&global.g))\n\
               /proc/w()\n\tvar/datum/t/T = new\n\t*(&T.v) = 3\n";
    let bugs = |ty: &str, name: &str, build: u32| -> Vec<String> {
        compiled_of(src, ty, name, dmasm_compiler::ByondVersion::new(516, build))
            .byond_bugs
            .into_iter()
            .map(|bug| bug.text)
            .collect()
    };
    let bug = "`*(&x)`: before 516.1668, DreamMaker compiles this as `*x`, causing a \"bad \
               pointer\" error unless `x` holds a pointer";
    assert_eq!(bugs("", "f", 1667), [bug]);
    assert_eq!(bugs("/datum/t", "m", 1667), [bug]);
    assert_eq!(bugs("", "w", 1667), [bug]);
    assert!(bugs("", "f", 1668).is_empty());
    assert!(bugs("/datum/t", "m", 1668).is_empty());
    assert_eq!(
        compile_on(src, "", "f", dmasm_compiler::ByondVersion::new(516, 1667)),
        compile(src, "", "f")
    );
    let held = "/proc/f(a)\n\tvar/p = &a\n\treturn *(p) + *p\n";
    assert!(
        compiled_of(held, "", "f", dmasm_compiler::ByondVersion::new(516, 1667))
            .byond_bugs
            .is_empty()
    );
}

#[test]
fn a_logical_assignment_through_a_safe_chain_warns_where_dreammaker_writes_another_var() {
    let types = "/datum/item\n\tvar/datum/item/a\n\tvar/datum/item/b\n\tvar/datum/item/c\n\
                 \tvar/list/l\n\tvar/static/S\n/datum/item/proc/f()\n\treturn src\n";
    let warns = |body: &str, build: u32| {
        let src = format!("{types}/proc/g(datum/item/i, list/items, datum/item/x)\n\t{body}\n");
        compiled_of(&src, "", "g", dmasm_compiler::ByondVersion::new(516, build))
            .byond_bugs
            .iter()
            .any(|bug| bug.id == dmasm_compiler::diagnostic::Id::ByondSafeLogicalWrite)
    };
    for body in [
        "i?.a.b ||= x",
        "i?.a.b &&= x",
        "i?.a.b.c ||= x",
        "i?.a:b ||= x",
        "items?[1]:a:b ||= x",
        "i?.f().a.b ||= x",
        "i?.a?.b.c ||= x",
        "return (i?.a.b ||= x)",
        "i?.a.b ||= x.c",
        "i?.a.b ||= i.f()",
    ] {
        assert!(warns(body, 1689), "no warning for {}", body);
        assert!(warns(body, 1637), "no warning before 516.1673 for {}", body);
    }
    for body in [
        "i?.a ||= x",
        "items?[1].a ||= x",
        "i.a?.b ||= x",
        "i?.a?.b ||= x",
        "i?.a.l[1] ||= x",
        "i?.a.S ||= x",
        "i.a.b ||= x",
        "i?.a.f().b ||= x",
        "i?.a.b += x",
    ] {
        assert!(!warns(body, 1689), "a warning for {}", body);
    }
}

#[test]
fn a_logical_assignment_through_a_safe_chain_writes_the_var_its_test_read() {
    let types = "/datum/item\n\tvar/datum/item/a\n\tvar/datum/item/b\n\tvar/datum/item/c\n\
                 /datum/item/proc/f()\n\treturn src\n";
    for (body, write) in [
        ("i?.a.b ||= x.c", "SetVar cache[\"b\"]"),
        ("i?.a.b &&= i.f()", "SetVar cache[\"b\"]"),
        ("i?.a.b.c ||= x.c", "SetVar cache[\"c\"]"),
        ("items?[1].a.b ||= x.c", "SetVar cache[\"b\"]"),
        ("i?.f().a.b &&= x.c", "SetVar cache[\"b\"]"),
        ("return (i?.a.b ||= x.c)", "SetVarExpr cache[\"b\"]"),
    ] {
        let code = compile(
            &format!("{types}/proc/g(datum/item/i, list/items, datum/item/x)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(&code, &["PopCache", write]);
    }
}

#[test]
fn a_logical_assignment_through_a_safe_chain_writes_its_last_var_after_a_branching_value() {
    let types = "/datum/item\n\tvar/datum/item/a\n\tvar/datum/item/b\n\tvar/datum/item/c\n";
    for (body, write) in [
        ("i?.a.b ||= (flag ? x : y)", "SetVar cache[\"b\"]"),
        ("i?.a.b &&= (x || y)", "SetVar cache[\"b\"]"),
        ("i?.a.b.c ||= (flag ? x : y)", "SetVar cache[\"c\"]"),
        ("i?.f().a.b ||= (flag ? x : y)", "SetVar cache[\"b\"]"),
        ("return (i?.a.b &&= (x || y))", "SetVarExpr cache[\"b\"]"),
        ("i?.a.b ||= (flag ? x.f() : y)", "SetVar cache[\"b\"]"),
        ("i?.a.b ||= x?.a", "SetVar cache[\"b\"]"),
        ("i?.a.b ||= (x.a ||= y)", "SetVar cache[\"b\"]"),
    ] {
        let code = compile(
            &format!(
                "{types}/datum/item/proc/f()\n\treturn src\n\
                 /proc/g(datum/item/i, flag, datum/item/x, y)\n\t{body}\n"
            ),
            "",
            "g",
        );
        let last = code
            .lines()
            .rfind(|l| l.starts_with("SetVar") || l.starts_with("SetVarExpr"));
        assert_eq!(last, Some(write), "{}\n{}", body, code);
    }
}

#[test]
fn a_logical_assignment_to_a_safe_element_keeps_its_key_across_the_value() {
    let types = "/datum/item\n\tvar/datum/item/a\n\tvar/list/items\n\tvar/list/counters\n";
    for body in [
        "holder?.items[i] ||= counters[j]++",
        "holder?.items[i] &&= holder.counters[j]++",
        "holder?.a.items[i] ||= (counters[j] += 1)",
        "holder?.items[i] ||= (counters[j] ||= 1)",
        "holder?.items[i] ||= f(counters[j]++)",
        "holder?.items[i] ||= holder?.counters[j]++",
    ] {
        let code = compile(
            &format!(
                "{types}/proc/f(x)\n\treturn x\n\
                 /proc/g(datum/item/holder, i, j, list/counters)\n\t{body}\n"
            ),
            "",
            "g",
        );
        assert_has(&code, &["PushCache", "PushCacheKey"]);
        assert_has(
            &code,
            &["PopCacheKey", "PopCache", "SetVar cache[cache_key]"],
        );
    }
}

#[test]
fn a_logical_assignment_to_an_element_keeps_its_key_across_the_value() {
    let types = "/datum/holder\n\tvar/list/items\n";
    for body in [
        "items[i] ||= counters[j]++",
        "return (items[i] ||= counters[j]++)",
        "items[i] &&= (counters[j] ||= 1)",
        "h.items[i] ||= counters[j]++",
        "return (h.items[i] ||= counters[j]++)",
        "return (items[i] ||= counters[j])",
    ] {
        let code = compile(
            &format!("{types}/proc/g(list/items, i, j, list/counters, datum/holder/h)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(&code, &["PushCache", "PushCacheKey"]);
        assert_has(&code, &["PopCacheKey", "PopCache"]);
    }
}

#[test]
fn a_safe_write_calls_an_indexed_item_on_the_item() {
    let types =
        "/datum/item\n\tvar/flag\n\tvar/datum/item/next\n/datum/item/proc/make(x)\n\treturn src\n\
                 /datum/holder\n\tvar/list/items\n";
    for (body, call) in [
        (
            "holder?.items[1]:make().flag = 1",
            "Call dynamic_proc(\"make\") 0",
        ),
        (
            "holder?.items[1]:make(other.next).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.items[1].make().flag ||= 1",
            "Call dynamic_proc(\"make\") 0",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/g(datum/holder/holder, datum/item/other)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(&code, &["ListGet", "SetVar cache", "PushCache"]);
        assert_has(&code, &["PopCache", call]);
        assert!(
            !code.contains(&format!("PopCache\nPushCache\n{call}")),
            "{}\n{}",
            body,
            code
        );
    }
}

#[test]
fn a_logical_assignment_to_a_safe_element_has_a_value() {
    let types = "/datum/holder\n\tvar/list/items\n\tvar/datum/holder/next\n";
    for (body, jump) in [
        ("return (holder?.items[i] ||= fallback)", "JmpOr"),
        ("return (holder?.next.items[i] &&= fallback)", "JmpAnd"),
        ("return (holder?.next?.items[i] ||= fallback)", "JmpOr"),
        ("return (items?[i] ||= fallback)", "JmpOr"),
    ] {
        let code = compile(
            &format!("{types}/proc/g(datum/holder/holder, list/items, i, fallback)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(
            &code,
            &[
                "SetVar cache_key",
                "SetVar cache",
                "GetVar cache[cache_key]",
                jump,
            ],
        );
        assert_has(&code, &["GetVar arg(3)", "SetVarExpr cache[cache_key]"]);
        assert!(code.starts_with("GetVar arg"), "{}\n{}", body, code);
        assert!(code.contains("SetCacheJmpIfNull"), "{}\n{}", body, code);
    }
}

#[test]
fn a_safe_write_calls_on_the_receiver_when_the_arguments_move_the_cache() {
    let types = "/datum/holder\n\tvar/flag\n\tvar/datum/holder/child\n\
                 /datum/holder/proc/make(x)\n\treturn src\n";
    for (body, call) in [
        (
            "holder?.make(counters[i]++).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.child.make(counters[i]++).flag = 1",
            "Call cache = cache[\"child\"]; dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(o.flag).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(counters[i]--).flag ||= 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(other.get()).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(other.o.get()).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(counters[other.get()]).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.make(other?.get()).flag = 1",
            "Call dynamic_proc(\"make\") 1",
        ),
        (
            "holder?.child.make(other.get(o.make(1))).flag = 1",
            "Call cache = cache[\"child\"]; dynamic_proc(\"make\") 1",
        ),
    ] {
        let code = compile(
            &format!(
                "{types}/datum/other\n\tvar/datum/other/o\n/datum/other/proc/get(x)\n\treturn 1\n\
                 /proc/g(datum/holder/holder, list/counters, i, datum/holder/o, datum/other/other)\n\t{body}\n"
            ),
            "",
            "g",
        );
        assert_has(&code, &["PopCache", "PushCache", call]);
    }
}

#[test]
fn a_logical_assignment_through_two_safe_accesses_has_a_value() {
    let types = "/datum/h\n\tvar/v\n\tvar/datum/h/c\n/datum/h/proc/m()\n\treturn src\n";
    for (body, jump) in [
        ("return (h?.c?.v ||= x)", "JmpOr"),
        ("return (h?.c?.c?.v &&= x)", "JmpAnd"),
        ("return (h?.m()?.v ||= x)", "JmpOr"),
        ("return (h?.c?.v ||= x.v)", "JmpOr"),
    ] {
        let code = compile(
            &format!("{types}/proc/g(datum/h/h, datum/h/x)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(&code, &["GetVar cache[\"v\"]", jump]);
        assert_has(&code, &["SetVarExpr cache[\"v\"]"]);
    }
}

#[test]
fn a_second_call_after_a_safe_access_keeps_its_receiver_across_the_arguments() {
    let types = "/datum/h\n\tvar/v\n\tvar/datum/h/c\n/datum/h/proc/m(a)\n\treturn src\n";
    for (body, args) in [
        (
            "return h?.m().c.m(x.v).v",
            "GetVar cache = arg(1); cache[\"v\"]\n",
        ),
        ("return h?.m().c.m().v", ""),
        ("h?.m().c.m(x.v)", "GetVar cache = arg(1); cache[\"v\"]\n"),
        (
            "return h?.m().c.c.m(x.v)",
            "GetVar cache = arg(1); cache[\"v\"]\n",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/g(datum/h/h, datum/h/x)\n\t{body}\n"),
            "",
            "g",
        );
        assert_has(
            &code,
            &[&format!(
                "SetVar cache\nPushCache\n{args}PopCache\nCall cache = cache[\"c\"]; "
            )],
        );
    }
}

#[test]
fn new_without_arguments_is_true_in_a_test() {
    let src = "/datum/t\n/proc/f(a, b)\n\treturn (new /datum/t ? a : b)\n";
    assert_eq!(compile(src, "", "f"), "GetVar arg(0)\nRet\nEnd");
    let src = "/datum/t\n/proc/f(a, b)\n\treturn !(new /datum/t()) || (new /datum/t && a)\n";
    assert_eq!(compile(src, "", "f"), "GetVar arg(0)\nRet\nEnd");
    let src = "/datum/t\n/proc/f(a, b)\n\treturn (new /datum/t || a)\n";
    assert_has(
        &compile(src, "", "f"),
        &["PushVal /datum/t", "New 0", "Ret"],
    );
    let src = "/datum/t\n/proc/f(a, b)\n\treturn (new /datum/t(a) ? a : b)\n";
    assert_has(
        &compile(src, "", "f"),
        &["PushVal /datum/t", "GetVar arg(0)", "New 1", "Test"],
    );
}

#[test]
fn writing_a_static_var_through_safe_access() {
    let src = "/datum/t\n\tvar/static/s = 2\n\tvar/datum/t/n\n/proc/f(datum/t/a, b)\n\ta?.s = b\n\ta?.n.s += b\n\tb = a?.s++\n";
    assert_has(
        &compile(src, "", "f"),
        &[
            "GetVar arg(0)",
            "SetCachePopJmpIfNull LAB_0001",
            "PushCache",
            "GetVar arg(1)",
            "PopCache",
            "SetVar global(\"s\")",
            "LAB_0001:",
            "GetVar arg(0)",
            "SetCachePopJmpIfNull LAB_0004",
            "PushCache",
            "GetVar arg(1)",
            "PopCache",
            "AugAdd global(\"s\")",
            "LAB_0004:",
            "GetVar arg(0)",
            "SetCacheJmpIfNull LAB_0007",
            "PushCache",
            "PopCache",
            "PostInc global(\"s\")",
        ],
    );
}

#[test]
fn logical_assignment_through_safe_access() {
    let src =
        "/datum/t\n\tvar/v\n\tvar/datum/t/n\n/proc/f(datum/t/a, b)\n\ta?.n?.v ||= b\n\treturn a\n";
    assert_eq!(
        compile(src, "", "f"),
        [
            "GetVar arg(0)",
            "SetCachePopJmpIfNull LAB_0001",
            "PushCache",
            "GetVar cache[\"n\"]",
            "SetCachePopJmpIfNull LAB_0002",
            "PushCache",
            "PopCache",
            "GetVar cache[\"v\"]",
            "Test",
            "Jnz LAB_0002",
            "GetVar arg(1)",
            "SetVar cache[\"v\"]",
            "LAB_0002:",
            "PopCache",
            "LAB_0001:",
            "GetVar arg(0)",
            "Ret",
            "End",
        ]
        .join("\n")
    );
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/n\n/proc/f(datum/t/a, b)\n\ta?.v &&= a.n\n";
    assert_has(
        &compile(src, "", "f"),
        &[
            "Jz LAB_0001",
            "PushCache",
            "GetVar cache = arg(0); cache[\"n\"]",
            "PopCache",
            "SetVar cache[\"v\"]",
        ],
    );
}

#[test]
fn writing_what_a_call_returns_through_safe_access() {
    let types =
        "/datum/d\n\tvar/datum/d/n\n\tvar/x\n\tvar/list/L\n/datum/d/proc/f(a)\n\treturn n\n";
    let body = |line: &str| {
        compile(
            &format!("{types}/proc/g(datum/d/a, b)\n\t{line}\n"),
            "",
            "g",
        )
    };
    assert_eq!(
        body("a?.f(1).x = b"),
        [
            "GetVar arg(0)",
            "SetCachePopJmpIfNull LAB_0001",
            "PushCache",
            "GetVar arg(1)",
            "PushInt 1",
            "Call dynamic_proc(\"f\") 1",
            "SetVar cache",
            "SetVar cache[\"x\"]",
            "PopCache",
            "LAB_0001:",
            "End",
        ]
        .join("\n")
    );
    assert_has(
        &body("a?.f(1).x = a.n.x"),
        &[
            "GetVar cache = arg(0); cache = cache[\"n\"]; cache[\"x\"]",
            "PopCache",
            "PushCache",
            "PushInt 1",
            "Call dynamic_proc(\"f\") 1",
        ],
    );
    assert_has(
        &body("return (a?.f(1).n.x = b)"),
        &[
            "GetVar arg(1)",
            "PushTop",
            "PushInt 1",
            "Call dynamic_proc(\"f\") 1",
            "SetVar cache",
            "SetVar cache = cache[\"n\"]; cache[\"x\"]",
            "PopCache",
        ],
    );
    assert_has(
        &body("return a?.f(1).x++"),
        &["SetVar cache", "PostInc cache[\"x\"]", "PopCache"],
    );
    assert_has(
        &body("a?.f(1).L[2] = b"),
        &[
            "SetVar cache",
            "GetVar cache[\"L\"]",
            "PushInt 2",
            "ListSet",
            "PopCache",
        ],
    );
    assert_has(
        &body("a?.f(1).L[2] += b"),
        &[
            "SetVar cache",
            "GetVar cache[\"L\"]",
            "PushInt 2",
            "PopCache",
            "SetVar cache_key",
            "SetVar cache",
            "AugAdd cache[cache_key]",
        ],
    );
    assert_has(
        &body("a?.L[1].x ||= a.x"),
        &[
            "GetVar cache[\"L\"]",
            "PushInt 1",
            "ListGet",
            "SetVar cache",
            "GetVar cache[\"x\"]",
            "Test",
            "Jnz LAB_0003",
            "PushCache",
            "GetVar cache = arg(0); cache[\"x\"]",
            "PopCache",
            "SetVar cache[\"x\"]",
            "LAB_0003:",
            "PopCache",
            "LAB_0001:",
        ],
    );
    assert_has(
        &body("return (a?.f(1)[2] &&= b)"),
        &[
            "Call dynamic_proc(\"f\") 1",
            "PushInt 2",
            "PopCache",
            "SetVar cache_key",
            "SetVar cache",
            "GetVar cache[cache_key]",
            "JmpAnd LAB_0006",
            "GetVar arg(1)",
            "SetVarExpr cache[cache_key]",
        ],
    );
}

#[test]
fn or_assign_saves_the_cache_for_some_values() {
    let types =
        "var/gx = 1\n/datum/t\n\tvar/n = 1\n\tvar/m = 2\n\tvar/static/st = 3\n\tvar/const/k = 4\n";
    let value = |v: &str| {
        compile(
            &format!("{types}/proc/f(datum/t/o, list/L)\n\to.n ||= {v}\n"),
            "",
            "f",
        )
    };
    for v in ["o.st", "o.k", "global.gx", "gx"] {
        assert!(!value(v).contains("PushCache"), "{v}: {}", value(v));
    }
    for v in ["o.m", "L[1]", "/datum/t::st", "o::st"] {
        assert!(value(v).contains("PushCache"), "{v}: {}", value(v));
    }
}

#[test]
fn safe_access_to_a_const_is_not_folded() {
    let src =
        "/datum/t\n\tvar/const/k = 256\n/proc/f(datum/t/a)\n\tif (a?.k) return 1\n\treturn 2\n";
    assert_has(
        &compile(src, "", "f"),
        &[
            "GetVar arg(0)",
            "SetCacheJmpIfNull LAB_0003",
            "GetVar global(\"k\")",
            "LAB_0003:",
            "Test",
        ],
    );
}

#[test]
fn hex_escapes_are_characters() {
    let code = compile("/proc/f()\n\treturn \"\\xe9t\\x41\"\n", "", "f");
    assert_has(&code, &["PushVal \"étA\"", "Ret"]);
}

#[test]
fn hashes_of_text_fold() {
    let code = compile("/proc/f()\n\treturn md5(\"x\")\n", "", "f");
    assert_has(
        &code,
        &["PushVal \"9dd4e461268c8034f5c8564e155c67a6\"", "Ret"],
    );
    let code = compile(
        "/proc/f()\n\treturn sha1(\"k\" + \"UPPER lower\")\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "PushVal \"7806b65f635265368f10c2abc91db9eae1753a54\"",
            "Ret",
        ],
    );
    let code = compile("/proc/f()\n\treturn md5(\"\\xff\")\n", "", "f");
    assert_has(
        &code,
        &["PushVal \"f3f7437e8c1f303fc6742d9368b36cf6\"", "Ret"],
    );
    let code = compile("/proc/f()\n\treturn md5(1)\n", "", "f");
    assert_has(&code, &["PushInt 1", "Md5"]);
}

#[test]
fn assert_gives_numbers_as_written() {
    let code = compile("/proc/f(n)\n\tASSERT(n > 1e3 + 0.50)\n", "", "f");
    assert!(code.contains("PushVal \"n > 1e3 + 0.50\""), "{}", code);
}

#[test]
fn folded_var_defaults_have_their_escapes() {
    let src = "/datum/t\n\tvar/v = \"q\\\"q\"\n\tvar/const/k = \"a\\tb\"\n/proc/f()\n\treturn (\"a\" + /datum/t::v) + /datum/t::k\n";
    let code = compile(src, "", "f");
    assert_has(&code, &["PushVal \"aq\\\"qa\tb\"", "Ret"]);
}

#[test]
fn constant_lists_are_true_in_a_test() {
    for v in [
        "list(1, \"k\" = 2)",
        "list()",
        "new /list(2)",
        "newlist(/datum)",
        "list(k = new /datum)",
    ] {
        let code = compile(&format!("/proc/f(a, b)\n\treturn ({v} ? a : b)\n"), "", "f");
        assert_eq!(code, "GetVar arg(0)\nRet\nEnd", "{v}");
    }
    let code = compile("/proc/f(a, b)\n\treturn (list(a) ? a : b)\n", "", "f");
    assert_has(&code, &["GetVar arg(0)", "NewList 1", "Test"]);
}

#[test]
fn a_const_chosen_by_a_constant_test_is_read_alone() {
    let types = "/datum/t\n\tvar/const/k = 1000\n";
    for v in [
        "(7 && /datum/t::k)",
        "(/datum/t::k || \"abc\")",
        "(1 ? /datum/t::k : 2)",
    ] {
        let code = compile(&format!("{types}/proc/f()\n\treturn {v}\n"), "", "f");
        assert_eq!(code, "GetVar global(\"k\")\nRet\nEnd", "{v}");
    }
    let code = compile(
        &format!("{types}/proc/f()\n\treturn (0 || /datum/t::k + 1)\n"),
        "",
        "f",
    );
    assert_eq!(code, "PushInt 1001\nRet\nEnd");
}

#[test]
fn goto_in_a_try_block_uses_try_jmp() {
    let src = "/proc/f(a)\n\ttry\n\t\tif (a) goto l1\n\t\ta = 2\n\t\tl1:\n\t\ta += 1\n\tcatch\n\t\tif (a) goto l2\n\t\tl2:\n\treturn a\n";
    let code = compile(src, "", "f");
    assert!(code.contains("TryJmp USER_l1"), "{}", code);
    assert!(code.contains("JmpLoop USER_l2"), "{}", code);
}

#[test]
fn type_and_proc_macros_fold_in_a_test() {
    let code = compile(
        "/datum/t/proc/f(a, b)\n\treturn (__TYPE__ ? a : b)\n",
        "/datum/t",
        "f",
    );
    assert_eq!(code, "GetVar arg(0)\nRet\nEnd");
    let code = compile("/proc/f(a, b)\n\treturn (__TYPE__ ? a : b)\n", "", "f");
    assert_eq!(code, "GetVar arg(1)\nRet\nEnd");
    let code = compile("/proc/f(a, b)\n\treturn (__PROC__ ? a : b)\n", "", "f");
    assert_eq!(code, "GetVar arg(0)\nRet\nEnd");
}

#[test]
fn call_arguments_are_a_procs() {
    let code = compile(
        "/proc/f(o, n)\n\treturn call(o, \"f\")((n = 1), 2)\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "PushVal \"f\"",
            "PushInt 1",
            "SetVarExpr arg(1)",
            "PushInt 2",
            "CallName 2",
        ],
    );
    let code = compile(
        "/proc/f(o, n)\n\treturn call(o, \"f\")((n = 1), x = 2)\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar arg(1)",
            "PushInt 1",
            "PushVal \"x\"",
            "PushInt 2",
            "NewAssocList 2",
            "CallNameArgList",
        ],
    );
}

#[test]
fn a_false_else_if_leaves_its_jump() {
    let code = compile(
        "/proc/f(a, b)\n\tif (a) b = 1\n\telse if (0) b = 2\n\treturn b\n",
        "",
        "f",
    );
    assert_has(&code, &["SetVar arg(1)", "Jmp LAB_0000", "LAB_0001:"]);
    let code = compile(
        "/proc/f(a, b)\n\tif (0) b = 1\n\telse if (a) b = 2\n\treturn b\n",
        "",
        "f",
    );
    assert!(!code.contains("Jmp "), "{}", code);
}

#[test]
fn or_assign_goes_by_the_source_of_a_folded_value() {
    let types = "/datum/t\n\tvar/n = 1\n\tvar/m = 2\n\tvar/static/st = 3\n";
    let code = compile(
        &format!("{types}/proc/f(datum/t/o)\n\to.n &&= (0 && o.m)\n"),
        "",
        "f",
    );
    assert_has(&code, &["PushCache", "PushInt 0", "PopCache"]);
    let code = compile(
        &format!("{types}/proc/f(datum/t/o)\n\to.n &&= (0 && o.st)\n"),
        "",
        "f",
    );
    assert!(!code.contains("PushCache"), "{}", code);
}

#[test]
fn a_dropped_if_forgets_the_cache() {
    let src = "/datum/t\n\tvar/list/l = list(1)\n/proc/f(datum/t/o, a)\n\to.l.Remove(a)\n\tif (0)\n\t\ta = 2\n\treturn o.l.len\n";
    assert_has(
        &compile(src, "", "f"),
        &[
            "Pop",
            "GetVar cache = arg(0); cache = cache[\"l\"]; cache[\"len\"]",
        ],
    );
}

#[test]
fn folding_and_or_forgets_the_cache() {
    let types = "/datum/t\n\tvar/a = 1\n\tvar/list/l\n";
    let code = compile(
        &format!("{types}/proc/f(datum/t/p, n)\n\tp.l = list()\n\tn = (1 || 2)\n\treturn p.a\n"),
        "",
        "f",
    );
    assert_has(
        &code,
        &["SetVar arg(1)", "GetVar cache = arg(0); cache[\"a\"]"],
    );
    let code = compile(
        &format!("{types}/proc/f(datum/t/p, n)\n\tp.l = list()\n\tn = (1 ? 2 : 3)\n\treturn p.a\n"),
        "",
        "f",
    );
    assert_has(&code, &["SetVar arg(1)", "GetVar cache[\"a\"]"]);
}

#[test]
fn an_if_decided_when_compiled_forgets_the_cache_after_it() {
    let src = "/datum/t\n\tvar/a = 1\n\tvar/b = 2\n/proc/f(datum/t/p, n)\n\tif (1) n = p.a\n\treturn p.b\n";
    assert_has(
        &compile(src, "", "f"),
        &["SetVar arg(1)", "GetVar cache = arg(0); cache[\"b\"]"],
    );
}

#[test]
fn initial_of_a_static_or_const_is_its_globals() {
    let types = "/datum/t\n\tvar/n = 1\n\tvar/static/s = 2\n\tvar/const/k = 3\n\tvar/datum/t/o\n";
    let code = compile(
        &format!("{types}/proc/f(datum/t/a)\n\treturn initial(a.o.s) + initial(a.k)\n"),
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar initial(global(\"s\"))",
            "GetVar initial(global(\"k\"))",
            "Add",
        ],
    );
    let code = compile(
        &format!("{types}/proc/f(datum/t/a)\n\treturn initial(a?.o?.n)\n"),
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar arg(0)",
            "SetVar cache",
            "PushCache",
            "GetVar cache[\"o\"]",
            "SetVar cache",
            "PopCache",
            "GetVar initial(cache[\"n\"])",
        ],
    );
}

fn compile_with_lines(src: &str) -> Vec<String> {
    compile_with_lines_of(src, "", "f")
}

fn compile_with_lines_of(src: &str, ty: &str, name: &str) -> Vec<String> {
    let ctx = dreammaker::Context::default();
    dmasm_compiler::ByondVersion::LATEST.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = if ty.is_empty() {
        tree.root()
    } else {
        tree.find(ty).expect("type")
    };
    let value = ty.get().procs.get(name).unwrap().value.last().unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty,
        name,
        value,
        file: "test.dm",
        debug_info: true,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: Some(&|_| "other.dm".to_owned()),
    };
    let code = dmasm_bytecode::format(&compile_proc(&source).unwrap().nodes);
    code.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("LAB_"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_type_scope_default_records_where_it_is_written() {
    let code =
        compile_with_lines("/datum/u\n\tvar/x = 3\n/proc/f(a)\n\ta = /datum/u::x\n\treturn a\n");
    assert_eq!(
        code,
        [
            "DbgFile \"test.dm\"",
            "DbgLine 4",
            "DbgLine 2",
            "PushInt 3",
            "SetVar arg(0)",
            "DbgLine 5",
            "GetVar arg(0)",
            "Ret",
            "End"
        ]
    );
}

#[test]
fn only_compound_terms_record_a_later_line() {
    let code = compile_with_lines("/proc/g()\n/proc/f(datum/a)\n\ta = list(1,\n\t\ta,\n\t\ta.type,\n\t\t-1,\n\t\t1 + 2,\n\t\t\"[a]\",\n\t\tg())\n");
    let lines: Vec<&str> = code
        .iter()
        .map(String::as_str)
        .filter(|l| l.starts_with("DbgLine"))
        .collect();
    assert_eq!(lines, ["DbgLine 3", "DbgLine 7", "DbgLine 8", "DbgLine 9"]);
}

#[test]
fn after_a_default_the_next_compound_term_records_its_line() {
    let code = compile_with_lines(
        "/proc/f(a)\n\tif (text(\"[]\", /datum/u::x) || \"[a]\")\n\t\ta = 1\n/datum/u\n\tvar/x = 3\n",
    );
    let at = code.iter().position(|l| l.starts_with("JmpOr")).unwrap();
    assert_eq!(
        code[at + 1..at + 3],
        ["DbgLine 2", "GetVar arg(0)"],
        "{code:?}"
    );
    let code = compile_with_lines(
        "/proc/f(a)\n\ta = list(/datum/u::x, a, a:type)\n/datum/u\n\tvar/x = 3\n",
    );
    assert_eq!(
        code.iter().filter(|l| l.starts_with("DbgLine")).count(),
        2,
        "{code:?}"
    );
}

#[test]
fn locate_in_a_list_in_another() {
    let code = compile(
        "/datum/t\n/proc/f(a, b)\n\treturn locate(/datum/t) in a in b\n",
        "",
        "f",
    );
    assert_eq!(
        code,
        "GetVar arg(1)\nPushVal /datum/t\nGetVar arg(0)\nLocateType\nIsIn Value\nGetFlag\nRet\nEnd"
    );
}

#[test]
fn for_loop_separators_can_be_mixed() {
    let body = |head: &str| {
        compile(
            &format!("/proc/f(n)\n\tvar/i\n\tfor({head})\n\t\tworld.log << i\n"),
            "",
            "f",
        )
    };
    let want = body("i = 1; i <= n; i++");
    assert!(want.contains("Inc local(0)"), "{}", want);
    assert_eq!(body("i = 1; i <= n, i++"), want);
    assert_eq!(body("i = 1, i <= n; i++"), want);
}

#[test]
fn assert_keeps_raw_strings_as_written() {
    let code = compile(
        "/proc/f(a)\n\tASSERT(a == @{\"brace\"} || a == @'one')\n",
        "",
        "f",
    );
    assert!(
        code.contains(r#"PushVal "a == @{\"brace\"} || a == @'one'""#),
        "{}",
        code
    );
}

#[test]
fn the_place_of_an_augmented_assignment_records_no_line() {
    let lines = |code: Vec<String>| {
        code.into_iter()
            .filter(|l| l.starts_with("DbgLine"))
            .collect::<Vec<_>>()
    };
    let src =
        |op: &str| format!("/proc/f(list/L)\n\tL[\"b\"] {op} /datum/u::x\n/datum/u\n\tvar/x = 3\n");
    assert_eq!(
        lines(compile_with_lines(&src("-="))),
        ["DbgLine 2", "DbgLine 4"]
    );
    assert_eq!(
        lines(compile_with_lines(&src("="))),
        ["DbgLine 2", "DbgLine 4", "DbgLine 2"]
    );
}

#[test]
fn a_folded_default_from_another_file_still_names_the_file_again() {
    let ctx = dreammaker::Context::default();
    let mut pp = dreammaker::Preprocessor::from_buffer(
        &ctx,
        "test.dm".into(),
        "/proc/f(a)\n\ta = /datum/u::x + 1\n\ta = 2\n".to_owned(),
    );
    pp.push_file(
        "other.dm".into(),
        std::io::Cursor::new(b"/datum/u\n\tvar/x = 3\n".to_vec()),
    )
    .unwrap();
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .unwrap()
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: true,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: Some(&|_| "other.dm".to_owned()),
    };
    let code = dmasm_bytecode::format(&compile_proc(&source).unwrap().nodes);
    let code: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        code,
        [
            "DbgFile \"test.dm\"",
            "DbgLine 2",
            "PushInt 4",
            "SetVar arg(0)",
            "DbgFile \"test.dm\"",
            "DbgLine 3",
            "PushInt 2",
            "SetVar arg(0)",
            "End"
        ]
    );
}

fn records_with_default_from_other_file(expr: &str) -> Vec<String> {
    let ctx = dreammaker::Context::default();
    let mut pp = dreammaker::Preprocessor::from_buffer(
        &ctx,
        "test.dm".into(),
        format!("/proc/f(a)\n\ta = {expr}\n\ta = 2\n"),
    );
    pp.push_file(
        "other.dm".into(),
        std::io::Cursor::new(b"/datum/u\n\tvar/x = -4\n".to_vec()),
    )
    .unwrap();
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .unwrap()
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: true,
        index: None,
        byond: dmasm_compiler::ByondVersion::LATEST,
        file_names: Some(&|_| "other.dm".to_owned()),
    };
    dmasm_bytecode::format(&compile_proc(&source).unwrap().nodes)
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("Dbg"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_default_from_another_file_in_an_operand_folded_away_names_nothing() {
    let files = |expr: &str| {
        records_with_default_from_other_file(expr)
            .iter()
            .filter(|l| l.starts_with("DbgFile"))
            .count()
    };
    for expr in [
        "(1 ? -1 : /datum/u::x)",
        "(0 ? /datum/u::x : 2)",
        "(1 || /datum/u::x)",
        "(0 && /datum/u::x)",
        "(/datum/u::x && 0)",
        "((~(\"A,b,c\" ? -1 : /datum/u::x)) || 3)",
        "min(1, (1 ? 2 : /datum/u::x))",
    ] {
        assert_eq!(files(expr), 1, "{expr}");
    }
    for expr in [
        "/datum/u::x + 1",
        "(/datum/u::x ? 1 : 2)",
        "(/datum/u::x || 3)",
    ] {
        assert!(files(expr) > 1, "{}", expr);
    }
}

#[test]
fn a_constant_condition_from_another_file_names_the_line_again() {
    assert_eq!(
        records_with_default_from_other_file("(/datum/u::x ? a : 2)"),
        [
            "DbgFile \"test.dm\"",
            "DbgLine 2",
            "DbgFile \"test.dm\"",
            "DbgLine 2",
            "DbgLine 3"
        ]
    );
}

#[test]
fn a_fold_that_differs_by_platform_is_warned_about() {
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let warnings =
        |expr: &str, byond| warnings_for(&format!("/proc/f(a)\n\treturn {expr}\n"), byond);
    let warned = |expr: &str, what: &str| {
        let w = warnings(expr, latest);
        assert!(w.len() == 1 && w[0].contains(what), "{}: {:?}", expr, w);
    };
    let quiet = |expr: &str, byond| {
        let w = warnings(expr, byond);
        assert!(w.is_empty(), "{} on {:?}: {:?}", expr, byond, w);
    };
    warned(
        "arctan(2)",
        "`arctan(2)` is folded to 63.434948, matching DreamMaker on Windows",
    );
    warned(
        "arctan(2)",
        "with glibc 2.41 or later folds it to 63.43495)",
    );
    warned(
        "arccos(0.7)",
        "with glibc 2.41 or later folds it to 45.572994)",
    );
    warned("arctan(1, 2)", "`arctan(1, 2)` is folded to 63.434948");
    warned("arctan(16777215)", "folds it to 89.99999)");
    quiet("arctan(1)", latest);
    quiet("arcsin(0.5)", latest);
    quiet("arctan(a)", latest);
    quiet("arctan(2)", dmasm_compiler::ByondVersion::new(515, 1637));
    warned(
        "rgb(0, 60, 25, space = COLORSPACE_HSV)",
        "`rgb()` is folded to `#401919` following Linux DreamMaker's rounding",
    );
    warned(
        "rgb(h = 180, s = 60, l = 25)",
        "Windows or Linux x87 extended precision may round a channel differently",
    );
    quiet("rgb(0, 60, 26, space = COLORSPACE_HSV)", latest);
    quiet("rgb(127.5, 2, 3)", latest);
    quiet("rgb(0, 60, a, space = COLORSPACE_HSV)", latest);
    let old = dmasm_compiler::ByondVersion::new(515, 1637);
    let warned_on = |byond, expr: &str, expected: &str| {
        let compiled = compiled_of(&format!("/proc/f(a)\n\treturn {expr}\n"), "", "f", byond);
        assert!(
            compiled
                .warnings
                .iter()
                .any(|w| w.message.contains(expected)),
            "{expr} on {byond}: {:?}",
            compiled.warnings
        );
    };
    warned_on(
        old,
        "rgb(0, 60, 25, space = COLORSPACE_HSV)",
        "`rgb()` is folded to `#401919` following Linux DreamMaker's rounding",
    );
    warned_on(
        old,
        "rgb(0, 0, 70, space = COLORSPACE_HSV)",
        "`rgb()` is folded to `#b2b2b2` following Linux DreamMaker's rounding",
    );
    warned_on(
        old,
        "rgb(24, 100, 0.49019605, space = COLORSPACE_HSV)",
        "Windows or Linux x87 extended precision may round a channel differently",
    );
    warned_on(
        latest,
        "rgb(24, 100, 0.49019605, space = COLORSPACE_HSV)",
        "Windows or Linux x87 extended precision may round a channel differently",
    );
    warned_on(
        latest,
        "rgb(1e18, 100, 100, space = COLORSPACE_HSV)",
        "`rgb()` is folded to `#ffaa00` following Linux DreamMaker's rounding",
    );
    warned_on(
        latest,
        "rgb(1e20, 100, 100, space = COLORSPACE_HSV)",
        "Windows or Linux x87 extended precision may round a channel differently",
    );
    let transition = dmasm_compiler::ByondVersion::new(515, 1644);
    for space in ["COLORSPACE_HSV", "COLORSPACE_HSL", "COLORSPACE_HCY"] {
        for byond in [transition, latest] {
            for hue in ["999999", "-999999"] {
                quiet(&format!("rgb({hue}, 0, 26, space = {space})"), byond);
            }
            for hue in [
                "1000000",
                "-1000000",
                "1000001",
                "-1000001",
                "5000000",
                "-5000000",
                "10000000",
                "-10000000",
            ] {
                warned_on(
                    byond,
                    &format!("rgb({hue}, 0, 26, space = {space})"),
                    "Windows or Linux x87 extended precision may round a channel differently",
                );
            }
        }
        for hue in [
            "999999", "-999999", "1000000", "-1000000", "5000000", "-5000000",
        ] {
            quiet(&format!("rgb({hue}, 0, 26, space = {space})"), old);
        }
    }
    for hue in ["1000000", "-1000000", "10000000"] {
        quiet(&format!("rgb({hue}, 0, 26)"), latest);
        quiet(
            &format!("rgb({hue}, 0, 26, space = COLORSPACE_RGB)"),
            latest,
        );
    }
    quiet("rgb(0, 0, 71, space = COLORSPACE_HSV)", old);
}

#[test]
fn a_folded_angle_carries_both_values() {
    use dmasm_compiler::diagnostic::{Detail, Id};
    let compiled = compiled_of(
        "/proc/f()\n\treturn arctan(2)\n",
        "",
        "f",
        dmasm_compiler::ByondVersion::LATEST,
    );
    let [warning] = &compiled.warnings[..] else {
        panic!("{:?}", compiled.warnings);
    };
    assert_eq!(warning.id, Id::FoldedAngle);
    assert_eq!(
        warning.detail,
        Some(Detail::FoldedAngle {
            folded: 63.434948,
            rounded: 63.43495
        })
    );
}

fn compiled_of(
    code: &str,
    ty: &str,
    name: &str,
    byond: dmasm_compiler::ByondVersion,
) -> dmasm_compiler::compiler::CompiledProc {
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = if ty.is_empty() {
        tree.root()
    } else {
        tree.find(ty).unwrap()
    };
    let value = ty.get().procs.get(name).unwrap().value.last().unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty,
        name,
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    compile_proc(&source).unwrap()
}

fn warnings_of(
    code: &str,
    ty: &str,
    name: &str,
    byond: dmasm_compiler::ByondVersion,
) -> Vec<String> {
    let compiled = compiled_of(code, ty, name, byond);
    let warnings: Vec<String> = compiled.warnings.iter().map(ToString::to_string).collect();
    for bug in &compiled.byond_bugs {
        let text = match bug.line {
            Some(line) => format!("line {}: {}", line, bug.text),
            None => bug.text.clone(),
        };
        assert!(
            compiled
                .warnings
                .iter()
                .any(|w| w.id == bug.id && w.to_string().starts_with(&text)),
            "{:?}",
            warnings
        );
    }
    warnings
}

#[test]
fn warnings_about_byonds_bugs_are_told_from_the_rest() {
    let bugs = |code: &str, build| -> Vec<String> {
        let compiled = compiled_of(code, "", "f", dmasm_compiler::ByondVersion::new(516, build));
        compiled
            .byond_bugs
            .into_iter()
            .map(|bug| bug.text)
            .collect()
    };
    let pointer = "/proc/f(list/L)\n\treturn *L[1]\n";
    assert_eq!(
        bugs(pointer, 1688),
        [
            "`*p[i]`: from 516.1668, DreamMaker omits the index, causing a \"bad index\" error on \
          a list of pointers"
        ]
    );
    let weights = "/proc/f(a, b)\n\treturn pick(1; a, 0; b)\n";
    assert_eq!(
        bugs(weights, 1688),
        ["`pick()` ends with a zero-weight entry, for which DreamMaker generates a jump out of the proc"]
    );
    let divided = "/datum/proc/f(list/a, b = a.len/10)\n\treturn b\n";
    let compiled = compiled_of(
        divided,
        "/datum",
        "f",
        dmasm_compiler::ByondVersion::new(516, 1688),
    );
    assert!(compiled.warnings[0]
        .to_string()
        .ends_with("drops the division, whereas dmasm performs the division"));
    assert!(compiled.byond_bugs[0].text.ends_with("drops the division"));
    assert_eq!(bugs(weights, 1689), [] as [String; 0]);
    let wide = "/proc/f(a)\n\treturn (-1e10) ^ a\n";
    assert_eq!(bugs(wide, 1688), [] as [String; 0]);
    let compiled = compiled_of(wide, "", "f", dmasm_compiler::ByondVersion::new(516, 1688));
    assert!(!compiled.warnings.is_empty());
}

#[test]
fn code_that_byond_gets_wrong_is_warned_about() {
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let v = |build| dmasm_compiler::ByondVersion::new(516, build);
    let warned = |code: &str, ty: &str, name: &str, byond, what: &str| {
        let w = warnings_of(code, ty, name, byond);
        assert!(
            w.iter().any(|w| w.contains(what)),
            "{} of {:?} on {:?}: {:?}",
            name,
            code,
            byond,
            w
        );
    };
    let quiet = |code: &str, ty: &str, name: &str, byond| {
        let w = warnings_of(code, ty, name, byond);
        assert!(
            w.is_empty(),
            "{} of {:?} on {:?}: {:?}",
            name,
            code,
            byond,
            w
        );
    };

    let labelled = |outer: &str, go_on: &str| {
        format!(
            "/proc/f()\n\t{outer}\n\t\tvar/i = 0\n\t\tinner:\n\t\t\tdo\n\t\t\t\ti++\n\
             \t\t\t\tif (i == 1)\n\t\t\t\t\t{go_on}\n\t\t\twhile (i < 2)\n"
        )
    };
    let counted = "for (var/j in 1 to 2)";
    warned(
        &labelled(counted, "continue inner"),
        "",
        "f",
        latest,
        "line 8: `continue inner`",
    );
    warned(
        &labelled("for (var/j = 1 to 2)", "continue inner"),
        "",
        "f",
        latest,
        "crashes the world",
    );
    quiet(&labelled(counted, "continue"), "", "f", latest);
    quiet(&labelled(counted, "break inner"), "", "f", latest);
    quiet(
        &labelled("for (var/j in list(1, 2))", "continue inner"),
        "",
        "f",
        latest,
    );
    quiet(
        "/proc/f()\n\tfor (var/j in 1 to 2)\n\t\tvar/i = 0\n\t\tinner:\n\t\t\twhile (i < 2)\n\
         \t\t\t\ti++\n\t\t\t\tcontinue inner\n",
        "",
        "f",
        latest,
    );

    let nested = |outer: &str, between: &str, inner: &str| {
        format!(
            "/proc/f()\n\t{outer}\n\t\ttry\n\t\t\t{between}\n\t\t\t\t{inner}\n\
             \t\t\t\t\tthrow 1\n\t\tcatch\n\t\t\treturn\n"
        )
    };
    let list = "for (var/a in list(1, 2))";
    warned(
        &nested(list, "if (1)", "for (var/b in list(1))"),
        "",
        "f",
        latest,
        "line 5: nested list loops separated by `try`",
    );
    warned(
        &nested(list, "for (var/c in 1 to 2)", "for (var/k, v in list(1))"),
        "",
        "f",
        latest,
        "can end the loop early, loop forever",
    );
    quiet(
        &nested(list, "if (1)", "for (var/b in 1 to 2)"),
        "",
        "f",
        latest,
    );
    quiet(
        &nested("for (var/a in 1 to 2)", "if (1)", "for (var/b in list(1))"),
        "",
        "f",
        latest,
    );
    quiet(
        "/proc/f()\n\tfor (var/a in list(1))\n\t\tfor (var/b in list(1))\n\t\t\ttry\n\
         \t\t\t\tthrow 1\n\t\t\tcatch\n\t\t\t\treturn\n",
        "",
        "f",
        latest,
    );
    quiet(
        "/proc/f()\n\tfor (var/a in list(1))\n\t\tfor (var/b in list(1))\n\t\t\treturn\n",
        "",
        "f",
        latest,
    );

    let pointer = "/proc/f()\n\tvar/v\n\tvar/list/L = list(&v)\n\treturn *L[1]\n";
    warned(pointer, "", "f", v(1668), "omits the index");
    quiet(pointer, "", "f", v(1667));

    let types = "/datum/t/proc/operator<<=(b)\n\treturn 1\n/datum/t/proc/operator>>=(b)\n\treturn 1\n\
                 /datum/t/proc/operator++()\n\treturn 1\n/datum/t/proc/operator--()\n\treturn 1\n\
                 /datum/t/proc/operator**(b)\n\treturn 1\n/datum/t/proc/operator*(b)\n\treturn 1\n\
                 /datum/t/proc/operator<=>(b)\n\treturn 0\n/datum/t/proc/operator~=(b)\n\treturn 0\n\
                 /datum/t/proc/operator~!(b)\n\treturn 1\n\
                 /datum/t/proc/operator+=(b)\n\treturn 1\n\
                 /datum/u/proc/operator**(b)\n\treturn 1\n\
                 /area/x/Uncross(atom/movable/O)\n\treturn 0\n/turf/x/Uncross(atom/movable/O)\n\treturn 0\n";
    for name in ["operator<<=", "operator>>="] {
        warned(types, "/datum/t", name, latest, "discards the result");
    }
    warned(types, "/datum/t", "operator++", latest, "`a++` and `++a`");
    warned(types, "/datum/t", "operator--", latest, "`a--` and `--a`");
    warned(
        types,
        "/datum/t",
        "operator**",
        latest,
        "calls `operator*(a)`",
    );
    quiet(types, "/datum/u", "operator**", latest);
    quiet(types, "/datum/t", "operator*", latest);
    quiet(types, "/datum/t", "operator+=", latest);
    warned(types, "/datum/t", "operator<=>", v(1674), "list.Find(x)");
    quiet(types, "/datum/t", "operator<=>", v(1673));
    for name in ["operator~=", "operator~!"] {
        warned(types, "/datum/t", name, v(1674), "discard the result");
        warned(types, "/datum/t", name, v(1688), "discard the result");
        quiet(types, "/datum/t", name, v(1673));
        quiet(types, "/datum/t", name, v(1689));
    }
    warned(types, "/area/x", "Uncross", v(1683), "ignores the result");
    quiet(types, "/area/x", "Uncross", v(1682));
    quiet(types, "/turf/x", "Uncross", latest);
}

fn warnings_for(code: &str, byond: dmasm_compiler::ByondVersion) -> Vec<String> {
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .unwrap()
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    compile_proc(&source)
        .unwrap()
        .warnings
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn deliberate_differences_and_copied_quirks_are_warned_about() {
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let v = |build| dmasm_compiler::ByondVersion::new(516, build);
    let warned = |code: &str, byond, what: &str| {
        let w = warnings_for(code, byond);
        assert!(
            w.iter().any(|w| w.contains(what)),
            "{:?} on {:?}: {:?}",
            code,
            byond,
            w
        );
    };
    let quiet = |code: &str, byond| {
        let w = warnings_for(code, byond);
        assert!(w.is_empty(), "{:?} on {:?}: {:?}", code, byond, w);
    };
    let types = "/datum/t\n\tvar/n = 1\n\tvar/list/L = list(1)\n\tvar/datum/t/o\n\tproc/g(x)\n";
    warned(
        "/proc/f(t = world.fps/10)\n\treturn t\n",
        latest,
        "parses it as a path",
    );
    quiet("/proc/f(t = 1/10)\n\treturn t\n", latest);
    warned(
        &format!("{types}/proc/f(datum/t/a, datum/t/b)\n\ta?.g(b?.n)?.n = 1\n"),
        latest,
        "dmasm uses `a`",
    );
    for line in [
        "a?.g().n = b.n",
        "a?.g(b.n).n = 1",
        "a?.L[1].n = b.n",
        "return a?.g(b.n).n",
    ] {
        warned(
            &format!("{types}/proc/f(datum/t/a, datum/t/b)\n\t{line}\n"),
            latest,
            "(`b`), whereas dmasm uses `a`",
        );
    }
    for line in ["a?.g().n = b", "return a?.g(b:n)", "return a?.g(b).n"] {
        quiet(&format!("{types}/proc/f(datum/t/a, b)\n\t{line}\n"), latest);
    }
    warned(
        &format!("{types}/proc/f(datum/t/a)\n\ta?.n ||= 1\n"),
        v(1672),
        "before 516.1673",
    );
    quiet(
        &format!("{types}/proc/f(datum/t/a)\n\ta?.n ||= 1\n"),
        v(1673),
    );
    let pointer = "/proc/f()\n\tvar/list/L = list(1, 2)\n\tvar/p = &L\n\t*p[1] = 5\n";
    warned(pointer, v(1668), "omits the index");
    quiet(pointer, v(1667));
    warned("/proc/f(x)\n\treturn (-1e10) ^ x\n", latest, "32-bit range");
    warned(
        "/proc/f()\n\treturn isnan(1)\n",
        v(1659),
        "the previous test flag",
    );
    quiet("/proc/f()\n\treturn isnan(1)\n", v(1672));
    warned(
        &format!("{types}/proc/f(datum/t/a, datum/t/b)\n\ta?.L[1] += b.n\n"),
        v(1684),
        "before 516.1685",
    );
    quiet(
        &format!("{types}/proc/f(datum/t/a, datum/t/b)\n\ta?.L[1] += b.n\n"),
        v(1685),
    );
    quiet(
        &format!("{types}/proc/f(datum/t/a)\n\ta?.L[1] += 2\n"),
        v(1684),
    );
}

#[test]
fn initial_of_a_static_field() {
    let src = "/obj/item\n\tvar/throwforce = 7\n\tvar/static/sv = 3\n\tvar/obj/item/other\n\
        /proc/a()\n\treturn initial(/obj/item::throwforce)\n\
        /proc/b()\n\treturn initial(/obj/item::sv)\n\
        /proc/c()\n\tvar/obj/item/I = new\n\treturn initial(I.other::throwforce)\n\
        /obj/item/proc/m()\n\treturn initial(src::throwforce)\n";
    assert_has(
        &compile(src, "", "a"),
        &[
            "PushVal /obj/item",
            "SetVar cache",
            "GetVar initial(cache[\"throwforce\"])",
            "Ret",
        ],
    );
    assert_has(
        &compile(src, "", "b"),
        &[
            "PushVal /obj/item",
            "SetVar cache",
            "GetVar initial(global(\"sv\"))",
            "Ret",
        ],
    );
    assert_has(
        &compile(src, "", "c"),
        &[
            "GetVar cache = local(0); cache[\"other\"]",
            "SetVar cache",
            "GetVar initial(cache[\"throwforce\"])",
        ],
    );
    assert_has(
        &compile(src, "/obj/item", "m"),
        &[
            "GetVar src",
            "SetVar cache",
            "GetVar initial(cache[\"throwforce\"])",
        ],
    );
}

#[test]
fn a_name_alone_on_its_line_that_a_goto_names_is_a_label() {
    let src = "/proc/f()\n\tvar/i = 0\n\tagain\n\ti++\n\tif (i < 5)\n\t\tgoto again\n\treturn i\n";
    let code = compile(src, "", "f");
    assert_eq!(
        code,
        "PushInt 0\nSetVar local(0)\nUSER_again:\nInc local(0)\nGetVar local(0)\nPushInt 5\nTl\nTest\nJz LAB_0002\nJmpLoop USER_again\nLAB_0002:\nLAB_0001:\nGetVar local(0)\nRet\nEnd"
    );
    let src = "/proc/f(L)\n\tout\n\tfor (var/x in L)\n\t\tif (x) goto out\n";
    let code = compile(src, "", "f");
    assert!(code.contains("USER_out:"), "{}", code);
    let code = compile("/proc/f(a)\n\ta\n\treturn 1\n", "", "f");
    assert!(!code.contains("USER_"), "{}", code);
}

#[test]
fn a_proc_of_the_world_s_never_calls_by_name() {
    let src = "/mob/proc/known()\n/proc/f(mob/M, x)\n\tM.known()\n\tM.unknown()\n\tx:unknown()\n";
    let code = compile(src, "", "f");
    assert!(!code.contains("CallName"), "{}", code);
    assert!(code.contains("dynamic_proc(\"known\")"), "{}", code);
    assert!(code.contains("dynamic_proc(\"unknown\")"), "{}", code);
}

fn dbg_lines(src: &str) -> Vec<String> {
    compile_with_lines(src)
        .into_iter()
        .filter(|l| l.starts_with("DbgLine"))
        .collect()
}

#[test]
fn the_first_line_is_the_first_with_anything_on_it() {
    let empty_macro = "#define EMPTY\n/proc/f()\n\tEMPTY\n\tvar/x\n\treturn x\n";
    assert_eq!(
        dbg_lines(empty_macro),
        ["DbgLine 3", "DbgLine 4", "DbgLine 5"]
    );
    let semicolon = "/proc/f()\n\t;\n\treturn 1\n";
    assert_eq!(dbg_lines(semicolon), ["DbgLine 2", "DbgLine 3"]);
    let doc_comment = "/proc/f()\n\t/// doc\n\treturn 1\n";
    assert_eq!(dbg_lines(doc_comment), ["DbgLine 3"]);
    let call_macro = "#define CALL(a, b) world.log << list(a, b)\n/proc/f()\n\tCALL(1,\n\t\t2)\n";
    assert_eq!(dbg_lines(call_macro), ["DbgLine 3", "DbgLine 4"]);
    let empty = "/proc/f()\n\t// nothing\n\n/proc/g()\n";
    assert_eq!(dbg_lines(empty), ["DbgLine 4"]);
    let before_a_type = "/proc/f()\n\n/datum\n\tvar/v\n";
    assert_eq!(dbg_lines(before_a_type), ["DbgLine 3"]);
}

#[test]
fn a_return_type_records_the_header_after_the_first_line() {
    let src = "/proc/f() as num\n\t// comment\n\treturn 1\n";
    assert_eq!(dbg_lines(src), ["DbgLine 3", "DbgLine 1", "DbgLine 3"]);
}

#[test]
fn an_assignment_operator_begins_with_dot_src() {
    let assigning = [
        "+=", "-=", "*=", "/=", "%=", "%%=", "&=", "|=", "^=", "<<=", ">>=", ":=", "++", "--",
    ];
    let others = [
        "+", "-", "*", "/", "%", "%%", "**", "&", "|", "^", "~", "<<", ">>", "<", ">", "<=", ">=",
        "~=", "~!", "[]", "[]=", "\"\"",
    ];
    let mut code = "/datum/d\n\tvar/n\n".to_owned();
    for op in assigning.iter().chain(&others) {
        code += &format!("/datum/d/proc/operator{op}(b = 1)\n\tn = b\n");
    }
    for op in assigning {
        let compiled = compile(&code, "/datum/d", &format!("operator{op}"));
        assert_has(
            &compiled,
            &[
                "SetVar arg(0)",
                "LAB_0000:",
                "GetVar src",
                "SetVar dot",
                "GetVar arg(0)",
            ],
        );
    }
    for op in others {
        let compiled = compile(&code, "/datum/d", &format!("operator{op}"));
        assert!(
            !compiled.contains("SetVar dot"),
            "operator{}:\n{}",
            op,
            compiled
        );
    }
}

#[test]
fn an_assignment_operator_records_the_header_for_dot_src() {
    let lines = |header: &str, body: &str| {
        let src = format!("/datum/d\n\tvar/n\n/datum/d/proc/{header}\n{body}/datum/d/proc/g()\n");
        let name = header.split('(').next().unwrap();
        compile_with_lines_of(&src, "/datum/d", name)
            .into_iter()
            .filter(|l| l.starts_with("DbgLine") || l.starts_with("SetVar dot"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines("operator+=(b)", "\tn = b\n"),
        ["DbgLine 4", "DbgLine 3", "SetVar dot", "DbgLine 4"]
    );
    assert_eq!(
        lines("operator+=(b = 1)", "\tn = b\n"),
        [
            "DbgLine 4",
            "DbgLine 3",
            "DbgLine 4",
            "DbgLine 3",
            "SetVar dot",
            "DbgLine 4"
        ]
    );
    assert_eq!(
        lines("operator+=(b = 1) as num", "\tn = b\n"),
        ["DbgLine 4", "DbgLine 3", "SetVar dot", "DbgLine 4"]
    );
    assert_eq!(
        lines("operator-=(b) as num", "\tn = b\n"),
        ["DbgLine 4", "DbgLine 3", "SetVar dot", "DbgLine 4"]
    );
    assert_eq!(
        lines("operator++()", ""),
        ["DbgLine 4", "DbgLine 3", "SetVar dot"]
    );
}

#[test]
fn lines_read_on_are_recorded_as_dreammaker_does() {
    let lines = |src: &str| dbg_lines(&format!("/proc/f(a, b)\n{src}"));
    assert_eq!(
        lines("\tf(1)\n\tvar/s = \"[a]\"\n\treturn s\n"),
        [
            "DbgLine 2",
            "DbgLine 3",
            "DbgLine 4",
            "DbgLine 3",
            "DbgLine 4"
        ]
    );
    assert_eq!(
        lines("\tif(a)\n\t\treturn \"[a]\"\n\treturn 1\n"),
        ["DbgLine 2", "DbgLine 4", "DbgLine 3", "DbgLine 4"]
    );
    assert_eq!(
        lines("\tfor(var/k, v in a)\n\t\tf(v)\n"),
        ["DbgLine 2", "DbgLine 3", "DbgLine 2", "DbgLine 3"]
    );
    assert_eq!(lines("\tf(1,\n\t\tb = 2)\n"), ["DbgLine 2", "DbgLine 3"]);
    assert_eq!(
        lines("\tif(f(1,\n\t\t2))\n\t\tf(3)\n"),
        ["DbgLine 2", "DbgLine 3", "DbgLine 2", "DbgLine 4"]
    );
    assert_eq!(lines("\ta = {\"x\n[a]\ny\"}\n"), ["DbgLine 2", "DbgLine 4"]);
    assert_eq!(lines("\ta = a \\\n\t\t+ 1\n"), ["DbgLine 2", "DbgLine 3"]);
    assert_eq!(
        lines("\ta = f(1,\n\t\t2) + 3\n"),
        ["DbgLine 2", "DbgLine 3", "DbgLine 2"]
    );
}

#[test]
fn a_scoped_chain_from_a_type_path_follows_the_declared_type_of_each_var() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\
                 /datum/settings\n\tvar/static/item_type = 5\n";
    for body in [
        "return /datum/config::settings::item_type",
        "return /datum/config::settings.item_type",
    ] {
        let src = format!("{types}/proc/f()\n\t{body}\n");
        assert_eq!(
            global_scopes(&src),
            ["Some(Type(\"/datum/settings\"))"],
            "{}",
            body
        );
    }
    let code = compile(
        &format!("{types}/proc/f()\n\treturn /datum/config::settings::item_type\n"),
        "",
        "f",
    );
    assert!(
        code.starts_with("GetVar global(\"item_type\")"),
        "reads more than the static:\n{}",
        code
    );
}

#[test]
fn a_scoped_static_after_a_computed_value_is_read_alone() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\tvar/static/own_type = 4\n\
                 /datum/config/proc/get()\n\treturn src\n\
                 /datum/settings\n\tvar/static/item_type = 5\n\
                 var/datum/config/config\nvar/list/configs = list(null)\n\
                 /proc/get_config() as /datum/config\n\treturn config\n\
                 /proc/get_untyped()\n\treturn null\n";
    for (body, read) in [
        ("return get_config()::settings::item_type", "item_type"),
        ("return configs[1]:settings::item_type", "item_type"),
        ("return get_untyped()::item_type", "item_type"),
        ("return config.get()::own_type", "own_type"),
        ("return config.get()::settings::item_type", "item_type"),
    ] {
        let code = compile(&format!("{types}/proc/f()\n\t{body}\n"), "", "f");
        assert!(
            code.starts_with(&format!("GetVar global(\"{read}\")\nRet")),
            "{}: reads more than the static:\n{}",
            body,
            code
        );
    }
    let body = "return get_config()?.settings::item_type";
    let code = compile(&format!("{types}/proc/f()\n\t{body}\n"), "", "f");
    assert_has(
        &code,
        &["PushCache", "GetVar global(\"item_type\")", "PopCache"],
    );
}

#[test]
fn a_scoped_static_after_a_safe_access_is_read_alone() {
    let types = "/datum/holder\n\tvar/datum/settings/b\n\tvar/list/l\n\
                 /datum/holder/proc/f() as /datum/settings\n\treturn b\n\
                 /datum/settings\n\tvar/static/x = 5\n\tvar/plain = 2\n\
                 /datum/settings/proc/f2() as /datum/settings\n\treturn src\n";
    for body in ["return a?.f()::x", "return a?.b.f2()::x", "return a?.b::x"] {
        let code = compile(
            &format!("{types}/proc/s(datum/holder/a)\n\t{body}\n"),
            "",
            "s",
        );
        assert_has(&code, &["PushCache", "GetVar global(\"x\")", "PopCache"]);
        assert!(
            !code.contains("Call"),
            "{}: calls before the static:\n{}",
            body,
            code
        );
    }
}

#[test]
fn a_scoped_var_after_a_safe_access_warns_where_dreammaker_reads_the_receivers() {
    let types = "/datum/holder\n\tvar/datum/settings/b\n\tvar/list/l\n\
                 /datum/holder/proc/f() as /datum/settings\n\treturn b\n\
                 /datum/holder/proc/g()\n\treturn b\n\
                 /datum/settings\n\tvar/static/x = 5\n\tvar/plain = 2\n";
    let warns = |body: &str| {
        let src = format!("{types}/proc/s(datum/holder/a)\n\t{body}\n");
        compiled_of(&src, "", "s", dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .iter()
            .any(|bug| bug.id == dmasm_compiler::diagnostic::Id::ByondSafeScopeReceiver)
    };
    for body in [
        "return a?.f()::plain",
        "return a?.l[1]::x",
        "return a?.b::plain",
        "return a?.g()::x",
    ] {
        assert!(warns(body), "{}", body);
    }
    for body in ["return a?.f()::x", "return a?.b::x", "return a.b::plain"] {
        assert!(!warns(body), "{}", body);
    }
}

#[test]
fn a_scoped_const_after_a_value_folds_as_the_code_finds_it() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\tvar/const/LIMIT = 3\n\
                 /datum/config/proc/refresh() as /datum/config\n\treturn src\n\
                 /datum/settings\n\tvar/const/KIND = 9\n\
                 /datum/later\n\tvar/const/LIMIT = 11\n\
                 var/datum/config/config\nvar/list/configs\n\
                 /proc/get_config() as /datum/config\n\treturn config\n";
    for (body, folded) in [
        ("return get_config()::LIMIT + 1", "PushInt 4"),
        ("return config.refresh()::LIMIT + 1", "PushInt 4"),
        ("return config.settings::KIND + 1", "PushInt 10"),
        ("return get_config()::settings::KIND + 1", "PushInt 10"),
        ("return configs[1]::LIMIT + 1", "PushInt 12"),
    ] {
        let code = compile(&format!("{types}/proc/f()\n\t{body}\n"), "", "f");
        assert!(
            code.starts_with(&format!("{folded}\nRet")),
            "{}: not folded to {}:\n{}",
            body,
            folded,
            code
        );
    }
}

#[test]
fn a_scoped_static_further_along_a_chain_leaves_out_the_calls_before_it() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\tvar/count = 0\n\
                 /datum/config/proc/refresh() as /datum/config\n\tcount++\n\treturn src\n\
                 /datum/settings\n\tvar/static/item_type = 7\n\tvar/datum/config/back\n\
                 /datum/settings/proc/refresh() as /datum/settings\n\treturn src\n\
                 var/datum/config/config\n";
    for body in [
        "return /datum/config::settings.refresh()::item_type",
        "return config?.refresh()::settings::item_type",
        "return config?.settings.back.refresh()::settings::item_type",
        "return config?.refresh().settings.refresh()::item_type",
    ] {
        let code = compile(&format!("{types}/proc/f()\n\t{body}\n"), "", "f");
        assert!(
            !code.contains("Call"),
            "{}: calls before the static:\n{}",
            body,
            code
        );
        assert!(
            code.contains("GetVar global(\"item_type\")"),
            "{}:\n{}",
            body,
            code
        );
    }
}

#[test]
fn a_scoped_read_from_a_path_that_names_no_type_is_refused() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\tvar/const/LIMIT = 3\n\
                 /datum/settings\n\tvar/datum/config/back\n\tvar/static/item_type = 7\n\
                 /datum/later\n\tvar/static/item_type = 13\n\tvar/const/LIMIT = 11\n";
    for body in [
        "return /datum/nothing.settings::item_type",
        "return /datum/nothing.settings::back::LIMIT",
        "return /datum/nothing.settings::back::LIMIT + 1",
    ] {
        let src = format!("{types}/proc/g()\n\t{body}\n");
        assert!(compile_error(&src).contains("::"), "{}", body);
    }
}

const SCOPED_TYPES: &str = "var/datum/config/config\n/datum/config\n\tvar/datum/settings/settings\n\tvar/const/LIMIT = 3\n\
                            \tvar/static/S = 5\n\
                            /datum/settings\n\tvar/datum/config/back\n\tvar/static/item_type = 7\n\
                            \tvar/plain = 4\n\
                            /datum/later\n\tvar/const/LIMIT = 11\n\tvar/static/S = 13\n\
                            \tvar/static/item_type = 17\n";

fn assert_scoped_reads(reads: &[(&str, &str)], folds: &[(&str, &str)]) {
    for (body, scope) in reads {
        let src = format!("{SCOPED_TYPES}/proc/f()\n\t{body}\n");
        let scopes = global_scopes(&src);
        assert!(
            scopes.contains(&format!("Some(Type(\"{scope}\"))"))
                && !scopes.iter().any(|s| s.contains("/datum/later")),
            "{}: {:?}",
            body,
            scopes
        );
    }
    for (body, folded) in folds {
        let code = compile(&format!("{SCOPED_TYPES}/proc/f()\n\t{body}\n"), "", "f");
        assert!(
            code.starts_with(&format!("{folded}\nRet")),
            "{}:\n{}",
            body,
            code
        );
    }
}

#[test]
fn a_scoped_read_from_a_searched_type_path_finds_the_type_it_names() {
    assert_scoped_reads(
        &[
            (
                "return /datum/config.settings::back::LIMIT",
                "/datum/config",
            ),
            ("return /datum/config.settings::back::S", "/datum/config"),
            (
                "return /datum/config.settings::item_type",
                "/datum/settings",
            ),
        ],
        &[
            (
                "return /datum/config.settings::back::LIMIT + 1",
                "PushInt 4",
            ),
            ("return /datum/config.settings::plain", "PushInt 4"),
        ],
    );
}

#[test]
fn a_scoped_read_from_a_parenthesised_type_path_finds_that_type() {
    assert_scoped_reads(
        &[
            ("return (/datum/config)::LIMIT", "/datum/config"),
            ("return (/datum/config)::S", "/datum/config"),
            (
                "return ((/datum/config))::settings::item_type",
                "/datum/settings",
            ),
            ("return (config)?.settings::item_type", "/datum/settings"),
        ],
        &[("return (/datum/config)::LIMIT + 1", "PushInt 4")],
    );
}

#[test]
fn an_astype_of_a_scoped_var_casts_to_its_declared_type() {
    let types = "/datum/config\n\tvar/datum/settings/settings\n\
                 /datum/config/proc/refresh() as /datum/config\n\treturn src\n\
                 /datum/settings\n\tvar/datum/config/back\n\
                 var/datum/config/config\n";
    for (body, cast) in [
        ("return astype(config::settings)", "/datum/settings"),
        ("return astype(/datum/config::settings)", "/datum/settings"),
        (
            "return astype(config.refresh()::settings)",
            "/datum/settings",
        ),
        ("return astype(config::settings::back)", "/datum/config"),
    ] {
        let code = compile(&format!("{types}/proc/f()\n\t{body}\n"), "", "f");
        assert!(
            code.contains(&format!("PushVal {cast}\nAsType")),
            "{}: doesn't cast to {}:\n{}",
            body,
            cast,
            code
        );
    }
}

#[test]
fn a_discarded_call_is_a_call_statement() {
    let head =
        "/datum/var/datum/d\n/datum/var/x\n/datum/proc/g()\n/datum/proc/f(datum/a, list/l)\n";
    for (body, want) in [
        (
            "\ta.g()\n",
            "CallStatement cache = arg(0); dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\t(a.g())\n",
            "Call cache = arg(0); dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\tg()\n",
            "CallStatement cache = src; dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\tl[1].g()\n",
            "GetVar arg(1);PushInt 1;ListGet;SetVar cache;PushCache;PopCache;Call dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\tl[1].d.g()\n",
            "GetVar arg(1);PushInt 1;ListGet;SetVar cache;PushCache;PopCache;Call cache = cache[\"d\"]; dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\ta.g().d.g()\n",
            "Call cache = arg(0); dynamic_proc(\"g\") 0;SetVar cache;PushCache;PopCache;Call cache = cache[\"d\"]; dynamic_proc(\"g\") 0;Pop;End",
        ),
        (
            "\ta.g().x\n",
            "Call cache = arg(0); dynamic_proc(\"g\") 0;SetVar cache;GetVar cache[\"x\"];Pop;End",
        ),
        (
            "\tg().x\n",
            "Call cache = src; dynamic_proc(\"g\") 0;SetVar cache;GetVar cache[\"x\"];Pop;End",
        ),
    ] {
        let code = compile(&format!("{head}{body}"), "/datum", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn a_comparison_leaves_its_result_in_the_test_flag() {
    for (body, want) in [
        ("\ta in b\n", "GetVar arg(1);GetVar arg(0);IsIn Value;End"),
        ("\ta == b\n", "GetVar arg(0);GetVar arg(1);Teq;Pop;GetFlag;Pop;End"),
        (
            "\tcmptext(a, b)\n",
            "GetVar arg(0);GetVar arg(1);CmpText;Pop;GetFlag;Pop;End",
        ),
        (
            "\tif ((a in b))\n\t\treturn 1\n",
            "GetVar arg(1);GetVar arg(0);IsIn Value;Jz LAB_0001;PushInt 1;Ret;LAB_0001:;LAB_0000:;End",
        ),
        (
            "\tif (TRUE && (a in b))\n\t\treturn 1\n",
            "GetVar arg(1);GetVar arg(0);IsIn Value;GetFlag;Test;Jz LAB_0001;PushInt 1;Ret;LAB_0001:;LAB_0000:;End",
        ),
        (
            "\treturn (a == b) ? 1 : 2\n",
            "GetVar arg(0);GetVar arg(1);Teq;Pop;Jz LAB_RHS_0005;PushInt 1;Jmp LAB_END_0005;LAB_RHS_0005:;PushInt 2;LAB_END_0005:;Ret;End",
        ),
        (
            "\treturn (a in b):x\n",
            "GetVar arg(1);GetVar arg(0);IsIn Value;GetFlag;SetVar cache;GetVar cache[\"x\"];Ret;End",
        ),
        (
            "\treturn (a in b):s\n/datum/t\n\tvar/static/s\n",
            "GetVar arg(1);GetVar arg(0);IsIn Value;GetFlag;SetVar cache;GetVar global(\"s\");Ret;End",
        ),
    ] {
        let code = compile(&format!("/proc/f(a, b)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn a_scoped_static_followed_by_a_field_or_call_is_read_into_the_cache() {
    let types =
        "/datum/u\n\tvar/x\n/datum/u/proc/g(a)\n/datum/t\n\tvar/static/datum/u/s\n\tvar/datum/t/o\n";
    for (body, want) in [
        (
            "\treturn a::s.x\n",
            "GetVar global(\"s\");SetVar cache;GetVar cache[\"x\"];Ret;End",
        ),
        (
            "\ta::s.x = 1\n",
            "PushInt 1;GetVar global(\"s\");SetVar cache;SetVar cache[\"x\"];End",
        ),
        (
            "\ta::s.g(a)\n",
            "GetVar global(\"s\");SetVar cache;PushCache;GetVar arg(0);PopCache;Call dynamic_proc(\"g\") 1;Pop;End",
        ),
        ("\treturn a::s\n", "GetVar global(\"s\");Ret;End"),
        (
            "\treturn a?.o::s.g(a)\n",
            "GetVar arg(0);SetCacheJmpIfNull LAB_0001;PushCache;GetVar global(\"s\");SetVar cache;PushCache;GetVar arg(0);PopCache;Call dynamic_proc(\"g\") 1;PopCache;LAB_0001:;Ret;End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn vars_named_alone_in_a_global_proc_reads_the_global_vars_list() {
    for (body, want) in [
        ("\treturn vars\n", "GetVar global(\"vars\");Ret;End"),
        (
            "\treturn vars[\"gv\"]\n",
            "GetVar global(\"vars\");PushVal \"gv\";ListGet;Ret;End",
        ),
    ] {
        let code = compile(&format!("var/gv = 1\n/proc/f()\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn global_names_only_a_global_declared_at_the_root() {
    let declared = "var/gv = 1\nvar/const/GC = 2\n/datum/q\n\tvar/static/ts = 1\n\tvar/global/tg = 2\n/datum/q/proc/m()\n\tvar/static/ms = 1\n\tvar/global/mg = 2\n\treturn ms + mg\n/proc/p()\n\tvar/static/ps = 1\n\treturn ps\n";
    for (body, name) in [
        ("\tglobal.type = 1\n", "global.type"),
        ("\tglobal.parent_type = 1\n", "global.parent_type"),
        ("\treturn global.ts\n", "global.ts"),
        ("\treturn global.tg\n", "global.tg"),
        ("\treturn global.ms\n", "global.ms"),
        ("\treturn global.mg\n", "global.mg"),
        ("\treturn global.ps\n", "global.ps"),
        ("\treturn global.undeclared\n", "global.undeclared"),
        ("\treturn global:ts\n", "global:ts"),
    ] {
        assert_eq!(
            compile_error(&format!("{declared}/proc/g()\n{body}")),
            format!("line 14: undefined variable: {name}"),
            "{body}"
        );
    }
    for (body, want) in [
        ("\treturn global.gv\n", "GetVar global(\"gv\")"),
        ("\treturn global:gv\n", "GetVar global(\"gv\")"),
        ("\treturn global.GC\n", "GetVar global(\"GC\")"),
        ("\treturn global.FLOAT_LAYER\n", "FLOAT_LAYER"),
        ("\treturn global.vars[\"gv\"]\n", "GetVar global(\"vars\")"),
    ] {
        let code = compile(&format!("{declared}/proc/f()\n{body}"), "", "f");
        assert!(code.contains(want), "{}: {}", body, code);
    }
}

#[test]
fn a_write_to_a_builtin_const_var_is_refused() {
    let types = "/datum/q\n\tvar/plain\n\tvar/static/datum/q/held\n";
    for (ty, body, name) in [
        ("/datum/q", "\tsrc.type = 1\n", "type"),
        ("/datum/q", "\ttype = 1\n", "type"),
        ("/datum/q", "\tparent_type = 1\n", "parent_type"),
        ("/datum/q", "\tvars = 1\n", "vars"),
        ("/datum/q", "\tsrc.vars = 1\n", "vars"),
        ("", "\ta.type = 1\n", "type"),
        ("", "\ta.vars = 1\n", "vars"),
        ("", "\ta.parent_type = 1\n", "parent_type"),
        ("", "\tl.type = 1\n", "type"),
        ("", "\tl.vars = 1\n", "vars"),
        ("", "\tworld.vars = 1\n", "vars"),
        ("", "\tu:type = 1\n", "type"),
        ("", "\ta:type = 1\n", "type"),
        ("", "\ta.type++\n", "type"),
        ("", "\t--a.type\n", "type"),
        ("", "\ta.type += 1\n", "type"),
        ("", "\ta.vars += 1\n", "vars"),
        ("", "\ta.type ||= 1\n", "type"),
        ("", "\treturn &a.type\n", "type"),
        ("", "\treturn *a.type\n", "type"),
        ("", "\ta?.type = 1\n", "type"),
        ("", "\ta?.type := 1\n", "type"),
        ("", "\ta::type++\n", "type"),
        ("", "\ta::vars += 1\n", "vars"),
        ("", "\ta?.vars = 1\n", "vars"),
        ("", "\ta?:type = 1\n", "type"),
        ("", "\treturn a?.type++\n", "type"),
        ("", "\tu = ++a?.type\n", "type"),
        ("", "\tu = a?.type--\n", "type"),
        ("", "\treturn a::held?.type++\n", "type"),
    ] {
        let code = format!("{types}{ty}/proc/g(datum/q/a, list/l, u)\n{body}");
        let line = 5;
        assert_eq!(
            compile_error_in(&code, ty),
            format!("line {line}: cannot change constant variable: {name}"),
            "{body}"
        );
    }
    for (body, want) in [
        ("\ta.vars[\"plain\"] = 1\n", "ListSet"),
        ("\ta.vars.len = 0\n", "cache[\"len\"]"),
        ("\ta.tag = 1\n", "cache[\"tag\"]"),
        (
            "\treturn a.type\n",
            "GetVar cache = local(0); cache[\"type\"]",
        ),
    ] {
        let code = compile(
            &format!("{types}/proc/f()\n\tvar/datum/q/a = new\n{body}"),
            "",
            "f",
        );
        assert!(
            code.replace('\n', "; ").contains(want),
            "{}: {}",
            body,
            code
        );
    }
}

#[test]
fn a_write_to_a_const_global_is_refused() {
    let globals =
        "var/const/GC = 1\nvar/gv = 1\n/datum/t\n\tvar/const/c = 2\n\tvar/const/list/cl\n";
    for body in [
        "\tglobal.vars = list()\n",
        "\tglobal.vars += 1\n",
        "\tglobal.vars++\n",
        "\treturn &global.vars\n",
        "\treturn *global.vars\n",
        "\tvars = list()\n",
        "\treturn *vars\n",
        "\tGC = 2\n",
        "\tglobal.GC ||= 2\n",
        "\tfor (GC in list(1))\n",
        "\treturn &GC\n",
        "\treturn *GC\n",
        "\t*GC = 2\n",
        "\ta::c = 3\n",
        "\tvar/const/L = 1\n\tL = 2\n",
        "\tvar/const/L = 1\n\treturn &L\n",
        "\tvar/const/L = 1\n\treturn *L\n",
        "\tvar/static/const/SL = 1\n\tSL = 2\n",
    ] {
        let code = format!("{globals}/proc/g(datum/t/a)\n{body}");
        let line = 7 + body.lines().count() - 1;
        assert_eq!(
            compile_error(&code),
            format!("line {line}: expected an assignable expression"),
            "{body}"
        );
    }
    for (body, want) in [
        ("\tglobal.vars[\"gv\"] = 2\n", "ListSet"),
        ("\tglobal.gv = 2\n", "SetVar global(\"gv\")"),
        ("\ta::cl[1] = 2\n", "GetVar global(\"cl\")"),
        (
            "\tif (gv)\n\t\tvar/const/L = 1\n\t\treturn L\n\telse\n\t\tvar/static/L = 2\n\t\tL = 3\n",
            "SetVar global(\"L\")",
        ),
        (
            "\tif (gv)\n\t\tvar/static/L = 2\n\t\tL = 3\n\telse\n\t\tvar/const/L = 1\n\t\treturn L\n",
            "SetVar global(\"L\")",
        ),
    ] {
        let code = compile(&format!("{globals}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert!(code.contains(want), "{}: {}", body, code);
    }
}

#[test]
fn a_catch_into_a_const_a_path_or_several_parameters_is_refused() {
    let catch = |target: &str| format!("\ttry\n\t\tthrow 1\n\tcatch({target})\n");
    let globals = "var/const/GC = 1\n";
    for (body, error) in [
        (catch("GC"), "line 3: expected an assignable expression"),
        (catch("vars"), "line 3: expected an assignable expression"),
        (
            catch("var/const/c"),
            "line 3: expected an assignable expression",
        ),
        (
            catch("var/static/const/c"),
            "line 3: expected an assignable expression",
        ),
        (
            catch("var/list/const/c"),
            "line 3: expected an assignable expression",
        ),
        (
            format!("\tvar/e = 1\n{}", catch("var/e")),
            "line 4: duplicate definition of `e`",
        ),
        (
            format!(
                "\tvar/static/e = 1\n\tif (e)\n\t{}",
                catch("var/e").replace("\n\t", "\n\t\t")
            ),
            "line 5: duplicate definition of `e`",
        ),
        (
            format!("{}{}", catch("var/e"), catch("var/datum/e")),
            "line 6: duplicate definition of `e`",
        ),
        (
            format!("\tvar/const/L = 1\n{}", catch("L")),
            "line 4: expected an assignable expression",
        ),
        (catch("obj/o"), "line 3: expected an assignable expression"),
        (catch("GC + 1"), "line 3: expected an assignable expression"),
        (catch("/GC"), "line 3: expected an assignable expression"),
        (
            "\ttry\n\t\tthrow 1\n\tcatch(var/a, var/b)\n".to_owned(),
            "line 3: `catch` takes at most one parameter",
        ),
        (
            "\ttry\n\t\tthrow 1\n\tcatch(var/a, GC)\n".to_owned(),
            "line 3: `catch` takes at most one parameter",
        ),
    ] {
        let code = format!("{globals}/proc/g()\n{body}");
        assert_eq!(compile_error(&code), error, "{body}");
    }
    assert_eq!(
        compile_error(&format!("/proc/g(e)\n{}", catch("var/e"))),
        "line 2: duplicate definition of `e`"
    );
}

#[test]
fn a_catch_stores_into_a_place_that_needs_no_evaluation() {
    let src = "/datum/t\n\tvar/n\n/proc/f(datum/t/a)\n\ttry\n\t\tthrow 1\n\tcatch(a.n)\n/proc/g(q)\n\ttry\n\t\tthrow 1\n\tcatch(*q)\n/proc/j(datum/t/a)\n\ttry\n\t\tthrow 1\n\tcatch(((a.n)))\n/proc/k()\n\ttry\n\t\tthrow 1\n\tcatch((var/e))\n\treturn e\n";
    for (name, want) in [
        ("f", "SetVar cache = arg(0); cache[\"n\"]"),
        ("g", "SetVar *arg(0)"),
        ("j", "SetVar cache = arg(0); cache[\"n\"]"),
        ("k", "SetVar local(0)"),
    ] {
        let code = compile(src, "", name);
        assert!(code.contains(want), "{}: {}", name, code);
    }
}

#[test]
fn a_catch_parameter_dreammaker_does_not_store_into_is_unsupported() {
    let globals = "var/datum/t/gt\nvar/const/GC = 1\n/datum/t\n\tvar/n\n\tvar/list/l\n\tproc/g()\n\t\treturn src\n";
    for target in [
        "-(a = 2)",
        "var/e = f()",
        "a++",
        "a.n = a.nosuch",
        "list(a)",
        "length(L)",
        "-(var/e)",
        "list(var/e)",
        "L[1]",
        "a.g().n",
        "(a).n",
        "a?.n",
        "::gt.n",
        "null",
        "..()",
        "var/list/e[3]",
        "var/e.",
        "global",
        "var/global",
        "list(global)",
    ] {
        let code =
            format!("{globals}/proc/g(datum/t/a, list/L)\n\ttry\n\t\tthrow 1\n\tcatch({target})\n");
        let error = compile_error(&code);
        assert!(
            error.starts_with("line 9: unsupported: "),
            "{}: {}",
            target,
            error
        );
    }
    for target in [
        "a.n",
        "a:n",
        "*a",
        "::gt",
        "global.gt",
        "var/e",
        "var/static/e",
    ] {
        let code =
            format!("{globals}/proc/f(datum/t/a, list/L)\n\ttry\n\t\tthrow 1\n\tcatch({target})\n");
        let compiled = compile_f_on(&code, dmasm_compiler::ByondVersion::LATEST).expect(&code);
        assert!(!compiled.contains("cache_key"), "{}", target);
    }
}

#[test]
fn a_local_declared_again_while_its_name_is_visible_is_refused() {
    let list = "\tvar/list/L = list(1)\n";
    for (body, error) in [
        (
            "\tvar/e = 1\n\tvar/e = 2\n".to_owned(),
            "line 3: duplicate definition of `e`",
        ),
        (
            "\tvar/e = 1\n\tif (e)\n\t\tvar/e = 2\n".to_owned(),
            "line 4: duplicate definition of `e`",
        ),
        (
            "\tvar/static/e = 1\n\tvar/e = 2\n".to_owned(),
            "line 3: duplicate definition of `e`",
        ),
        (
            "\tvar/e = 1\n\tvar/static/e = 2\n".to_owned(),
            "line 3: duplicate definition of `e`",
        ),
        (
            "\tvar/e = 1\n\tvar/const/e = 2\n".to_owned(),
            "line 3: duplicate definition of `e`",
        ),
        (
            "\tvar/a = 1, a = 2\n".to_owned(),
            "line 2: duplicate definition of `a`",
        ),
        (
            "\tvar/e = 1\n\tspawn()\n\t\tvar/e = 2\n".to_owned(),
            "line 4: duplicate definition of `e`",
        ),
        (
            "\tvar/e = 1\n\tswitch (e)\n\t\tif (1)\n\t\t\tvar/e = 2\n".to_owned(),
            "line 5: duplicate definition of `e`",
        ),
        (
            "\ttry\n\t\tthrow 1\n\tcatch(var/e)\n\tvar/e = 2\n".to_owned(),
            "line 5: duplicate definition of `e`",
        ),
        (
            "\ttry\n\t\tthrow 1\n\tcatch(var/e)\n\t\tvar/e = 2\n".to_owned(),
            "line 5: duplicate definition of `e`",
        ),
        (
            format!("{list}\tvar/i = 1\n\tfor (var/i in L)\n\t\tbreak\n"),
            "line 4: duplicate definition of `i`",
        ),
        (
            "\tvar/i = 1\n\tfor (var/i = 0, i < 2, i++)\n\t\tbreak\n".to_owned(),
            "line 3: duplicate definition of `i`",
        ),
        (
            "\tvar/i = 1\n\tfor (var/i in 1 to 2)\n\t\tbreak\n".to_owned(),
            "line 3: duplicate definition of `i`",
        ),
        (
            format!("{list}\tfor (var/i in L)\n\t\tvar/i = 2\n"),
            "line 4: duplicate definition of `i`",
        ),
        (
            format!("{list}\tvar/k = 1\n\tfor (var/k, v in L)\n\t\tbreak\n"),
            "line 4: duplicate definition of `k`",
        ),
        (
            format!("{list}\tvar/v = 1\n\tfor (var/k, v in L)\n\t\tbreak\n"),
            "line 4: duplicate definition of `v`",
        ),
    ] {
        let body: &str = &body;
        let code = format!("/proc/g()\n{body}");
        assert_eq!(compile_error(&code), error, "{body}");
    }
    assert_eq!(
        compile_error("/proc/g(e)\n\tvar/e = 2\n"),
        "line 2: duplicate definition of `e`"
    );
    assert_eq!(
        compile_error("/proc/g(i)\n\tfor (var/i in 1 to 2)\n\t\tbreak\n"),
        "line 2: duplicate definition of `i`"
    );
}

#[test]
fn a_local_may_reuse_the_name_of_one_whose_block_has_ended() {
    for body in [
        "\tif (gv)\n\t\tvar/e = 1\n\t\tgv = e\n\tvar/e = 2\n\treturn e\n",
        "\tif (gv) var/e = 1\n\tvar/e = 2\n\treturn e\n",
        "\tfor (var/i in 1 to 2)\n\t\tgv = i\n\tfor (var/i in 1 to 2)\n\t\tgv = i\n\tvar/i = 3\n\treturn i\n",
        "\tif (gv)\n\t\tvar/e = 1\n\t\tgv = e\n\telse\n\t\tvar/e = 2\n\t\tgv = e\n",
        "\tif (gv)\n\t\tvar/e = 1\n\t\tgv = e\n\tif (gv)\n\t\tvar/static/e = 2\n\t\tgv = e\n",
    ] {
        let code = format!("var/gv\n/proc/f()\n{body}");
        compile(&code, "", "f");
    }
}

#[test]
fn changing_a_scoped_static_in_place_first_evaluates_the_expression_before_it() {
    let types = "/datum/t\n\tvar/static/n\n/proc/mk() as /datum/t\n";
    for (body, want) in [
        (
            "\tmk()::n++\n",
            "CallGlob 0 /proc/mk;SetVar cache;Inc global(\"n\");End",
        ),
        (
            "\tmk()::n += 2\n",
            "PushInt 2;CallGlob 0 /proc/mk;SetVar cache;AugAdd global(\"n\");End",
        ),
        (
            "\treturn mk()::n--\n",
            "CallGlob 0 /proc/mk;SetVar cache;PostDec global(\"n\");Ret;End",
        ),
        (
            "\tmk()::n ||= 2\n",
            "CallGlob 0 /proc/mk;SetVar cache;GetVar global(\"n\");Test;Jnz LAB_0000;PushInt 2;SetVar global(\"n\");LAB_0000:;End",
        ),
        ("\tmk()::n = 2\n", "PushInt 2;SetVar global(\"n\");End"),
        ("\treturn mk()::n\n", "GetVar global(\"n\");Ret;End"),
    ] {
        let code = compile(&format!("{types}/proc/f()\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn deleting_a_scoped_static_or_a_chain_through_one_clears_it_first() {
    let types = "/datum/t\n\tvar/static/datum/t/s\n\tvar/datum/t/d\n";
    for (body, want) in [
        (
            "\tdel a::s\n",
            "GetVar global(\"s\");PushVal null;SetVar global(\"s\");Del;End",
        ),
        (
            "\tdel a::s.d\n",
            "GetVar global(\"s\");SetVar cache;GetVar cache[\"d\"];PushVal null;GetVar global(\"s\");SetVar cache;SetVar cache[\"d\"];Del;End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn a_write_through_a_safe_chain_reaches_a_scoped_static() {
    let types = "/datum/t\n\tvar/static/n\n\tvar/static/datum/t/s\n\tvar/datum/t/o\n\tvar/x\n";
    for (body, want) in [
        (
            "\ta?.o::s.x = 1\n",
            "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;PushInt 1;GetVar global(\"s\");SetVar cache;SetVar cache[\"x\"];PopCache;LAB_0001:;End",
        ),
        (
            "\ta?.o::s.x++\n",
            "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;GetVar global(\"s\");SetVar cache;Inc cache[\"x\"];PopCache;LAB_0001:;End",
        ),
        (
            "\ta?.o::s.x += 1\n",
            "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;PushInt 1;GetVar global(\"s\");SetVar cache;AugAdd cache[\"x\"];PopCache;LAB_0001:;End",
        ),
        (
            "\ta?.o::n = 1\n",
            "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;PushInt 1;SetVar global(\"n\");PopCache;LAB_0001:;End",
        ),
        (
            "\ta?.o::n++\n",
            "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;GetVar cache[\"o\"];SetVar cache;Inc global(\"n\");PopCache;LAB_0001:;End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn deleting_through_a_safe_chain_clears_the_place_when_the_chain_reaches_it() {
    let types = "/datum/t\n\tvar/static/datum/t/s\n\tvar/datum/t/o\n\tvar/datum/t/d\n";
    for (body, want) in [
        (
            "\tdel a?.o.d\n",
            "GetVar arg(0);SetCacheJmpIfNull LAB_0001;GetVar cache = cache[\"o\"]; cache[\"d\"];LAB_0001:;PushVal null;GetVar arg(0);SetCachePopJmpIfNull LAB_0003;SetVar cache = cache[\"o\"]; cache[\"d\"];LAB_0003:;Del;End",
        ),
        (
            "\tdel a?.o::s\n",
            "GetVar arg(0);SetCacheJmpIfNull LAB_0001;PushCache;GetVar global(\"s\");PopCache;LAB_0001:;PushVal null;GetVar arg(0);SetCachePopJmpIfNull LAB_0003;PushCache;PopCache;SetVar global(\"s\");LAB_0003:;Del;End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn an_increment_of_a_parenthesised_place_compiles_when_its_value_is_used() {
    let types = "/datum/t\n\tvar/x\n";
    for (body, want) in [
        ("\treturn (v)++\n", "PostInc arg(1);Ret;End"),
        (
            "\treturn --(a.x)\n",
            "PreDec cache = arg(0); cache[\"x\"];Ret;End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a, v)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn dereferencing_a_field_marks_only_the_last_field() {
    let types = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n";
    for (body, want) in [
        (
            "\treturn *a.o.v\n",
            "GetVar cache = arg(0); cache = cache[\"o\"]; *cache[\"v\"];Ret;End",
        ),
        (
            "\t*a.v = 2\n",
            "PushInt 2;SetVar cache = arg(0); *cache[\"v\"];End",
        ),
    ] {
        let code = compile(&format!("{types}/proc/f(datum/t/a)\n{body}"), "", "f");
        assert_eq!(code.replace('\n', ";"), want, "{body}");
    }
}

#[test]
fn dereferencing_a_scoped_static_follows_the_target_build() {
    let src = "/datum/t\n\tvar/static/s\n/proc/f(datum/t/a)\n\treturn *a::s\n";
    let on = |build| compile_on(src, "", "f", dmasm_compiler::ByondVersion::new(516, build));
    assert_eq!(
        on(1668).replace('\n', ";"),
        "GetVar global(\"s\");SetVar cache_key;GetVar *cache_key;Ret;End"
    );
    assert_eq!(
        on(1667).replace('\n', ";"),
        "GetVar arg(0);SetVar cache;GetVar *global(\"s\");Ret;End"
    );
}

#[test]
fn dereferencing_an_increment_reads_the_place_where_dreammaker_does() {
    let src = "/datum/t\n\tvar/v\n/proc/f(datum/t/a, list/l, p)\n\treturn *p++\n\
               /proc/g(datum/t/a, list/l, p)\n\treturn *a.v--\n\
               /proc/h(datum/t/a, list/l, p)\n\treturn *l[1]++\n";
    let on = |name, build| {
        compile_on(src, "", name, dmasm_compiler::ByondVersion::new(516, build)).replace('\n', ";")
    };
    assert_eq!(on("f", 1689), "GetVar *arg(2);Ret;End");
    assert_eq!(
        on("g", 1689),
        "GetVar cache = arg(0); *cache[\"v\"];Ret;End"
    );
    assert_eq!(
        on("h", 1689),
        "GetVar arg(1);PushInt 1;SetVar cache_key;SetVar cache;PostInc cache[cache_key];SetVar cache_key;GetVar *cache_key;Ret;End"
    );
    assert_eq!(
        on("h", 1667),
        "GetVar arg(1);PushInt 1;SetVar cache_key;SetVar cache;GetVar *cache[cache_key];Ret;End"
    );
    let bugs: Vec<_> = compiled_of(src, "", "f", dmasm_compiler::ByondVersion::LATEST)
        .byond_bugs
        .into_iter()
        .map(|bug| bug.id)
        .collect();
    assert_eq!(
        bugs,
        [dmasm_compiler::diagnostic::Id::ByondDerefDropsOperator]
    );
}

#[test]
fn dereferencing_through_a_safe_chain_skips_the_dereference_on_null() {
    let src =
        "/datum/t\n\tvar/v\n/proc/f(datum/t/a)\n\treturn *a?.v\n/proc/g(datum/t/a)\n\t*a?.v += 1\n";
    let on = |name, build| {
        compile_on(src, "", name, dmasm_compiler::ByondVersion::new(516, build)).replace('\n', ";")
    };
    assert_eq!(on("f", 1668), "GetVar arg(0);SetCacheJmpIfNull LAB_0001;PushCache;GetVar *cache[\"v\"];PopCache;LAB_0001:;Ret;End");
    assert_eq!(on("f", 1667), "GetVar arg(0);SetCacheJmpIfNull LAB_0001;PushCache;PopCache;GetVar *cache[\"v\"];LAB_0001:;Ret;End");
    assert_eq!(on("g", 1668), "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;PushInt 1;AugAdd *cache[\"v\"];PopCache;LAB_0001:;End");
    assert_eq!(on("g", 1667), "GetVar arg(0);SetCachePopJmpIfNull LAB_0001;PushCache;PushInt 1;PopCache;AugAdd *cache[\"v\"];LAB_0001:;End");
}

#[test]
fn deleting_a_field_after_a_call_clears_it_by_evaluating_the_chain_again() {
    let src = "/datum/t\n\tvar/datum/t/d\n/datum/t/proc/g()\n\treturn src\n/proc/f(datum/t/a)\n\tdel a.g().d\n";
    assert_eq!(
        compile(src, "", "f").replace('\n', ";"),
        "Call cache = arg(0); dynamic_proc(\"g\") 0;SetVar cache;GetVar cache[\"d\"];PushVal null;Call cache = arg(0); dynamic_proc(\"g\") 0;SetVar cache;SetVar cache[\"d\"];Del;End"
    );
}

#[test]
fn assigning_into_a_safe_chain_skips_the_null_tests() {
    let src = "/datum/t\n\tvar/static/datum/t/s\n\tvar/datum/t/o\n\tvar/x\n\tvar/list/l\n\
               /datum/t/proc/g() as /datum/t\n\treturn src\n\
               /proc/f(datum/t/a)\n\ta?.x := 1\n\
               /proc/g(datum/t/a)\n\treturn (a?.o.x := 1)\n\
               /proc/h(datum/t/a)\n\ta?.g()?.x := 1\n\
               /proc/i(datum/t/a)\n\ta?.o::s := 1\n\
               /proc/j(list/l)\n\tl?[1] := 1\n";
    let code = |name| compile(src, "", name).replace('\n', ";");
    assert_eq!(
        code("f"),
        "PushInt 1;GetVar arg(0);SetVar cache;AssignInto cache[\"x\"];End"
    );
    assert_eq!(
        code("g"),
        "PushInt 1;GetVar arg(0);SetVar cache;AssignInto cache = cache[\"o\"]; cache[\"x\"];PushEval;Ret;End"
    );
    assert_eq!(
        code("h"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;PopCache;Call dynamic_proc(\"g\") 0;SetVar cache;AssignInto cache[\"x\"];End"
    );
    assert_eq!(
        code("i"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar cache[\"o\"];SetVar cache;PopCache;AssignInto global(\"s\");End"
    );
    assert_eq!(
        code("j"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar cache;PushInt 1;SetVar cache_key;SetVar cache;PopCache;AssignInto cache[cache_key];End"
    );
    for name in ["f", "g", "h", "i", "j"] {
        let bugs = compiled_of(src, "", name, dmasm_compiler::ByondVersion::LATEST).byond_bugs;
        assert!(bugs.is_empty(), "{}", name);
    }
}

#[test]
fn assigning_into_a_safe_chain_writes_its_own_target_after_another_object() {
    let src = "/datum/t\n\tvar/static/datum/t/s\n\tvar/datum/t/o\n\tvar/x\n\tvar/list/l\n\
               /datum/t/proc/m() as /datum/t\n\treturn o\n\
               /proc/f(datum/t/a)\n\ta?.o?.x := 1\n\
               /proc/g(datum/t/a)\n\ta?.o::s.x := 1\n\
               /proc/h(datum/t/a)\n\ta?.l[1] := 1\n\
               /proc/i(datum/t/a)\n\ta?.m().m().x := 1\n\
               /proc/j(datum/t/a)\n\ta?.l[1].m().x := 1\n";
    let code = |name| compile(src, "", name).replace('\n', ";");
    assert_eq!(
        code("f"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar cache[\"o\"];SetVar cache;AssignInto cache[\"x\"];PopCache;End"
    );
    assert_eq!(
        code("g"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar global(\"s\");SetVar cache;AssignInto cache[\"x\"];PopCache;End"
    );
    assert_eq!(
        code("h"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar cache[\"l\"];PushInt 1;SetVar cache_key;SetVar cache;AssignInto cache[cache_key];PopCache;End"
    );
    assert_eq!(
        code("i"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;Call dynamic_proc(\"m\") 0;SetVar cache;PushCache;PopCache;Call dynamic_proc(\"m\") 0;SetVar cache;AssignInto cache[\"x\"];PopCache;End"
    );
    assert_eq!(
        code("j"),
        "PushInt 1;GetVar arg(0);SetVar cache;PushCache;GetVar cache[\"l\"];PushInt 1;ListGet;SetVar cache;PushCache;PopCache;Call dynamic_proc(\"m\") 0;SetVar cache;AssignInto cache[\"x\"];PopCache;End"
    );
    for name in ["f", "g", "h", "i", "j"] {
        let bugs: Vec<_> = compiled_of(src, "", name, dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .into_iter()
            .map(|bug| bug.id)
            .collect();
        assert_eq!(
            bugs,
            [dmasm_compiler::diagnostic::Id::ByondSafeAssignIntoTarget],
            "{name}"
        );
    }
}

#[test]
fn issaved_and_initial_read_safe_chains_without_null_tests() {
    let src = "/datum/t\n\tvar/static/datum/t/s\n\tvar/datum/t/o\n\tvar/x\n\
               /proc/f(datum/t/a)\n\treturn issaved(a?.x)\n\
               /proc/g(datum/t/a)\n\treturn initial(a?.o::s.x)\n";
    assert_eq!(
        compile(src, "", "f").replace('\n', ";"),
        "GetVar arg(0);SetVar cache;GetVar issaved(cache[\"x\"]);Ret;End"
    );
    assert_eq!(compile(src, "", "g").replace('\n', ";"), "GetVar arg(0);SetVar cache;PushCache;GetVar global(\"s\");SetVar cache;PopCache;GetVar initial(cache[\"x\"]);Ret;End");
    let bugs: Vec<_> = compiled_of(src, "", "g", dmasm_compiler::ByondVersion::LATEST)
        .byond_bugs
        .into_iter()
        .map(|bug| bug.id)
        .collect();
    assert_eq!(
        bugs,
        [dmasm_compiler::diagnostic::Id::ByondSafeInitialReceiver]
    );
}

#[test]
fn a_bare_name_that_resolves_to_nothing_is_refused() {
    let types = "var/gv\n/datum/w\n\tvar/x\n\tvar/static/n\n\tvar/global/q\n";
    for (ty, body, name) in [
        ("", "\treturn undefinedthing\n", "undefinedthing"),
        ("", "\tundefinedthing = 1\n", "undefinedthing"),
        ("", "\tworld.log << undefinedthing\n", "undefinedthing"),
        ("", "\treturn undefinedthing.x\n", "undefinedthing"),
        ("/datum/w", "\treturn nonexistent\n", "nonexistent"),
        ("", "\treturn n\n", "n"),
        ("", "\treturn q\n", "q"),
        ("", "\treturn x\n", "x"),
        ("", "\treturn type\n", "type"),
    ] {
        let code = format!("{types}{ty}/proc/g()\n{body}");
        assert_eq!(
            compile_error_in(&code, ty),
            format!("line 7: undefined variable: {name}"),
            "{ty}{body}"
        );
    }
    for (ty, body, want) in [
        ("", "\treturn gv\n", "GetVar global(\"gv\")"),
        ("", "\treturn vars\n", "GetVar global(\"vars\")"),
        ("", "\treturn NORTH\n", "PushInt 1"),
        (
            "/datum/w",
            "\treturn x\n",
            "GetVar cache = src; cache[\"x\"]",
        ),
        ("/datum/w", "\treturn n\n", "GetVar global(\"n\")"),
        ("/datum/w", "\treturn q\n", "GetVar global(\"q\")"),
        (
            "/datum/w",
            "\treturn type\n",
            "GetVar cache = src; cache[\"type\"]",
        ),
        ("", "\tvar/static/s\n\treturn s\n", "GetVar global(\"s\")"),
    ] {
        let code = compile(&format!("{types}{ty}/proc/f()\n{body}"), ty, "f");
        assert!(
            code.replace('\n', "; ").contains(want),
            "{}{}: {}",
            ty,
            body,
            code
        );
    }
}

#[test]
fn a_field_no_declaration_allows_is_refused() {
    let types = "var/datum/w/gw\n/datum/w\n\tvar/x\n\tvar/u\n\tvar/list/l\n/datum/w/proc/m()\n";
    for (ty, body, name) in [
        ("", "\treturn a.nonexistent\n", ".nonexistent"),
        ("", "\ta.nonexistent = 1\n", ".nonexistent"),
        ("", "\treturn a?.nonexistent\n", ".nonexistent"),
        ("", "\ta?.nonexistent = 1\n", ".nonexistent"),
        ("", "\ta?.nonexistent := 1\n", ".nonexistent"),
        ("", "\treturn a:nonexistent\n", ":nonexistent"),
        ("", "\treturn L.nonexistent\n", ".nonexistent"),
        ("", "\treturn gw.nonexistent\n", ".nonexistent"),
        ("", "\treturn a.l.nonexistent\n", ".nonexistent"),
        ("", "\treturn a.m().nonexistent\n", ".nonexistent"),
        ("", "\treturn L[1].nonexistent\n", ".nonexistent"),
        ("", "\treturn get_step(a, 1).nonexistent\n", ".nonexistent"),
        ("/datum/w", "\treturn src.nonexistent\n", ".nonexistent"),
        ("", "\treturn u.type\n", ".type"),
        ("", "\treturn u.x\n", ".x"),
        ("", "\tu.nonexistent = 1\n", ".nonexistent"),
        ("", "\treturn u:nonexistent\n", ":nonexistent"),
        ("", "\treturn a.u.x\n", ".x"),
        ("", "\treturn a:u.x\n", ".x"),
        ("", "\treturn src.x\n", ".x"),
        ("", "\treturn vars.len\n", ".len"),
        ("", "\treturn global.vars.len\n", ".len"),
        ("", "\tglobal.vars.len = 0\n", ".len"),
        ("", "\treturn global.vars.nonexistent\n", ".nonexistent"),
        ("", "\treturn callee.nonexistent\n", ".nonexistent"),
    ] {
        let code = format!("{types}{ty}/proc/g(datum/w/a, list/L, u)\n{body}");
        assert_eq!(
            compile_error_in(&code, ty),
            format!("line 8: undefined variable: {name}"),
            "{ty}{body}"
        );
    }
    for (ty, body) in [
        ("", "\treturn u:x\n"),
        ("", "\treturn u:type\n"),
        ("", "\treturn u?:x\n"),
        ("", "\treturn a:x\n"),
        ("", "\treturn global.vars:len\n"),
        ("", "\tvar/list/G = global.vars\n\treturn G.len\n"),
        ("", "\tvar/G[5]\n\treturn G.len\n"),
        ("", "\treturn a.l.len\n"),
        ("", "\treturn L[1].x\n"),
        ("", "\treturn a.m().x\n"),
        ("", "\treturn args.len\n"),
        ("", "\treturn callee.args.len\n"),
        ("", "\treturn callee.proc.name\n"),
        ("", "\treturn callee.caller.name\n"),
        ("", "\treturn world.contents.len\n"),
        ("", "\treturn usr.ckey\n"),
        ("", "\treturn get_step(usr, 1).x\n"),
        ("", "\treturn (a || u).x\n"),
        ("", "\treturn new /datum/w().x\n"),
        ("", "\treturn \"abc\".len\n"),
        ("", "\t. = a\n\treturn (.).x\n"),
        ("/datum/w", "\treturn vars.len\n"),
        ("/datum/w", "\treturn src.x\n"),
        ("/atom", "\treturn appearance.loc\n"),
    ] {
        compile(
            &format!("{types}{ty}/proc/f(datum/w/a, list/L, u)\n{body}"),
            ty,
            "f",
        );
    }
}

#[test]
fn assign_into_through_a_safe_segment_with_several_calls_warns() {
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n/datum/t/proc/n() as /datum/t\n\treturn src\n\
               /proc/f(datum/t/a)\n\ta?.n().n()?.o.v := 1\n\
               /proc/h(datum/t/a)\n\treturn a?.n().n()?.v := 1\n";
    for name in ["f", "h"] {
        let bugs: Vec<_> = compiled_of(src, "", name, dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .into_iter()
            .map(|bug| bug.id)
            .collect();
        assert_eq!(
            bugs,
            [dmasm_compiler::diagnostic::Id::ByondSafeAssignIntoTarget],
            "{}",
            name
        );
    }
    let src = "/datum/t\n\tvar/v\n/datum/t/proc/n() as /datum/t\n\treturn src\n/proc/g(datum/t/a)\n\t*a?.n().n()?.v := 1\n";
    assert!(compile_error(src).contains(": unsupported: "));
}

#[test]
fn dereferences_of_non_static_scoped_variables_warn_before_516_1668() {
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n\
               /proc/f(datum/t/a)\n\treturn *a::v\n\
               /proc/g(datum/t/a)\n\treturn *a?.o::v\n\
               /proc/h(datum/t/a)\n\t*a::v = 1\n\
               /proc/r(datum/t/a)\n\treturn a::v\n";
    let bugs = |name: &str, byond| -> Vec<_> {
        compiled_of(src, "", name, byond)
            .byond_bugs
            .into_iter()
            .map(|bug| bug.id)
            .collect()
    };
    let old = dmasm_compiler::ByondVersion::new(515, 1637);
    let deref = [dmasm_compiler::diagnostic::Id::ByondScopedVariableDeref];
    for name in ["f", "g", "h"] {
        assert_eq!(bugs(name, old), deref, "{name}");
        assert!(
            bugs(name, dmasm_compiler::ByondVersion::LATEST).is_empty(),
            "{}",
            name
        );
    }
    assert!(bugs("r", old).is_empty());
}

#[test]
fn updates_of_non_static_scoped_variables_warn() {
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n\tvar/static/datum/t/s\n\
               /proc/f(datum/t/a)\n\ta::v++\n\
               /proc/g(datum/t/a)\n\ta?.o::v += 1\n\
               /proc/i(datum/t/a)\n\ta::v := 1\n\
               /proc/j(datum/t/a)\n\ta::s::v++\n\
               /proc/k(datum/t/a)\n\t/datum/t::v++\n\
               /proc/h(datum/t/a)\n\treturn *a::v\n\
               /proc/r(datum/t/a)\n\treturn a::v\n";
    let update = dmasm_compiler::diagnostic::Id::ByondScopedVariableUpdate;
    for byond in [
        dmasm_compiler::ByondVersion::new(515, 1637),
        dmasm_compiler::ByondVersion::new(516, 1689),
    ] {
        let bugs = |name: &str| -> Vec<_> {
            compiled_of(src, "", name, byond)
                .byond_bugs
                .into_iter()
                .map(|bug| bug.id)
                .collect()
        };
        for name in ["f", "g", "i", "j", "k"] {
            assert_eq!(bugs(name), [update], "{name} on {byond}");
        }
        assert!(!bugs("h").contains(&update), "h on {}", byond);
        assert!(bugs("r").is_empty(), "r on {}", byond);
    }
}

#[test]
fn plain_assignments_to_non_static_scoped_variables_are_refused() {
    for body in ["a::v = 1", "a?.o::v = 1", "return &a::v"] {
        let src = format!("/datum/t\n\tvar/v\n\tvar/datum/t/o\n/proc/g(datum/t/a)\n\t{body}\n");
        assert!(
            compile_error(&src).contains("expected an assignable expression"),
            "{body}: {}",
            compile_error(&src)
        );
    }
}

#[test]
fn assign_into_non_static_scoped_variables_through_safe_chains_warns() {
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n\tvar/static/datum/t/s\n\
               /proc/f(datum/t/a)\n\ta?.o::v := 1\n\
               /proc/h(datum/t/a)\n\ta?.o::s::v := 1\n\
               /proc/i(datum/t/a)\n\treturn a?.o::v := 1\n";
    for name in ["f", "h", "i"] {
        let bugs: Vec<_> = compiled_of(src, "", name, dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .into_iter()
            .map(|bug| bug.id)
            .collect();
        assert_eq!(
            bugs,
            [
                dmasm_compiler::diagnostic::Id::ByondScopedVariableUpdate,
                dmasm_compiler::diagnostic::Id::ByondSafeAssignIntoTarget
            ],
            "{}",
            name
        );
    }
    let src = "/datum/t\n\tvar/v\n\tvar/datum/t/o\n/proc/g(datum/t/a)\n\t*a?.o::v := 1\n";
    assert!(compile_error(src).contains(": unsupported: "));
}

#[test]
fn a_write_to_a_builtin_const_callee_var_is_refused() {
    for body in [
        "\tcallee.X = 1\n",
        "\tcaller.X = 1\n",
        "\tc.X = 1\n",
        "\tc.X++\n",
        "\tcallee?.X = 1\n",
        "\tcallee?.X := 1\n",
        "\tcallee::X++\n",
        "\tcallee:X = 1\n",
    ] {
        for name in ["name", "line", "file", "desc", "category", "caller", "type"] {
            let code = format!(
                "/proc/g()\n\tvar/callee/c = callee\n{}",
                body.replace('X', name)
            );
            assert_eq!(
                compile_error_in(&code, ""),
                format!("line 3: cannot change constant variable: {name}"),
                "{body} {name}"
            );
        }
    }
    for body in [
        "\tc.args = null\n",
        "\tc.src = null\n",
        "\tc.proc = null\n",
        "\tc.usr = null\n",
        "\tcallee.args = null\n",
        "\tcallee.usr = null\n",
        "\tcaller.src = null\n",
        "\tu:name = 1\n",
        "\tu:line = 1\n",
        "\to:name = 1\n",
        "\to.name = 1\n",
    ] {
        compile(
            &format!("/proc/f(obj/o, u)\n\tvar/callee/c = callee\n{body}"),
            "",
            "f",
        );
    }
    for body in ["\ta?.o::type := 1\n", "\ta?.o::type += 1\n"] {
        let code = format!("/datum/t\n\tvar/v\n\tvar/datum/t/o\n/proc/g(datum/t/a)\n{body}");
        assert_eq!(
            compile_error_in(&code, ""),
            "line 5: cannot change constant variable: type",
            "{body}"
        );
    }
}

const WORLD_CONSTANTS: [&str; 22] = [
    "area",
    "byond_build",
    "byond_version",
    "cache_lifespan",
    "contents",
    "cpu",
    "host",
    "icon_size",
    "map_cpu",
    "map_format",
    "movement_mode",
    "port",
    "process",
    "reachable",
    "realtime",
    "system_type",
    "tick_usage",
    "timeofday",
    "timezone",
    "turf",
    "url",
    "view",
];

const CLIENT_CONSTANTS: [&str; 14] = [
    "address",
    "authenticate",
    "bound_height",
    "bound_width",
    "bound_x",
    "bound_y",
    "bounds",
    "byond_build",
    "byond_version",
    "computer_id",
    "connection",
    "gender",
    "inactivity",
    "timezone",
];

#[test]
fn a_write_to_a_builtin_const_world_or_client_var_is_refused() {
    let mut cases = vec![];
    for name in WORLD_CONSTANTS {
        cases.push(("", format!("\tworld.{name} = 1\n"), name));
        cases.push(("", format!("\tworld.{name}++\n"), name));
        cases.push(("", format!("\tworld.{name} += 1\n"), name));
        cases.push(("", format!("\tworld?.{name} = 1\n"), name));
        cases.push(("", format!("\tworld:{name} = 1\n"), name));
        cases.push(("/world", format!("\t{name} = 1\n"), name));
    }
    for name in CLIENT_CONSTANTS {
        cases.push(("", format!("\tc.{name} = 1\n"), name));
        cases.push(("", format!("\tc.{name} ||= 1\n"), name));
        cases.push(("/client", format!("\t{name} = 1\n"), name));
    }
    for (ty, body, name) in [
        ("", "\tm.locs = null\n".to_owned(), "locs"),
        ("", "\tm.locs += 1\n".to_owned(), "locs"),
        ("/atom/movable", "\tlocs = null\n".to_owned(), "locs"),
        ("", "\tu:locs = 1\n".to_owned(), "locs"),
        ("", "\tu:cpu = 1\n".to_owned(), "cpu"),
        ("", "\tu:timezone = 1\n".to_owned(), "timezone"),
        ("", "\tm:cpu = 1\n".to_owned(), "cpu"),
        ("", "\tl[1].cpu = 1\n".to_owned(), "cpu"),
        ("", "\tl[1]?.locs = 1\n".to_owned(), "locs"),
        ("", "\tu?:cpu = 1\n".to_owned(), "cpu"),
    ] {
        cases.push((ty, body, name));
    }
    for (ty, body, name) in cases {
        let code = format!("{ty}/proc/g(client/c, atom/movable/m, list/l, u)\n{body}");
        assert_eq!(
            compile_error_in(&code, ty),
            format!("line 2: cannot change constant variable: {name}"),
            "{ty} {body}"
        );
    }
}

#[test]
fn a_builtin_const_name_another_type_declares_writable_is_written_through_colon() {
    for body in [
        "\tu:view = 1\n",
        "\tu:contents = 1\n",
        "\tu:gender = 1\n",
        "\tu:bound_x = 1\n",
        "\tu:x = 1\n",
        "\tu:loc = null\n",
        "\tu?:view = 1\n",
        "\tl[1].x = 1\n",
        "\tt:bound_x = 1\n",
        "\tt?:x = 1\n",
        "\tc?:bound_x = 1\n",
        "\tcallee?:name = 1\n",
        "\tc.view = 1\n",
        "\tc.dir = 1\n",
        "\tworld.fps = 1\n",
        "\tworld.address = 1\n",
        "\tworld.contents[1] = 1\n",
        "\tworld.contents.len = 0\n",
        "\tworld.contents.Add(1)\n",
        "\treturn world.view + world.cpu\n",
    ] {
        compile(
            &format!("/proc/f(client/c, turf/t, list/l, u)\n{body}"),
            "",
            "f",
        );
    }
    for name in ["thing_view", "url", "port"] {
        compile(
            &format!("/datum/thing\n\tvar/{name}\n/proc/f(u)\n\tu:{name} = 1\n"),
            "",
            "f",
        );
    }
}

#[test]
fn a_builtin_const_world_var_is_read_from_the_world_not_folded() {
    let code = compile(
        "/world\n\tview = 7\n\ticon_size = 64\n/proc/f()\n\treturn world.view + world.icon_size\n",
        "",
        "f",
    );
    assert_has(
        &code,
        &[
            "GetVar cache = world; cache[\"view\"]",
            "GetVar cache[\"icon_size\"]",
            "Add",
        ],
    );
    let code = compile(
        "/world\n\tview = 7\n/world/proc/f()\n\treturn view\n",
        "/world",
        "f",
    );
    assert_has(&code, &["GetVar cache = src; cache[\"view\"]"]);
}

#[test]
fn a_write_to_a_position_var_is_refused_unless_the_atom_is_movable() {
    for ty in ["/atom", "/turf", "/area"] {
        for name in ["loc", "x", "y", "z", "pixloc"] {
            for body in [
                format!("\t{name} = null\n"),
                format!("\tsrc.{name} = null\n"),
                format!("\ta.{name} = null\n"),
                format!("\ta.{name}++\n"),
                format!("\ta?.{name} = null\n"),
                format!("\ta?.{name} ||= null\n"),
                format!("\ta:{name} = null\n"),
                format!("\treturn &a.{name}\n"),
            ] {
                let code = format!("{ty}/proc/g({}/a)\n{body}", &ty[1..]);
                assert_eq!(
                    compile_error_in(&code, ty),
                    format!("line 2: cannot change constant variable: {name}"),
                    "{ty} {body}"
                );
            }
        }
    }
    for ty in ["/atom/movable", "/obj", "/mob"] {
        for name in ["loc", "x", "y", "z", "pixloc"] {
            for body in [
                format!("\t{name} = null\n"),
                format!("\tsrc.{name} = null\n"),
                format!("\ta.{name} = null\n"),
                format!("\ta.{name}++\n"),
                format!("\ta?.{name} = null\n"),
                format!("\treturn &a.{name}\n"),
            ] {
                compile(&format!("{ty}/proc/f({}/a)\n{body}", &ty[1..]), ty, "f");
            }
        }
    }
}

#[test]
fn del_clears_a_builtin_field_only_where_it_is_writable() {
    for (ty, body, clears) in [
        ("", "\tdel a.loc\n", false),
        ("", "\tdel t.loc\n", false),
        ("", "\tdel t?.loc\n", false),
        ("", "\tdel world.contents\n", false),
        ("", "\tdel m.locs\n", false),
        ("", "\tdel u:locs\n", false),
        ("/turf", "\tdel loc\n", false),
        ("", "\tdel m.loc\n", true),
        ("", "\tdel t?:loc\n", true),
        ("/obj", "\tdel loc\n", true),
    ] {
        let code = compile(
            &format!("{ty}/proc/f(atom/a, turf/t, atom/movable/m, u)\n{body}"),
            ty,
            "f",
        );
        assert_eq!(code.contains("SetVar"), clears, "{ty} {body}\n{code}");
    }
}

#[test]
fn a_static_or_const_local_used_before_its_declaration_is_unsupported() {
    let types = "var/S = 1\nvar/const/CG = 5\n/datum/w\n\tvar/x\n\tvar/mv\n";
    for (ty, code) in [
        ("", "/proc/g()\n\tS = 1\n\tvar/static/S\n"),
        (
            "",
            "/proc/g()\n\tvar/q = CG + 1\n\tvar/static/CG\n\treturn q\n",
        ),
        (
            "",
            "/proc/g()\n\tfor(S2 in list(1))\n\t\treturn\n\tvar/static/datum/w/S2\n",
        ),
        ("", "/proc/g()\n\tdel K\n\tvar/const/K = 3\n"),
        ("", "/proc/g()\n\tworld << usr\n\tvar/static/usr\n"),
        ("", "/proc/g()\n\tS.x = 1\n\tvar/static/S\n"),
        ("", "/proc/g()\n\tS:x = 1\n\tvar/static/S\n"),
        ("", "/proc/g()\n\tvar/A = T, static/T = 2\n\treturn A\n"),
        ("", "/proc/g(a = T)\n\tvar/static/T = 1\n\treturn a\n"),
        (
            "",
            "/proc/g()\n\tS = 1\n\ttry\n\t\tthrow 1\n\tcatch(var/static/S)\n",
        ),
        ("", "/proc/g()\n\tif (S)\n\t\treturn S\n\tvar/static/S\n"),
        (
            "/datum/w",
            "/datum/w/proc/g()\n\tmv = 2\n\tvar/static/mv = 1\n",
        ),
    ] {
        let error = compile_error_in(&format!("{types}{code}"), ty);
        assert!(error.contains("unsupported: "), "{}: {}", code, error);
    }
    for code in [
        "/proc/g()\n\tvar/static/T = 1\n\treturn T\n",
        "/proc/g()\n\tvar/static/T = 1, A = T\n\treturn A\n",
        "/proc/g()\n\tif (S)\n\t\tvar/static/T = 1\n\treturn S\n",
        "/proc/g()\n\tS = 1\n\tif (S)\n\t\tvar/static/S = 2\n",
    ] {
        compile(&format!("{types}{code}"), "", "g");
    }
}

#[test]
fn a_user_const_leaves_a_builtin_const_name_constant() {
    let types =
        "/datum/q\n\tvar/const/locs = 3\n\tvar/const/tick_usage = 3\n\tvar/const/realtime = 3\n";
    for name in ["locs", "tick_usage", "realtime"] {
        assert_eq!(
            compile_error_in(&format!("{types}/proc/g(u)\n\tu?:{name} = 1\n"), ""),
            format!("line 6: cannot change constant variable: {name}"),
            "{name}"
        );
    }
}

#[test]
fn a_for_loop_over_a_constant_field_is_refused() {
    let types = "/datum/w\n\tvar/y\n";
    for (body, name) in [
        ("\tfor(a.type in l)\n\t\tworld.log << 1\n", "type"),
        ("\tfor(a.vars in l)\n\t\tworld.log << 1\n", "vars"),
        ("\tfor(callee.name in l)\n\t\tworld.log << 1\n", "name"),
    ] {
        let code = format!("{types}/proc/g(datum/w/a, list/l)\n{body}");
        assert_eq!(
            compile_error_in(&code, ""),
            format!("line 4: cannot change constant variable: {name}"),
            "{body}"
        );
    }
    for body in [
        "\tfor(a.y in l)\n\t\tworld.log << 1\n",
        "\tfor(callee.args in l)\n\t\tworld.log << 1\n",
    ] {
        compile(
            &format!("{types}/proc/f(datum/w/a, list/l)\n{body}"),
            "",
            "f",
        );
    }
}

#[test]
fn a_for_loop_over_an_undefined_field_is_refused() {
    let types = "var/gm\n/datum/w\n\tvar/y\n\tvar/datum/w/next\n";
    for (body, name) in [
        (
            "\tfor(a.nonexistent in l)\n\t\tworld.log << 1\n",
            ".nonexistent",
        ),
        (
            "\tfor(a.next.nonexistent in l)\n\t\tworld.log << 1\n",
            ".nonexistent",
        ),
        (
            "\tfor(a:nonexistent in l)\n\t\tworld.log << 1\n",
            ":nonexistent",
        ),
        ("\tfor(u.y in l)\n\t\tworld.log << 1\n", ".y"),
        (
            "\tfor(undefinedthing in l)\n\t\tworld.log << 1\n",
            "undefinedthing",
        ),
    ] {
        let code = format!("{types}/proc/g(datum/w/a, u, list/l)\n{body}");
        assert_eq!(
            compile_error_in(&code, ""),
            format!("line 6: undefined variable: {name}"),
            "{body}"
        );
    }
    for body in [
        "\tfor(a.y in l)\n\t\tworld.log << 1\n",
        "\tfor(u:y in l)\n\t\tworld.log << 1\n",
        "\tfor(global.gm in world)\n\t\tworld.log << 1\n",
    ] {
        compile(
            &format!("{types}/proc/f(datum/w/a, u, list/l)\n{body}"),
            "",
            "f",
        );
    }
}

#[test]
fn a_safe_loop_variable_is_refused_where_its_assignment_is() {
    let types = "/datum/q\n\tvar/plain\n\tvar/datum/q/next\n\tproc/f()\n\t\treturn src\n";
    for (body, error) in [
        (
            "\tfor (a?.type in l)\n",
            "line 7: cannot change constant variable: type",
        ),
        (
            "\tfor (a?.next.vars in l)\n",
            "line 7: cannot change constant variable: vars",
        ),
        (
            "\tfor (a?.f() in l)\n",
            "line 7: expected an assignable expression",
        ),
        (
            "\tfor (a?.missing in l)\n",
            "line 7: undefined variable: .missing",
        ),
    ] {
        let code = format!("{types}/proc/g(datum/q/a, list/l)\n{body}\t\treturn\n");
        assert_eq!(compile_error(&code), error, "{body}");
    }
}

fn loop_error_on_516(types: &str, params: &str, head: &str, build: u32) -> Option<String> {
    let code = format!("{types}/proc/f({params})\n\tfor ({head})\n\t\treturn\n");
    error_on_516(&code, build)
}

fn is_unsupported(error: &Option<String>) -> bool {
    error
        .as_deref()
        .is_some_and(|e| e.starts_with("unsupported: "))
}

#[test]
fn a_range_loop_variable_that_needs_code_is_unsupported() {
    let types =
        "/datum/w\n\tvar/y\n\tvar/datum/w/n\n\tvar/list/l\n/proc/g()\n\treturn new /datum/w\n";
    let error = |head: &str, build| loop_error_on_516(types, "datum/w/a, list/l, b", head, build);
    for head in [
        "l[1] = 1 to 3",
        "a.l[a.y] in 1 to 3 step 2",
        "g().y = 1 to 3",
        "*a.n.y = 1 to 3",
    ] {
        assert!(is_unsupported(&error(head, 1667)), "{}", head);
    }
    for head in [
        "l[1] = 1 to 3",
        "g().y = 1 to 3",
        "a?.y = 1 to 3",
        "l?[1] = 1 to 3 step 2",
        "a.n?.y = 1 to 3",
        "(a?.y) = 1 to 3",
        "a?.y in 1 to 3 step 2",
        "l?[1] in 1 to 3",
        "a?.n.y in 1 to 3",
        "b = 1 to 3 step b = 2",
        "var/i = 1 to 3 step b += 1",
    ] {
        assert!(is_unsupported(&error(head, 1689)), "{}", head);
    }
    for head in [
        "a.y = 1 to 3",
        "a.n.y in 1 to 3",
        "*a.n.y = 1 to 3",
        "null = 1 to 3",
    ] {
        assert_eq!(error(head, 1689), None, "{}", head);
    }
}

#[test]
fn a_key_value_loop_refuses_what_its_stores_refuse() {
    let types = "/datum/w\n\tvar/y\n\tvar/datum/w/n\n\tproc/g()\n\t\treturn src\n";
    for (head, error) in [
        ("a.type, b", "line 7: cannot change constant variable: type"),
        ("b, a.vars", "line 7: cannot change constant variable: vars"),
        ("a.g(), b", "line 7: expected an assignable expression"),
        ("b, a.g()", "line 7: expected an assignable expression"),
        (
            "a?.type, b",
            "line 7: cannot change constant variable: type",
        ),
    ] {
        let code =
            format!("{types}/proc/g(datum/w/a, list/l, b)\n\tfor ({head} in l)\n\t\treturn\n");
        assert_eq!(compile_error(&code), error, "{head}");
    }
    for head in ["b, a?.y", "b, l?[1]"] {
        let error = loop_error_on_516(types, "datum/w/a, list/l, b", &format!("{head} in l"), 1689);
        assert!(is_unsupported(&error), "{}", head);
    }
}

#[test]
fn a_key_value_loop_value_that_needs_code_before_516_1670_is_unsupported() {
    let types = "/datum/w\n\tvar/y\n\tvar/list/l\n/proc/g()\n\treturn new /datum/w\n";
    let error = |head: &str, build| {
        loop_error_on_516(
            types,
            "datum/w/a, list/l, b",
            &format!("{head} in l"),
            build,
        )
    };
    for head in ["b, l[1]", "b, g().y", "b, a.l[2]"] {
        assert!(is_unsupported(&error(head, 1669)), "{}", head);
        assert_eq!(error(head, 1670), None, "{}", head);
    }
    for head in ["l[1], b", "g().y, b", "b, a.y"] {
        assert_eq!(error(head, 1669), None, "{}", head);
    }
}

#[test]
fn a_dereferenced_list_element_as_a_loop_variable_is_unsupported() {
    let types = "/datum/w\n\tvar/y\n\tvar/datum/w/n\n\tvar/list/l\n";
    for head in [
        "*l[1] in l",
        "*a.l[1] in l",
        "*(a.l[1]) as anything in l",
        "*a.l[1] = 1 to 3",
        "*a.n.l[1] in 1 to 3",
        "b, *a.l[1] in l",
        "*a.l[1], b in l",
    ] {
        for build in [1667, 1668, 1689] {
            let error = loop_error_on_516(types, "datum/w/a, list/l, b", head, build);
            assert!(is_unsupported(&error), "{} on {}: {:?}", head, build, error);
        }
    }
}

fn error_on_516(code: &str, build: u32) -> Option<String> {
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .unwrap()
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond: dmasm_compiler::ByondVersion::new(516, build),
        file_names: None,
    };
    compile_proc(&source).err().map(|e| match e {
        dmasm_compiler::compiler::CompileError::AtLine(_, e) => e.to_string(),
        e => e.to_string(),
    })
}

fn refused_on_516(code: &str, build: u32) -> bool {
    error_on_516(code, build).is_some()
}

const DEREFERENCED_CALLS: &str =
    "/datum/w\n\tvar/p\n\tvar/list/l\n\tproc/g()\n\t\treturn src\n/proc/h(a)\n\treturn a\n";

fn loop_refused(head: &str, build: u32) -> bool {
    let code =
        format!("{DEREFERENCED_CALLS}/proc/f(datum/w/a, b, list/l)\n\tfor ({head})\n\t\treturn\n");
    refused_on_516(&code, build)
}

#[test]
fn a_dereferenced_proc_call_as_a_loop_place_is_refused() {
    for place in ["*h(a)", "*a.g()", "*.()", "*l.Copy()", "*global.h(a)"] {
        for head in [
            format!("{place} = 1 to 3"),
            format!("b, {place} in l"),
            format!("{place}, b in l"),
            format!("{place} in l"),
        ] {
            assert!(loop_refused(&head, 1689), "{}", head);
            assert!(loop_refused(&head, 1667), "{}", head);
        }
    }
    for place in ["*length(l)", "*(a).g()", "*a.g().p"] {
        for head in [format!("{place}, b in l"), format!("{place} in l")] {
            assert!(!loop_refused(&head, 1689), "{}", head);
            assert!(loop_refused(&head, 1667), "{}", head);
        }
    }
}

#[test]
fn a_computed_dereferenced_range_variable_is_refused() {
    for place in [
        "*h(a).p",
        "*a.g().p",
        "*a.l[1].p",
        "*length(l)",
        "*(a).g()",
        "*(a.g())",
        "*.().p",
        "*call(a, \"g\")()",
        "*pick(l)",
        "*new /datum/w()",
        "*list(1)",
    ] {
        let range = format!("{place} = 1 to 3");
        let key_value = format!("b, {place} in l");
        assert!(loop_refused(&range, 1689), "{}", range);
        assert!(loop_refused(&range, 1667), "{}", range);
        assert!(!loop_refused(&key_value, 1689), "{}", key_value);
        assert!(loop_refused(&key_value, 1667), "{}", key_value);
    }
    for head in ["*a.p = 1 to 3", "b, *a.p in l"] {
        assert!(!loop_refused(head, 1689), "{}", head);
        assert!(loop_refused(head, 1667), "{}", head);
    }
}

#[test]
fn a_constant_field_as_a_loop_variable_is_refused() {
    let cases = [
        (
            "/turf",
            "/turf/proc/g()\n\tfor (src.x in 1 to 3)\n\t\treturn\n",
        ),
        ("", "/proc/g()\n\tfor (world.view in 1 to 3)\n\t\treturn\n"),
        ("", "/proc/g(turf/T)\n\tfor (T.x in 1 to 3)\n\t\treturn\n"),
        ("", "/proc/g(turf/T)\n\tfor (T.x = 1 to 3)\n\t\treturn\n"),
        ("", "/proc/g(T)\n\tfor (T:cpu in 1 to 3)\n\t\treturn\n"),
        (
            "",
            "/proc/g(datum/D)\n\tfor (D.type in 1 to 3)\n\t\treturn\n",
        ),
        (
            "",
            "/proc/g(list/l)\n\tfor (world.contents in l)\n\t\treturn\n",
        ),
        (
            "",
            "/proc/g(turf/T, b, list/l)\n\tfor (b, T.x in l)\n\t\treturn\n",
        ),
        (
            "",
            "/proc/g(turf/T, b, list/l)\n\tfor (T.x, b in l)\n\t\treturn\n",
        ),
        (
            "",
            "/proc/g(datum/D, b, list/l)\n\tfor (b, D.type in l)\n\t\treturn\n",
        ),
    ];
    for (ty, code) in cases {
        let error = compile_error_in(code, ty);
        assert!(
            error.contains("cannot change constant variable"),
            "{}: {}",
            code,
            error
        );
    }
}

#[test]
fn a_range_loop_step_dreammaker_misreads_is_unsupported() {
    use dmasm_compiler::diagnostic::Id;
    let types = "/datum/w\n\tvar/n\n\tvar/list/l\n\tproc/h()\n\t\treturn 2\n";
    let bugs = |step: &str| -> Vec<Id> {
        let code = format!(
            "{types}/proc/f(datum/w/d, list/l, s)\n\tfor (var/i = 1 to 10 step {step})\n\t\treturn\n"
        );
        compiled_of(&code, "", "f", dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .iter()
            .map(|bug| bug.id)
            .collect()
    };
    for step in ["2", "d.n", "l?[2]", "l[1].n", "(l)[1]", "d?.h()"] {
        assert_eq!(bugs(step), [], "{step}");
    }
    for step in [
        "s = 2",
        "d.n += 1",
        "d.h()",
        "d:h()",
        "..()",
        ".()",
        "l[2]",
        "d.l[1]",
        "s++",
        "d.n--",
        "\"ab\"[1]",
    ] {
        let code =
            format!("{types}/proc/g(datum/w/d, list/l, s)\n\tfor (var/i = 1 to 10 step {step})\n\t\treturn\n");
        assert!(
            compile_error(&code).starts_with("line 7: unsupported: "),
            "{step}: {}",
            compile_error(&code)
        );
    }
}

#[test]
fn a_sized_declaration_with_a_value_builds_its_sizes_after_it() {
    use dmasm_compiler::diagnostic::Id;
    let code = "/proc/g(a)\n\treturn a\n/proc/f()\n\tvar/L[g(1)] = list(1)\n\treturn L\n";
    let code = compile(code, "", "f");
    let lines: Vec<_> = code.lines().take(6).collect();
    assert_eq!(
        lines,
        [
            "PushInt 1",
            "NewList 1",
            "SetVar local(0)",
            "PushInt 1",
            "CallGlob 1 /proc/g",
            "EmptyList"
        ],
        "{code}"
    );
    let bugs = |body: &str| -> Vec<Id> {
        let code = format!("/proc/g(a)\n\treturn a\n/proc/f()\n{body}");
        compiled_of(&code, "", "f", dmasm_compiler::ByondVersion::LATEST)
            .byond_bugs
            .iter()
            .map(|bug| bug.id)
            .collect()
    };
    assert_eq!(bugs("\tvar/L[g(1)] = list(1)\n"), []);
    assert_eq!(
        bugs("\tfor (var/i in 1 to 3)\n\t\tvar/L[g(1)] = list(i)\n"),
        [Id::ByondSizedListLeftOnStack]
    );
}

fn compile_f_on(code: &str, byond: dmasm_compiler::ByondVersion) -> Result<String, String> {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree.root().get().procs["f"].value.last().unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    compile_proc(&source)
        .map(|compiled| dmasm_bytecode::format(&compiled.nodes))
        .map_err(|e| e.to_string())
}

#[test]
fn locals_named_after_built_in_variables_are_refused() {
    let b516 = dmasm_compiler::ByondVersion::LATEST;
    let b515 = dmasm_compiler::ByondVersion::new(515, 1647);
    for decl in [
        "var/src",
        "var/usr = 1",
        "var/args",
        "var/world",
        "var/null",
        "var/const/src = 1",
        "for (var/src in list())",
        "for (var/world = 1 to 2)",
    ] {
        let code = format!("/proc/f()\n\t{}\n", decl);
        for byond in [b516, b515] {
            let error = compile_f_on(&code, byond).expect_err(&code);
            assert!(error.contains("built-in variable"), "{}: {}", code, error);
        }
    }
    let error = compile_f_on("/proc/f()\n\tfor (var/args, v in list())\n", b516).unwrap_err();
    assert!(error.contains("built-in variable"), "{}", error);
    for decl in ["var/caller", "var/callee = 1"] {
        let code = format!("/proc/f()\n\t{}\n", decl);
        assert!(compile_f_on(&code, b516).is_err(), "{}", code);
        assert!(compile_f_on(&code, b515).is_ok(), "{}", code);
    }
    for decl in [
        "var/static/usr = 1",
        "var/global/src",
        "var/static/caller",
        "var/dot",
    ] {
        let code = format!("/proc/f()\n\t{}\n", decl);
        assert!(compile_f_on(&code, b516).is_ok(), "{}", code);
    }
}

#[test]
fn a_static_or_const_loop_variable_is_unsupported() {
    for head in [
        "var/static/q in 1 to 3",
        "var/static/q = 1 to 3",
        "var/static/q in l",
        "var/const/q in l",
        "var/static/q, b in l",
    ] {
        for build in [1667, 1689] {
            let error = loop_error_on_516("", "list/l, b", head, build);
            assert!(is_unsupported(&error), "{} on {}: {:?}", head, build, error);
        }
    }
}

#[test]
fn a_dereferenced_relative_call_or_early_proc_result_as_a_loop_variable_is_unsupported() {
    let types = "/datum/w\n\tvar/p\n";
    for (head, builds) in [
        ("*..() in l", &[1667, 1689][..]),
        ("b, *..() in l", &[1667, 1689][..]),
        ("*..(), b in l", &[1667, 1689][..]),
        ("*length(l) in l", &[1667][..]),
        ("*pick(l) in l", &[1667][..]),
        ("*istype(a) in l", &[1667][..]),
    ] {
        for &build in builds {
            let error = loop_error_on_516(types, "datum/w/a, list/l, b", head, build);
            assert!(is_unsupported(&error), "{} on {}: {:?}", head, build, error);
        }
    }
    for head in ["*a.p in l", "*a in l", "*length(l) in l"] {
        assert_eq!(
            loop_error_on_516(types, "datum/w/a, list/l, b", head, 1689),
            None,
            "{}",
            head
        );
    }
}

#[test]
fn input_followed_by_two_in_lists_is_unsupported() {
    let error = compile_error("/proc/g(list/L, list/M)\n\treturn input(\"x\") in L in M\n");
    assert!(error.starts_with("line 2: unsupported: "), "{}", error);
    compile(
        "/proc/f(list/L, list/M)\n\treturn input(\"x\") in (L in M)\n",
        "",
        "f",
    );
}

#[test]
fn a_text_macro_directly_followed_by_a_digit_is_unsupported() {
    for text in ["[n]\\th1", "[n]\\red2"] {
        let error = compile_error(&format!("/proc/g(n)\n\treturn \"{text}\"\n"));
        assert!(
            error.starts_with("line 2: unsupported: "),
            "{}: {}",
            text,
            error
        );
    }
    for text in ["\\n1", "\\t1", "[n]\\th", "[n]\\th "] {
        compile(&format!("/proc/f(n)\n\treturn \"{text}\"\n"), "", "f");
    }
}

const SAFE_TYPES: &str = "/datum/w\n\tvar/v\n\tvar/x\n\tvar/datum/w/o\n\tvar/list/l\n\tvar/static/sv\n\tproc/g()\n\t\treturn src\n";

#[test]
fn an_assign_into_through_a_dereferenced_safe_chain_is_unsupported() {
    for target in ["*a?.o", "*a?.o.x", "*a?.o?.x"] {
        let error = compile_error(&format!(
            "{SAFE_TYPES}/proc/g(datum/w/a)\n\t{target} := 1\n"
        ));
        assert!(error.contains(": unsupported: "), "{}: {}", target, error);
    }
    compile(
        &format!("{SAFE_TYPES}/proc/f(datum/w/a)\n\ta?.o.x := 1\n"),
        "",
        "f",
    );
}

#[test]
fn an_assign_into_a_static_through_a_safe_scoped_chain_is_unsupported() {
    let error = compile_error(&format!(
        "{SAFE_TYPES}/proc/g(datum/w/a)\n\ta?.o::o::sv := 1\n"
    ));
    assert!(error.contains(": unsupported: "), "{}", error);
    compile(
        &format!("{SAFE_TYPES}/proc/f(datum/w/a)\n\ta?.o::sv := 1\n"),
        "",
        "f",
    );
    compile(
        &format!("{SAFE_TYPES}/proc/f(datum/w/a)\n\ta?.o.sv := 1\n"),
        "",
        "f",
    );
}

#[test]
fn del_through_a_computed_pointer_is_unsupported() {
    let types = "/datum/w\n\tvar/v\n\tvar/datum/w/o\n\tvar/list/l\n\tvar/static/sv\n\tproc/g()\n\t\treturn src\n/proc/f()\n\treturn 1\n";
    for target in [
        "*(a?.v)",
        "*a?.v++",
        "*++a?.v",
        "*(a?.v++)",
        "*-a?.v",
        "*a?.l[1]++",
        "*a?.g().v++",
        "*++a?.o::sv",
        "*(f())",
        "*-f()",
        "*(a.g())",
        "*(p + 1)",
        "*(p ? p : i)",
        "*(p || i)",
        "*(p)",
        "*p++",
        "*a.v++",
        "*(p++)",
        "*++p",
        "*-p",
        "*(&a.v)",
    ] {
        let code = format!("{types}/proc/g(datum/w/a, p, i)\n\tdel {target}\n");
        let error = compile_error(&code);
        assert!(error.contains(": unsupported: "), "{}: {}", target, error);
    }
    for target in ["*p", "*a.v", "*a?.v", "a?.v", "a.o.v"] {
        compile(
            &format!("{types}/proc/h(datum/w/a, p, i)\n\tdel {target}\n"),
            "",
            "h",
        );
    }
}

#[test]
fn a_reference_of_a_dereference_before_516_1668_is_unsupported() {
    let code = "/datum/w\n\tvar/v\n/proc/f(datum/w/a, p)\n\treturn &*a.v\n";
    let old = compile_f_on(code, dmasm_compiler::ByondVersion::new(516, 1667)).unwrap_err();
    assert!(old.contains("unsupported: "), "{}", old);
    compile_f_on(code, dmasm_compiler::ByondVersion::new(516, 1668)).unwrap();
}

#[test]
fn del_of_a_colon_field_named_after_a_constant_somewhere_is_unsupported() {
    let types = "/datum/q\n\tvar/realtime\n";
    let error = compile_error(&format!("{types}/proc/g(client/c)\n\tdel c:realtime\n"));
    assert!(error.contains(": unsupported: "), "{}", error);
    compile(&format!("{types}/proc/f(client/c)\n\tdel c:key\n"), "", "f");
    compile("/proc/f(u)\n\tdel u:realtime\n", "", "f");
}

#[test]
fn a_typed_colon_lookup_falling_back_to_another_types_static_is_unsupported() {
    let types = "/zz\n\tvar/static/CGI = 1\n\tvar/const/KK = 2\n\tvar/plain\n";
    for read in ["x:CGI", "x:KK"] {
        let error = compile_error(&format!("{types}/proc/g(atom/x)\n\treturn {read}\n"));
        assert!(error.contains(": unsupported: "), "{}: {}", read, error);
    }
    for (params, read) in [
        ("obj/O", "O:key"),
        ("atom/x", "x:plain"),
        ("u", "u:CGI"),
        ("list/l", "l:CGI"),
    ] {
        compile(
            &format!("{types}/proc/f({params})\n\treturn {read}\n"),
            "",
            "f",
        );
    }
}

#[test]
fn a_world_reparenting_an_engine_type_is_unsupported() {
    for ty in ["/atom", "/mob", "/obj", "/turf", "/area", "/image"] {
        let error = compile_error(&format!(
            "/datum/zz\n{ty}\n\tparent_type = /datum/zz\n/proc/g()\n\treturn 1\n"
        ));
        assert!(error.contains("unsupported: "), "{}: {}", ty, error);
    }
    compile(
        "/client\n\tparent_type = /datum\n/proc/f()\n\treturn 1\n",
        "",
        "f",
    );
}

fn leniency_warnings(
    code: &str,
    byond: dmasm_compiler::ByondVersion,
) -> Vec<dmasm_compiler::diagnostic::Id> {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree.root().get().procs["f"].value.last().unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::new(&tree),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    compile_proc(&source)
        .unwrap_or_else(|e| panic!("{}: {}", code, e))
        .warnings
        .iter()
        .map(|w| w.id)
        .collect()
}

#[test]
fn caller_and_callee_before_516_warn() {
    use dmasm_compiler::diagnostic::Id;
    let old = dmasm_compiler::ByondVersion::new(515, 1637);
    for code in [
        "/proc/f()\n\treturn caller\n",
        "/proc/f()\n\treturn callee\n",
    ] {
        assert_eq!(
            leniency_warnings(code, old),
            [Id::CallerOrCalleeBefore516],
            "{}",
            code
        );
        assert_eq!(
            leniency_warnings(code, dmasm_compiler::ByondVersion::LATEST),
            [],
            "{}",
            code
        );
    }
}

#[test]
fn text_with_an_empty_embed_and_no_argument_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    for code in [
        "/proc/f()\n\treturn text(\"[]\")\n",
        "/proc/f()\n\treturn text(\"a[]\", )\n",
    ] {
        assert_eq!(
            leniency_warnings(code, latest),
            [Id::TextEmbedWithoutArgument],
            "{}",
            code
        );
    }
    for code in [
        "/proc/f(a)\n\treturn text(\"[a]\")\n",
        "/proc/f(a)\n\treturn text(\"[]\", a)\n",
        "/proc/f()\n\treturn text(\"x\")\n",
    ] {
        assert_eq!(leniency_warnings(code, latest), [], "{}", code);
    }
}

#[test]
fn an_assignment_through_a_dereferenced_proc_call_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let types = "/datum/w\n\tvar/p\n\tproc/g()\n\t\treturn src\n/proc/h()\n\treturn 1\n";
    for body in ["*h() = 3", "*a.g() = 3", "b = (*h() = 3)"] {
        let code = format!("{types}/proc/f(datum/w/a, b)\n\t{body}\n");
        assert_eq!(
            leniency_warnings(&code, latest),
            [Id::AssignmentToDereferencedCall],
            "{}",
            body
        );
    }
    for body in ["*b = 3", "*a.p = 3", "*length(b) = 3", "*(a).g() = 3"] {
        let code = format!("{types}/proc/f(datum/w/a, b)\n\t{body}\n");
        assert_eq!(leniency_warnings(&code, latest), [], "{}", body);
    }
}

#[test]
fn a_scope_on_an_untyped_variable_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let types = "/datum/t\n\tvar/x\n\tvar/static/s\n\tvar/datum/t/n\n";
    for body in ["return u::x", "u::x++"] {
        let code = format!("{types}/proc/f(u, datum/t/a)\n\t{body}\n");
        assert!(
            leniency_warnings(&code, latest).contains(&Id::ScopeOnUntypedVariable),
            "{}",
            body
        );
    }
    for body in ["return a::x", "return a::n::x", "return a.n::s"] {
        let code = format!("{types}/proc/f(u, datum/t/a)\n\t{body}\n");
        assert_eq!(leniency_warnings(&code, latest), [], "{}", body);
    }
}

#[test]
fn a_write_through_type_scope_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let code = |body: &str| {
        format!("/datum/d\n\tvar/static/datum/d/sd\n\tvar/x\n/datum/d/proc/f()\n\t{body}\n/proc/f()\n\treturn new /datum/d\n")
    };
    let warnings = |body: &str| {
        let src = code(body);
        compiled_of(&src, "/datum/d", "f", latest)
            .warnings
            .iter()
            .map(|w| w.id)
            .collect::<Vec<_>>()
    };
    for body in ["type::sd = 1", "for (type::sd = 1 to 10)\n\t\treturn"] {
        assert_eq!(warnings(body), [Id::WriteThroughTypeScope], "{}", body);
    }
    for body in ["sd = 1", "return type::sd"] {
        assert_eq!(warnings(body), [], "{}", body);
    }
}

#[test]
fn a_local_const_with_a_non_constant_initializer_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    for init in ["world.view", "world.cpu"] {
        let code = format!("/proc/f()\n\tvar/const/K = {init}\n\treturn K\n");
        assert_eq!(
            leniency_warnings(&code, latest),
            [Id::LocalConstNotConstant],
            "{}",
            init
        );
    }
    for init in ["3 + 4", "\"a\"", "/client::bound_x", "NORTH | SOUTH"] {
        let code = format!("/proc/f()\n\tvar/const/K = {init}\n\treturn K\n");
        assert_eq!(leniency_warnings(&code, latest), [], "{}", init);
    }
    let code = "/proc/f()\n\tvar/static/K = world.view\n\treturn K\n";
    assert_eq!(leniency_warnings(code, latest), []);
    let code = "/turf/proc/g()\n\tvar/const/K = x\n\treturn K\n/proc/f()\n";
    let warned = compiled_of(code, "/turf", "g", latest)
        .warnings
        .iter()
        .map(|w| w.id)
        .collect::<Vec<_>>();
    assert_eq!(warned, [Id::LocalConstNotConstant]);
}

#[test]
fn a_safe_write_to_a_constant_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    let types =
        "/datum/t\n\tvar/const/c = 1\n\tvar/static/const/sc = 2\n\tvar/static/s\n\tvar/datum/t/n\n";
    for body in ["a?.c = 1", "a?.n::sc = 1", "for (a?.c in l)\n\t\treturn"] {
        let code = format!("{types}/proc/f(datum/t/a, list/l)\n\t{body}\n");
        assert!(
            leniency_warnings(&code, latest).contains(&Id::SafeWriteToConstant),
            "{}",
            body
        );
    }
    for body in ["a?.s = 1", "a?.n = null"] {
        let code = format!("{types}/proc/f(datum/t/a, list/l)\n\t{body}\n");
        assert_eq!(leniency_warnings(&code, latest), [], "{}", body);
    }
}

#[test]
fn a_use_of_a_variable_with_an_undefined_type_warns() {
    use dmasm_compiler::diagnostic::Id;
    let latest = dmasm_compiler::ByondVersion::LATEST;
    for code in [
        "/proc/f()\n\tvar/nothere/x\n\tx = 1\n",
        "/proc/f()\n\tvar/list/nothere/x\n\tx = 1\n",
        "/proc/f(nothere/y)\n\treturn y\n",
        "/datum/q\n\tvar/nothere/x\n/proc/f(datum/q/a)\n\ta.x = 1\n",
    ] {
        assert!(
            leniency_warnings(code, latest).contains(&Id::UndefinedDeclaredType),
            "{}",
            code
        );
    }
    for code in [
        "/proc/f()\n\tvar/nothere/x\n",
        "/proc/f(list/l)\n\tvar/list/obj/x\n\tfor (x in l)\n\t\treturn\n",
        "/proc/f(mob/m)\n\treturn m.loc\n",
    ] {
        assert_eq!(leniency_warnings(code, latest), [], "{}", code);
    }
}

#[test]
fn zero_arg_input_with_clause_compiles_and_bare_input_is_rejected() {
    let in_list = compile("/proc/f(list/L)\n\treturn input() in L\n", "", "f");
    assert_has(
        &in_list,
        &[
            "GetVar arg(0)",
            "PushVal null",
            "PushVal null",
            "PushVal null",
            "PushVal null",
            "Input 0 0 64",
            "PromptCheck",
        ],
    );
    let as_text = compile("/proc/f()\n\treturn input() as text\n", "", "f");
    assert_has(
        &as_text,
        &[
            "PushVal null",
            "PushVal null",
            "PushVal null",
            "PushVal null",
            "Input 4 0 0",
            "PromptCheck",
        ],
    );
    let error = compile_error("/proc/g()\n\treturn input()\n");
    assert!(
        error.contains("wrong number of arguments for `input`"),
        "{}",
        error
    );
}

#[test]
fn implied_type_in_new_istype_and_astype_matches_dreammaker() {
    let types = "/datum/w\n\tvar/datum/w/child\n/datum/other\n";
    assert_eq!(
        compile(
            &format!("{types}/proc/f()\n\tvar/datum/w/a = new __IMPLIED_TYPE__\n\treturn a\n"),
            "",
            "f",
        ),
        compile(
            &format!("{types}/proc/f()\n\tvar/datum/w/a = new\n\treturn a\n"),
            "",
            "f",
        ),
    );
    let istype_code = compile(
        &format!(
            "{types}/proc/f(datum/w/a)\n\tvar/datum/other/o = istype(a, __IMPLIED_TYPE__)\n\treturn o\n"
        ),
        "",
        "f",
    );
    assert_has(
        &istype_code,
        &["GetVar arg(0)", "PushVal /datum/w", "IsType"],
    );
    let astype_code = compile(
        &format!(
            "{types}/proc/f(datum/w/a)\n\tvar/datum/other/o = astype(a, __IMPLIED_TYPE__)\n\treturn o\n"
        ),
        "",
        "f",
    );
    assert_has(
        &astype_code,
        &["GetVar arg(0)", "PushVal /datum/w", "AsType"],
    );
    for bad in [
        "/proc/g()\n\tvar/x = new __IMPLIED_TYPE__\n\treturn x\n",
        "/proc/g()\n\tnew __IMPLIED_TYPE__\n",
        "/proc/g(u)\n\treturn istype(u, __IMPLIED_TYPE__)\n",
        "/datum/other\n/proc/g(u)\n\tvar/datum/other/o = istype(u, __IMPLIED_TYPE__)\n\treturn o\n",
        "/datum/other\n/proc/g(u)\n\tvar/datum/other/o = astype(u, __IMPLIED_TYPE__)\n\treturn o\n",
        "/proc/g(u)\n\treturn __IMPLIED_TYPE__\n",
    ] {
        let error = compile_error(bad);
        assert!(!error.is_empty(), "expected error for: {}", bad);
    }
}

#[test]
fn dot_on_untyped_field_after_list_element_or_untyped_call_compiles() {
    let types = "/datum/w\n\tvar/datum/w/n\n\tvar/list/l\n\tvar/p\n\tproc/g()\n\t\treturn src\n\tproc/gw() as /datum/w\n\t\treturn src\n/datum/other\n\tvar/static/so = 2\n";
    for body in [
        "world << a.l[1].n.p.p",
        "world << l[1].n.p.p",
        "world << l[1].p.p",
        "world << a.l?[1].n.p.p",
        "world << l[1]?.n.p.p",
        "world << a.g().n.p.p",
        "a?.l[1].n.p.p = 1",
        "for (a.n.l[1].n.p.p in l)\n\t\tworld << 1",
        "for (*a.n.l[1].n.p.p in l)\n\t\tworld << 1",
    ] {
        compile(
            &format!("{types}/proc/f(datum/w/a, list/l)\n\t{body}\n"),
            "",
            "f",
        );
    }
    for expr in [
        "l[1].n.p.so",
        "(a || b).p.so",
        "(a || b).n.p.so",
        "new /datum/w().n.p.so",
        "(.).so",
    ] {
        let code = compile(
            &format!("{types}/proc/f(datum/w/a, datum/w/b, list/l)\n\treturn {expr}\n"),
            "",
            "f",
        );
        assert_has(&code, &["GetVar global(\"so\")"]);
    }
    for (body, name) in [
        ("world << a.p.p", ".p"),
        ("world << a.gw().n.p.p", ".p"),
        ("world << l[1].n.gw().p.p", ".p"),
        ("world << l[1].n.zz", ".zz"),
        ("world << l[1].n.p.zz", ".zz"),
    ] {
        let error = compile_error(&format!("{types}/proc/g(datum/w/a, list/l)\n\t{body}\n"));
        assert!(
            error.contains(&format!("undefined variable: {name}")),
            "{}: {}",
            body,
            error
        );
    }
}

#[test]
fn writes_through_safe_increment_dereferences_preserve_cache_and_refuse_assign_into() {
    let types = "/datum/w\n\tvar/v\n";
    let src = format!("{types}/proc/f(datum/w/a, datum/w/b)\n\t*a?.v++ = b.v\n");
    let code = compile(&src, "", "f");
    assert_has(
        &code,
        &[
            "SetCachePopJmpIfNull LAB_0001",
            "PushCache",
            "GetVar cache = arg(1); cache[\"v\"]",
            "PopCache",
            "PushCache",
            "PostInc cache[\"v\"]",
            "SetVar cache_key",
            "SetVar *cache_key",
            "PopCache",
        ],
    );
    let bugs: Vec<_> = compiled_of(&src, "", "f", dmasm_compiler::ByondVersion::LATEST)
        .byond_bugs
        .into_iter()
        .map(|bug| bug.id)
        .collect();
    assert_eq!(
        bugs,
        [dmasm_compiler::diagnostic::Id::ByondSafeChainReceiver]
    );
    let err = compile_error(&format!("{types}/proc/g(datum/w/a)\n\t*a?.v++ := 1\n"));
    assert!(
        err.contains("unsupported:"),
        "expected unsupported error for `*a?.v++ := 1`: {}",
        err
    );
}

#[test]
fn safe_dereferences_handle_scoped_nested_parenthesized_and_loop_forms() {
    let types = "/datum/w\n\tvar/v\n\tvar/datum/w/o\n\tvar/list/l\n";
    let b1667 = dmasm_compiler::ByondVersion::new(516, 1667);
    let b1689 = dmasm_compiler::ByondVersion::LATEST;
    for body in ["*a?.o::v++", "*(a?.o::v++)", "*(a?.o::v)", "*a?.o::v++ = 1"] {
        let src = format!("{types}/proc/f(datum/w/a)\n\t{body}\n");
        assert!(
            !compiled_of(&src, "", "f", b1667).nodes.is_empty(),
            "516.1667 `{}`",
            body
        );
        assert!(
            !compiled_of(&src, "", "f", b1689).nodes.is_empty(),
            "516.1689 `{}`",
            body
        );
    }
    for body in [
        "return (*(*a?.v) = 2)",
        "return (*(*(*a?.v)) = 2)",
        "*(*a?.l[1]) = 2",
        "*(*a?.o::v) = 2",
        "*++(a?.v) = 1",
        "*(a?.v)++ = 1",
        "return (*++(a?.v) = 1)",
        "return (*(a?.v)++ = 1)",
        "return (*(*(a?.v)++) = 2)",
        "return (*(*++(a?.v)) = 2)",
    ] {
        let src = format!("{types}/proc/f(datum/w/a)\n\t{body}\n");
        let code = compile(&src, "", "f");
        assert!(
            code.contains("SetVar *cache_key"),
            "`{}` did not write through `*cache_key`:\n{}",
            body,
            code
        );
    }
    for (body, op) in [
        ("return *(*(a?.v)++)", "PostInc cache[\"v\"]"),
        ("return *(*++(a?.v))", "PreInc cache[\"v\"]"),
    ] {
        let src = format!("{types}/proc/f(datum/w/a)\n\t{body}\n");
        let code = compile(&src, "", "f");
        assert_has(
            &code,
            &[
                "SetCacheJmpIfNull LAB_0003",
                "PushCache",
                op,
                "SetVar cache_key",
                "GetVar *cache_key",
                "PopCache",
                "SetVar cache_key",
                "GetVar *cache_key",
                "LAB_0003:",
                "Ret",
            ],
        );
    }
    for body in [
        "for (*a?.v++ in l)\n\t\treturn 1",
        "for (*++a?.v in l)\n\t\treturn 1",
        "for (*(a?.v++) in l)\n\t\treturn 1",
        "for (*(*a?.v) in l)\n\t\treturn 1",
    ] {
        let src = format!("{types}/proc/g(datum/w/a, list/l)\n\t{body}\n");
        let err = compile_error(&src);
        assert!(
            err.contains("unsupported:"),
            "expected unsupported error for `{}`: {}",
            body,
            err
        );
    }
}

#[test]
fn cursed_dereference_forms_are_refused_as_unsupported() {
    let types = "/datum/w\n\tvar/v\n";
    let b1667 = dmasm_compiler::ByondVersion::new(516, 1667);
    let b1668 = dmasm_compiler::ByondVersion::new(516, 1668);
    let err_on = |src: &str, byond: dmasm_compiler::ByondVersion| {
        let ctx = dreammaker::Context::default();
        byond.read_as(&ctx);
        let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), src.to_owned());
        let mut parser = dreammaker::Parser::new(&ctx, pp);
        parser.enable_procs();
        let tree = parser.parse_object_tree();
        let ty = tree.root();
        let value = &ty.get().procs.get("f").unwrap().value[0];
        let order = dmasm_compiler::compiler::VisitingOrder::new(&tree);
        let source = dmasm_compiler::compiler::ProcSource {
            tree: &tree,
            order: &order,
            ty,
            name: "f",
            value,
            file: "test.dm",
            debug_info: false,
            index: None,
            byond,
            file_names: None,
        };
        dmasm_compiler::compiler::compile_proc(&source)
            .unwrap_err()
            .to_string()
    };
    for body in [
        "return initial(*a.v)",
        "return initial(*p)",
        "return issaved(*a.v)",
        "return issaved(*p)",
        "return &*a.v",
    ] {
        let src = format!("{types}/proc/f(datum/w/a, p)\n\t{body}\n");
        let err = err_on(&src, b1667);
        assert!(err.contains("unsupported:"), "516.1667 `{}`: {}", body, err);
    }
    for body in ["return initial(*a.v)", "return issaved(*a.v)"] {
        let src = format!("{types}/proc/f(datum/w/a, p)\n\t{body}\n");
        let err = err_on(&src, b1668);
        assert!(
            err.contains("expected a variable, field, or list element"),
            "516.1668 `{}`: {}",
            body,
            err
        );
    }
    for body in [
        "return *(-p)++",
        "return *(!p)++",
        "return *(~p)--",
        "return *++(-a?.v)",
        "return *(-a?.v)++",
        "return *(!a?.v)++",
        "return (*-a?.v = 2)",
        "return (*-a?.v ||= 2)",
        "return (*!a?.v &&= 2)",
        "return (*(-a?.v) = 2)",
        "return (*(-a?.v) ||= 2)",
        "return (*((-a?.v)) = 2)",
        "return (*-(a?.v) = 2)",
    ] {
        let src = format!("{types}/proc/f(datum/w/a, p)\n\t{body}\n");
        let err = err_on(&src, b1668);
        assert!(err.contains("unsupported:"), "516.1668 `{}`: {}", body, err);
    }
}

#[test]
fn pre_1668_deref_of_negated_multi_safe_chain_warns_without_claiming_parity() {
    let types = "/datum/w\n\tvar/v\n\tvar/datum/w/o\n\tvar/list/l\n";
    let b1667 = dmasm_compiler::ByondVersion::new(516, 1667);
    for expr in [
        "*-a?.o?.v",
        "*!a?.o?.v",
        "*~a?.o?.v",
        "*-a?.o.o?.v",
        "*!a?.o.o?.v",
        "*-a?.l[1]",
        "*!a?.l[1]",
        "*~a?.l[1]",
        "*-a?[1]",
        "*!a?[1]",
        "*-l?[1]",
        "*~l?[1]",
        "*-(a?.v++)",
        "*!(a?.v++)",
        "*~(a?.v++)",
    ] {
        let src = format!("{types}/proc/f(datum/w/a, list/l)\n\treturn {expr}\n");
        let compiled = compiled_of(&src, "", "f", b1667);
        assert_eq!(
            compiled.byond_bugs.len(),
            1,
            "{}: {:?}",
            expr,
            compiled.byond_bugs
        );
        assert_eq!(
            compiled.byond_bugs[0].id,
            dmasm_compiler::diagnostic::Id::ByondDerefDropsOperator,
            "{}",
            expr
        );
        assert_eq!(
            compiled.warnings.len(),
            1,
            "{}: {:?}",
            expr,
            compiled.warnings
        );
        assert!(
            compiled.warnings[0]
                .message
                .contains("does not reproduce DreamMaker on this form"),
            "{}: {}",
            expr,
            compiled.warnings[0].message
        );
    }
}

#[test]
fn pre_1668_in_place_deref_field_updates_warn_once_and_later_builds_stay_silent() {
    let types = "/datum/w\n\tvar/v\n\tvar/datum/w/o\n\tvar/list/l\n\tvar/static/sv\n\tvar/static/datum/w/s\n/datum/w/proc/g() as /datum/w\n\treturn src\nvar/gp\n";
    let b1667 = dmasm_compiler::ByondVersion::new(516, 1667);
    let b1668 = dmasm_compiler::ByondVersion::new(516, 1668);
    let warns = |ty: &str, src: &str, byond| -> Vec<dmasm_compiler::diagnostic::Id> {
        compiled_of(src, ty, "f", byond)
            .byond_bugs
            .into_iter()
            .map(|b| b.id)
            .collect()
    };
    for (ty, sig, body) in [
        ("", "/proc/f(datum/w/a)", "*a.v += 1"),
        ("", "/proc/f(datum/w/a)", "(*a.v)++"),
        ("", "/proc/f(datum/w/a)", "++*a.v"),
        ("", "/proc/f(datum/w/a)", "return ++*a.v"),
        ("", "/proc/f(datum/w/a)", "return (*a.v)++"),
        ("", "/proc/f(datum/w/a)", "*a.o.o.v -= 1"),
        ("", "/proc/f(datum/w/a)", "*a.v ||= 1"),
        ("", "/proc/f(datum/w/a)", "*a.v &&= 1"),
        ("", "/proc/f(datum/w/a)", "*a.v := 1"),
        ("", "/proc/f(datum/w/a)", "return (*a.v := 1)"),
        ("", "/proc/f(datum/w/a)", "return (*a.v ||= 1)"),
        ("", "/proc/f(datum/w/a)", "return (*a.v &&= 1)"),
        ("", "/proc/f(datum/w/a)", "return (*a.v += 2)"),
        ("", "/proc/f(datum/w/a)", "*a.s.v += 1"),
        ("/datum/w", "/datum/w/proc/f()", "*v += 1"),
        ("/datum/w", "/datum/w/proc/f()", "(*v)++"),
        ("/datum/w", "/datum/w/proc/f()", "*v ||= 1"),
        ("/datum/w", "/datum/w/proc/f()", "*v := 1"),
        ("/datum/w", "/datum/w/proc/f()", "*o.v += 1"),
        ("/datum/w", "/datum/w/proc/f()", "*src.v += 1"),
        ("/datum/w", "/datum/w/proc/f()", "(*src.v)++"),
    ] {
        let src = format!("{types}{sig}\n\t{body}\n");
        assert_eq!(
            warns(ty, &src, b1667),
            [dmasm_compiler::diagnostic::Id::ByondDerefUpdateReceiver],
            "516.1667 `{}`",
            body
        );
        assert_eq!(warns(ty, &src, b1668), [], "516.1668 `{}`", body);
    }
    for (ty, sig, body) in [
        ("", "/proc/f(datum/w/a, list/l, p)", "return *a.v"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a.v = 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "return (*a.v = 1)"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*p += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "(*p)++"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*gp += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a.sv += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a::sv += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a?.v += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "(*a?.v)++"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*l[1] += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a.g().v += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a.g().o.v += 1"),
        ("", "/proc/f(datum/w/a, list/l, p)", "*a::s.v += 1"),
        ("/datum/w", "/datum/w/proc/f()", "*sv += 1"),
    ] {
        let src = format!("{types}{sig}\n\t{body}\n");
        assert!(
            !warns(ty, &src, b1667)
                .contains(&dmasm_compiler::diagnostic::Id::ByondDerefUpdateReceiver),
            "516.1667 `{}` should not warn ByondDerefUpdateReceiver",
            body
        );
    }
}
