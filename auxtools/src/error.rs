use std::fmt;

use crate::value::Value;

/// The kind of an [`Error`].
///
/// New kinds may be added in a minor release, so a `match` on an
/// `ErrorKind` needs a wildcard arm.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
	/// A value was not of the type an operation needed.
	Type,
	/// BYOND could not read a variable.
	VarRead,
	/// BYOND could not write a variable.
	VarWrite,
	/// The proc being called no longer exists.
	ProcNotFound,
	/// BYOND refused to call a proc.
	CallFailed,
	/// A string passed to BYOND contained a NUL byte.
	NulInString,
	/// No world is initialized.
	NoWorld,
	/// A [`ByondCell`](crate::ByondCell) initializer re-entered the same cell.
	ReentrantInit,
	/// Any other error, including those made with
	/// [`runtime!`](crate::runtime!).
	Other
}

/// An error returned by auxtools and by proc hooks.
///
/// `Display` formats the error message. When a [`hook`](crate::hook) function
/// returns `Err`, the hooked proc returns `null` without raising a BYOND
/// runtime error. If the world defines `/proc/auxtools_stack_trace`, auxtools
/// calls it with the message followed by ` HookPath: ` and the hooked proc's
/// path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
	kind: ErrorKind,
	message: String
}

impl Error {
	/// Creates an error of the given kind with `message`.
	pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
		Self {
			kind,
			message: message.into()
		}
	}

	/// Returns the kind of this error.
	pub const fn kind(&self) -> ErrorKind {
		self.kind
	}

	/// Returns this error's message.
	pub fn message(&self) -> &str {
		&self.message
	}
}

impl fmt::Display for Error {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.message)
	}
}

impl std::error::Error for Error {}

/// Creates an [`Error`] of kind [`ErrorKind::Other`].
///
/// A single argument is used verbatim as the message without formatting, so
/// `runtime!("x is {x}")` preserves the braces. With additional arguments, the
/// message is formatted with `format!` (for example, `runtime!("x is {}", x)`).
#[macro_export]
macro_rules! runtime {
	($fmt:expr) => {
		$crate::Error::new($crate::ErrorKind::Other, $fmt)
	};
	($fmt: expr, $( $args:expr ),*) => {
		$crate::Error::new($crate::ErrorKind::Other, format!( $fmt, $( $args, )* ))
	};
}

/// Result type for BYOND operations and proc hooks, defaulting to [`Value`].
pub type DMResult<T = Value> = Result<T, Error>;
