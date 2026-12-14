use std::{
	borrow::Cow,
	collections::{HashMap, HashSet},
	sync::Mutex
};

use auxtools_dm::text_of;
use auxtools_protocol::Macro;
use dreammaker::{
	lexer::{Punctuation, Token},
	Context, FileId, Location
};

static MACROS: Mutex<Option<Macros>> = Mutex::new(None);

static BUILTIN: Mutex<Vec<Macro>> = Mutex::new(vec![]);

const REMEMBERED: usize = 1000;

struct Macros {
	by_name: HashMap<String, Macro>,
	given: Option<Vec<Macro>>,
	expanded: HashMap<String, Expansion>,
	expanded_at: HashMap<ExpansionKey, Result<Option<String>, String>>
}

impl Macros {
	fn new(builtin: &[Macro], given: Option<Vec<Macro>>) -> Self {
		let by_name = builtin
			.iter()
			.chain(given.iter().flatten())
			.map(|define| (define.name.clone(), define.clone()))
			.collect();
		Self {
			by_name,
			given,
			expanded: HashMap::new(),
			expanded_at: HashMap::new()
		}
	}
}

pub fn set(macros: Vec<Macro>) {
	let builtin = BUILTIN.lock().unwrap();
	*MACROS.lock().unwrap() = Some(Macros::new(&builtin, Some(macros)));
}

pub fn set_builtin(macros: Vec<Macro>) {
	let mut builtin = BUILTIN.lock().unwrap();
	*builtin = macros;
	let mut current = MACROS.lock().unwrap();
	let given = current.take().and_then(|macros| macros.given);
	*current = Some(Macros::new(&builtin, given));
}

pub fn given() -> bool {
	MACROS.lock().unwrap().as_ref().is_some_and(|macros| macros.given.is_some())
}

pub fn builtin_macros(stddef: &str) -> Vec<Macro> {
	let ctx = Context::default();
	let mut pp = dreammaker::Preprocessor::from_buffer(&ctx, "stddef.dm".into(), stddef);
	pp.by_ref().for_each(drop);
	let history = pp.finalize();
	let mut defined: HashMap<String, (u16, Macro)> = HashMap::new();
	for (range, (name, define)) in history.iter() {
		let at_end = range.end.file == FileId::UNKNOWN && range.end.line == !0;
		if !at_end || define.location.file == FileId::BUILTINS {
			continue;
		}
		if defined.get(name.as_str()).is_some_and(|(order, _)| *order > range.end.column) {
			continue;
		}
		let mut params: Vec<String> = define.params.iter().map(|param| param.to_string()).collect();
		if define.variadic {
			if let Some(last) = params.last_mut() {
				last.push_str("...");
			}
		}
		defined.insert(
			name.to_string(),
			(range.end.column, Macro {
				name: name.to_string(),
				params,
				text: text_of(&define.subst)
			})
		);
	}
	defined.into_values().map(|(_, define)| define).collect()
}

pub const FILE: &str = "__FILE__";
pub const LINE: &str = "__LINE__";

pub const LOCATION_UNAVAILABLE: &str = "Requires a paused stack frame with debug information (build with #define DEBUG)";

pub fn is_location(name: &str) -> bool {
	name == FILE || name == LINE
}

fn unplaced(name: &str, place: Place) -> bool {
	(name == FILE && place.file.is_none()) || (name == LINE && place.line.is_none())
}

fn refuse_unplaced(names: &[String], place: Place) -> Result<(), String> {
	match names.iter().find(|name| unplaced(name, place)) {
		Some(name) => Err(format!("undefined variable: {name}. {LOCATION_UNAVAILABLE}")),
		None => Ok(())
	}
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct Place<'a> {
	pub file: Option<&'a str>,
	pub line: Option<u32>
}

type ExpansionKey = (String, Option<String>, Option<u32>);

enum Expansion {
	Anywhere(Result<Option<String>, String>),
	ByPlace
}

pub fn expand<'a>(text: &'a str, place: Place) -> Result<Cow<'a, str>, String> {
	if text.contains(FILE) || text.contains(LINE) {
		refuse_unplaced(&names(text), place)?;
	}
	let text = located(text, place).map_or(Cow::Borrowed(text), Cow::Owned);
	let mut macros = MACROS.lock().unwrap();
	let Some(macros) = macros.as_mut() else {
		return Ok(text);
	};
	let key = || (text.to_string(), place.file.map(str::to_owned), place.line);
	let cached = match macros.expanded.get(text.as_ref()) {
		Some(Expansion::Anywhere(expanded)) => Some(expanded.clone()),
		Some(Expansion::ByPlace) => macros.expanded_at.get(&key()).cloned(),
		None => None
	};
	let expanded = match cached {
		Some(expanded) => expanded,
		None => {
			let mut by_place = false;
			let expanded = expand_noting(&macros.by_name, &text, place, &mut by_place);
			if macros.expanded.len() + macros.expanded_at.len() >= REMEMBERED {
				macros.expanded.clear();
				macros.expanded_at.clear();
			}
			if by_place {
				macros.expanded.insert(text.to_string(), Expansion::ByPlace);
				macros.expanded_at.insert(key(), expanded.clone());
			} else {
				macros.expanded.insert(text.to_string(), Expansion::Anywhere(expanded.clone()));
			}
			expanded
		}
	};
	expanded.map(|expanded| expanded.map_or(text, Cow::Owned))
}

fn located(text: &str, place: Place) -> Option<String> {
	if place == Place::default() {
		return None;
	}
	let file = place.file.map(dm_string);
	let line = place.line.map(|line| line.to_string());
	let ctx = Context::default();
	let line_starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
	let mut out = String::new();
	let mut copied = 0;
	for token in dreammaker::lexer::Lexer::new(&ctx, FileId::BUILTINS, text.as_bytes()) {
		let Token::Ident(name, _) = &token.token else {
			continue;
		};
		let replacement = match name.as_str() {
			FILE => file.as_deref(),
			LINE => line.as_deref(),
			_ => None
		};
		let Some(replacement) = replacement else {
			continue;
		};
		let start = byte_offset(&line_starts, token.start)?;
		out.push_str(text.get(copied..start)?);
		out.push_str(replacement);
		copied = start + name.len();
	}
	if copied == 0 {
		return None;
	}
	out.push_str(text.get(copied..)?);
	Some(out)
}

fn dm_string(text: &str) -> String {
	let mut quoted = String::from('"');
	for c in text.chars() {
		if matches!(c, '\\' | '"' | '[') {
			quoted.push('\\');
		}
		quoted.push(c);
	}
	quoted.push('"');
	quoted
}

fn byte_offset(line_starts: &[usize], at: Location) -> Option<usize> {
	Some(line_starts.get((at.line as usize).checked_sub(1)?)? + (at.column as usize).checked_sub(1)?)
}

fn expand_noting(macros: &HashMap<String, Macro>, text: &str, place: Place, by_place: &mut bool) -> Result<Option<String>, String> {
	if macros.is_empty() {
		return Ok(None);
	}
	let ctx = Context::default();
	let tokens: Vec<_> = dreammaker::lexer::Lexer::new(&ctx, FileId::BUILTINS, text.as_bytes()).collect();
	let line_starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
	let offset = |at: Location| byte_offset(&line_starts, at);

	let mut out = String::new();
	let mut copied = 0;
	let mut any = false;
	let mut i = 0;
	while i < tokens.len() {
		let Token::Ident(name, _) = &tokens[i].token else {
			i += 1;
			continue;
		};
		let Some(define) = macros.get(name.as_str()) else {
			i += 1;
			continue;
		};
		let (last, length) = if define.params.is_empty() {
			(i, name.len())
		} else {
			match closing(&tokens[i + 1..]) {
				Some(after) => (i + 1 + after, 1),
				None if is(tokens.get(i + 1).map(|t| &t.token), Punctuation::LParen) => {
					return Err(format!("missing closing ')' for macro {}", name))
				}
				None => {
					i += 1;
					continue;
				}
			}
		};
		let (Some(start), Some(end)) = (offset(tokens[i].start), offset(tokens[last].start).map(|at| at + length)) else {
			return Err(format!("could not locate macro {} in expression text", name));
		};
		let (Some(used), Some(before)) = (text.get(start..end), text.get(copied..start)) else {
			return Err(format!("could not locate macro {} in expression text", name));
		};
		let expanded = expand_use(macros, used, place, by_place)?;
		out.push_str(before);
		if out.chars().next_back().zip(expanded.chars().next()).is_some_and(|(a, b)| glued(a, b)) {
			out.push(' ');
		}
		out.push_str(&expanded);
		if expanded
			.chars()
			.next_back()
			.zip(text[end..].chars().next())
			.is_some_and(|(a, b)| glued(a, b))
		{
			out.push(' ');
		}
		copied = end;
		any = true;
		i = last + 1;
	}
	if !any {
		return Ok(None);
	}
	out.push_str(&text[copied..]);
	Ok(Some(out))
}

fn glued(a: char, b: char) -> bool {
	let word = |c: char| c.is_alphanumeric() || c == '_';
	let operator = |c: char| "+-*/%<>=!&|^~?:.".contains(c);
	(word(a) && word(b)) || (operator(a) && operator(b))
}

fn is(token: Option<&Token>, punctuation: Punctuation) -> bool {
	matches!(token, Some(Token::Punct(p)) if *p == punctuation)
}

fn closing(tokens: &[dreammaker::lexer::LocatedToken]) -> Option<usize> {
	if !is(tokens.first().map(|t| &t.token), Punctuation::LParen) {
		return None;
	}
	let mut depth = 0;
	for (at, token) in tokens.iter().enumerate() {
		if is(Some(&token.token), Punctuation::LParen) {
			depth += 1;
		} else if is(Some(&token.token), Punctuation::RParen) {
			depth -= 1;
			if depth == 0 {
				return Some(at);
			}
		}
	}
	None
}

fn names(text: &str) -> Vec<String> {
	let ctx = Context::default();
	dreammaker::lexer::Lexer::new(&ctx, FileId::BUILTINS, text.as_bytes())
		.filter_map(|token| match token.token {
			Token::Ident(name, _) => Some(name.to_string()),
			_ => None
		})
		.collect()
}

fn expand_use(macros: &HashMap<String, Macro>, used: &str, place: Place, by_place: &mut bool) -> Result<String, String> {
	let mut needed = vec![];
	let mut seen = HashSet::new();
	let mut names_left = names(used);
	while let Some(name) = names_left.pop() {
		if let Some(define) = macros.get(&name) {
			if seen.insert(name) {
				let body_names = names(&define.text);
				*by_place |= body_names.iter().any(|name| is_location(name));
				refuse_unplaced(&body_names, place)?;
				names_left.extend(body_names);
				needed.push(define);
			}
		}
	}

	let mut buffer = String::new();
	for define in needed {
		buffer += &define_line(define, place);
	}
	buffer += used;
	buffer.push('\n');
	let ctx = Context::default();
	let expanded: Vec<Token> = dreammaker::Preprocessor::from_buffer(&ctx, "<expression>".into(), buffer)
		.map(|token| token.token)
		.collect();
	if let Some(error) = ctx.errors().iter().find(|e| e.severity() == dreammaker::Severity::Error) {
		return Err(format!("could not expand macros in {}: {}", used, error.description()));
	}
	Ok(text_of(&expanded))
}

fn define_line(define: &Macro, place: Place) -> String {
	let mut line = format!("#define {}", define.name);
	if !define.params.is_empty() {
		line += &format!("({})", define.params.join(", "));
	}
	line.push(' ');
	line += &located(&define.text, place).unwrap_or_else(|| define.text.clone());
	line.push('\n');
	line
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use super::{builtin_macros, expand_noting, located, Macro, Place};

	fn macros() -> HashMap<String, Macro> {
		let define = |name: &str, params: &[&str], text: &str| Macro {
			name: name.to_owned(),
			params: params.iter().map(|p| p.to_string()).collect(),
			text: text.to_owned()
		};
		[
			define("DOUBLE", &["x"], "((x) * 2)"),
			define("ANSWER", &[], "42"),
			define("MINUS_ONE", &[], "-1"),
			define("TWICE_ANSWER", &[], "DOUBLE(ANSWER)"),
			define("NAMED", &["x"], "#x")
		]
		.into_iter()
		.map(|define| (define.name.clone(), define))
		.collect()
	}

	fn expanded(text: &str) -> Option<String> {
		expand_noting(&macros(), text, Place::default(), &mut false).unwrap()
	}

	#[test]
	fn text_without_macros_is_left_alone() {
		assert_eq!(expanded("1 + double(2)"), None);
		assert_eq!(expanded("\"ANSWER\""), None);
		assert_eq!(expanded("DOUBLE + 1"), None);
	}

	#[test]
	fn uses_are_expanded_in_place() {
		assert_eq!(expanded("DOUBLE(ANSWER) + 1").as_deref(), Some("((42) * 2) + 1"));
		assert_eq!(expanded("TWICE_ANSWER").as_deref(), Some("((42) * 2)"));
		assert_eq!(expanded("x-MINUS_ONE").as_deref(), Some("x- - 1"));
		assert_eq!(expanded("\"[ANSWER]!\"").as_deref(), Some("\"[42]!\""));
		assert_eq!(expanded("NAMED(a + b)").as_deref(), Some("@\"a + b\""));
		assert_eq!(
			expanded("var/x = ANSWER\n\tif (x)\n\t\treturn DOUBLE(f(1, 2))").as_deref(),
			Some("var/x = 42\n\tif (x)\n\t\treturn ((f(1, 2)) * 2)")
		);
	}

	#[test]
	fn file_and_line_come_from_the_frame() {
		let at = |file, line| Place { file, line };
		let place = at(Some("a.dm"), Some(7));
		assert_eq!(located("__LINE__ + 1", place).as_deref(), Some("7 + 1"));
		assert_eq!(
			located("\"[__FILE__]:[__LINE__]\"", at(Some("code\\x[1].dm"), Some(3))).as_deref(),
			Some("\"[\"code\\\\x\\[1].dm\"]:[3]\"")
		);
		assert_eq!(
			located("__FILE__ + __LINE__", at(Some("a.dm"), None)).as_deref(),
			Some("\"a.dm\" + __LINE__")
		);
		assert_eq!(located("\"__LINE__\" + x__LINE__", place), None);
		assert_eq!(located("__LINE__", Place::default()), None);
		let mut macros = macros();
		macros.insert("HERE".to_owned(), Macro {
			name: "HERE".to_owned(),
			params: vec![],
			text: "\"[__FILE__]:[__LINE__]\"".to_owned()
		});
		assert_eq!(
			expand_noting(&macros, "HERE", place, &mut false).unwrap().as_deref(),
			Some("\"[\"a.dm\"]:[7]\"")
		);
		let depends_on_place = |text| {
			let mut by_place = false;
			expand_noting(&macros, text, place, &mut by_place).unwrap();
			by_place
		};
		let unplaced = expand_noting(&macros, "DOUBLE(HERE)", at(Some("a.dm"), None), &mut false).unwrap_err();
		assert!(unplaced.starts_with("undefined variable: __LINE__. "), "{unplaced}");
		assert!(depends_on_place("DOUBLE(HERE)") && !depends_on_place("DOUBLE(ANSWER)") && !depends_on_place("__LINE__"));
	}

	#[test]
	fn a_refusal_without_a_place_is_not_reused_at_a_place() {
		super::set(vec![Macro {
			name: "HERE".to_owned(),
			params: vec![],
			text: "__LINE__".to_owned()
		}]);
		assert!(super::expand("HERE", Place::default()).is_err());
		let at = |line| Place {
			file: Some("a.dm"),
			line: Some(line)
		};
		assert_eq!(super::expand("HERE", at(7)).unwrap(), "7");
		assert_eq!(super::expand("HERE", at(8)).unwrap(), "8");
		assert!(super::expand("HERE", Place::default()).is_err());
	}

	#[test]
	fn a_use_without_its_end_is_an_error() {
		assert!(expand_noting(&macros(), "DOUBLE(1", Place::default(), &mut false).is_err());
	}

	#[test]
	fn byonds_own_macros_come_from_its_stddef() {
		let stddef = "#define TILE_BOUND 256\n#define LINEAR_RAND 2   // proportional\n#define REGEX_QUOTE(a) regex((a), 1)\n#define GONE 1\n#undef \
		              GONE\nvar/const\n\tNORTH = 1\n";
		let by_name: HashMap<String, Macro> = builtin_macros(stddef).into_iter().map(|define| (define.name.clone(), define)).collect();
		let mut names: Vec<&str> = by_name.keys().map(String::as_str).collect();
		names.sort();
		assert_eq!(names, ["LINEAR_RAND", "REGEX_QUOTE", "TILE_BOUND"]);
		assert_eq!(
			expand_noting(&by_name, "TILE_BOUND | LINEAR_RAND", Place::default(), &mut false)
				.unwrap()
				.as_deref(),
			Some("256 | 2")
		);
		assert_eq!(
			expand_noting(&by_name, "REGEX_QUOTE(\"a\")", Place::default(), &mut false)
				.unwrap()
				.as_deref(),
			Some("regex((\"a\"), 1)")
		);
	}
}
