use std::{
	path::{Path, PathBuf},
	sync::{Arc, Mutex}
};

use dmasm::{
	diagnostic::{Diagnostic, Id},
	reload::{ParseOptions, ProcKey, Snapshot},
	ByondVersion
};
use serde_json::json;

use super::{args, Failure, Result};
use crate::code::parse_define;

pub const FOUND: i32 = 5;

fn proc_name(proc: &ProcKey) -> String {
	match proc.override_id {
		0 => proc.path.clone(),
		n => format!("{}#{}", proc.path, n)
	}
}

fn only_dme() -> Result<PathBuf> {
	let mut found: Vec<PathBuf> = std::fs::read_dir(".")
		.map_err(|e| format!("cannot read current directory: {}", e))?
		.filter_map(|entry| Some(entry.ok()?.path()))
		.filter(|path| path.extension().is_some_and(|extension| extension == "dme"))
		.collect();
	match found.len() {
		1 => Ok(found.remove(0)),
		0 => Err("no .dme file found in the current directory. Specify DME.".into()),
		_ => Err("multiple .dme files found in the current directory. Specify DME.".into())
	}
}

fn counted(count: usize, one: &str, many: &str) -> String {
	match count {
		1 => format!("1 {}", one),
		n => format!("{} {}", n, many)
	}
}

#[derive(Debug, PartialEq, Eq)]
struct Panicked {
	place: String,
	message: String
}

struct Panics(Arc<Mutex<Option<Panicked>>>);

impl Panics {
	fn take_last(&self) -> Option<Panicked> {
		self.0.lock().unwrap().take()
	}
}

fn not_checked_because(error: &Diagnostic, panics: &Panics) -> String {
	match (error.id, panics.take_last()) {
		(Id::CompilerPanicked, Some(panic)) => format!("{} at {}: {}", error, panic.place, panic.message),
		_ => error.to_string()
	}
}

fn catching_panics<T>(run: impl FnOnce(&Panics) -> T) -> std::result::Result<T, Panicked> {
	let here = std::thread::current().id();
	let last = Arc::new(Mutex::new(None));
	let elsewhere = Arc::new(std::panic::take_hook());
	let (seen, restored) = (last.clone(), elsewhere.clone());
	std::panic::set_hook(Box::new(move |panic| {
		if std::thread::current().id() != here {
			return elsewhere(panic);
		}
		*seen.lock().unwrap() = Some(Panicked {
			place: panic.location().map(ToString::to_string).unwrap_or_default(),
			message: panic.payload_as_str().unwrap_or_default().to_owned()
		});
	}));
	let panics = Panics(last.clone());
	let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&panics)));
	std::panic::set_hook(Box::new(move |panic| restored(panic)));
	result.map_err(|_| {
		last.lock().unwrap().take().unwrap_or(Panicked {
			place: String::new(),
			message: String::new()
		})
	})
}

pub fn check(args: &args::Check) -> Result<()> {
	let dme = match &args.dme {
		Some(dme) => dme.clone(),
		None => only_dme()?
	};
	let dme = std::path::absolute(&dme).map_err(|e| format!("invalid path {}: {}", dme.display(), e))?;
	if !dme.is_file() {
		return Err(format!("{} does not exist", dme.display()).into());
	}
	let dir = dme.parent().unwrap_or(Path::new("."));
	std::env::set_current_dir(dir).map_err(|e| format!("cannot enter directory {}: {}", dir.display(), e))?;
	let name = PathBuf::from(dme.file_name().unwrap_or_default());

	let latest = ByondVersion::LATEST;
	let (major, build) = args.byond_version.unwrap_or((latest.major, latest.build));
	let options = ParseOptions {
		defines: args.defines.iter().map(|define| parse_define(define)).collect(),
		byond: Some((major, build))
	};
	let read = catching_panics(|panics| -> Result<_> {
		let mut snapshot = Snapshot::parse(&name, &options).map_err(|e| e.to_string())?;
		snapshot.set_byond(ByondVersion::new(major, build));

		let unread: Vec<String> = snapshot.parse_errors().iter().map(ToString::to_string).collect();
		let found = snapshot.known_bugs_describing(|error| not_checked_because(error, panics));
		let procs = snapshot.procs().count() - found.not_checked.len();
		Ok((unread, found, procs))
	});
	let (unread, found, procs) = read.map_err(|panic| {
		format!(
			"internal error in auxtools. Include this in a bug report: {}: {}",
			panic.place, panic.message
		)
	})??;

	if args.json {
		say!(
			"{}",
			json!({
				"byond": format!("{}.{}", major, build),
				"procs": procs,
				"found": found.bugs.iter().map(|bug| json!({
					"id": bug.id,
					"file": bug.file,
					"line": bug.line,
					"proc": bug.proc.path,
					"override": bug.proc.override_id,
					"text": bug.text
				})).collect::<Vec<_>>(),
				"not_checked": found.not_checked.iter().map(|(proc, file, error)| json!({
					"file": file,
					"proc": proc.path,
					"override": proc.override_id,
					"error": error
				})).collect::<Vec<_>>(),
				"parse_errors": unread
			})
		);
	} else {
		for error in &unread {
			eprintln!("not checked: {}", error);
		}
		for (proc, file, error) in &found.not_checked {
			eprintln!("not checked: {}: {}: {}", file, proc_name(proc), error);
		}
		for bug in &found.bugs {
			match bug.line {
				Some(line) => say!("{}:{}: {}: {}", bug.file, line, proc_name(&bug.proc), bug.text),
				None => say!("{}: {}: {}", bug.file, proc_name(&bug.proc), bug.text)
			}
		}
	}

	let mut summary = format!(
		"{} found in {} for BYOND {}.{}",
		match found.bugs.len() {
			0 => "no issues".to_owned(),
			n => counted(n, "issue", "issues")
		},
		counted(procs, "proc", "procs"),
		major,
		build
	);
	if !found.not_checked.is_empty() {
		summary += &format!(", {} not checked", counted(found.not_checked.len(), "proc", "procs"));
	}
	if !unread.is_empty() {
		summary += &format!(", {}", counted(unread.len(), "parse error", "parse errors"));
	}
	if !found.bugs.is_empty() {
		return Err(Failure(FOUND, summary));
	}
	if !args.json {
		say!("{}", summary);
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use dmasm::diagnostic::{Diagnostic, Id};

	use super::{catching_panics, not_checked_because};

	#[test]
	fn only_a_panic_nothing_caught_is_reported() {
		let caught = catching_panics(|_| {
			let inner = std::panic::catch_unwind(|| panic!("caught inside"));
			inner.is_err()
		});
		assert_eq!(caught, Ok(true));

		let reported = catching_panics(|_| -> u32 { panic!("nothing caught {}", 7) }).unwrap_err();
		assert_eq!(reported.message, "nothing caught 7");
		assert!(reported.place.contains("check.rs:"), "{}", reported.place);

		let after = catching_panics(|_| 5);
		assert_eq!(after, Ok(5));
	}

	#[test]
	fn a_compiler_panic_says_where_and_what() {
		let said = catching_panics(|panics| {
			let refused = Diagnostic::error(Id::ExpectedLValue, "expected an assignable expression");
			let _ = std::panic::catch_unwind(|| panic!("no operand {}", 2));
			let panicked = Diagnostic::error(Id::CompilerPanicked, "the compiler panicked");
			(not_checked_because(&panicked, panics), not_checked_because(&refused, panics))
		})
		.unwrap();
		let (place, message) = said.0.strip_prefix("the compiler panicked at ").unwrap().rsplit_once(": ").unwrap();
		assert!(place.contains("check.rs:") && message == "no operand 2", "{}", said.0);
		assert_eq!(said.1, "expected an assignable expression");
	}
}
