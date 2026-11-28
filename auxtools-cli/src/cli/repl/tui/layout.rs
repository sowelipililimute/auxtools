use std::collections::HashMap;

use super::screen::Rect;

pub const WINDOWS: &[&str] = &["src", "asm", "vars", "stack", "threads", "breaks", "log", "status", "cmd"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
	Window(String),
	Group { horizontal: bool, items: Vec<(Node, u16)> }
}

impl Node {
	pub fn windows(&self) -> Vec<String> {
		match self {
			Self::Window(name) => vec![name.clone()],
			Self::Group { items, .. } => items.iter().flat_map(|(node, _)| node.windows()).collect()
		}
	}

	pub fn text(&self) -> String {
		match self {
			Self::Window(name) => name.clone(),
			Self::Group { horizontal, items } => {
				let inside: Vec<String> = items.iter().map(|(node, weight)| format!("{} {}", node.text(), weight)).collect();
				format!("{{{}{}}}", if *horizontal { "-horizontal " } else { "" }, inside.join(" "))
			}
		}
	}

	pub fn top_text(&self) -> String {
		match self {
			Self::Group { horizontal: false, items } => items
				.iter()
				.map(|(node, weight)| format!("{} {}", node.text(), weight))
				.collect::<Vec<_>>()
				.join(" "),
			other => other.text()
		}
	}
}

pub fn builtin(name: &str) -> Option<Node> {
	let text = match name {
		"src" => "src 2 status 0 cmd 1",
		"asm" => "asm 2 status 0 cmd 1",
		"split" => "src 1 asm 1 status 0 cmd 1",
		"vars" => "{-horizontal src 2 vars 1} 2 status 0 cmd 1",
		"debug" => "{-horizontal src 3 {vars 1 stack 1} 2} 3 log 1 status 0 cmd 1",
		_ => return None
	};
	parse(text).ok()
}

pub const BUILTIN: &[&str] = &["src", "asm", "split", "vars", "debug"];

fn tokens(text: &str) -> Vec<String> {
	let mut out = vec![];
	let mut word = String::new();
	for c in text.chars() {
		match c {
			'{' | '}' => {
				if !word.is_empty() {
					out.push(std::mem::take(&mut word));
				}
				out.push(c.to_string());
			}
			c if c.is_whitespace() => {
				if !word.is_empty() {
					out.push(std::mem::take(&mut word));
				}
			}
			c => word.push(c)
		}
	}
	if !word.is_empty() {
		out.push(word);
	}
	out
}

pub fn parse(text: &str) -> Result<Node, String> {
	let tokens = tokens(text);
	let mut at = 0;
	let items = items(&tokens, &mut at, false)?;
	if at != tokens.len() {
		return Err(format!("unexpected \"{}\" in the layout", tokens[at]));
	}
	let node = Node::Group { horizontal: false, items };
	let windows = node.windows();
	if !windows.iter().any(|w| w == "cmd") {
		return Err("a layout must include the cmd window".to_owned());
	}
	for (i, window) in windows.iter().enumerate() {
		if !WINDOWS.contains(&window.as_str()) {
			return Err(format!("unknown window \"{}\" (windows: {})", window, WINDOWS.join(", ")));
		}
		if windows[..i].contains(window) {
			return Err(format!("window \"{}\" appears twice", window));
		}
	}
	Ok(node)
}

fn items(tokens: &[String], at: &mut usize, nested: bool) -> Result<Vec<(Node, u16)>, String> {
	let mut items = vec![];
	while *at < tokens.len() {
		let token = &tokens[*at];
		let node = match token.as_str() {
			"}" if nested => {
				*at += 1;
				return Ok(items);
			}
			"}" => return Err("unmatched }".to_owned()),
			"{" => {
				*at += 1;
				let horizontal = tokens.get(*at).is_some_and(|t| t == "-horizontal");
				if horizontal {
					*at += 1;
				}
				Node::Group {
					horizontal,
					items: self::items(tokens, at, true)?
				}
			}
			name => {
				*at += 1;
				Node::Window(name.to_owned())
			}
		};
		let weight = tokens
			.get(*at)
			.and_then(|w| w.parse::<u16>().ok())
			.ok_or_else(|| format!("missing weight after \"{}\"", node.text()))?;
		*at += 1;
		items.push((node, weight));
	}
	if nested {
		return Err("missing }".to_owned());
	}
	Ok(items)
}

pub struct Sizes<'a> {
	pub heights: &'a HashMap<String, u16>,
	pub widths: &'a HashMap<String, u16>
}

pub fn place(node: &Node, rect: Rect, sizes: &Sizes, out: &mut Vec<(String, Rect)>) {
	match node {
		Node::Window(name) => out.push((name.clone(), rect)),
		Node::Group { horizontal, items } => {
			let total = if *horizontal { rect.w } else { rect.h };
			let fixed = |node: &Node| -> Option<u16> {
				let Node::Window(name) = node else {
					return None;
				};
				if *horizontal {
					sizes.widths.get(name).copied()
				} else if name == "status" {
					Some(1)
				} else {
					sizes.heights.get(name).copied()
				}
			};
			let minimum = |node: &Node| -> u16 {
				match node {
					Node::Window(name) if name == "cmd" && !*horizontal => 3,
					_ => 3
				}
			};
			let mut lengths: Vec<Option<u16>> = items.iter().map(|(node, _)| fixed(node)).collect();
			let used: u16 = lengths.iter().flatten().sum();
			let left = total.saturating_sub(used);
			let weights: u32 = items
				.iter()
				.zip(&lengths)
				.filter(|(_, l)| l.is_none())
				.map(|((_, w), _)| u32::from((*w).max(1)))
				.sum();
			let mut given = 0u16;
			let flexible: Vec<usize> = (0..items.len()).filter(|&i| lengths[i].is_none()).collect();
			for (n, &i) in flexible.iter().enumerate() {
				let share = if n + 1 == flexible.len() {
					left.saturating_sub(given)
				} else {
					((u32::from(left) * u32::from(items[i].1.max(1))) / weights.max(1)) as u16
				};
				let share = share.max(minimum(&items[i].0).min(left));
				lengths[i] = Some(share);
				given = given.saturating_add(share);
			}
			let mut offset = 0u16;
			for ((node, _), length) in items.iter().zip(lengths) {
				let length = length.unwrap_or(0).min(total.saturating_sub(offset));
				let part = if *horizontal {
					Rect {
						x: rect.x + offset,
						y: rect.y,
						w: length,
						h: rect.h
					}
				} else {
					Rect {
						x: rect.x,
						y: rect.y + offset,
						w: rect.w,
						h: length
					}
				};
				offset += length;
				place(node, part, sizes, out);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use super::{builtin, parse, place, Node, Sizes, BUILTIN};
	use crate::cli::repl::tui::screen::Rect;

	#[test]
	fn gdbs_layout_syntax_parses() {
		let node = parse("{-horizontal src 3 {vars 1 stack 1} 2} 3 log 1 status 0 cmd 1").unwrap();
		assert_eq!(node.windows(), ["src", "vars", "stack", "log", "status", "cmd"]);
		assert_eq!(node.top_text(), "{-horizontal src 3 {vars 1 stack 1} 2} 3 log 1 status 0 cmd 1");
		assert!(parse("src 1").unwrap_err().contains("cmd"));
		assert!(parse("src 1 cmd").unwrap_err().contains("weight"));
		assert!(parse("regs 1 cmd 1").unwrap_err().contains("unknown window"));
		assert!(parse("src 1 src 1 cmd 1").unwrap_err().contains("twice"));
		assert!(parse("{src 1 cmd 1").unwrap_err().contains("missing }"));
		for name in BUILTIN {
			assert!(builtin(name).is_some(), "{}", name);
		}
	}

	#[test]
	fn windows_share_the_screen_by_weight() {
		let node = builtin("debug").unwrap();
		let (heights, widths) = (HashMap::new(), HashMap::new());
		let mut out = vec![];
		place(
			&node,
			Rect { x: 0, y: 0, w: 120, h: 40 },
			&Sizes {
				heights: &heights,
				widths: &widths
			},
			&mut out
		);
		let get = |name: &str| out.iter().find(|(n, _)| n == name).unwrap().1;
		assert_eq!(get("status").h, 1);
		assert_eq!(get("src").h + get("log").h + get("status").h + get("cmd").h, 40);
		assert_eq!(get("src").w + get("vars").w, 120);
		assert_eq!(get("vars").h + get("stack").h, get("src").h);
		assert!(get("cmd").h >= 3);
		let _ = Node::Window("x".to_owned());
	}
}
