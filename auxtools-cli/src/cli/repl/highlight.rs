use dreammaker::lexer::{LocatedToken, Punctuation, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	Keyword,
	Text,
	Number,
	Comment,
	Directive,
	Path
}

impl Kind {
	const fn code(self) -> &'static str {
		match self {
			Self::Keyword => "35",
			Self::Text => "32",
			Self::Number => "33",
			Self::Comment => "2",
			Self::Directive => "34",
			Self::Path => "36"
		}
	}
}

const KEYWORDS: &[&str] = &[
	"var", "proc", "verb", "if", "else", "for", "while", "do", "return", "in", "to", "step", "new", "del", "spawn", "switch", "set", "global",
	"static", "const", "tmp", "try", "catch", "throw", "break", "continue", "goto", "as", "null", "src", "usr", "world", "args", "operator", "final"
];

pub type Span = (usize, usize, Kind);

pub fn spans(text: &str) -> Vec<Vec<Span>> {
	let lines: Vec<&str> = text.split('\n').collect();
	let tokens = std::panic::catch_unwind(|| lexed(text)).unwrap_or_default();
	let mut out: Vec<Vec<Span>> = vec![vec![]; lines.len()];
	let mut covered: Vec<Vec<bool>> = lines.iter().map(|line| vec![false; line.len()]).collect();
	let mut previous: Option<&LocatedToken> = None;
	let mut path_end: Option<dreammaker::Location> = None;
	for (at, token) in tokens.iter().enumerate() {
		let in_path = path_end.is_some_and(|end| end == token.start);
		let kind = match &token.token {
			Token::Punct(Punctuation::Slash) if in_path || starts_path(previous, token, tokens.get(at + 1)) => Some(Kind::Path),
			Token::Ident(..) if in_path => Some(Kind::Path),
			Token::Ident(name, _) if KEYWORDS.contains(&name.as_str()) => Some(Kind::Keyword),
			Token::String(..) | Token::InterpStringBegin(_) | Token::InterpStringPart(_) | Token::InterpStringEnd(_) | Token::Resource(_) => {
				Some(Kind::Text)
			}
			Token::Int(_) | Token::Float(_) => Some(Kind::Number),
			Token::DocComment(_) => Some(Kind::Comment),
			_ => None
		};
		path_end = (kind == Some(Kind::Path)).then_some(token.end);
		mark(&lines, &mut covered, &mut out, token, kind);
		if !matches!(token.token, Token::Punct(Punctuation::Space | Punctuation::Tab | Punctuation::Newline)) {
			previous = Some(token);
		}
	}
	for (number, line) in lines.iter().enumerate() {
		let bytes = line.as_bytes();
		let head = bytes.iter().position(|b| !b.is_ascii_whitespace());
		if head.is_some_and(|at| bytes[at] == b'#') {
			let at = head.unwrap_or(0);
			out[number].retain(|&(start, ..)| start < at);
			out[number].push((at, line.len(), Kind::Directive));
			continue;
		}
		let mut at = 0;
		while at < bytes.len() {
			if covered[number][at] || bytes[at].is_ascii_whitespace() {
				at += 1;
				continue;
			}
			let start = at;
			while at < bytes.len() && !covered[number][at] {
				at += 1;
			}
			let end = line[..at].trim_end().len();
			out[number].push((start, end.max(start + 1), Kind::Comment));
		}
		out[number].sort_by_key(|&(start, ..)| start);
		out[number].dedup_by(|next, kept| {
			let joins = kept.2 == next.2 && kept.1 == next.0;
			if joins {
				kept.1 = next.1;
			}
			joins
		});
	}
	out
}

fn lexed(text: &str) -> Vec<LocatedToken> {
	let context = dreammaker::Context::default();
	dreammaker::lexer::Lexer::new(&context, dreammaker::FileId::BUILTINS, text.as_bytes()).collect()
}

const fn adjacent(before: &LocatedToken, after: &LocatedToken) -> bool {
	before.end.line == after.start.line && before.end.column == after.start.column
}

fn starts_path(previous: Option<&LocatedToken>, slash: &LocatedToken, next: Option<&LocatedToken>) -> bool {
	if !next.is_some_and(|next| matches!(next.token, Token::Ident(..)) && adjacent(slash, next)) {
		return false;
	}
	match previous {
		None => true,
		Some(previous) if previous.start.line != slash.start.line => true,
		Some(previous) => {
			let operand = matches!(
				previous.token,
				Token::Int(_)
					| Token::Float(_)
					| Token::String(..)
					| Token::InterpStringEnd(_)
					| Token::Punct(Punctuation::RParen | Punctuation::RBracket)
			) || matches!(&previous.token, Token::Ident(name, _) if !KEYWORDS.contains(&name.as_str()));
			!(operand && adjacent(previous, slash))
		}
	}
}

fn mark(lines: &[&str], covered: &mut [Vec<bool>], out: &mut [Vec<Span>], token: &LocatedToken, kind: Option<Kind>) {
	let (first, last) = (token.start.line as usize, token.end.line as usize);
	if first == 0 {
		return;
	}
	for line in first..=last.max(first) {
		let Some(text) = lines.get(line - 1) else { break };
		let start = if line == first {
			(token.start.column as usize).saturating_sub(1)
		} else {
			0
		};
		let end = if line == last {
			(token.end.column as usize).saturating_sub(1)
		} else {
			text.len()
		};
		let (start, end) = (start.min(text.len()), end.min(text.len()));
		if start >= end {
			continue;
		}
		for flag in &mut covered[line - 1][start..end] {
			*flag = true;
		}
		if let Some(kind) = kind {
			out[line - 1].push((start, end, kind));
		}
	}
}

pub fn paint(line: &str, spans: &[Span]) -> String {
	let mut out = String::with_capacity(line.len() + spans.len() * 8);
	let mut at = 0;
	for &(start, end, kind) in spans {
		if start < at || end > line.len() || !line.is_char_boundary(start) || !line.is_char_boundary(end) {
			continue;
		}
		out.push_str(&line[at..start]);
		out.push_str(&format!("\x1b[{}m{}\x1b[0m", kind.code(), &line[start..end]));
		at = end;
	}
	out.push_str(&line[at..]);
	out
}

pub fn painted(text: &str) -> Vec<String> {
	let spans = spans(text);
	text.split('\n')
		.zip(spans)
		.map(|(line, spans)| paint(line.trim_end_matches('\r'), &spans))
		.collect()
}

#[cfg(test)]
mod tests {
	use super::{spans, Kind};

	fn kinds(text: &str) -> Vec<Vec<(String, Kind)>> {
		let lines: Vec<&str> = text.split('\n').collect();
		spans(text)
			.into_iter()
			.zip(&lines)
			.map(|(spans, line)| spans.into_iter().map(|(s, e, k)| (line[s..e].to_owned(), k)).collect())
			.collect()
	}

	#[test]
	fn dm_tokens_get_their_colours() {
		let found = kinds("/mob/living/proc/Life(seconds) // the life\n\tvar/x = \"a[b]c\" + 1.5 * a/b\n#define X 3\n/* block\nstill */ return null");
		assert_eq!(found[0], [
			("/mob/living/proc/Life".to_owned(), Kind::Path),
			("// the life".to_owned(), Kind::Comment)
		]);
		assert_eq!(found[1], [
			("var".to_owned(), Kind::Keyword),
			("/x".to_owned(), Kind::Path),
			("\"a[".to_owned(), Kind::Text),
			("]c\"".to_owned(), Kind::Text),
			("1.5".to_owned(), Kind::Number)
		]);
		assert_eq!(found[2], [("#define X 3".to_owned(), Kind::Directive)]);
		assert_eq!(found[3], [("/* block".to_owned(), Kind::Comment)]);
		assert_eq!(found[4], [
			("still */".to_owned(), Kind::Comment),
			("return".to_owned(), Kind::Keyword),
			("null".to_owned(), Kind::Keyword)
		]);
	}

	#[test]
	fn painting_keeps_the_text_and_survives_bad_input() {
		let text = "if(x) world << \"ünïcode\" // ok\n{\"multi\nline\"}\n\"unterminated";
		for (painted, line) in super::painted(text).iter().zip(text.split('\n')) {
			assert_eq!(crate::cli::repl::strip_ansi(painted), line);
		}
		assert!(super::painted("if(x)")[0].starts_with("\x1b[35mif\x1b[0m"));
	}
}
