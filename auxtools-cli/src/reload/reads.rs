use auxtools_protocol::{ParsedRead, ReadOf};
use dmasm::{
	reload::locals,
	syntax::{catch_declarations, walk_expression, Node}
};
use dreammaker::ast::{Case, Expression, Follow, ForListVar, Parameter, Spanned, Statement, Term, VarStatement};

pub fn parsed_reads(params: &[Parameter], block: &[Spanned<Statement>], name: &str) -> Vec<ParsedRead> {
	let declared = locals::declared(block)
		.into_iter()
		.filter(|local| local.name == name)
		.map(|local| (local.line, local.nth_of_name))
		.collect();
	let mut scan = Scan {
		name,
		declared,
		frames: vec![Frame::default()],
		statics: 0,
		lines: (0, 0),
		reached: 0,
		seen: vec![]
	};
	for param in params {
		if let Some(default) = &param.default {
			scan.frames.push(Frame {
				visible: vec![],
				rest: block
			});
			scan.lines.0 = param.location.line;
			scan.expression(default);
			scan.frames.pop();
		}
		if param.name.as_str() == name {
			scan.frames[0].visible.push(Visible::Other);
		}
	}
	scan.frames.push(Frame {
		visible: vec![],
		rest: block
	});
	scan.block_from(block);
	scan.seen
}

#[derive(Clone, Copy)]
enum Visible {
	Local(u32),
	Unsure,
	Other
}

#[derive(Default)]
struct Frame<'a> {
	visible: Vec<Visible>,
	rest: &'a [Spanned<Statement>]
}

struct Scan<'n, 'a> {
	name: &'n str,
	declared: Vec<(u32, u32)>,
	frames: Vec<Frame<'a>>,
	statics: u32,
	lines: (u32, u32),
	reached: u32,
	seen: Vec<ParsedRead>
}

impl<'a> Scan<'_, 'a> {
	fn note(&mut self, of: ReadOf) {
		self.seen.push(ParsedRead {
			first_line: self.lines.0,
			last_line: self.lines.1,
			of
		});
	}

	fn bare(&mut self) {
		let found = self
			.frames
			.iter()
			.rev()
			.find_map(|frame| (frame.visible.last().map(|visible| (*visible, false))).or_else(|| Some((self.declared_later(frame.rest)?, true))));
		let of = match found.map(|(visible, _)| visible) {
			Some(Visible::Local(nth)) => ReadOf::Local(nth),
			Some(Visible::Unsure) => ReadOf::Either,
			Some(Visible::Other) => return,
			None => ReadOf::Global
		};
		self.note(of);
		if let Some((_, true)) = found {
			self.seen.push(ParsedRead {
				first_line: 0,
				last_line: 0,
				of
			});
		}
	}

	fn declared_later(&self, rest: &[Spanned<Statement>]) -> Option<Visible> {
		rest.iter().find_map(|statement| {
			let declares = |var: &&VarStatement| var.name.as_str() == self.name;
			let flags = match &statement.elem {
				Statement::Var(var) => Some(&**var).filter(declares).map(|var| var.var_type.flags),
				Statement::Vars(vars) => vars.iter().find(declares).map(|var| var.var_type.flags),
				Statement::TryCatch { catch_params, .. } => catch_declarations(catch_params)
					.into_iter()
					.find(|var| var.name.as_str() == self.name)
					.map(|var| var.var_type.flags),
				_ => None
			}?;
			if !(flags.is_static() || flags.is_const()) {
				return Some(Visible::Other);
			}
			let on_line: Vec<u32> = (self.declared.iter())
				.filter(|(line, _)| *line == statement.location.line)
				.map(|(_, nth)| *nth)
				.collect();
			Some(match on_line[..] {
				[nth] => Visible::Local(nth),
				_ => Visible::Unsure
			})
		})
	}

	fn condition(&mut self, condition: &Spanned<Expression>) {
		self.lines = (condition.location.line, condition.location.line);
		self.expression(&condition.elem);
	}

	fn block(&mut self, block: &'a [Spanned<Statement>]) {
		self.frames.push(Frame {
			visible: vec![],
			rest: block
		});
		self.block_from(block);
	}

	fn block_from(&mut self, block: &'a [Spanned<Statement>]) {
		for (at, statement) in block.iter().enumerate() {
			if let Some(frame) = self.frames.last_mut() {
				frame.rest = &block[at..];
			}
			self.lines = (statement.location.line, statement.location.line);
			self.reached = self.reached.max(self.lines.1);
			self.statement(&statement.elem);
		}
		self.frames.pop();
	}

	fn scoped(&mut self, scan: impl FnOnce(&mut Self)) {
		self.frames.push(Frame::default());
		scan(self);
		self.frames.pop();
	}

	fn visible(&mut self, visible: Visible) {
		if let Some(frame) = self.frames.last_mut() {
			frame.visible.push(visible);
		}
	}

	fn declare(&mut self, var: &VarStatement) {
		if let Some(value) = &var.value {
			self.expression(value);
		}
		if var.name.as_str() != self.name {
			return;
		}
		if var.var_type.flags.is_static() || var.var_type.flags.is_const() {
			self.visible(Visible::Local(self.statics));
			self.statics += 1;
		} else {
			self.visible(Visible::Other);
		}
	}

	fn loop_var(&mut self, name: &str, declared: bool) {
		if name != self.name {
			return;
		}
		if declared {
			self.visible(Visible::Other);
		} else {
			self.bare();
		}
	}

	fn loop_place(&mut self, var: &'a ForListVar, declared: bool) {
		match var {
			ForListVar::Name(name) => self.loop_var(name.as_str(), declared),
			ForListVar::Place(place) => self.expression(place)
		}
	}

	fn statement(&mut self, statement: &'a Statement) {
		match statement {
			Statement::Expr(value) | Statement::Throw(value) | Statement::Del(value) => self.expression(value),
			Statement::Return(value) | Statement::Crash(value) => {
				if let Some(value) = value {
					self.expression(value);
				}
			}
			Statement::While { condition, block } => {
				self.condition(condition);
				self.block(block);
			}
			Statement::DoWhile { block, condition } => {
				self.block(block);
				self.condition(condition);
			}
			Statement::If { arms, else_arm } => {
				for (condition, block) in arms {
					self.condition(condition);
					self.block(block);
				}
				if let Some(block) = else_arm {
					self.block(block);
				}
			}
			Statement::ForInfinite { block } | Statement::Spawn { block, delay: None } | Statement::Label { block, .. } => self.block(block),
			Statement::Spawn { delay: Some(delay), block } => {
				self.expression(delay);
				self.block(block);
			}
			Statement::ForLoop { init, test, inc, block } => self.scoped(|scan| {
				let line = scan.lines.0;
				if let Some(init) = init {
					scan.statement(init);
				}
				if let Some(test) = test {
					scan.lines.0 = line;
					scan.expression(test);
				}
				if let Some(inc) = inc {
					scan.lines.0 = line;
					scan.statement(inc);
				}
				scan.block(block);
			}),
			Statement::ForList(each) => {
				if let Some(list) = &each.in_list {
					self.expression(list);
				}
				self.scoped(|scan| {
					scan.loop_place(&each.var, each.var_type.is_some());
					scan.block(&each.block);
				});
			}
			Statement::ForKeyValue(each) => {
				if let Some(list) = &each.in_list {
					self.expression(list);
				}
				self.scoped(|scan| {
					scan.loop_place(&each.key, each.var_type.is_some());
					scan.loop_place(&each.value, each.var_type.is_some());
					scan.block(&each.block);
				});
			}
			Statement::ForRange(each) => {
				self.expression(&each.start);
				self.expression(&each.end);
				if let Some(step) = &each.step {
					self.expression(step);
				}
				self.scoped(|scan| {
					scan.loop_place(&each.var, each.var_type.is_some());
					scan.block(&each.block);
				});
			}
			Statement::Var(var) => self.declare(var),
			Statement::Vars(vars) => vars.iter().for_each(|var| self.declare(var)),
			Statement::Setting { value, .. } => self.expression(value),
			Statement::Switch { input, cases, default } => {
				self.expression(input);
				for (values, block) in cases.iter() {
					self.lines = (values.location.line, values.location.line);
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
				catch_block
			} => {
				let line = self.lines.0;
				let reached = std::mem::replace(&mut self.reached, line);
				self.block(try_block);
				let last = std::mem::replace(&mut self.reached, reached);
				self.reached = reached.max(last);
				let declared = catch_declarations(catch_params).into_iter().find(|var| var.name.as_str() == self.name);
				match (declared, &catch_params[..]) {
					(Some(var), _) => {
						if var.var_type.flags.is_static() {
							self.visible(Visible::Local(self.statics));
							self.statics += 1;
							self.lines = (line, last);
							self.bare();
						} else {
							self.visible(Visible::Other);
						}
					}
					(None, [param])
						if param
							.as_term()
							.is_some_and(|term| matches!(term, Term::Ident(name) if name.as_str() == self.name)) =>
					{
						self.lines = (line, last);
						self.bare();
					}
					(None, [param]) => self.expression_on_lines(param, (line, last)),
					_ => {}
				}
				self.block(catch_block);
			}
			Statement::Continue(_) | Statement::Break(_) | Statement::Goto(_) => {}
		}
	}

	fn expression(&mut self, expression: &Expression) {
		let lines = (self.lines.0, self.lines.0.max(last_line(expression)));
		self.expression_on_lines(expression, lines);
	}

	fn expression_on_lines(&mut self, expression: &Expression, lines: (u32, u32)) {
		let name = self.name;
		self.lines = lines;
		self.reached = self.reached.max(self.lines.1);
		walk_expression(expression, &mut |node| match node {
			Node::Term(Term::Ident(used)) if used.as_str() == name => self.bare(),
			Node::Term(Term::GlobalIdent(used)) if used.as_str() == name => self.note(ReadOf::Global),
			Node::Term(Term::NewMiniExpr { expr, .. }) => {
				if expr.ident.as_str() == name {
					self.bare();
				}
				if expr.fields.iter().any(|field| field.ident.as_str() == name) {
					self.note(ReadOf::Global);
				}
			}
			Node::Follow(Follow::Field(_, used) | Follow::StaticField(used)) if used.as_str() == name => self.note(ReadOf::Global),
			_ => {}
		});
	}
}

fn last_line(expression: &Expression) -> u32 {
	let mut last = 0;
	walk_expression(expression, &mut |node| {
		if let Node::Expression(Expression::Base { term, follow }) = node {
			last = follow
				.iter()
				.map(|follow| follow.location.line)
				.fold(last.max(term.location.line), u32::max);
		}
	});
	last
}

#[cfg(test)]
mod tests {
	use std::sync::atomic::{AtomicU32, Ordering};

	use auxtools_protocol::ReadOf;
	use dmasm::reload::{ParseOptions, Snapshot};

	use super::parsed_reads;

	fn reads(body: &str, name: &str) -> Vec<String> {
		reads_with("x", body, name)
	}

	fn reads_with(params: &str, body: &str, name: &str) -> Vec<String> {
		static PARSED: AtomicU32 = AtomicU32::new(0);
		let dir = std::env::temp_dir().join(format!(
			"auxtools-locals-{}-{}",
			std::process::id(),
			PARSED.fetch_add(1, Ordering::Relaxed)
		));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		std::fs::write(dir.join("world.dme"), "#include \"code.dm\"\n").unwrap();
		std::fs::write(
			dir.join("code.dm"),
			format!("var/{name} = 1\n/datum/a/var/{name} = 2\n/proc/g(a, b)\n\treturn a\n/datum/a/proc/f({params})\n{body}")
		)
		.unwrap();
		let snapshot = Snapshot::parse(&dir.join("world.dme"), &ParseOptions::default()).unwrap();
		let _ = std::fs::remove_dir_all(&dir);
		let key = snapshot.procs().find(|key| key.path.ends_with("/f")).unwrap().clone();
		parsed_reads(snapshot.proc_parameters(&key).unwrap(), snapshot.proc_code(&key).unwrap(), name)
			.into_iter()
			.map(|read| {
				let lines = match read.last_line == read.first_line {
					true => read.first_line.to_string(),
					false => format!("{}-{}", read.first_line, read.last_line)
				};
				match read.of {
					ReadOf::Local(nth) => format!("{}:{}", lines, nth),
					ReadOf::Global => format!("{}:-", lines),
					ReadOf::Either => format!("{}:?", lines)
				}
			})
			.collect()
	}

	#[test]
	fn a_read_of_a_visible_local_is_a_read_of_that_local() {
		assert_eq!(reads("\tvar/static/n = 0\n\tn++\n\treturn n\n", "n"), ["7:0", "8:0"]);
		let branches = "\tif (x)\n\t\tvar/static/n = 0\n\t\treturn n\n\tvar/const/n = 2\n\treturn \"[n]\"\n";
		assert_eq!(reads(branches, "n"), ["8:0", "10:1"]);
		let second = "\tif (x)\n\t\tvar/static/n = 0\n\tvar/const/n = 2\n\treturn n\n";
		assert_eq!(reads(second, "n"), ["9:1"]);
		assert!(reads("\tvar/static/n = 0\n\treturn 1\n", "n").is_empty());
	}

	#[test]
	fn a_read_that_may_be_of_another_var_of_the_name_reads_a_global() {
		for body in [
			"\tvar/static/n = 0\n\treturn global.n\n",
			"\tvar/static/n = 0\n\treturn src.n\n",
			"\tvar/static/n = 0\n\treturn x:n\n",
			"\tvar/static/n = 0\n\treturn /datum/a::n\n"
		] {
			assert_eq!(reads(body, "n"), ["7:-"], "{}", body);
		}
		assert_eq!(reads("\tif (x)\n\t\tvar/static/n = 0\n\treturn n\n", "n"), ["8:-"]);
		assert_eq!(reads("\tvar/static/n = 0\n\treturn n + global.n\n", "n"), ["7:0", "7:-"]);
	}

	#[test]
	fn a_read_before_a_declaration_in_its_block_or_an_enclosing_one_reads_that_declaration() {
		assert_eq!(reads("\t. = n\n\tvar/static/n = 0\n", "n"), ["6:0", "0:0"]);
		assert_eq!(reads("\tif (x)\n\t\t. = n\n\tvar/static/n = 0\n", "n"), ["7:0", "0:0"]);
		assert_eq!(reads("\tif (x)\n\t\t. = n\n\t\tvar/static/n = 0\n", "n"), ["7:0", "0:0"]);
		assert_eq!(reads("\tvar/static/n = 0\n\tif (x)\n\t\t. = n\n\t\tvar/static/n = 1\n", "n"), [
			"8:1", "0:1"
		]);
		assert_eq!(reads("\t. = n\n\tif (x)\n\t\tvar/static/n = 0\n", "n"), ["6:-"]);
		assert_eq!(reads("\tif (x)\n\t\tvar/static/n = 0\n\t. = n\n\tvar/static/n = 1\n", "n"), [
			"8:1", "0:1"
		]);
		assert!(reads("\t. = n\n\tvar/n = 0\n", "n").is_empty());
		let body = "\t. = n\n\ttry\n\t\tthrow 1\n\tcatch(var/static/n)\n";
		assert_eq!(reads(body, "n"), ["6:0", "0:0", "7-8:0"]);
	}

	#[test]
	fn a_parameter_default_reads_on_its_parameter_s_line_and_on_line_zero_before_a_later_static() {
		let body = "\tvar/const/n = 5\n\treturn n + 1\n";
		assert_eq!(reads_with("x = global.n", body, "n"), ["5:-", "7:0"]);
		assert_eq!(reads_with("x = n", body, "n"), ["5:0", "0:0", "7:0"]);
		assert_eq!(reads_with("x = n + global.n", body, "n"), ["5:0", "0:0", "5:-", "7:0"]);
		assert_eq!(reads_with("x = g(n, global.n)", body, "n"), ["5:0", "0:0", "5:-", "7:0"]);
		assert_eq!(reads_with("x = n, y = global.n", body, "n"), ["5:0", "0:0", "5:-", "7:0"]);
		assert_eq!(reads_with("x = 2,\n\ty = n", "\tif (x)\n\t\tvar/static/n = 0\n", "n"), ["6:-"]);
		assert_eq!(reads_with("x = 2", body, "n"), ["7:0"]);
	}

	#[test]
	fn a_read_counts_on_every_line_from_its_statement_to_its_last_term() {
		let body = "\tvar/static/n = 0\n\treturn g(\n\t\tg(n, 0),\n\t\tglobal.n)\n";
		assert_eq!(reads(body, "n"), ["7-9:0", "7-9:-"]);
		let body = "\tvar/static/n = 0\n\tx = g(1,\n\t\tg(0, n)); x += global.n\n\treturn n\n";
		assert_eq!(reads(body, "n"), ["7-8:0", "8:-", "9:0"]);
		let body = "\tvar/static/n = 0\n\tif (x &&\n\t\tn)\n\t\treturn\n\tfor (var/i = n;\n\t\ti < global.n; i++)\n\t\tx++\n";
		assert_eq!(reads(body, "n"), ["7-8:0", "10:0", "10-11:-"]);
	}

	#[test]
	fn a_loop_variable_without_a_list_reads_on_its_loop_s_line() {
		let body = "\tvar/static/n = 0\n\tx = g(1,\n\t\t2)\n\tfor (n)\n\t\tx++\n";
		assert_eq!(reads(body, "n"), ["9:0"]);
	}

	#[test]
	fn a_place_loop_variable_reads_the_names_it_uses() {
		let body = "\tvar/static/list/n = list(0)\n\tfor (n[1] = 1 to 3)\n\t\tx++\n\tfor (n[1], x in list(1))\n\t\tx++\n\tfor (x, n[1] in \
		            list(1))\n\t\tx++\n";
		assert_eq!(reads(body, "n"), ["7:0", "9:0", "11:0"]);
	}

	#[test]
	fn a_catch_into_a_static_writes_on_the_lines_of_its_try_block() {
		let body = "\tvar/static/n = 0\n\ttry\n\t\tx++\n\t\tif (x)\n\t\t\tthrow 1\n\tcatch(n)\n\t\treturn n\n";
		assert_eq!(reads(body, "n"), ["7-10:0", "12:0"]);
		let body = "\tvar/static/n = 0\n\ttry\n\t\tg(1,\n\t\t\tg(2,\n\t\t\t\t3))\n\tcatch(n)\n\treturn n\n";
		assert_eq!(reads(body, "n"), ["7-10:0", "12:0"]);
		for place in ["(n)", "-n", "n = 1"] {
			let body = format!("\tvar/static/n = 0\n\ttry\n\t\tx++\n\t\tif (x)\n\t\t\tthrow 1\n\tcatch({place})\n\t\treturn n\n");
			assert_eq!(reads(&body, "n"), ["7-10:0", "12:0"], "{place}");
		}
		let body = "\ttry\n\t\tfor (var/i = 1, i < 2, i++)\n\t\t\tx++\n\tcatch(global.n)\n";
		assert_eq!(reads(body, "n"), ["6-8:-"]);
	}

	#[test]
	fn a_catch_declaration_hides_a_static_of_its_name_after_its_try() {
		let body = "\tif (x)\n\t\tvar/static/n = 0\n\t\treturn n\n\ttry\n\t\tthrow 1\n\tcatch(var/n)\n\treturn n\n";
		assert_eq!(reads(body, "n"), ["8:0"]);
	}

	#[test]
	fn a_catch_into_a_static_declaration_writes_that_static_on_the_lines_of_its_try_block() {
		let body = "\tif (x)\n\t\tvar/static/n = 0\n\t\treturn n\n\ttry\n\t\tthrow 1\n\tcatch(var/static/n)\n\t\tx = n\n\treturn n\n";
		assert_eq!(reads(body, "n"), ["8:0", "9-10:1", "12:1", "13:1"]);
	}

	#[test]
	fn a_condition_reads_on_its_own_line() {
		let body = "\tvar/static/n = 0\n\tdo\n\t\tx++\n\twhile (n < x)\n\tif (x)\n\t\tx++\n\telse if (n)\n\t\tx++\n\twhile (global.n)\n\t\tx++\n";
		assert_eq!(reads(body, "n"), ["9:0", "12:0", "14:-"]);
	}

	#[test]
	fn an_ordinary_local_hides_a_static_of_its_name() {
		let body = "\tvar/static/n = 0\n\tn++\n\tfor (var/n in list(1))\n\t\tx += n\n\tif (x)\n\t\tvar/n = 3\n\t\treturn n\n\treturn n\n";
		assert_eq!(reads(body, "n"), ["7:0", "13:0"]);
	}
}
