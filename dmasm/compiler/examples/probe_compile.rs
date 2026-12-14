use std::process::ExitCode;

use dmasm_compiler::compiler::{compile_proc, ProcSource};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file_path, type_path, proc_name] = args.as_slice() else {
        eprintln!("usage: probe_compile FILE TYPE PROC (use \"\" for global procs)");
        return ExitCode::from(2);
    };
    let code = std::fs::read_to_string(file_path).unwrap();
    let byond = match std::env::var("BYOND") {
        Ok(v) => {
            let (major, build) = v.split_once('.').expect("BYOND=MAJOR.BUILD");
            dmasm_compiler::ByondVersion::new(major.parse().unwrap(), build.parse().unwrap())
        }
        Err(_) => dmasm_compiler::ByondVersion::LATEST,
    };
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code);
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let errors: Vec<String> = ctx
        .errors()
        .iter()
        .filter(|e| e.severity() == dreammaker::Severity::Error)
        .map(|e| {
            format!(
                "{}:{}: {}",
                e.location().line,
                e.location().column,
                e.description()
            )
        })
        .collect();
    if !errors.is_empty() {
        for error in &errors {
            eprintln!("parse error: {error}");
        }
        return ExitCode::from(1);
    }
    let ty = if type_path.is_empty() {
        tree.root()
    } else {
        tree.find(type_path).expect("type")
    };
    let value = ty
        .get()
        .procs
        .get(proc_name.as_str())
        .expect("proc")
        .value
        .last()
        .unwrap();
    let file = ctx
        .file_path(value.location.file)
        .to_string_lossy()
        .replace('\\', "/");
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::for_build(&tree, byond),
        ty,
        name: proc_name,
        value,
        file: &file,
        debug_info: std::env::var("DEBUG").is_ok(),
        index: None,
        byond,
        file_names: None,
    };
    let compiled = compile_proc(&source).expect("compiles");
    print!("{}", dmasm_bytecode::format(&compiled.nodes));
    if std::env::var("WARNINGS").is_ok() {
        for w in &compiled.warnings {
            println!("warning: {w}");
        }
    }
    ExitCode::SUCCESS
}
