use dmasm::{
	diagnostic::{Diagnostic, Id},
	reload::{
		BuiltinInherited, ConstValue, GlobalInit, InList, InitProc, InputType, LineMove, NewProc, NewType, NewVar, Param, Plan, ProcKey, ProcReload,
		ProcSettings, Redeclared, RemovedProc, RemovedVar, Reparented, ReparentedType, SettingsChange, StaticOwner, StaticVar, VarDefault
	},
	DMString, GlobalVar, Instruction, Label, Node, StaticScope, Value, Variable
};

use crate::{
	BuiltLocalReads, BuiltProcStatics, BuiltStaticInit, BuiltStaticKind, BuiltStaticLocal, BuiltStaticName, BuiltStaticSlot, BuiltStaticValue,
	BuiltStatics, HotReloadRequest, HotReloadResource, LocalBlock, LocalDeclaration, LocalReads, LocalStatement, ParsedRead, ProcLocalScopes, ReadOf,
	ShadowingProc, SourceGlobals, PROTOCOL_VERSION
};

const RECORDED: (u32, u64) = (27, 0x192A_EC3C_14C0_5313);

fn key(path: &str, override_id: u32) -> ProcKey {
	ProcKey {
		path: path.to_owned(),
		override_id
	}
}

fn global(name: &str, scope: Option<StaticScope>) -> Variable {
	Variable::Global(GlobalVar::named(name.as_bytes(), scope))
}

fn nodes() -> Vec<Node> {
	let in_proc = StaticScope::Proc {
		path: "/datum/a/proc/f".to_owned(),
		nth: 1
	};
	let set = |var| Node::Instruction(Instruction::SetVar(var), ());
	vec![
		Node::Comment("a comment".to_owned()),
		Node::Instruction(Instruction::DbgFile(DMString(b"code/a.dm".to_vec())), ()),
		Node::Instruction(Instruction::DbgLine(7), ()),
		Node::Instruction(Instruction::PushVal(Value::Number(1.5)), ()),
		set(global("total", None)),
		Node::Instruction(Instruction::PushVal(Value::DMString(DMString(b"text".to_vec()))), ()),
		set(global("total", Some(StaticScope::Global))),
		Node::Instruction(Instruction::PushVal(Value::Path("/datum/a".to_owned())), ()),
		set(global("count", Some(StaticScope::Type("/datum/a".to_owned())))),
		Node::Instruction(Instruction::PushVal(Value::Resource("icons/a.dmi".to_owned())), ()),
		set(global("seen", Some(in_proc))),
		Node::Instruction(Instruction::Jmp(Label::Named("end".to_owned())), ()),
		Node::Label(Label::Named("end".to_owned())),
		Node::Instruction(
			Instruction::GetVar(Variable::SetCache(
				Box::new(Variable::Src),
				Box::new(Variable::Field(DMString(b"name".to_vec())))
			)),
			()
		),
		Node::Instruction(Instruction::Ret, ()),
		Node::Instruction(Instruction::End, ()),
	]
}

fn code(path: &str) -> ProcReload {
	let value = |path: &str| ProcReload {
		proc: key(path, 0),
		nodes: nodes(),
		locals: vec![],
		params: vec![],
		settings: None,
		statics: vec![],
		warnings: vec![]
	};
	let param = |name: &str, in_list| Param {
		name: name.to_owned(),
		input: InputType::TEXT | InputType::COMMAND_TEXT,
		in_list
	};
	ProcReload {
		proc: key(path, 2),
		nodes: nodes(),
		locals: vec!["i".to_owned()],
		params: vec![
			param("a", InList::Builtin(0x7D01)),
			param("b", InList::Kept),
			param("c", InList::New(Box::new(value("(in list)")))),
		],
		settings: Some(ProcSettings {
			waitfor: false,
			background: true,
			name: Some("Name".to_owned()),
			desc: Some("What it does".to_owned()),
			category: Some("Category".to_owned()),
			no_category: true,
			hidden: true,
			popup_menu: false,
			instant: true,
			invisibility: Some(3),
			src: Some((true, 0x7F08))
		}),
		statics: vec![
			StaticVar {
				name: "seen".to_owned(),
				scope: StaticScope::Proc {
					path: path.to_owned(),
					nth: 0
				},
				value: Some(ConstValue::Number(2.0)),
				init: None,
				constant: true
			},
			StaticVar {
				name: "seen".to_owned(),
				scope: StaticScope::Proc {
					path: path.to_owned(),
					nth: 1
				},
				value: None,
				init: Some(Box::new(value("(static)"))),
				constant: false
			},
		],
		warnings: vec![Diagnostic::warning(Id::FoldedAngle, "a warning")]
	}
}

fn sample() -> HotReloadRequest {
	let default = |var: &str, value| VarDefault {
		var: var.to_owned(),
		value,
		types: vec!["/datum/a".to_owned(), "/datum/a/b".to_owned()]
	};
	HotReloadRequest {
		plan: Plan {
			new_types: vec![NewType {
				path: "/datum/a/new".to_owned(),
				parent: "/datum/a".to_owned(),
				fields: vec![
					("name".to_owned(), ConstValue::String("new".to_owned())),
					("icon".to_owned(), ConstValue::Resource("icons/a.dmi".to_owned())),
				]
			}],
			reloads: vec![code("/datum/a/f")],
			settings: vec![SettingsChange {
				proc: key("/datum/a/g", 1),
				settings: ProcSettings::default()
			}],
			new_procs: vec![NewProc {
				type_path: "/datum/a".to_owned(),
				name: "h".to_owned(),
				declared: true,
				verb: true,
				code: code("/datum/a/h")
			}],
			removed_procs: vec![RemovedProc {
				proc: key("/datum/a/gone", 0),
				type_path: "/datum/a".to_owned(),
				name: "gone".to_owned(),
				verb: false
			}],
			new_vars: vec![NewVar {
				type_path: "/datum/a".to_owned(),
				var: "added".to_owned(),
				flags: 5,
				value: ConstValue::Null,
				init: Some(Box::new(code("(initial value)"))),
				moved_from: vec!["/datum/a/b".to_owned()]
			}],
			redeclared: vec![Redeclared {
				type_path: String::new(),
				var: "total".to_owned(),
				flags: 2,
				value: Some(ConstValue::Path("/datum/a".to_owned())),
				init: Some(Box::new(code("(initial value)")))
			}],
			var_defaults: vec![default("hp", ConstValue::Number(4.0))],
			builtin_defaults: vec![default("desc", ConstValue::String("described".to_owned()))],
			builtin_inherited: vec![BuiltinInherited {
				var: "layer".to_owned(),
				types: vec!["/obj/a".to_owned()]
			}],
			init_procs: vec![
				InitProc {
					type_path: "/datum/a".to_owned(),
					code: Some(code("/datum/a/(init)"))
				},
				InitProc {
					type_path: "/datum/a/b".to_owned(),
					code: None
				},
			],
			reparented: vec![Reparented {
				type_path: "/datum/c".to_owned(),
				parent: "/datum/a".to_owned(),
				types: vec![ReparentedType {
					path: "/datum/c".to_owned(),
					declares: vec!["own".to_owned()],
					sets: vec!["hp".to_owned()],
					builtins: vec!["name".to_owned()],
					name: ConstValue::String("c".to_owned()),
					text: ConstValue::Null
				}]
			}],
			line_moves: vec![LineMove {
				proc: key("/datum/a/moved", 0),
				lines: vec![(3, 5), (4, 6)]
			}],
			removed_vars: vec![RemovedVar {
				type_path: "/datum/a".to_owned(),
				var: "old".to_owned()
			}]
		},
		resources: vec![HotReloadResource {
			path: "icons/a.dmi".to_owned(),
			ids: vec![3, 9]
		}],
		resource_dirs: vec!["icons".to_owned()],
		global_init: Some(GlobalInit {
			code: code("(global init)"),
			table: 1,
			owners: vec![
				None,
				Some(StaticOwner {
					proc: key("/datum/a/f", 1),
					new: false
				}),
				Some(StaticOwner {
					proc: key("/datum/a/f", 2),
					new: true
				}),
			]
		}),
		shadowing_procs: vec![ShadowingProc {
			global: "total".to_owned(),
			proc: key("/datum/a/f", 1),
			reads: vec![None, Some(0)],
			parsed: vec![ParsedRead {
				first_line: 7,
				last_line: 8,
				of: ReadOf::Global
			}]
		}],
		local_reads: vec![LocalReads {
			proc: key("/datum/a/f", 1),
			name: "seen".to_owned(),
			reads: vec![Some(1), None],
			parsed: vec![
				ParsedRead {
					first_line: 4,
					last_line: 5,
					of: ReadOf::Local(2)
				},
				ParsedRead {
					first_line: 5,
					last_line: 5,
					of: ReadOf::Global
				},
				ParsedRead {
					first_line: 0,
					last_line: 0,
					of: ReadOf::Either
				},
			],
			kept: vec![(0, 1)]
		}],
		source_globals: SourceGlobals {
			names: vec!["seen".to_owned()],
			shadowing_procs: vec![ShadowingProc {
				global: "seen".to_owned(),
				proc: key("/datum/a/f", 1),
				reads: vec![Some(0)],
				parsed: vec![]
			}],
			local_scopes: vec![ProcLocalScopes {
				proc: key("/datum/a/f", 1),
				files: vec!["code/a.dm".to_owned()],
				declarations: vec![
					LocalDeclaration {
						name: "x".to_owned(),
						block: 1,
						statement: 1,
						line: 10
					},
					LocalDeclaration {
						name: "x".to_owned(),
						block: 2,
						statement: 3,
						line: 13
					},
				],
				blocks: vec![
					LocalBlock {
						parent: None,
						first_statement: 0,
						end_statement: 4
					},
					LocalBlock {
						parent: Some(0),
						first_statement: 1,
						end_statement: 2
					},
					LocalBlock {
						parent: Some(0),
						first_statement: 3,
						end_statement: 4
					},
				],
				statements: vec![
					LocalStatement {
						block: 0,
						file: Some(0),
						first_line: 9,
						last_line: 9
					},
					LocalStatement {
						block: 1,
						file: Some(0),
						first_line: 10,
						last_line: 11
					},
					LocalStatement {
						block: 0,
						file: Some(0),
						first_line: 12,
						last_line: 12
					},
					LocalStatement {
						block: 2,
						file: Some(0),
						first_line: 13,
						last_line: 14
					},
				]
			}]
		}
	}
}

fn sample_built_statics() -> BuiltStatics {
	BuiltStatics {
		procs: vec![BuiltProcStatics {
			proc: key("/datum/a/f", 1),
			locals: vec![
				BuiltStaticLocal {
					name: "seen".to_owned(),
					nth: 0,
					constant: false
				},
				BuiltStaticLocal {
					name: "limit".to_owned(),
					nth: 0,
					constant: true
				},
			],
			reads: vec![BuiltLocalReads {
				name: "seen".to_owned(),
				reads: vec![Some(0), None],
				parsed: vec![ParsedRead {
					first_line: 4,
					last_line: 5,
					of: ReadOf::Local(0)
				}]
			}]
		}],
		names: vec![BuiltStaticName {
			name: "seen".to_owned(),
			slots: vec![
				BuiltStaticSlot {
					kind: BuiltStaticKind::Proc {
						proc: key("/datum/a/f", 1),
						nth: 0
					},
					constant: false,
					computed: true,
					literal: None
				},
				BuiltStaticSlot {
					kind: BuiltStaticKind::Global,
					constant: false,
					computed: false,
					literal: Some(BuiltStaticValue::Null)
				},
				BuiltStaticSlot {
					kind: BuiltStaticKind::Type("/datum/a".to_owned()),
					constant: true,
					computed: false,
					literal: Some(BuiltStaticValue::Number(1.0f32.to_bits()))
				},
				BuiltStaticSlot {
					kind: BuiltStaticKind::Type("/datum/b".to_owned()),
					constant: true,
					computed: false,
					literal: Some(BuiltStaticValue::String("hi".to_owned()))
				},
				BuiltStaticSlot {
					kind: BuiltStaticKind::Type("/datum/c".to_owned()),
					constant: true,
					computed: false,
					literal: Some(BuiltStaticValue::Path("/datum/a".to_owned()))
				},
				BuiltStaticSlot {
					kind: BuiltStaticKind::Type("/datum/d".to_owned()),
					constant: true,
					computed: false,
					literal: Some(BuiltStaticValue::Resource("icons/a.dmi".to_owned()))
				},
			],
			inits: vec![BuiltStaticInit {
				kind: BuiltStaticKind::Proc {
					proc: key("/datum/a/f", 1),
					nth: 0
				},
				code_hash: Some(0x1234_5678_9ABC_DEF0),
				reads: vec![("seen".to_owned(), Some(0)), ("total".to_owned(), None)]
			}]
		}]
	}
}

fn hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
	bytes.into_iter().fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
		(hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
	})
}

fn shape() -> u64 {
	let sent = crate::framing::encode_payload(&sample()).expect("the sample serializes");
	let built = crate::framing::encode_payload(&sample_built_statics()).expect("built statics serialize");
	let instructions = Instruction::SHAPES
		.iter()
		.flat_map(|(name, operands)| format!("{}({});", name, operands.join(",")).into_bytes());
	hash(sent.into_iter().chain(built).chain(instructions))
}

#[test]
fn a_plan_of_another_shape_is_another_protocol_version() {
	let now = (PROTOCOL_VERSION, shape());
	let version_to_record = PROTOCOL_VERSION + u32::from(PROTOCOL_VERSION == RECORDED.0 && now.1 != RECORDED.1);
	assert!(
		now == RECORDED,
		"protocol {} with a plan of shape {:#018X}, where `RECORDED` has protocol {} with {:#018X}. If the shape is another, dmasm's reload types, \
		 its instructions or `HotReloadRequest` changed: `PROTOCOL_VERSION` needs its next number. Record `({}, {:#018X})`.",
		now.0,
		now.1,
		RECORDED.0,
		RECORDED.1,
		version_to_record,
		now.1
	);
}

#[test]
fn the_sample_comes_back_as_it_went() {
	let sent = crate::framing::encode_payload(&sample()).unwrap();
	let read: HotReloadRequest = crate::framing::decode_payload(&sent).unwrap();
	assert_eq!(crate::framing::encode_payload(&read).unwrap(), sent);
	let mut unwarned = sample().plan.reloads;
	unwarned.iter_mut().for_each(|reload| reload.warnings.clear());
	assert_eq!(read.plan.reloads, unwarned);
	assert_eq!(read.len(), 16);
	let built = crate::framing::encode_payload(&sample_built_statics()).unwrap();
	let read_built: BuiltStatics = crate::framing::decode_payload(&built).unwrap();
	assert_eq!(read_built, sample_built_statics());
}
