use dmasm_compiler::compiler::{compile_proc, ProcSource};
use dmasm_compiler::ByondVersion;

const B515_1637: ByondVersion = ByondVersion::new(515, 1637);
const B515_1647: ByondVersion = ByondVersion::new(515, 1647);
const B516_1659: ByondVersion = ByondVersion::new(516, 1659);
const B516_1688: ByondVersion = ByondVersion::new(516, 1688);

fn compile_for(byond: ByondVersion, code: &str) -> Result<String, String> {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    let tree = parser.parse_object_tree();
    let value = tree
        .root()
        .get()
        .procs
        .get("f")
        .expect("proc")
        .value
        .last()
        .unwrap();
    let source = ProcSource {
        tree: &tree,
        order: &dmasm_compiler::compiler::VisitingOrder::for_build(&tree, byond),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    let compiled = compile_proc(&source).map_err(|e| e.to_string())?;
    Ok(dmasm_bytecode::format(&compiled.nodes)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

#[track_caller]
fn ret(byond: ByondVersion, expr: &str) -> String {
    let code = compile_for(byond, &format!("/proc/f(a)\n\treturn {expr}\n")).unwrap();
    code.strip_suffix("Ret\nEnd")
        .expect("ends in Ret End")
        .trim()
        .to_owned()
}

#[test]
fn trig_instructions() {
    for (f, old, new) in [
        ("sin", "Sin", "Sin2"),
        ("cos", "Cos", "Cos2"),
        ("tan", "Tan", "Tan2"),
    ] {
        assert_eq!(
            ret(B515_1647, &format!("{f}(a)")),
            format!("GetVar arg(0)\n{old}")
        );
        assert_eq!(
            ret(B516_1659, &format!("{f}(a)")),
            format!("GetVar arg(0)\n{new}")
        );
    }
}

#[test]
fn rounding_folds_from_516() {
    assert_eq!(ret(B515_1647, "ceil(2.5)"), "PushVal 2.5\nCeil");
    assert_eq!(ret(B515_1647, "floor(2.5)"), "PushVal 2.5\nRound");
    assert_eq!(ret(B515_1647, "round(-2.5)"), "PushVal -2.5\nRound");
    assert_eq!(
        ret(B515_1647, "round(2.5, 2)"),
        "PushVal 2.5\nPushInt 2\nRoundN"
    );
    assert_eq!(ret(B515_1647, "trunc(-2.5)"), "PushVal -2.5\nTrunc");
    assert_eq!(ret(B515_1647, "fract(-2.5)"), "PushVal -2.5\nFract");
    assert_eq!(ret(B516_1659, "ceil(2.5)"), "PushInt 3");
    assert_eq!(ret(B516_1659, "round(2.5, 2)"), "PushInt 2");
    assert_eq!(ret(B516_1659, "fract(-2.5)"), "PushVal -0.5");
}

#[test]
fn nan_tests_fold_from_516() {
    assert_eq!(ret(B515_1647, "isnan(1)"), "PushInt 1\nIsNaN\nGetFlag");
    assert_eq!(ret(B516_1659, "isnan(1)"), "PushInt 0\nGetFlag");
    assert_eq!(
        ret(B516_1659, "-(isnan(31))"),
        "PushInt 0\nGetFlag\nUnaryNeg"
    );
    assert_eq!(ret(B516_1659, "isinf(1e39)"), "PushInt 1\nGetFlag");
    assert_eq!(ret(B516_1688, "isnan(1)"), "PushInt 0");
    assert_eq!(ret(ByondVersion::new(516, 1670), "isnan(1)"), "PushInt 0");
    assert_eq!(
        ret(ByondVersion::new(516, 1671), "isnan(1)"),
        "PushInt 0\nGetFlag"
    );
    assert_eq!(
        ret(ByondVersion::new(516, 1669), "!isnan(1)"),
        "PushInt 0\nGetFlag\nNot"
    );
    for build in [1670, 1671, 1672] {
        assert_eq!(ret(ByondVersion::new(516, build), "!isnan(1)"), "PushInt 1");
        assert_eq!(
            ret(ByondVersion::new(516, build), "-(isnan(31))"),
            "PushInt 0"
        );
    }
    assert_eq!(ret(B516_1688, "!isnan(1)"), "PushInt 1");
    assert_eq!(ret(B516_1688, "isinf(-1e39)"), "PushInt 1");
    assert_eq!(
        ret(B516_1688, "isinf(/obj)"),
        "PushVal /obj\nIsInf\nGetFlag"
    );
}

#[test]
fn sin_and_cos_of_quarter_turns_are_exact_from_516() {
    assert_eq!(
        ret(B515_1647, "sin(180)"),
        "PushVal 0.00000000000000012246469"
    );
    assert_eq!(ret(B516_1659, "sin(180)"), "PushInt 0");
    assert_eq!(ret(B516_1659, "cos(270)"), "PushInt 0");
    assert_eq!(ret(B515_1647, "cos(1e10)"), "PushVal 0.1736482");
    assert_eq!(ret(B516_1659, "cos(1e10)"), "PushVal 0.17364818");
    assert_eq!(ret(B516_1688, "sin(-731.272)"), "PushVal -0.19546643");
}

#[test]
fn inverse_trig_folds_in_f64() {
    assert_eq!(ret(B515_1637, "arctan(16777215)"), "PushInt 90");
    assert_eq!(ret(B516_1688, "arctan(16777215)"), "PushInt 90");
    assert_eq!(ret(B515_1637, "arctan(2)"), "PushVal 63.434948");
    assert_eq!(ret(B516_1688, "arctan(2)"), "PushVal 63.434948");
    assert_eq!(ret(B516_1688, "arctan(1, 2)"), "PushVal 63.434948");
    assert_eq!(ret(B516_1688, "arctan(3, -4)"), "PushVal -53.130104");
    assert_eq!(ret(B516_1688, "arctan(-1, -(0))"), "PushInt 180");
    assert_eq!(ret(B516_1688, "arctan(-1, 0 * -1)"), "PushInt 180");
    assert_eq!(ret(B516_1688, "arctan(-1, -0.5)"), "PushVal -153.43495");
    assert_eq!(ret(B515_1637, "arccos(0.7071)"), "PushVal 45.000553");
    assert_eq!(ret(B516_1688, "arccos(0.7071)"), "PushVal 45.000553");
    assert_eq!(ret(B516_1688, "arcsin(0.5)"), "PushInt 30");
    assert_eq!(ret(B516_1688, "arcsin(2)"), "PushInt 2\nArcSin");
}

#[test]
fn tan_folds_as_each_build_does() {
    assert_eq!(ret(B515_1647, "tan(90)"), "PushVal 16331240000000000");
    assert_eq!(ret(B516_1688, "tan(30)"), "PushVal 0.57735026");
    assert_eq!(ret(B516_1688, "tan(60)"), "PushVal 1.7320509");
    assert_eq!(ret(B516_1688, "tan(45)"), "PushInt 1");
    assert_eq!(ret(B516_1688, "tan(89)"), "PushVal 57.28996");
    assert_eq!(ret(B516_1688, "tan(90)"), "PushVal -inf");
    assert_eq!(ret(B516_1688, "tan(270)"), "PushVal inf");
    assert_eq!(ret(B516_1688, "tan(-90)"), "PushVal inf");
    assert_eq!(ret(B516_1688, "tan(-180)"), "PushInt 0");
    assert_eq!(ret(B516_1688, "tan(1e10)"), "PushVal -5.671282");
}

#[test]
fn a_colour_left_to_run_keeps_a_null_alpha_as_0() {
    for byond in [B515_1637, ByondVersion::new(515, 1643)] {
        assert_eq!(
            ret(byond, "rgb(10, 20, 50, null, COLORSPACE_HSL)"),
            "PushVal \"#996e6600\""
        );
    }
    for byond in [ByondVersion::new(515, 1644), B515_1647, B516_1688] {
        assert_eq!(
            ret(byond, "rgb(10, 20, 50, null, COLORSPACE_HSL)"),
            "PushVal \"#996f6600\""
        );
    }
    for byond in [B515_1637, ByondVersion::new(515, 1644), B516_1688] {
        let code = ret(byond, "rgb(10, 20, 50, null, 4)");
        assert!(code.ends_with("PushInt 0\nPushInt 4\nRgbEx"), "{}", code);
        let code = ret(byond, "rgb(10, 20, 50, \"x\", 1.5)");
        assert!(code.ends_with("PushInt 0\nPushVal 1.5\nRgbEx"), "{}", code);
        let code = ret(byond, "rgb(a, 20, 50, null, COLORSPACE_HSL)");
        assert!(code.ends_with("GetVar null\nPushInt 2\nRgbEx"), "{}", code);
        let code = ret(byond, "rgb(a, 20, 50, \"x\", COLORSPACE_HSL)");
        assert!(
            code.ends_with("PushVal \"x\"\nPushInt 2\nRgbEx"),
            "{}",
            code
        );
        let code = ret(byond, "rgb(10, 20, 50, null, a)");
        assert!(
            code.ends_with("GetVar null\nGetVar arg(0)\nRgbEx"),
            "{}",
            code
        );
    }
}

#[track_caller]
fn returned_nodes(byond: ByondVersion, expr: &str) -> Vec<dmasm_bytecode::Node> {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let code = format!("/proc/f(a)\n\treturn {expr}\n");
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code);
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
        order: &dmasm_compiler::compiler::VisitingOrder::for_build(&tree, byond),
        ty: tree.root(),
        name: "f",
        value,
        file: "test.dm",
        debug_info: false,
        index: None,
        byond,
        file_names: None,
    };
    compile_proc(&source).unwrap().nodes
}

#[track_caller]
fn pushed_number(byond: ByondVersion, expr: &str) -> f32 {
    returned_nodes(byond, expr)
        .iter()
        .find_map(|node| match node {
            dmasm_bytecode::Node::Instruction(
                dmasm_bytecode::Instruction::PushVal(dmasm_bytecode::Value::Number(n)),
                _,
            ) => Some(*n),
            dmasm_bytecode::Node::Instruction(dmasm_bytecode::Instruction::PushInt(n), _) => {
                Some(*n as f32)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{}: no number pushed", expr))
}

#[test]
fn trig_of_an_infinity_or_a_nan_is_dreammakers_nan() {
    let negative = |byond, expr: &str| {
        let n = pushed_number(byond, expr);
        assert!(n.is_nan(), "{}: unexpected folded result {}", expr, n);
        n.is_sign_negative()
    };
    for byond in [B515_1637, B516_1688] {
        assert!(negative(byond, "tan(1.#INF)"));
        assert!(negative(byond, "sin(1.#INF)"));
        assert!(negative(byond, "cos(-1.#INF)"));
        assert!(negative(byond, "cos(1.#INF)"));
        assert!(negative(byond, "tan(1.#INF - 1.#INF)"));
    }
    assert!(negative(B515_1637, "tan(-1.#INF)"));
    assert!(!negative(B516_1688, "tan(-1.#INF)"));
    assert!(negative(B515_1637, "sin(-1.#INF)"));
    assert!(!negative(B516_1688, "sin(-1.#INF)"));
    assert!(!negative(B516_1688, "cos(1.#INF - 1.#INF)"));
    assert!(!negative(B515_1637, "arccos(1.#INF - 1.#INF)"));
    assert!(negative(B516_1688, "arccos(1.#INF - 1.#INF)"));
}

#[test]
fn abs_and_clamp_keep_a_nan() {
    for byond in [B515_1637, B516_1688] {
        for expr in ["abs(1.#INF - 1.#INF)", "clamp(1.#INF - 1.#INF, 0, 1)"] {
            let n = pushed_number(byond, expr);
            assert!(
                n.is_nan() && n.is_sign_negative(),
                "{}: unexpected folded result {}",
                expr,
                n
            );
        }
        assert_eq!(pushed_number(byond, "clamp(5, 3, 1)"), 3.0);
        assert_eq!(pushed_number(byond, "abs(-2.5)"), 2.5);
    }
}

#[test]
fn a_macro_that_takes_a_value_goes_to_the_next_one() {
    let text = |expr: &str| ret(B516_1688, expr);
    assert_eq!(text(r#""\ref[a]""#), "GetVar arg(0)\nFormat \"\\ref[]\" 1");
    assert_eq!(
        text(r#""x\ref y[a]""#),
        "GetVar arg(0)\nFormat \"x y\\ref[]\" 1"
    );
    assert_eq!(
        text(r#""\roman x [a]""#),
        "GetVar arg(0)\nFormat \" x \\roman[]\" 1"
    );
    assert_eq!(text(r#""x \ref""#), "PushVal \"x \"");
    assert_eq!(text(r#""[a]\roman""#), "GetVar arg(0)\nFormat \"[]\" 1");
    assert_eq!(
        text(r#""\ref\icon[a]""#),
        "GetVar arg(0)\nFormat \"\\ref[]\" 1"
    );
    assert_eq!(
        text(r#""\the \ref[a]""#),
        "GetVar arg(0)\nFormat \"\\the[]\" 1"
    );
    assert_eq!(text(r#""\U01F600""#), "PushVal \"\u{1F600}\"");
}

#[test]
fn a_colour_or_style_macro_again_ends_it() {
    let text = |t: &str| ret(B516_1688, &format!("\"{t}\""));
    assert_eq!(text(r"\red x \red y"), r#"PushVal "\red x\color y""#);
    assert_eq!(text(r"\red x\red y"), r#"PushVal "\red x\color y""#);
    assert_eq!(text(r"\red x \blue y"), r#"PushVal "\red x\blue  y""#);
    assert_eq!(
        text(r"\red x \red y \red z"),
        r#"PushVal "\red x\color y \red z""#
    );
    assert_eq!(text(r"\bold x \bold y"), r#"PushVal "\bold x\bold  y""#);
    assert_eq!(text(r"\bold x \italic y"), r#"PushVal "\bold x \italic y""#);
    assert_eq!(
        text(r"\italic x \italic y"),
        r#"PushVal "\italic x\italic  y""#
    );
}

#[test]
fn a_macro_that_ends_a_colour_drops_greens_code_byte_before_it() {
    let bytes = |t: &str| {
        returned_nodes(B516_1688, &format!("\"{t}\""))
            .into_iter()
            .find_map(|node| match node {
                dmasm_bytecode::Node::Instruction(
                    dmasm_bytecode::Instruction::PushVal(dmasm_bytecode::Value::DMString(s)),
                    _,
                ) => Some(s.0),
                _ => None,
            })
            .expect("a string is pushed")
    };
    assert_eq!(bytes(r"\green \red x"), b"\xFF\xFF\x1F x");
    assert_eq!(bytes(r"\green \green x"), b"\xFF\xFF\x1E x");
}

#[test]
fn strike_is_not_a_text_macro() {
    for (string, sequence) in [
        (r"\strike x", r"\strike"),
        (r"\strike1", r"\strike1"),
        (r"\q_r y", r"\q_r"),
        (r"\xzz", r"\x"),
        (r"\! y", r"\!"),
        (r"\!a y", r"\!a"),
        (r"\foo-bar", r"\foo-bar"),
        (r"\foo.bar y", r"\foo.bar"),
    ] {
        let err =
            compile_for(B516_1688, &format!("/proc/f(a)\n\treturn \"{string}\"\n")).unwrap_err();
        assert!(
            err.contains(&format!("`{sequence}`")),
            "{}: {}",
            string,
            err
        );
    }
}

#[test]
fn json_decode_takes_flags() {
    for byond in [B515_1637, B516_1688] {
        assert_eq!(ret(byond, "json_decode(a)"), "GetVar arg(0)\nJsonDecode");
        assert_eq!(
            ret(byond, "json_decode(a, 1)"),
            "GetVar arg(0)\nPushInt 1\nJsonDecodeFlags 2"
        );
    }
}

#[test]
fn text2ascii_char_of_a_constant_folds() {
    for byond in [B515_1637, B516_1688] {
        assert_eq!(ret(byond, "text2ascii_char(\"abc\")"), "PushInt 97");
        assert_eq!(ret(byond, "text2ascii_char(\"é\")"), "PushInt 233");
        assert_eq!(ret(byond, "text2ascii(\"é\")"), "PushInt 233");
    }
}

#[test]
fn rgb2num_of_a_constant_colour() {
    for byond in [B515_1637, B516_1688] {
        let v = |expr: &str| ret(byond, expr);
        assert_eq!(
            v("rgb2num(\"#102030\")"),
            "PushInt 16\nPushInt 32\nPushInt 48\nNewList 3"
        );
        assert_eq!(
            v("rgb2num(\"#10203040\")"),
            "PushInt 16\nPushInt 32\nPushInt 48\nPushInt 64\nNewList 4"
        );
        assert_eq!(
            v("rgb2num(\"#123\")"),
            "PushInt 17\nPushInt 34\nPushInt 51\nNewList 3"
        );
        assert_eq!(
            v("rgb2num(\"#1234\")"),
            "PushInt 17\nPushInt 34\nPushInt 51\nPushInt 68\nNewList 4"
        );
        assert_eq!(
            v("rgb2num(\"Green\")"),
            "PushInt 0\nPushInt 192\nPushInt 0\nNewList 3"
        );
        assert_eq!(
            v("rgb2num(\"none\")"),
            "PushInt 0\nPushInt 0\nPushInt 0\nPushInt 0\nNewList 4"
        );
        assert_eq!(
            v("rgb2num(null)"),
            "PushInt 255\nPushInt 255\nPushInt 255\nNewList 3"
        );
        assert_eq!(
            v("rgb2num(\"#102030\", COLORSPACE_RGB)"),
            "PushInt 16\nPushInt 32\nPushInt 48\nNewList 3"
        );
        assert_eq!(
            v("rgb2num(\"#102030\", 5)"),
            "PushInt 16\nPushInt 32\nPushInt 48\nNewList 3"
        );
        assert_eq!(
            compile_for(
                byond,
                "var/colour_literal = \"#102030\"\n/proc/f(a)\n\treturn rgb2num(\"#102030\", COLORSPACE_HSV)\n",
            )
            .unwrap(),
            "PushVal \"#102030\"\nPushInt 1\nRgb2Num\nRet\nEnd"
        );
        assert_eq!(
            v("rgb2num(\"#GGGGGG\")"),
            "PushVal \"#GGGGGG\"\nPushInt 0\nRgb2Num"
        );
        assert_eq!(
            v("rgb2num(\"pink\")"),
            "PushVal \"pink\"\nPushInt 0\nRgb2Num"
        );
        assert_eq!(v("rgb2num(\"#102030\") ? a : 2"), "GetVar arg(0)");
        assert_eq!(v("rgb2num(\"red\", COLORSPACE_HSV) && a"), "GetVar arg(0)");
        assert_eq!(v("!rgb2num(\"#123\")"), "PushInt 0");
    }
}

#[test]
fn rarer_forms_of_builtins() {
    let v = |expr: &str| ret(B516_1688, expr);
    assert_eq!(
        v("block(a, 2, 3)"),
        "GetVar arg(0)\nPushInt 2\nPushInt 3\nPushVal null\nPushVal null\nPushVal null\nBlockXYZ"
    );
    assert_eq!(
        v("block(a, 2, 3, 4)"),
        "GetVar arg(0)\nPushInt 2\nPushInt 3\nPushInt 4\nPushVal null\nPushVal null\nBlockXYZ"
    );
    assert_eq!(v("time2text()"), "PushVal null\nPushVal null\nTime2Text");
    assert_eq!(v("round()"), "PushVal null\nRound");
    assert_eq!(v("browse(a)"), "GetVar arg(0)");
    assert_eq!(
        v("browse(a, 1, 2)"),
        "GetVar arg(0)\nPushInt 1\nPop\nPushInt 2\nPop"
    );
    assert_eq!(v("output(a, 1)"), "GetVar arg(0)\nPushInt 1\nPop");
    assert_eq!(v("load_resource(a)"), "GetVar arg(0)");
    assert_eq!(
        v("shutdown(a)"),
        "GetVar arg(0)\nPushVal null\nShutdownArgs"
    );
    assert_eq!(v("statpanel(a)"), "GetVar arg(0)\nStatPanelCheck\nGetFlag");
    assert_eq!(v("animate(a)"), "GetVar arg(0)\nNullAnimate");
    assert_eq!(
        v("animate(a, time = 5)"),
        "PushInt 1\nGetVar arg(0)\nPushVal \"time\"\nPushInt 5\nNewAssocList 2\nAnimate"
    );
    assert_eq!(v("animate(a, a + 1, 3)"), "GetVar arg(0)\nNullAnimate");
    assert_eq!(v("initial(a)"), "GetVar initial(arg(0))");
    assert_eq!(v("initial(src)"), "GetVar initial(src)");
    assert_eq!(v("initial(.)"), "GetVar initial(dot)");
    assert_eq!(
        v("alist(a, \"k\" = 2)"),
        "GetVar arg(0)\nPushVal null\nPushVal \"k\"\nPushInt 2\nNewAlist 2"
    );
    assert_eq!(
        v("alist(1, 2)"),
        "PushInt 1\nPushVal null\nPushInt 2\nPushVal null\nNewAlist 2"
    );
}

#[test]
fn an_integer_literal_beyond_an_i32_before_515_1644() {
    for byond in [B515_1637, ByondVersion::new(515, 1643)] {
        assert_eq!(
            ret(byond, "a + 3000000000"),
            "GetVar arg(0)\nPushVal 2147483600\nAdd"
        );
        assert_eq!(
            ret(byond, "a + 0xFFFFFFFF"),
            "GetVar arg(0)\nPushVal 2147483600\nAdd"
        );
        assert_eq!(
            ret(byond, "a + -3000000000"),
            "GetVar arg(0)\nPushVal -2147483600\nAdd"
        );
        assert_eq!(
            ret(byond, "a + 3e9"),
            "GetVar arg(0)\nPushVal 3000000000\nAdd"
        );
        assert_eq!(
            ret(byond, "a + 3000000000.0"),
            "GetVar arg(0)\nPushVal 3000000000\nAdd"
        );
    }
    for byond in [ByondVersion::new(515, 1644), B515_1647, B516_1688] {
        assert_eq!(
            ret(byond, "a + 3000000000"),
            "GetVar arg(0)\nPushVal 3000000000\nAdd"
        );
    }
}

#[test]
fn a_hexadecimal_literal_beyond_an_i32() {
    assert_eq!(
        ret(B516_1688, "a + 0xFFFFFFFF"),
        "GetVar arg(0)\nPushVal 4294967300\nAdd"
    );
    assert_eq!(
        ret(B516_1688, "a + 0x80000000"),
        "GetVar arg(0)\nPushVal 2147483600\nAdd"
    );
    assert_eq!(
        ret(B516_1688, "a + 0x7FFFFFFF"),
        "GetVar arg(0)\nPushVal 2147483600\nAdd"
    );
    assert_eq!(ret(B515_1647, "0xDEADBEEF"), "PushVal 3735928600");
}

#[test]
fn folds_at_the_edges() {
    for byond in [B515_1637, B516_1688] {
        let folds = |expr: &str, to: &str| assert_eq!(ret(byond, expr), to, "{expr}");
        folds("(1 << 32)", "PushInt 1");
        folds("(1 << 33)", "PushInt 2");
        folds("(1 << 31)", "PushInt 0");
        folds("(16777215 << 36)", "PushVal 16777200");
        folds("(255 >> 36)", "PushInt 15");
        folds("(-1 >> 36)", "PushVal 1048575");
        folds("(1 << 65505)", "PushInt 2");
        folds("(1 << 65537)", "PushInt 0");
        folds("(255 >> 131073)", "PushInt 0");
        folds("(1 << -1)", "PushInt 1");
        folds("(3e9 % 7)", "PushInt 1");
        folds("(-1e30 % 7)", "PushVal -1");
        folds("(3e9 % 3e9)", "PushInt 0");
        folds("(2147483648 % 7)", "PushVal -2");
        folds("(7 % 3e9)", "PushInt 7");
        folds("(0 ** -7)", "PushInt 0");
        folds("(0 ** -0.5)", "PushInt 0");
        folds("(0 ** -1)", "PushVal inf");
        folds("(2 ** -1)", "PushVal 0.5");
        folds("arctan(0, 0)", "PushInt 0");
        folds("(\"a\" << 2)", "PushInt 0");
        folds("(null << 2)", "PushInt 0");
        folds("(5 >> \"a\")", "PushInt 5");
        folds("(5 / \"a\")", "PushInt 5");
        folds("(6 / null)", "PushInt 6");
        folds("tan(1.#INF)", "PushVal NaN");
        folds("sqrt(1.#IND)", "PushVal NaN");
        folds("arcsin(1.#IND)", "PushVal NaN");
        folds("arccos(1.#INF - 1.#INF)", "PushVal NaN");
    }
    assert_eq!(ret(B516_1688, "fract(1.#INF)"), "PushInt 0");
}

#[test]
fn float_mod_folds() {
    assert_eq!(ret(B516_1688, "10 %% 3"), "PushInt 1");
    assert_eq!(ret(B516_1688, "7 %% 0.1"), "PushVal 0.0999999");
    assert_eq!(ret(B515_1637, "1e30 %% 1e10"), "PushVal 6688855000");
}

#[test]
fn builtins_515_lacks_are_calls() {
    let code = "/proc/sign(x)\n\treturn x\n/proc/f(a)\n\treturn sign(a)\n";
    assert_eq!(
        compile_for(B515_1647, code).unwrap(),
        "GetVar arg(0)\nCallGlob 1 /proc/sign\nRet\nEnd"
    );
    assert_eq!(
        compile_for(B516_1659, code).unwrap(),
        "GetVar arg(0)\nSign\nRet\nEnd"
    );
}

#[test]
fn language_515_lacks_is_refused() {
    let err = compile_for(B515_1647, "/proc/f(a)\n\treturn alist(a = 1)\n").unwrap_err();
    assert!(
        err.contains("BYOND 515.1647 does not support `alist()`"),
        "{}",
        err
    );
    let err = compile_for(
        B515_1647,
        "/proc/f(a)\n\tfor (var/k, v in a)\n\t\treturn k\n",
    )
    .unwrap_err();
    assert!(
        err.contains("does not support `for (k, v in list)`"),
        "{}",
        err
    );
    let err = compile_for(
        ByondVersion::new(515, 1643),
        "/proc/f(a)\n\treturn __PROC__\n",
    )
    .unwrap_err();
    assert!(err.contains("does not support `__PROC__`"), "{}", err);
    assert!(compile_for(
        ByondVersion::new(515, 1644),
        "/proc/f(a)\n\treturn __PROC__\n"
    )
    .is_ok());
}

#[test]
fn safe_element_changes_restore_the_cache_first_from_516_1685() {
    let code = "/datum/t\n\tvar/list/l = list(1)\n/proc/f(datum/t/a, b)\n\ta?.l[1] += b\n\ta?.l[1] ||= b\n";
    let new = compile_for(ByondVersion::new(516, 1685), code).unwrap();
    assert!(
        new.contains(
            "PushCache\nGetVar arg(1)\nPopCache\nGetVar cache[\"l\"]\nPushInt 1\nSetVar cache_key"
        ),
        "{}",
        new
    );
    assert!(
        new.contains("PushCache\nPopCache\nGetVar cache[\"l\"]\nPushInt 1\nSetVar cache_key"),
        "{}",
        new
    );
    for byond in [ByondVersion::new(516, 1684), ByondVersion::new(515, 1637)] {
        let old = compile_for(byond, code).unwrap();
        assert!(old.contains("PushCache\nGetVar arg(1)\nGetVar cache[\"l\"]\nPushInt 1\nPopCache\nSetVar cache_key"), "{}", old);
        assert!(
            old.contains("PushCache\nGetVar cache[\"l\"]\nPushInt 1\nPopCache\nSetVar cache_key"),
            "{}",
            old
        );
    }
}

#[test]
fn bit_not_folds() {
    let byond = ByondVersion::LATEST;
    assert_eq!(ret(byond, "~-1"), "PushVal 16777215");
    assert_eq!(ret(byond, "-~1"), "PushVal -16777214");
    assert_eq!(ret(byond, "~-3.25"), "PushVal 16777215");
    assert_eq!(ret(byond, "~\"x\""), "PushVal 16777215");
    assert_eq!(ret(byond, "~null"), "PushVal 16777215");
    assert_eq!(ret(byond, "~256"), "PushVal 16776959");
}

#[test]
fn text2ascii_of_empty_text_folds() {
    for byond in [ByondVersion::new(515, 1637), ByondVersion::LATEST] {
        assert_eq!(ret(byond, "text2ascii(\"\")"), "PushInt 0");
        assert_eq!(ret(byond, "text2ascii(\"x\")"), "PushInt 120");
    }
}

#[test]
fn log_folds_in_double_precision_before_515_1644() {
    assert_eq!(
        ret(ByondVersion::new(515, 1643), "log(1.5, 255.519)"),
        "PushVal 13.671452"
    );
    assert_eq!(
        ret(ByondVersion::new(515, 1644), "log(1.5, 255.519)"),
        "PushVal 13.6714525"
    );
}

#[test]
fn proc_macro_in_call_before_515_1644() {
    let b = ByondVersion::new(515, 1637);
    let code = compile_for(b, "/proc/f(a)\n\tcall(a, __PROC__)(a)\n").unwrap();
    assert!(code.contains("PushVal /proc/f"), "{}", code);
    assert_eq!(ret(b, "nameof(__PROC__)"), "PushVal \"f\"");
    assert!(compile_for(b, "/proc/f(a)\n\treturn __PROC__\n").is_err());
}

#[test]
fn a_colour_of_constants_is_its_text_in_any_colour_space() {
    let text = |expr: &str| ret(B516_1688, expr);
    assert_eq!(text("rgb(1.9, 2.5, 300, 127.9)"), "PushVal \"#0102ff7f\"");
    assert_eq!(
        text("rgb(120, 100, 50, space = COLORSPACE_RGB)"),
        "PushVal \"#786432\""
    );
    assert_eq!(text("rgb(1, 2, 3, null)"), "PushVal \"#01020300\"");
    assert_eq!(
        text("rgb(h = 120, s = 100, v = 60, a = null)"),
        "PushVal \"#00990000\""
    );
    assert_eq!(text("rgb(h = 120, s = 100, v = 60)"), "PushVal \"#009900\"");
    assert_eq!(
        text("rgb(359, 60, 60, 200, COLORSPACE_HSV)"),
        "PushVal \"#993d3fc8\""
    );
    assert_eq!(text("rgb(h = -30, s = 150, v = 64)"), "PushVal \"#a30052\"");
    assert_eq!(text("rgb(l = 13, h = 351, s = 180)"), "PushVal \"#42000a\"");
    assert_eq!(text("rgb(h = 120, c = 100, y = 50)"), "PushVal \"#00e500\"");
    assert_eq!(
        text("rgb(50, 300, 92, space = COLORSPACE_HCY)"),
        "PushVal \"#fffd25\""
    );
    assert_eq!(text("rgb(h = -27, y = -5, c = 255)"), "PushVal \"#001400\"");
    assert_eq!(
        text("rgb(h = 120, s = 100, l = 60) + \"x\""),
        "PushVal \"#33ff33x\""
    );
    for build in [
        B515_1647,
        ByondVersion::new(516, 1648),
        ByondVersion::new(516, 1656),
    ] {
        assert_eq!(
            ret(build, "rgb(h = 90, s = 100.4, v = 64)"),
            "PushVal \"#51a300\""
        );
    }
    for build in [ByondVersion::new(516, 1657), B516_1659] {
        assert_eq!(
            ret(build, "rgb(h = 90, s = 100.4, v = 64)"),
            "PushVal \"#52a300\""
        );
    }
    assert_eq!(
        text("rgb(0, 60, 25, space = COLORSPACE_HSV)"),
        "PushVal \"#401919\""
    );
    assert_eq!(
        text("rgb(200, 100, 75, space = COLORSPACE_HSV)"),
        "PushVal \"#0080bf\""
    );
    assert_eq!(
        text("rgb(0, 0, 70, space = COLORSPACE_HSV)"),
        "PushVal \"#b3b3b3\""
    );
    assert_eq!(
        text("rgb(180, 60, 25, space = COLORSPACE_HSL)"),
        "PushVal \"#196666\""
    );
    assert_eq!(
        text("rgb(200, 80, 50, space = COLORSPACE_HSL)"),
        "PushVal \"#19a2e6\""
    );
    assert_eq!(
        text("rgb(0, 60, 25, space = COLORSPACE_HCY)"),
        "PushVal \"#991919\""
    );
    for byond in [B515_1637, ByondVersion::new(515, 1643)] {
        assert_eq!(
            ret(byond, "rgb(158, 53, 70, 64, COLORSPACE_HSV)"),
            "PushVal \"#54b29040\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 70, space = COLORSPACE_HSV)"),
            "PushVal \"#b2b2b2\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 70, space = COLORSPACE_HSL)"),
            "PushVal \"#b3b3b3\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 70, space = COLORSPACE_HCY)"),
            "PushVal \"#b2b2b2\""
        );
        assert_eq!(
            ret(byond, "rgb(330, 60, 75, space = COLORSPACE_HCY)"),
            "PushVal \"#e6aac8\""
        );
        assert_eq!(
            ret(byond, "rgb(200, 100, 75, space = COLORSPACE_HSV)"),
            "PushVal \"#0080bf\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HSV)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HSL)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HCY)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(h = 90, s = 100.4, v = 64)"),
            "PushVal \"#51a300\""
        );
        assert_eq!(
            ret(byond, "rgb(h = -30, s = 150, v = 64)"),
            "PushVal \"#a30029\""
        );
        assert_eq!(
            ret(byond, "rgb(1e9, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#ff00ff\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(-1e18, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 50, space = COLORSPACE_HSL)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 50, space = COLORSPACE_HCY)"),
            "PushVal \"#ff4949\""
        );
        assert_eq!(
            ret(byond, "rgb(-1e18, 100, 50, space = COLORSPACE_HCY)"),
            "PushVal \"#ff4949\""
        );
    }
    for byond in [ByondVersion::new(515, 1644), B515_1647, B516_1688] {
        assert_eq!(
            ret(byond, "rgb(1e9, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#aa00ff\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#ffaa00\""
        );
        assert_eq!(
            ret(byond, "rgb(-1e18, 100, 100, space = COLORSPACE_HSV)"),
            "PushVal \"#ff00aa\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 50, space = COLORSPACE_HSL)"),
            "PushVal \"#ffaa00\""
        );
        assert_eq!(
            ret(byond, "rgb(1e18, 100, 50, space = COLORSPACE_HCY)"),
            "PushVal \"#be7f00\""
        );
        assert_eq!(
            ret(byond, "rgb(-1e18, 100, 50, space = COLORSPACE_HCY)"),
            "PushVal \"#ff33bb\""
        );
    }
    for byond in [ByondVersion::new(515, 1644), B515_1647] {
        assert_eq!(
            ret(byond, "rgb(330, 60, 75, space = COLORSPACE_HCY)"),
            "PushVal \"#e6aac8\""
        );
        assert_eq!(
            ret(byond, "rgb(158, 53, 70, 64, COLORSPACE_HSV)"),
            "PushVal \"#54b39040\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 70, space = COLORSPACE_HSV)"),
            "PushVal \"#b3b3b3\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 70, space = COLORSPACE_HCY)"),
            "PushVal \"#b3b3b3\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HSV)"),
            "PushVal \"#010101\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HSL)"),
            "PushVal \"#010101\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 0, 0.19607842, space = COLORSPACE_HCY)"),
            "PushVal \"#010101\""
        );
    }
    assert_eq!(
        ret(B515_1637, "rgb(0, 0, 71, space = COLORSPACE_HSV)"),
        "PushVal \"#b5b5b5\""
    );
    for byond in [B515_1637, ByondVersion::new(515, 1644), B516_1688] {
        assert_eq!(
            ret(byond, "hsl2rgb(0, 0, 0.19607842)"),
            "PushVal \"#000000\""
        );
        assert_eq!(ret(byond, "hsl2rgb(10, 20, 50)"), "PushVal \"#996f66\"");
        assert_eq!(ret(byond, "rgb(1e20, -1e20, 300)"), "PushVal \"#ff00ff\"");
        assert_eq!(
            ret(byond, "rgb(0, 100, 1e6, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 1e10, 1e10, space = COLORSPACE_HSL)"),
            "PushVal \"#ffffff\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 1e10, 1e10, space = COLORSPACE_HCY)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(120, 100, 1e10, space = COLORSPACE_HCY)"),
            "PushVal \"#00ff00\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1e6, space = COLORSPACE_HCY)"),
            "PushVal \"#ffffff\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1e9, space = COLORSPACE_HCY)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1.#INF, space = COLORSPACE_HCY)"),
            "PushVal \"#000000\""
        );
    }
    for byond in [
        B515_1637,
        ByondVersion::new(515, 1644),
        ByondVersion::new(516, 1656),
    ] {
        assert_eq!(
            ret(byond, "rgb(0, 1e10, 1e10, space = COLORSPACE_HSV)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1e9, space = COLORSPACE_HSV)"),
            "PushVal \"#000000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1.#INF, space = COLORSPACE_HSV)"),
            "PushVal \"#000000\""
        );
    }
    for byond in [ByondVersion::new(516, 1657), B516_1688] {
        assert_eq!(
            ret(byond, "rgb(0, 1e10, 1e10, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1e9, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
        assert_eq!(
            ret(byond, "rgb(0, 100, 1.#INF, space = COLORSPACE_HSV)"),
            "PushVal \"#ff0000\""
        );
    }
    assert!(text("rgb(a, 2, 3)").ends_with("Rgb"));
    assert!(text("rgb(h = a, s = 2, v = 3)").ends_with("RgbEx"));
}

#[test]
fn a_gradient_written_out_is_read_at_an_index() {
    assert_eq!(
        ret(B516_1688, "gradient(list(\"#000000\", \"#ffffff\"), a)"),
        "PushVal \"#000000\"\nPushVal \"#ffffff\"\nNewList 2\nGetVar arg(0)\nGradientIndex"
    );
    assert_eq!(
        ret(B516_1688, "gradient(a, 0.5)"),
        "GetVar arg(0)\nPushVal 0.5\nNewList 2\nGradient"
    );
    assert_eq!(
        ret(B516_1688, "gradient(arglist(a))"),
        "GetVar arg(0)\nGradient"
    );
}

#[test]
fn a_comparison_a_logical_operator_folds_to_is_tested_as_a_value() {
    let test = |condition: &str| {
        compile_for(
            B516_1688,
            &format!("/proc/f(a, b)\n\tif ({condition})\n\t\treturn 1\n"),
        )
        .unwrap()
    };
    assert!(
        test("a == b").contains("Teq\nPop\nJz"),
        "{}",
        test("a == b")
    );
    assert!(test("(a == b)").contains("Teq\nPop\nJz"));
    for condition in [
        "0 || (a == b)",
        "1 && (a == b)",
        "(0 || a == b)",
        "\"\" || (a == b)",
    ] {
        assert!(
            test(condition).contains("Teq\nPop\nGetFlag\nTest\nJz"),
            "{}: {}",
            condition,
            test(condition)
        );
    }
}

#[test]
fn a_logical_assignment_saves_the_cache_by_its_values_source() {
    let code = |body: &str| {
        compile_for(
            B516_1688,
            &format!("/datum/d\n\tvar/x\n/proc/f(datum/d/a, list/L, b)\n\t{body}\n"),
        )
        .unwrap()
    };
    let partly = code("a.x ||= (b ? (null ? L.len : 2) : 3)");
    assert!(
        partly.contains("PushCache") && partly.contains("PopCache"),
        "{}",
        partly
    );
    let side = code("a.x &&= (0 ? L.len : b)");
    assert!(
        side.contains("PushCache\nGetVar arg(2)\nPopCache"),
        "{}",
        side
    );
    let value = code("return (a.x ||= (b ? (null ? L.len : 2) : 3))");
    assert!(
        value.contains("PushCache") && value.contains("PopCache\nSetVarExpr"),
        "{}",
        value
    );
    assert!(!code("a.x ||= (b ? 2 : 3)").contains("PushCache"));
}

#[test]
fn an_implicit_value_in_a_safe_logical_assignment_is_refused_before_516_1673() {
    let types =
        "/datum/item\n/datum/thing\n\tvar/datum/item/o\n\tvar/datum/thing/t\n\tvar/list/l\n";
    let b516_1672 = ByondVersion::new(516, 1672);
    for body in [
        "b?.o ||= new",
        "b?.o &&= new",
        "b?.t.o ||= new",
        "b.t?.o ||= new",
        "b?.l[1] ||= new",
        "return (b?.o ||= new)",
        "b?.o ||= locate()",
        "b?.o ||= list(new)",
    ] {
        let src = format!("{types}/proc/f(datum/thing/b)\n\t{body}\n");
        for byond in [B515_1637, B516_1659, b516_1672] {
            assert_eq!(
                compile_for(byond, &src),
                Err("line 7: ?.: unknown variable type".to_owned()),
                "{} on {}",
                body,
                byond
            );
        }
        assert!(
            compile_for(ByondVersion::new(516, 1673), &src).is_ok(),
            "{}",
            body
        );
    }
    for body in ["b?.o = new", "b?.o += new", "b.o ||= new"] {
        let src = format!("{types}/proc/f(datum/thing/b)\n\t{body}\n");
        assert!(compile_for(B515_1637, &src).is_ok(), "{}", body);
    }
}

#[test]
fn vars_added_in_516_are_undefined_before_it() {
    for code in [
        "/proc/f(a)\n\treturn a:atom\n",
        "/proc/f(a)\n\treturn a:icon_w\n",
        "/proc/f(a)\n\treturn a:pixloc\n",
        "/proc/f(atom/a)\n\treturn a:icon_w\n",
        "/proc/f(sound/s)\n\treturn s.atom\n",
    ] {
        for byond in [B515_1637, B515_1647] {
            let refused = compile_for(byond, code).unwrap_err();
            assert!(
                refused.contains("undefined"),
                "{:?} {}: {}",
                byond,
                code,
                refused
            );
        }
        assert!(compile_for(B516_1659, code).is_ok(), "{}", code);
    }
}

fn parse_errors(byond: ByondVersion, code: &str) -> usize {
    let ctx = dreammaker::Context::default();
    byond.read_as(&ctx);
    let pp = dreammaker::Preprocessor::from_buffer(&ctx, "test.dm".into(), code.to_owned());
    let mut parser = dreammaker::Parser::new(&ctx, pp);
    parser.enable_procs();
    parser.parse_object_tree();
    let errors = ctx.errors();
    errors
        .iter()
        .filter(|e| e.severity() == dreammaker::Severity::Error)
        .count()
}

#[test]
fn empty_parentheses_are_omitted_expressions_before_516_1682() {
    let code = "/proc/g(a)\n/proc/f(a, list/l)\n\tg(())\n\tl[()] = 1\n\ta = \"[()]\"\n\ta = a ? () : ()\n\tCRASH(())\n\treturn ()\n";
    let old = compile_for(B516_1659, code).unwrap();
    assert_eq!(
        old.lines().take(10).collect::<Vec<_>>(),
        [
            "PushVal null",
            "CallGlob 1 /proc/g",
            "Pop",
            "PushInt 1",
            "GetVar arg(1)",
            "PushVal null",
            "ListSet",
            "PushVal null",
            "Format \"[]\" 1",
            "SetVar arg(0)",
        ],
    );
    assert!(old.ends_with("PushVal null\nCrash\nEnd\nEnd"), "{}", old);
    assert_eq!(parse_errors(B516_1659, code), 0);
    assert_eq!(parse_errors(B516_1688, code), 7);
    assert_eq!(parse_errors(B516_1659, "/proc/f(a)\n\ta = ()\n"), 1);
}

#[test]
fn builtin_members_match_dreammaker_across_builds() {
    let b1638 = ByondVersion::new(515, 1638);
    let b1642 = ByondVersion::new(515, 1642);
    let b1643 = ByondVersion::new(515, 1643);
    let b1644 = ByondVersion::new(515, 1644);
    let b1648 = ByondVersion::new(516, 1648);
    let all = [
        B515_1637, b1638, b1642, b1643, b1644, B515_1647, b1648, B516_1688,
    ];

    for byond in all {
        assert!(
            compile_for(byond, "/proc/f(image/i)\n\treturn i.vis_flags\n").is_err(),
            "{}: /image/vis_flags",
            byond
        );
        assert!(
            compile_for(
                byond,
                "/proc/f(image/i, client/c)\n\ti.Bump(null)\n\ti.Move(null)\n\treturn list(i.contents, c.pixel_step_size, world.channel)\n"
            )
            .is_ok(),
            "{}: build-independent additions",
            byond
        );
        for missing in ["blend_mode", "density", "factor", "threshold", "transform"] {
            assert!(
                compile_for(
                    byond,
                    &format!("/proc/f(dm_filter/d)\n\treturn d.{}\n", missing)
                )
                .is_err(),
                "{}: /dm_filter/{}",
                byond,
                missing
            );
        }
    }

    assert!(compile_for(B515_1637, "/proc/f(image/i)\n\treturn i.bounds\n").is_ok());
    assert!(compile_for(B515_1637, "/proc/f(image/i)\n\ti.locs = null\n").is_err());
    for byond in [b1638, b1642, b1643, b1644, B515_1647, b1648, B516_1688] {
        assert!(
            compile_for(byond, "/proc/f(image/i)\n\treturn i.bounds\n").is_err(),
            "{}: /image/bounds",
            byond
        );
    }

    for byond in [B515_1637, b1638, b1642] {
        assert!(
            compile_for(
                byond,
                "/proc/f(mutable_appearance/m)\n\treturn list(m.loc, m.x, m.contents)\n"
            )
            .is_ok(),
            "{}: ma inherits loc/x/contents",
            byond
        );
        assert!(
            compile_for(
                byond,
                "/proc/f(mutable_appearance/m)\n\treturn m.vis_flags\n"
            )
            .is_err(),
            "{}: ma lacks vis_flags",
            byond
        );
        assert!(
            compile_for(
                byond,
                "/proc/f(mutable_appearance/m)\n\treturn m.vis_locs\n"
            )
            .is_err(),
            "{}: ma lacks vis_locs",
            byond
        );
    }

    for byond in [b1643, b1644, B515_1647, b1648, B516_1688] {
        for missing in ["loc", "x", "y", "z", "contents"] {
            assert!(
                compile_for(
                    byond,
                    &format!("/proc/f(mutable_appearance/m)\n\treturn m.{}\n", missing)
                )
                .is_err(),
                "{}: ma/{}",
                byond,
                missing
            );
        }
        assert!(
            compile_for(
                byond,
                "/proc/f(mutable_appearance/m)\n\treturn list(m.vis_flags, m.vis_locs)\n"
            )
            .is_ok(),
            "{}: ma vis_flags/vis_locs",
            byond
        );
        assert!(
            compile_for(
                byond,
                "/image/var/u = 1\n/proc/f(mutable_appearance/m)\n\treturn m.u\n"
            )
            .is_ok(),
            "{}: ma inherits /image user vars",
            byond
        );
    }

    assert_eq!(parse_errors(b1643, "/mutable_appearance/proc/New()\n"), 0);
    assert_eq!(parse_errors(b1644, "/mutable_appearance/proc/New()\n"), 1);

    let scoped_bump = "/image/Bump()\n\treturn\n/proc/f()\n\treturn /mutable_appearance::Bump()\n";
    assert!(compile_for(b1643, scoped_bump).is_err());
    assert_eq!(
        compile_for(b1644, scoped_bump).unwrap(),
        "PushVal /image/Bump\nRet\nEnd"
    );
    let scoped_user =
        "/image/proc/custom()\n\treturn\n/proc/f()\n\treturn /mutable_appearance::custom()\n";
    assert_eq!(
        compile_for(b1643, scoped_user).unwrap(),
        "PushVal /image/proc/custom\nRet\nEnd"
    );

    for byond in [B515_1647, b1644] {
        assert!(
            compile_for(byond, "/proc/f(mutable_appearance/m)\n\treturn m.pixloc\n").is_err(),
            "{}: ma/pixloc",
            byond
        );
    }
    for byond in [b1648, B516_1688] {
        assert!(
            compile_for(
                byond,
                "/proc/f(mutable_appearance/m, alist/a, pixloc/p, vector/v)\n\tm.pixloc = p\n\ta.RemoveAll(1)\n\tp.Copy()\n\tp.Interpolate(p, 0.5)\n\tp.Normalize()\n\tv.Copy()\n\treturn callee.invisibility\n"
            )
            .is_ok(),
            "{}: 516 additions",
            byond
        );
        let err = compile_for(byond, "/proc/f()\n\tcallee.invisibility = 1\n").unwrap_err();
        assert!(err.contains("constant"), "{}: {}", byond, err);
    }
}

#[test]
fn alternating_builds_do_not_contaminate_builtin_tree_cache() {
    let builds = [
        B515_1637,
        ByondVersion::new(515, 1638),
        ByondVersion::new(515, 1643),
        ByondVersion::new(515, 1644),
        ByondVersion::new(516, 1648),
        B515_1637,
        ByondVersion::new(515, 1643),
        ByondVersion::new(516, 1689),
    ];
    for byond in builds {
        let tree = dmasm_compiler::compiler::builtin_object_tree(byond);
        let has_legacy = tree
            .expect("/image")
            .get_var_declaration("bounds")
            .is_some();
        assert_eq!(
            has_legacy,
            byond.legacy_movable_image_builtins(),
            "{}",
            byond
        );
        let ma_has_loc = tree
            .expect("/mutable_appearance")
            .get_var_declaration("loc")
            .is_some();
        assert_eq!(
            ma_has_loc,
            byond.image_derived_mutable_appearance(),
            "{}",
            byond
        );
        let ma_has_new = tree.expect("/mutable_appearance").get_proc("New").is_some();
        assert_eq!(
            ma_has_new,
            !byond.mutable_appearance_without_builtin_procs(),
            "{}",
            byond
        );
        let ma_has_pixloc = tree
            .expect("/mutable_appearance")
            .get_var_declaration("pixloc")
            .is_some();
        assert_eq!(ma_has_pixloc, byond.declares_516_builtins(), "{}", byond);
    }
}
