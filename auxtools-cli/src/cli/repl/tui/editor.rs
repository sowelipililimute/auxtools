#[derive(Default)]
pub struct Editor {
	pub text: Vec<char>,
	pub cursor: usize,
	pub history: Vec<String>,
	browsing: Option<usize>,
	saved: Vec<char>,
	pub search: Option<String>,
	pub added: bool
}

impl Editor {
	pub fn line(&self) -> String {
		self.text.iter().collect()
	}

	pub fn set(&mut self, text: &str) {
		self.text = text.chars().collect();
		self.cursor = self.text.len();
	}

	pub fn clear(&mut self) {
		self.text.clear();
		self.cursor = 0;
		self.browsing = None;
		self.search = None;
	}

	pub fn insert(&mut self, c: char) {
		if let Some(search) = self.search.as_mut() {
			search.push(c);
			self.find_back(false);
			return;
		}
		self.text.insert(self.cursor, c);
		self.cursor += 1;
	}

	#[cfg(test)]
	pub fn insert_str(&mut self, text: &str) {
		for c in text.chars() {
			self.text.insert(self.cursor, c);
			self.cursor += 1;
		}
	}

	pub fn backspace(&mut self) {
		if let Some(search) = self.search.as_mut() {
			search.pop();
			return;
		}
		if self.cursor > 0 {
			self.cursor -= 1;
			self.text.remove(self.cursor);
		}
	}

	pub fn delete(&mut self) {
		if self.cursor < self.text.len() {
			self.text.remove(self.cursor);
		}
	}

	pub const fn left(&mut self) {
		self.cursor = self.cursor.saturating_sub(1);
	}

	pub fn right(&mut self) {
		self.cursor = (self.cursor + 1).min(self.text.len());
	}

	pub const fn home(&mut self) {
		self.cursor = 0;
	}

	pub const fn end(&mut self) {
		self.cursor = self.text.len();
	}

	pub fn kill_end(&mut self) {
		self.text.truncate(self.cursor);
	}

	pub fn kill_start(&mut self) {
		self.text.drain(..self.cursor);
		self.cursor = 0;
	}

	pub fn kill_word(&mut self) {
		let mut start = self.cursor;
		while start > 0 && self.text[start - 1].is_whitespace() {
			start -= 1;
		}
		while start > 0 && !self.text[start - 1].is_whitespace() {
			start -= 1;
		}
		self.text.drain(start..self.cursor);
		self.cursor = start;
	}

	pub fn older(&mut self) {
		if self.history.is_empty() {
			return;
		}
		let at = match self.browsing {
			None => {
				self.saved = self.text.clone();
				self.history.len() - 1
			}
			Some(0) => 0,
			Some(n) => n - 1
		};
		self.browsing = Some(at);
		let line = self.history[at].clone();
		self.set(&line);
	}

	pub fn newer(&mut self) {
		match self.browsing {
			None => {}
			Some(n) if n + 1 >= self.history.len() => {
				self.browsing = None;
				self.text = std::mem::take(&mut self.saved);
				self.cursor = self.text.len();
			}
			Some(n) => {
				self.browsing = Some(n + 1);
				let line = self.history[n + 1].clone();
				self.set(&line);
			}
		}
	}

	pub fn start_search(&mut self) {
		if self.search.is_some() {
			self.find_back(true);
		} else {
			self.search = Some(String::new());
		}
	}

	fn find_back(&mut self, further: bool) {
		let Some(term) = self.search.clone() else {
			return;
		};
		let before = match (self.browsing, further) {
			(Some(n), true) => n,
			(Some(n), false) => n + 1,
			(None, _) => self.history.len()
		};
		if let Some(at) = self.history[..before.min(self.history.len())]
			.iter()
			.rposition(|line| line.contains(&term))
		{
			self.browsing = Some(at);
			let line = self.history[at].clone();
			self.text = line.chars().collect();
			self.cursor = self.text.len();
		}
	}

	pub fn end_search(&mut self) {
		self.search = None;
	}

	pub fn submit(&mut self) -> String {
		let line = self.line();
		self.added = !line.trim().is_empty() && self.history.last() != Some(&line);
		if self.added {
			self.history.push(line.clone());
		}
		self.clear();
		line
	}

	pub fn prompt_line(&self, prompt: &str) -> (String, usize) {
		match &self.search {
			Some(term) => {
				let shown = format!("(reverse-i-search)`{}': ", term);
				let cursor = shown.chars().count() + self.cursor;
				(format!("{}{}", shown, self.line()), cursor)
			}
			None => (format!("{}{}", prompt, self.line()), prompt.chars().count() + self.cursor)
		}
	}
}

#[cfg(test)]
mod tests {
	use super::Editor;

	#[test]
	fn the_line_edits_like_readline() {
		let mut editor = Editor::default();
		editor.insert_str("print src");
		editor.home();
		editor.insert('x');
		assert_eq!(editor.line(), "xprint src");
		editor.end();
		editor.kill_word();
		assert_eq!(editor.line(), "xprint ");
		editor.home();
		editor.delete();
		editor.end();
		editor.insert_str("usr");
		assert_eq!(editor.submit(), "print usr");
		editor.insert_str("bt");
		assert_eq!(editor.submit(), "bt");
		assert!(editor.added);
		assert_eq!(editor.submit(), "");
		assert!(!editor.added);
		editor.insert_str("bt");
		assert_eq!(editor.submit(), "bt");
		assert!(!editor.added, "a repeated line was added to the history again");
		editor.older();
		assert_eq!(editor.line(), "bt");
		editor.older();
		assert_eq!(editor.line(), "print usr");
		editor.newer();
		editor.newer();
		assert_eq!(editor.line(), "");
		editor.start_search();
		editor.insert('p');
		assert_eq!(editor.line(), "print usr");
	}
}
