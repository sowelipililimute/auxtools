use std::io::{self, Write};

use crossterm::{
	cursor, queue,
	style::{Attribute, Color, Print, SetAttribute, SetBackgroundColor, SetForegroundColor},
	terminal
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
	pub fg: Option<Color>,
	pub bg: Option<Color>,
	pub bold: bool,
	pub dim: bool,
	pub reverse: bool
}

impl Style {
	pub const PLAIN: Self = Self {
		fg: None,
		bg: None,
		bold: false,
		dim: false,
		reverse: false
	};

	pub const fn fg(color: Color) -> Self {
		Self {
			fg: Some(color),
			..Self::PLAIN
		}
	}

	pub const fn bold(self) -> Self {
		Self { bold: true, ..self }
	}

	pub const fn dim(self) -> Self {
		Self { dim: true, ..self }
	}

	pub const fn reverse(self) -> Self {
		Self { reverse: true, ..self }
	}
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cell {
	ch: char,
	style: Style
}

const BLANK: Cell = Cell {
	ch: ' ',
	style: Style::PLAIN
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
	pub x: u16,
	pub y: u16,
	pub w: u16,
	pub h: u16
}

impl Rect {
	pub const fn contains(self, x: u16, y: u16) -> bool {
		x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
	}

	pub const fn inner(self) -> Self {
		Self {
			x: self.x + 1,
			y: self.y + 1,
			w: self.w.saturating_sub(2),
			h: self.h.saturating_sub(2)
		}
	}
}

pub struct Screen {
	pub width: u16,
	pub height: u16,
	cells: Vec<Cell>,
	shown: Vec<Cell>,
	pub cursor: Option<(u16, u16)>,
	forced: bool
}

impl Screen {
	pub fn new(width: u16, height: u16) -> Self {
		let size = usize::from(width) * usize::from(height);
		Self {
			width,
			height,
			cells: vec![BLANK; size],
			shown: vec![BLANK; size],
			cursor: None,
			forced: true
		}
	}

	pub fn resize(&mut self, width: u16, height: u16) {
		*self = Self::new(width, height);
	}

	pub const fn force(&mut self) {
		self.forced = true;
	}

	pub fn clear(&mut self) {
		self.cells.fill(BLANK);
		self.cursor = None;
	}

	pub fn put(&mut self, x: u16, y: u16, ch: char, style: Style) {
		if x < self.width && y < self.height {
			self.cells[usize::from(y) * usize::from(self.width) + usize::from(x)] = Cell { ch, style };
		}
	}

	pub fn text(&mut self, x: u16, y: u16, max: u16, text: &str, style: Style) -> u16 {
		let mut at = x;
		for ch in text.chars() {
			if at >= x.saturating_add(max) {
				break;
			}
			let ch = if ch == '\t' || ch.is_control() { ' ' } else { ch };
			self.put(at, y, ch, style);
			at += 1;
		}
		at - x
	}

	pub fn styled(&mut self, x: u16, y: u16, max: u16, text: &str, base: Style) -> u16 {
		let mut at = x;
		let mut style = base;
		let mut chars = text.chars().peekable();
		while let Some(ch) = chars.next() {
			if ch == '\x1b' && chars.peek() == Some(&'[') {
				chars.next();
				let mut code = String::new();
				for c in chars.by_ref() {
					if c.is_ascii_alphabetic() {
						break;
					}
					code.push(c);
				}
				style = sgr(&code, base, style);
				continue;
			}
			if at >= x.saturating_add(max) {
				break;
			}
			if ch == '\t' {
				let next = ((at - x) / 4 + 1) * 4 + x;
				while at < next && at < x.saturating_add(max) {
					self.put(at, y, ' ', style);
					at += 1;
				}
				continue;
			}
			self.put(at, y, if ch.is_control() { ' ' } else { ch }, style);
			at += 1;
		}
		at - x
	}

	pub fn fill(&mut self, rect: Rect, style: Style) {
		for y in rect.y..rect.y + rect.h {
			for x in rect.x..rect.x + rect.w {
				self.put(x, y, ' ', style);
			}
		}
	}

	pub fn frame(&mut self, rect: Rect, title: &str, border: super::super::tui::Border, focused: bool, dim: bool) {
		if rect.w < 2 || rect.h < 2 {
			return;
		}
		let style = match (focused, dim) {
			(true, _) => Style::fg(Color::Cyan).bold(),
			(false, true) => Style::PLAIN.dim(),
			(false, false) => Style::PLAIN
		};
		let (h, v, tl, tr, bl, br) = match border {
			super::super::tui::Border::Acs => ('─', '│', '┌', '┐', '└', '┘'),
			super::super::tui::Border::Ascii => ('-', '|', '+', '+', '+', '+'),
			super::super::tui::Border::Space => (' ', ' ', ' ', ' ', ' ', ' ')
		};
		let (right, bottom) = (rect.x + rect.w - 1, rect.y + rect.h - 1);
		for x in rect.x..=right {
			self.put(x, rect.y, h, style);
			self.put(x, bottom, h, style);
		}
		for y in rect.y..=bottom {
			self.put(rect.x, y, v, style);
			self.put(right, y, v, style);
		}
		self.put(rect.x, rect.y, tl, style);
		self.put(right, rect.y, tr, style);
		self.put(rect.x, bottom, bl, style);
		self.put(right, bottom, br, style);
		if !title.is_empty() && rect.w > 4 {
			let title = format!(" {} ", title);
			self.text(rect.x + 1, rect.y, rect.w - 2, &title, style);
		}
	}

	pub fn flush(&mut self, out: &mut impl Write) -> io::Result<()> {
		queue!(out, cursor::Hide)?;
		if self.forced {
			queue!(out, terminal::Clear(terminal::ClearType::All))?;
			self.shown.fill(Cell {
				ch: '\0',
				style: Style::PLAIN
			});
			self.forced = false;
		}
		let mut current: Option<Style> = None;
		let mut position: Option<(u16, u16)> = None;
		for y in 0..self.height {
			for x in 0..self.width {
				let at = usize::from(y) * usize::from(self.width) + usize::from(x);
				let cell = self.cells[at];
				if self.shown[at] == cell {
					continue;
				}
				if position != Some((x, y)) {
					queue!(out, cursor::MoveTo(x, y))?;
				}
				if current != Some(cell.style) {
					queue!(out, SetAttribute(Attribute::Reset))?;
					if let Some(fg) = cell.style.fg {
						queue!(out, SetForegroundColor(fg))?;
					}
					if let Some(bg) = cell.style.bg {
						queue!(out, SetBackgroundColor(bg))?;
					}
					if cell.style.bold {
						queue!(out, SetAttribute(Attribute::Bold))?;
					}
					if cell.style.dim {
						queue!(out, SetAttribute(Attribute::Dim))?;
					}
					if cell.style.reverse {
						queue!(out, SetAttribute(Attribute::Reverse))?;
					}
					current = Some(cell.style);
				}
				queue!(out, Print(cell.ch))?;
				self.shown[at] = cell;
				position = Some((x + 1, y));
			}
		}
		queue!(out, SetAttribute(Attribute::Reset))?;
		if let Some((x, y)) = self.cursor {
			queue!(out, cursor::MoveTo(x, y), cursor::Show)?;
		}
		out.flush()
	}
}

fn sgr(code: &str, base: Style, mut style: Style) -> Style {
	for part in code.split(';') {
		match part {
			"" | "0" => style = base,
			"1" => style.bold = true,
			"2" => style.dim = true,
			"7" => style.reverse = true,
			"31" => style.fg = Some(Color::Red),
			"32" => style.fg = Some(Color::Green),
			"33" => style.fg = Some(Color::Yellow),
			"34" => style.fg = Some(Color::Blue),
			"35" => style.fg = Some(Color::Magenta),
			"36" => style.fg = Some(Color::Cyan),
			"39" => style.fg = base.fg,
			_ => {}
		}
	}
	style
}

#[cfg(test)]
mod tests {
	use super::{Screen, Style};

	#[test]
	fn colour_codes_become_styles_and_take_no_room() {
		let mut screen = Screen::new(20, 1);
		let used = screen.styled(0, 0, 20, "a\x1b[31mb\x1b[0mc", Style::PLAIN);
		assert_eq!(used, 3);
		assert_eq!(screen.cells[1].style.fg, Some(crossterm::style::Color::Red));
		assert_eq!(screen.cells[2].style, Style::PLAIN);
		let used = screen.text(0, 0, 2, "long", Style::PLAIN);
		assert_eq!(used, 2);
	}
}
