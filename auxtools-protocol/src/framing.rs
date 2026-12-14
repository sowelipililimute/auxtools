use std::io::{self, Read, Write};

use serde::{de::DeserializeOwned, Serialize};

pub const MAX_MESSAGE_LEN: u32 = 256 * 1024 * 1024;

pub(crate) fn encode_payload(message: &impl Serialize) -> io::Result<Vec<u8>> {
	postcard::to_allocvec(message).map_err(io::Error::other)
}

pub(crate) fn decode_payload<T: DeserializeOwned>(data: &[u8]) -> io::Result<T> {
	let (value, trailing) = postcard::take_from_bytes(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
	if !trailing.is_empty() {
		return Err(io::Error::new(
			io::ErrorKind::InvalidData,
			format!("{} trailing bytes in message payload", trailing.len())
		));
	}
	Ok(value)
}

pub(crate) fn frame_payload(data: &[u8]) -> io::Result<Vec<u8>> {
	let len = framed_length(data.len())?;
	let mut bytes = Vec::with_capacity(data.len() + 4);
	bytes.extend_from_slice(&len.to_le_bytes());
	bytes.extend_from_slice(data);
	Ok(bytes)
}

pub(crate) fn write_payload(stream: &mut impl Write, data: &[u8]) -> io::Result<()> {
	stream.write_all(&frame_payload(data)?)?;
	stream.flush()
}

pub(crate) fn read_payload(stream: &mut impl Read) -> io::Result<Vec<u8>> {
	let mut len = [0u8; 4];
	stream.read_exact(&mut len)?;
	let len = u32::from_le_bytes(len);
	if len > MAX_MESSAGE_LEN {
		return Err(too_long(len as usize));
	}
	let mut data = vec![];
	stream.take(u64::from(len)).read_to_end(&mut data)?;
	if data.len() < len as usize {
		return Err(io::ErrorKind::UnexpectedEof.into());
	}
	Ok(data)
}

pub fn frame(message: &impl Serialize) -> io::Result<Vec<u8>> {
	frame_payload(&encode_payload(message)?)
}

pub fn write(stream: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
	write_payload(stream, &encode_payload(message)?)
}

pub fn read<T: DeserializeOwned>(stream: &mut impl Read) -> io::Result<T> {
	decode_payload(&read_payload(stream)?)
}

fn framed_length(len: usize) -> io::Result<u32> {
	u32::try_from(len).ok().filter(|len| *len <= MAX_MESSAGE_LEN).ok_or_else(|| too_long(len))
}

fn too_long(len: usize) -> io::Error {
	io::Error::new(
		io::ErrorKind::InvalidData,
		format!("message length of {} bytes exceeds the protocol limit", len)
	)
}

#[cfg(test)]
mod tests {
	use std::io::{self, Cursor, Read};

	use super::{frame, framed_length, read, write, MAX_MESSAGE_LEN};
	use crate::{Request, Response};

	#[test]
	fn messages_come_back_as_they_went() {
		let mut wire = vec![];
		let request = Request::Locate {
			file: "code/mob.dm".to_owned(),
			line: 7
		};
		write(&mut wire, &request).unwrap();
		write(&mut wire, &Response::Notification { message: "one".to_owned() }).unwrap();
		write(&mut wire, &Response::Ack).unwrap();

		let mut wire = Cursor::new(wire);
		match read::<Request>(&mut wire).unwrap() {
			Request::Locate { file, line } => assert_eq!((file.as_str(), line), ("code/mob.dm", 7)),
			other => panic!("read {:?}", other)
		}
		assert!(matches!(read::<Response>(&mut wire).unwrap(), Response::Notification { message } if message == "one"));
		assert!(matches!(read::<Response>(&mut wire).unwrap(), Response::Ack));
		assert_eq!(read::<Response>(&mut wire).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
	}

	#[test]
	fn coverage_with_branches_round_trips() {
		let coverage = crate::Coverage {
			files: vec![crate::CoveredFile {
				file: "code/a.dm".to_owned(),
				lines: vec![crate::CoveredLine { line: 4, hits: 2 }],
				branches: vec![crate::CoveredBranch {
					line: 4,
					proc: crate::ProcRef {
						path: "/proc/f".to_owned(),
						override_id: 1
					},
					decision: 0,
					hits: vec![2, 0]
				}]
			}]
		};
		let wire = frame(&Response::CoverageEnded(coverage.clone())).unwrap();
		match read::<Response>(&mut Cursor::new(wire)).unwrap() {
			Response::CoverageEnded(got) => assert_eq!(got, coverage),
			other => panic!("read {:?}", other)
		}
	}

	#[test]
	fn a_frame_is_what_write_sends() {
		let mut wire = vec![];
		write(&mut wire, &Response::Resumed).unwrap();
		assert_eq!(frame(&Response::Resumed).unwrap(), wire);
	}

	struct EmptyReader {
		bytes_asked: usize
	}

	impl Read for EmptyReader {
		fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
			self.bytes_asked += buf.len();
			Ok(0)
		}
	}

	#[test]
	fn a_length_past_the_limit_is_refused_before_anything_is_read_for_it() {
		let mut wire = Cursor::new([0xff, 0xff, 0xff, 0xff, 1, 2, 3]);
		let error = read::<Request>(&mut wire).unwrap_err();
		assert_eq!(error.kind(), io::ErrorKind::InvalidData);
		assert!(error.to_string().contains("exceeds the protocol limit"), "{}", error);
		assert_eq!(wire.position(), 4);

		let mut wire = Cursor::new((MAX_MESSAGE_LEN + 1).to_le_bytes());
		assert_eq!(read::<Request>(&mut wire).unwrap_err().kind(), io::ErrorKind::InvalidData);
	}

	#[test]
	fn a_length_nothing_follows_allocates_nothing() {
		let mut wire = Cursor::new(MAX_MESSAGE_LEN.to_le_bytes()).chain(EmptyReader { bytes_asked: 0 });
		assert_eq!(read::<Request>(&mut wire).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
		let (_, empty) = wire.into_inner();
		assert!(empty.bytes_asked < 1024 * 1024, "asked for {} bytes at once", empty.bytes_asked);
	}

	#[test]
	fn bytes_that_are_no_message_are_an_error() {
		let mut wire = Cursor::new([3, 0, 0, 0, 0xfe, 0xfe, 0xfe]);
		assert_eq!(read::<Request>(&mut wire).unwrap_err().kind(), io::ErrorKind::InvalidData);
		let mut whole = frame(&Response::Notification { message: "cut".to_owned() }).unwrap();
		whole.truncate(whole.len() - 1);
		assert_eq!(
			read::<Response>(&mut Cursor::new(whole)).unwrap_err().kind(),
			io::ErrorKind::UnexpectedEof
		);
	}

	#[test]
	fn a_message_past_the_limit_is_not_framed() {
		assert_eq!(framed_length(MAX_MESSAGE_LEN as usize).unwrap(), MAX_MESSAGE_LEN);
		assert_eq!(
			framed_length(MAX_MESSAGE_LEN as usize + 1).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);
	}

	#[test]
	fn trailing_bytes_in_an_ordinary_payload_are_rejected() {
		let mut payload = super::encode_payload(&Response::Ack).unwrap();
		payload.push(0);
		let wire = super::frame_payload(&payload).unwrap();
		assert_eq!(read::<Response>(&mut Cursor::new(wire)).unwrap_err().kind(), io::ErrorKind::InvalidData);
	}

	#[test]
	fn floats_raw_strings_and_type_filters_round_trip_with_exact_bits() {
		use dmasm::{DMString, Instruction, IteratorKind, TypeFilter, Value};

		for number in [-0.0_f32, f32::INFINITY, f32::NEG_INFINITY, f32::from_bits(0x7FC0_1234)] {
			let mut wire = vec![];
			write(&mut wire, &crate::Rendered::Number(number)).unwrap();
			let crate::Rendered::Number(back) = read::<crate::Rendered>(&mut Cursor::new(wire)).unwrap() else {
				panic!("expected Rendered::Number");
			};
			assert_eq!(back.to_bits(), number.to_bits());
		}

		for number in [-0.0_f64, f64::INFINITY, f64::NEG_INFINITY, f64::from_bits(0x7FF8_0000_0000_1234)] {
			let mut wire = vec![];
			write(&mut wire, &Request::HoldMax { seconds: Some(number) }).unwrap();
			let Request::HoldMax { seconds: Some(back) } = read::<Request>(&mut Cursor::new(wire)).unwrap() else {
				panic!("expected Request::HoldMax");
			};
			assert_eq!(back.to_bits(), number.to_bits());
		}

		let raw = Instruction::PushVal(Value::DMString(DMString(vec![0xFF, 0x00, 0xFE, b'a'])));
		let filter = Instruction::IterLoad(IteratorKind::Unknown(0), TypeFilter::MOB | TypeFilter::TEXT);
		let kind = Instruction::IterLoad(IteratorKind::KeyValue, TypeFilter::empty());
		let mut wire = vec![];
		write(&mut wire, &raw).unwrap();
		write(&mut wire, &filter).unwrap();
		write(&mut wire, &kind).unwrap();
		let mut cursor = Cursor::new(wire);
		assert_eq!(read::<Instruction>(&mut cursor).unwrap(), raw);
		assert_eq!(read::<Instruction>(&mut cursor).unwrap(), filter);
		assert_eq!(read::<Instruction>(&mut cursor).unwrap(), kind);
	}

	#[test]
	fn interactive_evaluation_messages_round_trip() {
		use crate::{BreakpointReason, EvalError, EvalResponse, InstructionRef, ProcRef, RuntimeFilter, Stop, VariablesRef};

		let filter = RuntimeFilter::parse("bounds, !ignored");
		let stop = Stop {
			reason: BreakpointReason::Runtime {
				message: "cannot read from list".to_owned(),
				caught: false
			},
			thread: 7,
			at: InstructionRef {
				proc: ProcRef {
					path: "/fail_null".to_owned(),
					override_id: 0
				},
				offset_words: 12
			},
			paused_by: vec![3]
		};
		let outer = Stop {
			reason: BreakpointReason::Breakpoint,
			thread: 2,
			at: InstructionRef {
				proc: ProcRef {
					path: "/leaf".to_owned(),
					override_id: 0
				},
				offset_words: 4
			},
			paused_by: vec![1, 5]
		};

		let mut wire = vec![];
		write(&mut wire, &Request::EvalInteractive {
			frame_id: Some(2),
			command: "fail_deep()".to_owned(),
			filter: filter.clone()
		})
		.unwrap();
		write(&mut wire, &Request::FinishEval { token: 42, abandon: true }).unwrap();
		write(&mut wire, &Response::EvalPaused {
			token: 42,
			stop: stop.clone()
		})
		.unwrap();
		write(&mut wire, &Response::EvalFinished {
			result: Ok(EvalResponse {
				value: "null".to_owned(),
				variables: Some(VariablesRef(9)),
				kind: Some("null".to_owned()),
				entries: None
			}),
			outer: Some(outer.clone())
		})
		.unwrap();
		write(&mut wire, &Response::EvalFinished {
			result: Err(EvalError {
				message: "evaluation canceled".to_owned(),
				still_running: false
			}),
			outer: None
		})
		.unwrap();
		write(&mut wire, &Response::EvalBusy {
			message: "evaluation stop active".to_owned()
		})
		.unwrap();

		let mut cursor = Cursor::new(wire);
		assert!(matches!(
			read::<Request>(&mut cursor).unwrap(),
			Request::EvalInteractive {
				frame_id: Some(2),
				command,
				filter: read_filter
			} if command == "fail_deep()" && read_filter == filter
		));
		assert!(matches!(read::<Request>(&mut cursor).unwrap(), Request::FinishEval {
			token: 42,
			abandon: true
		}));
		assert!(matches!(
			read::<Response>(&mut cursor).unwrap(),
			Response::EvalPaused { token: 42, stop: read_stop } if read_stop == stop
		));
		assert!(matches!(
			read::<Response>(&mut cursor).unwrap(),
			Response::EvalFinished {
				result: Ok(EvalResponse {
					value,
					variables: Some(VariablesRef(9)),
					kind: Some(kind),
					entries: None
				}),
				outer: Some(read_outer)
			} if value == "null" && kind == "null" && read_outer == outer
		));
		assert!(matches!(
			read::<Response>(&mut cursor).unwrap(),
			Response::EvalFinished {
				result: Err(EvalError {
					message,
					still_running: false
				}),
				outer: None
			} if message == "evaluation canceled"
		));
		assert!(matches!(
			read::<Response>(&mut cursor).unwrap(),
			Response::EvalBusy { message } if message == "evaluation stop active"
		));
	}
}
