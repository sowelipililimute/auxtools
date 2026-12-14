use dmasm_bytecode::{Node, Variable};
use dmasm_compiler::compiler::{compile_proc, ProcSource};

#[test]
fn finds_globals_and_static_locals() {
    let code = "var/g = 1\n/proc/f()\n\tvar/static/s = 0\n\ts++\n\treturn g + s\n";
    let ctx = dreammaker::Context::default();
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code);
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let ty = tree.root();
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
    let compiled = compile_proc(&source).unwrap();

    let mut found: Vec<(String, Option<dmasm_bytecode::StaticScope>)> = compiled
        .nodes
        .iter()
        .filter_map(|n| match n {
            Node::Instruction(ins, _) => Some(ins.variables()),
            _ => None,
        })
        .flatten()
        .flat_map(Variable::globals)
        .map(|g| {
            (
                String::from_utf8_lossy(&g.name.0).into_owned(),
                g.scope.clone(),
            )
        })
        .collect();
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        [
            ("g".to_owned(), Some(dmasm_bytecode::StaticScope::Global)),
            (
                "s".to_owned(),
                Some(dmasm_bytecode::StaticScope::Proc {
                    path: "/proc/f".to_owned(),
                    nth: 0
                })
            ),
        ]
    );
}
