use std::{
	borrow::Cow,
	io::{self, BufRead, IsTerminal},
	path::PathBuf,
	sync::{
		atomic::{AtomicBool, Ordering},
		mpsc::{self, Receiver, Sender},
		Arc, Mutex
	},
	time::Duration
};

use auxtools_cli::local::Stream;
use auxtools_protocol::Response;
use reedline::{
	default_emacs_keybindings, ColumnarMenu, Completer, CompletionResult, Emacs, ExternalOutput, FileBackedHistory, KeyCode, KeyModifiers,
	MenuBuilder, Prompt, PromptEditMode, PromptHistorySearch, PromptHistorySearchStatus, Reedline, ReedlineEvent, ReedlineMenu, Signal, Span,
	Suggestion, ValidationResult, Validator
};

use crate::cli::trace::{interruptible, INTERRUPTED};

pub enum Input {
	Line(String),
	Cancelled,
	Ended,
	World {
		generation: u64,
		number: u64,
		event: Response
	},
	Closed {
		generation: u64,
		reason: String
	},
	Connected {
		generation: u64,
		found: Result<Stream, String>
	},
	Interrupt,
	Complete {
		line: String,
		pos: usize,
		reply: Sender<Vec<Completion>>
	},
	Key(crossterm::event::Event),
	#[cfg_attr(not(unix), allow(dead_code))]
	Stderr(String)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
	pub start: usize,
	pub text: String,
	pub space: bool
}

pub type Inbox = Sender<Input>;

pub fn watch_interrupts(inbox: Inbox) {
	interruptible();
	INTERRUPTED.store(false, Ordering::SeqCst);
	let _ = std::thread::Builder::new().name("repl interrupts".to_owned()).spawn(move || {
		let mut told = false;
		loop {
			std::thread::sleep(Duration::from_millis(20));
			let interrupted = INTERRUPTED.load(Ordering::SeqCst);
			if interrupted && !told && inbox.send(Input::Interrupt).is_err() {
				return;
			}
			told = interrupted;
		}
	});
}

pub fn clear_interrupt() {
	INTERRUPTED.store(false, Ordering::SeqCst);
}

pub fn interrupt() {
	INTERRUPTED.store(true, Ordering::SeqCst);
}

#[derive(Clone, Default)]
pub struct PromptText(Arc<Mutex<(String, String)>>);

impl PromptText {
	pub fn set(&self, text: &str, more: &str) {
		*self.0.lock().unwrap() = (text.to_owned(), more.to_owned());
	}

	pub fn get(&self) -> String {
		self.0.lock().unwrap().0.clone()
	}
}

impl Prompt for PromptText {
	fn render_prompt_left(&self) -> Cow<'_, str> {
		Cow::Owned(self.0.lock().unwrap().0.clone())
	}

	fn render_prompt_right(&self) -> Cow<'_, str> {
		Cow::Borrowed("")
	}

	fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
		Cow::Borrowed("")
	}

	fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
		Cow::Owned(self.0.lock().unwrap().1.clone())
	}

	fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
		let failing = if matches!(search.status, PromptHistorySearchStatus::Failing) {
			"failing "
		} else {
			""
		};
		Cow::Owned(format!("({}reverse-i-search)`{}': ", failing, search.term))
	}

	fn get_prompt_color(&self) -> reedline::Color {
		reedline::Color::Default
	}
}

struct Printed(Receiver<String>);

impl ExternalOutput for Printed {
	fn drain(&mut self) -> io::Result<Vec<String>> {
		Ok(self.0.try_iter().collect())
	}
}

struct Completing {
	inbox: Inbox
}

impl Completer for Completing {
	fn complete(&mut self, line: &str, pos: usize) -> CompletionResult {
		let (reply, answer) = mpsc::channel();
		let asked = Input::Complete {
			line: line.to_owned(),
			pos,
			reply
		};
		if self.inbox.send(asked).is_err() {
			return CompletionResult::fresh(vec![]);
		}
		let found = answer.recv_timeout(Duration::from_millis(700)).unwrap_or_default();
		let suggestions: Vec<Suggestion> = found
			.into_iter()
			.map(|completion| Suggestion {
				value: completion.text,
				display_override: None,
				description: None,
				style: None,
				extra: None,
				span: Span::new(completion.start.min(pos), pos),
				append_whitespace: completion.space,
				match_indices: None
			})
			.collect();
		CompletionResult::fresh(suggestions)
	}
}

struct Unfinished;

impl Validator for Unfinished {
	fn validate(&self, line: &str) -> ValidationResult {
		if continues(line) {
			ValidationResult::Incomplete
		} else {
			ValidationResult::Complete
		}
	}
}

pub fn continues(text: &str) -> bool {
	if text.ends_with('\\') {
		return true;
	}
	let mut depth = 0i32;
	let mut quoted = false;
	let mut escaped = false;
	for c in text.chars() {
		if quoted {
			match c {
				_ if escaped => escaped = false,
				'\\' => escaped = true,
				'"' => quoted = false,
				_ => {}
			}
			continue;
		}
		match c {
			'"' => quoted = true,
			'(' | '[' | '{' => depth += 1,
			')' | ']' | '}' => depth -= 1,
			_ => {}
		}
	}
	depth > 0
}

pub fn joined(text: &str) -> String {
	text.replace("\\\r\n", " ").replace("\\\n", " ").replace("\r\n", "\n")
}

pub enum Ask {
	Line,
	Stop
}

pub struct Reader {
	asks: Sender<Ask>,
	pub printer: Option<Sender<String>>,
	pub prompt: PromptText,
	pub interactive: bool,
	broken: Arc<AtomicBool>
}

impl Reader {
	pub fn start(inbox: Inbox, history: Option<PathBuf>) -> Self {
		let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
		let (asks, asked) = mpsc::channel();
		let prompt = PromptText::default();
		let broken = Arc::new(AtomicBool::new(false));
		let printer = if interactive {
			let (printer, printed) = mpsc::channel();
			let editor = editor(&inbox, history, printed, broken.clone());
			let prompt = prompt.clone();
			let inbox = inbox.clone();
			let _ = std::thread::Builder::new()
				.name("repl reader".to_owned())
				.spawn(move || read_edited(editor, &prompt, &asked, &inbox));
			Some(printer)
		} else {
			let _ = std::thread::Builder::new()
				.name("repl reader".to_owned())
				.spawn(move || read_plain(&asked, &inbox));
			None
		};
		Self {
			asks,
			printer,
			prompt,
			interactive,
			broken
		}
	}

	pub fn ask(&self) {
		let _ = self.asks.send(Ask::Line);
	}

	pub fn interrupt(&self) {
		self.broken.store(true, Ordering::Relaxed);
	}

	pub fn stop(&self) {
		let _ = self.asks.send(Ask::Stop);
	}

	pub fn print(&self, text: String) -> Result<(), String> {
		match &self.printer {
			Some(printer) => printer.send(text).map_err(|e| e.0),
			None => Err(text)
		}
	}
}

fn editor(inbox: &Inbox, history: Option<PathBuf>, printed: Receiver<String>, broken: Arc<AtomicBool>) -> Reedline {
	let mut keys = default_emacs_keybindings();
	keys.add_binding(
		KeyModifiers::NONE,
		KeyCode::Tab,
		ReedlineEvent::UntilFound(vec![ReedlineEvent::Menu("completion_menu".to_owned()), ReedlineEvent::MenuNext])
	);
	let menu = ColumnarMenu::default().with_name("completion_menu");
	let mut editor = Reedline::create()
		.with_edit_mode(Box::new(Emacs::new(keys)))
		.with_completer(Box::new(Completing { inbox: inbox.clone() }))
		.with_menu(ReedlineMenu::EngineCompleter(Box::new(menu)))
		.with_quick_completions(true)
		.with_partial_completions(true)
		.with_validator(Box::new(Unfinished))
		.with_external_printer(Printed(printed))
		.with_break_signal(broken)
		.with_ansi_colors(true);
	if let Some(path) = history {
		if let Some(dir) = path.parent() {
			let _ = std::fs::create_dir_all(dir);
		}
		if let Ok(history) = FileBackedHistory::with_file(1000, path) {
			editor = editor.with_history(Box::new(history));
		}
	}
	editor
}

fn read_edited(mut editor: Reedline, prompt: &PromptText, asked: &Receiver<Ask>, inbox: &Inbox) {
	while let Ok(Ask::Line) = asked.recv() {
		let read = match editor.read_line(prompt) {
			Ok(Signal::Success(line)) => Input::Line(line),
			Ok(Signal::CtrlC(_)) => Input::Cancelled,
			Ok(Signal::CtrlD) => Input::Ended,
			Ok(_) => Input::Cancelled,
			Err(_) => Input::Ended
		};
		if inbox.send(read).is_err() {
			return;
		}
	}
}

fn read_plain(asked: &Receiver<Ask>, inbox: &Inbox) {
	let stdin = io::stdin();
	let mut lines = stdin.lock().lines();
	while let Ok(Ask::Line) = asked.recv() {
		let mut text = String::new();
		let read = loop {
			match lines.next() {
				Some(Ok(line)) => {
					text.push_str(&line);
					if continues(&text) {
						text.push('\n');
						continue;
					}
					break Input::Line(std::mem::take(&mut text));
				}
				_ if !text.is_empty() => break Input::Line(std::mem::take(&mut text)),
				_ => break Input::Ended
			}
		};
		if inbox.send(read).is_err() {
			return;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::{continues, joined};

	#[test]
	fn an_open_bracket_or_a_backslash_continues_the_line() {
		assert!(continues("p list(1,"));
		assert!(continues("p a + \\"));
		assert!(continues("eval if(x) {"));
		assert!(!continues("p \"(\""));
		assert!(!continues("p list(1, 2)"));
		assert!(!continues("p \"a\\\"(\""));
		assert_eq!(joined("p 1 + \\\n2"), "p 1 +  2");
	}
}
