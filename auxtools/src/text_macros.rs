pub(crate) const MACRO: u8 = 0xFF;
const COLOUR_RESET: u8 = 30;
const GREEN_EATEN_AS_SPACE: u8 = b' ';

#[derive(Clone, Copy, PartialEq)]
enum Form {
	Embed,
	EmbedOrdinal,
	Article,
	Word,
	Spaced,
	Style,
	Colour,
	TakesEmbed
}

const fn form_of(code: u8) -> Option<(&'static str, Form)> {
	Some(match code {
		1..=3 => ("", Form::Embed),
		5 => ("th", Form::EmbedOrdinal),
		6 => ("a", Form::Article),
		7 => ("A", Form::Article),
		8 => ("the", Form::Article),
		9 => ("The", Form::Article),
		10 => ("he", Form::Word),
		11 => ("He", Form::Word),
		12 => ("his", Form::Word),
		13 => ("His", Form::Word),
		14 => ("hers", Form::Word),
		15 => ("Hers", Form::Word),
		16 => ("him", Form::Word),
		17 => ("himself", Form::Word),
		18 => ("...", Form::Word),
		20 => ("s", Form::Word),
		21 => ("proper", Form::Spaced),
		22 => ("improper", Form::Spaced),
		23 => ("bold", Form::Style),
		24 => ("italic", Form::Style),
		25 => ("underline", Form::Style),
		26 => ("strike", Form::Style),
		31 => ("red", Form::Colour),
		32 => ("green", Form::Colour),
		33 => ("blue", Form::Colour),
		34 => ("black", Form::Colour),
		35 => ("white", Form::Colour),
		36 => ("yellow", Form::Colour),
		37 => ("cyan", Form::Colour),
		38 => ("magenta", Form::Colour),
		39 => ("beep", Form::Spaced),
		42 => ("ref", Form::TakesEmbed),
		43 => ("icon", Form::TakesEmbed),
		44 => ("roman", Form::TakesEmbed),
		45 => ("Roman", Form::TakesEmbed),
		_ => return None
	})
}

#[derive(Default)]
struct Renderer {
	text: Vec<u8>,
	colour: Option<u8>,
	styles: Vec<u8>,
	ends_with_space_byte: bool,
	letter_would_join_macro: bool
}

impl Renderer {
	fn text_byte(&mut self, byte: u8) {
		if self.letter_would_join_macro && (byte.is_ascii_alphabetic() || !byte.is_ascii()) {
			self.text.extend_from_slice(b"\\ ");
		}
		match byte {
			b'\n' => self.text.extend_from_slice(b"\\n"),
			b'\r' => self.text.extend_from_slice(b"\\r"),
			b'\t' => self.text.extend_from_slice(b"\\t"),
			b'\\' | b'[' | b']' | b'"' => self.text.extend_from_slice(&[b'\\', byte]),
			_ => self.text.push(byte)
		}
		self.ends_with_space_byte = byte == b' ';
		self.letter_would_join_macro = false;
	}

	fn macro_text(&mut self, text: &[u8], letter_would_join: bool) {
		self.text.extend_from_slice(text);
		self.ends_with_space_byte = false;
		self.letter_would_join_macro = letter_would_join;
	}

	fn named(&mut self, name: &str, consumes_space: bool, ends_earlier: bool) {
		if ends_earlier && self.ends_with_space_byte {
			self.text.push(b' ');
		}
		let mut text = format!("\\{name}");
		if consumes_space {
			text.push(' ');
		}
		self.macro_text(text.as_bytes(), !consumes_space);
	}

	fn unknown(&mut self, code: u8) {
		self.macro_text(format!("{{macro {code}}}").as_bytes(), false);
	}

	fn code(&mut self, code: u8) {
		if code == COLOUR_RESET {
			match self.colour.take().and_then(form_of) {
				Some((name, _)) => self.named(name, false, true),
				None => self.unknown(code)
			}
			return;
		}
		let Some((name, form)) = form_of(code) else {
			self.unknown(code);
			return;
		};
		match form {
			Form::Embed => self.macro_text(b"[]", false),
			Form::EmbedOrdinal => self.macro_text(b"[]\\th", true),
			Form::Article | Form::Spaced => self.named(name, true, false),
			Form::Word => self.named(name, false, false),
			Form::TakesEmbed => self.macro_text(format!("\\{name}[]").as_bytes(), false),
			Form::Style => {
				let closes = match self.styles.iter().position(|open| *open == code) {
					Some(at) => {
						self.styles.remove(at);
						true
					}
					None => {
						self.styles.push(code);
						false
					}
				};
				self.named(name, !closes, closes);
			}
			Form::Colour => {
				let ends_previous = self.colour.replace(code).is_some();
				self.named(name, !ends_previous, ends_previous);
				self.ends_with_space_byte = code == GREEN_EATEN_AS_SPACE;
			}
		}
	}
}

pub(crate) fn dm_source(bytes: &[u8]) -> String {
	let mut renderer = Renderer::default();
	let mut at = 0;
	while let Some(&byte) = bytes.get(at) {
		at += 1;
		if byte != MACRO {
			renderer.text_byte(byte);
			continue;
		}
		match bytes.get(at) {
			Some(&MACRO) => {
				renderer.code(GREEN_EATEN_AS_SPACE);
				renderer.ends_with_space_byte = false;
			}
			Some(&code) => {
				renderer.code(code);
				at += 1;
			}
			None => break
		}
	}
	String::from_utf8_lossy(&renderer.text).into_owned()
}

#[cfg(test)]
mod tests {
	use super::dm_source;

	fn bytes(spec: &str) -> Vec<u8> {
		let mut out = Vec::new();
		let mut rest = spec;
		while let Some(start) = rest.find('<') {
			out.extend_from_slice(&rest.as_bytes()[..start]);
			let end = rest[start..].find('>').unwrap() + start;
			out.push(0xFF);
			if &rest[start + 1..end] != "!" {
				out.push(rest[start + 1..end].parse().unwrap());
			}
			rest = &rest[end + 1..];
		}
		out.extend_from_slice(rest.as_bytes());
		out
	}

	#[test]
	fn dreammaker_strings_render_as_their_source() {
		let cases = [
			("a <1> b", "a [] b"),
			("<2> starts", "[] starts"),
			("<8><3> hits <16>.", "\\the [] hits \\him."),
			("<6><3> and <6><3>", "\\a [] and \\a []"),
			("<2> <16>self", "[] \\him\\ self"),
			("<2> <17>!", "[] \\himself!"),
			("<5> place", "[]\\th place"),
			("<21><1>", "\\proper []"),
			("<22>text", "\\improper text"),
			("<23>text<23> rest", "\\bold text\\bold rest"),
			("a <23>b<23> c", "a \\bold b\\bold c"),
			("<31>red<33> blue<32> green", "\\red red\\blue blue\\green green"),
			("<31>red<30> plain", "\\red red\\red plain"),
			("<31>red <23>both<23><30> plain", "\\red red \\bold both\\bold\\red plain"),
			("<31><30>", "\\red \\red"),
			("<18> then", "\\... then"),
			("<2> one<20> two<20>", "[] one\\s two\\s"),
			("<42>", "\\ref[]"),
			(" <43>", " \\icon[]"),
			("<2><16><1>", "[]\\him[]"),
			("<2><20>.", "[]\\s."),
			("tab\tend", "tab\\tend"),
			("line\nnext", "line\\nnext"),
			("back\\slash", "back\\\\slash"),
			("[brackets]", "\\[brackets\\]"),
			("\"q\"", "\\\"q\\\""),
			("&lt; tag &gt;", "&lt; tag &gt;"),
			("<4> <30> <99>", "{macro 4} {macro 30} {macro 99}"),
			("<!><31>[", "\\green \\red\\["),
			("<31><!><33>", "\\red \\green\\blue"),
			("<33><32><31>", "\\blue \\green \\red"),
			("<2>\t<5>\u{e9}", "[]\\t[]\\th\\ \u{e9}")
		];
		for (compiled, source) in cases {
			assert_eq!(dm_source(&bytes(compiled)), source, "rendering {compiled}");
		}
	}

	#[test]
	fn a_closing_macro_keeps_the_text_space_before_it() {
		assert_eq!(dm_source(&bytes("<23>b <23>")), "\\bold b  \\bold");
		assert_eq!(dm_source(&bytes("<31>a <33>b")), "\\red a  \\blue\\ b");
	}

	#[test]
	fn a_truncated_macro_is_dropped() {
		assert_eq!(dm_source(&[b'a', 0xFF]), "a");
	}
}
