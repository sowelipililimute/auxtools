use auxtools_protocol::Rendered;

#[derive(Clone, Copy)]
pub struct Shape {
	pub elements: usize,
	pub characters: usize,
	pub hex: bool
}

impl Shape {
	pub const fn compact() -> Self {
		Self {
			elements: 3,
			characters: 40,
			hex: false
		}
	}
}

pub fn number(n: f32) -> String {
	if n.is_nan() {
		return "nan".to_owned();
	}
	if n.is_infinite() {
		return if n > 0.0 { "inf" } else { "-inf" }.to_owned();
	}
	if n == 0.0 {
		return "0".to_owned();
	}
	let n = f64::from(n);
	let exponent = n.abs().log10().floor() as i32;
	let scientific = format!("{:.5e}", n);
	let (mantissa, power) = scientific.split_once('e').unwrap_or((&scientific, "0"));
	let power: i32 = power.parse().unwrap_or(exponent);
	if !(-4..6).contains(&power) {
		let mantissa = trim_zeros(mantissa);
		return format!("{}e{}{:02}", mantissa, if power < 0 { '-' } else { '+' }, power.abs());
	}
	let decimals = (5 - power).max(0) as usize;
	trim_zeros(&format!("{:.*}", decimals, n)).to_owned()
}

fn trim_zeros(text: &str) -> &str {
	if !text.contains('.') {
		return text;
	}
	text.trim_end_matches('0').trim_end_matches('.')
}

pub fn literal(n: f32) -> String {
	if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e9 {
		return format!("{}", n as i64);
	}
	if n.is_nan() {
		return "(0/0)".to_owned();
	}
	if n.is_infinite() {
		return if n > 0.0 { "1.#INF" } else { "-1.#INF" }.to_owned();
	}
	format!("{:?}", n)
}

pub fn quoted(text: &str, limit: usize) -> String {
	let length = text.chars().count();
	let shown: String = if length > limit {
		text.chars().take(limit).collect()
	} else {
		text.to_owned()
	};
	let mut out = String::with_capacity(shown.len() + 2);
	out.push('"');
	for c in shown.chars() {
		match c {
			'"' => out.push_str("\\\""),
			'\\' => out.push_str("\\\\"),
			'\n' => out.push_str("\\n"),
			'\t' => out.push_str("\\t"),
			'[' => out.push_str("\\["),
			'\r' => {}
			c => out.push(c)
		}
	}
	out.push('"');
	if length > limit {
		out.push_str(&format!("… ({} chars)", length));
	}
	out
}

pub fn dm_text(text: &str) -> String {
	quoted(text, usize::MAX)
}

pub fn render(value: &Rendered, shape: Shape) -> String {
	match value {
		Rendered::Null => "null".to_owned(),
		Rendered::Number(n) if shape.hex && n.fract() == 0.0 && n.is_finite() => {
			let whole = *n as i64;
			if whole < 0 {
				format!("-0x{:x}", -whole)
			} else {
				format!("0x{:x}", whole)
			}
		}
		Rendered::Number(n) => number(*n),
		Rendered::Text(text) => quoted(text, shape.characters),
		Rendered::Object { reference, kind, name, .. } => object(kind, reference, name.as_deref(), shape.characters),
		Rendered::List { len, entries: None } => format!("/list (len {})", len),
		Rendered::List { len, entries: Some(entries) } => {
			let mut parts = vec![];
			for (key, value) in entries.iter().take(shape.elements) {
				let inner = Shape { hex: shape.hex, ..shape };
				parts.push(match value {
					Some(value) => format!("{} = {}", nested(key, inner), nested(value, inner)),
					None => nested(key, inner)
				});
			}
			if entries.len() > shape.elements {
				parts.push(format!("… ({} more)", entries.len() - shape.elements));
			}
			format!("/list (len {}) = {{{}}}", len, parts.join(", "))
		}
		Rendered::Other { kind, text } if kind == "path" => text.clone(),
		Rendered::Other { kind, text } if kind == "file" && !text.starts_with("Value(") => format!("'{}'", text),
		Rendered::Other { kind, text } if text.is_empty() || text.starts_with("Value(") => kind.clone(),
		Rendered::Other { text, .. } => text.clone()
	}
}

fn nested(value: &Rendered, shape: Shape) -> String {
	match value {
		Rendered::List { len, entries: Some(entries) } if entries.is_empty() => format!("/list (len {}) = {{}}", len),
		Rendered::List { len, entries: Some(_) } => {
			let inside = render(value, shape);
			let _ = len;
			inside
		}
		other => render(other, shape)
	}
}

pub fn object(kind: &str, reference: &str, name: Option<&str>, limit: usize) -> String {
	match name {
		Some(name) if !name.is_empty() => format!("{} {} {}", kind, reference, quoted(name, limit)),
		_ => format!("{} {}", kind, reference)
	}
}

pub fn compact(value: &Rendered) -> String {
	match value {
		Rendered::Object { reference, kind, .. } => format!("{} {}", kind, reference),
		Rendered::List { len, .. } => format!("/list (len {})", len),
		other => render(other, Shape::compact())
	}
}

pub const fn scalar(value: &Rendered) -> bool {
	matches!(value, Rendered::Null | Rendered::Number(_) | Rendered::Text(_) | Rendered::Other { .. })
}

pub fn expanded(value: &Rendered, shape: Shape) -> Vec<String> {
	match value {
		Rendered::Object { vars: Some(vars), .. } => {
			let mut lines = vec![format!("{} = {{", render(value, shape))];
			for (name, value) in vars {
				lines.push(format!("  {} = {}", name, render(value, shape)));
			}
			lines.push("}".to_owned());
			lines
		}
		Rendered::List { len, entries: Some(entries) } => {
			let mut lines = vec![format!("/list (len {}) = {{", len)];
			for (at, (key, value)) in entries.iter().enumerate().take(shape.elements.max(1) * 4) {
				lines.push(match value {
					Some(value) => format!("  [{}] = {}", render(key, shape), render(value, shape)),
					None => format!("  [{}] = {}", at + 1, render(key, shape))
				});
			}
			if entries.len() > shape.elements.max(1) * 4 {
				lines.push(format!("  … ({} more)", entries.len() - shape.elements.max(1) * 4));
			}
			lines.push("}".to_owned());
			lines
		}
		other => vec![render(other, shape)]
	}
}

#[cfg(test)]
mod tests {
	use auxtools_protocol::Rendered;

	use super::{compact, number, quoted, render, Shape};

	fn shape() -> Shape {
		Shape {
			elements: 50,
			characters: 200,
			hex: false
		}
	}

	#[test]
	fn numbers_print_as_dm_prints_them() {
		assert_eq!(number(12.0), "12");
		assert_eq!(number(0.5), "0.5");
		assert_eq!(number(1e6), "1e+06");
		assert_eq!(number(123456.0), "123456");
		assert_eq!(number(1234567.0), "1.23457e+06");
		assert_eq!(number(-2.25), "-2.25");
		assert_eq!(number(0.0001), "0.0001");
		assert_eq!(number(0.00001), "1e-05");
		assert_eq!(number(1.0 / 3.0), "0.333333");
	}

	#[test]
	fn text_is_quoted_escaped_and_cut() {
		assert_eq!(quoted("Bob", 200), "\"Bob\"");
		assert_eq!(quoted("a\"b[c]", 200), "\"a\\\"b\\[c]\"");
		assert_eq!(quoted("abcdef", 3), "\"abc\"… (6 chars)");
	}

	#[test]
	fn lists_and_objects_print_compactly() {
		let crowbar = Rendered::Object {
			reference: "[0x2000a1]".to_owned(),
			kind: "/obj/item".to_owned(),
			name: Some("crowbar".to_owned()),
			vars: None
		};
		let list = Rendered::List {
			len: 3,
			entries: Some(vec![
				(Rendered::Number(1.0), None),
				(Rendered::Text("two".to_owned()), None),
				(crowbar.clone(), None),
			])
		};
		assert_eq!(render(&list, shape()), "/list (len 3) = {1, \"two\", /obj/item [0x2000a1] \"crowbar\"}");
		let keyed = Rendered::List {
			len: 2,
			entries: Some(vec![
				(Rendered::Text("brute".to_owned()), Some(Rendered::Number(10.0))),
				(Rendered::Text("burn".to_owned()), Some(Rendered::Number(0.0))),
			])
		};
		assert_eq!(render(&keyed, shape()), "/list (len 2) = {\"brute\" = 10, \"burn\" = 0}");
		let long = Rendered::List {
			len: 1000,
			entries: Some((0..1000).map(|n| (Rendered::Number(n as f32), None)).collect())
		};
		assert!(render(&long, Shape { elements: 2, ..shape() }).ends_with("{0, 1, … (998 more)}"));
		assert_eq!(render(&Rendered::List { len: 40, entries: None }, shape()), "/list (len 40)");
		assert_eq!(compact(&crowbar), "/obj/item [0x2000a1]");
		let path = Rendered::Other {
			kind: "path".to_owned(),
			text: "/obj/item/weapon".to_owned()
		};
		assert_eq!(render(&path, shape()), "/obj/item/weapon");
		assert_eq!(render(&Rendered::Number(255.0), Shape { hex: true, ..shape() }), "0xff");
	}
}
