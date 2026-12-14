use std::io::{self, Read, Write};

use crate::{
	framing::{frame_payload, read_payload, write_payload},
	PROTOCOL_VERSION
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
	pub protocol: u32,
	pub auxtools: String,
	pub pid: u32
}

impl Hello {
	pub fn new(auxtools: &str) -> Self {
		Self {
			protocol: PROTOCOL_VERSION,
			auxtools: auxtools.to_owned(),
			pid: std::process::id()
		}
	}

	fn encode(&self) -> Vec<u8> {
		let version = self.auxtools.as_bytes();
		let mut data = Vec::with_capacity(4 + 8 + version.len() + 4);
		data.extend_from_slice(&self.protocol.to_le_bytes());
		data.extend_from_slice(&(version.len() as u64).to_le_bytes());
		data.extend_from_slice(version);
		data.extend_from_slice(&self.pid.to_le_bytes());
		data
	}

	fn decode(data: &[u8]) -> io::Result<Self> {
		let invalid = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why);
		if data.len() < 12 {
			return Err(invalid("truncated hello header"));
		}
		let protocol = u32::from_le_bytes(data[0..4].try_into().unwrap());
		let version_len = u64::from_le_bytes(data[4..12].try_into().unwrap());
		let version_len = usize::try_from(version_len).map_err(|_| invalid("hello version string length overflows"))?;
		let version_end = 12usize
			.checked_add(version_len)
			.filter(|&end| end <= data.len())
			.ok_or_else(|| invalid("hello version string exceeds frame length"))?;
		let pid_end = version_end
			.checked_add(4)
			.filter(|&end| end <= data.len())
			.ok_or_else(|| invalid("truncated hello process ID"))?;
		let auxtools = std::str::from_utf8(&data[12..version_end])
			.map_err(|_| invalid("hello version string is not UTF-8"))?
			.to_owned();
		let pid = u32::from_le_bytes(data[version_end..pid_end].try_into().unwrap());
		Ok(Self { protocol, auxtools, pid })
	}
}

pub fn frame_hello(hello: &Hello) -> io::Result<Vec<u8>> {
	frame_payload(&hello.encode())
}

pub fn write_hello(stream: &mut impl Write, hello: &Hello) -> io::Result<()> {
	write_payload(stream, &hello.encode())
}

pub fn read_hello(stream: &mut impl Read) -> io::Result<Hello> {
	Hello::decode(&read_payload(stream)?)
}

pub fn world_socket_name(pid: u32) -> String {
	format!("auxtools-debug-{}", pid)
}

pub const LAST_NAMED_PROTOCOL: u32 = 12;

const _: () = assert!(PROTOCOL_VERSION > LAST_NAMED_PROTOCOL);

pub fn old_socket_name(protocol: u32, pid: u32) -> String {
	format!("auxtools-debug-v{}-{}", protocol, pid)
}

#[cfg(test)]
mod tests {
	use std::io::{self, Cursor};

	use super::{frame_hello, old_socket_name, read_hello, world_socket_name, write_hello, Hello, LAST_NAMED_PROTOCOL};
	use crate::{framing::frame_payload, read, write, Response, PROTOCOL_VERSION};

	#[test]
	fn a_hello_says_this_version_and_process() {
		let hello = Hello::new("4.0.0");
		assert_eq!(
			(hello.protocol, hello.auxtools.as_str(), hello.pid),
			(PROTOCOL_VERSION, "4.0.0", std::process::id())
		);
		let mut wire = vec![];
		write_hello(&mut wire, &hello).unwrap();
		assert_eq!(frame_hello(&hello).unwrap(), wire);
		assert_eq!(read_hello(&mut Cursor::new(wire)).unwrap(), hello);
	}

	#[test]
	fn hello_matches_the_released_wire_layout() {
		let hello = Hello {
			protocol: 19,
			auxtools: "4.1.3-\u{03B2}".to_owned(),
			pid: 0x1234_5678
		};
		let expected: Vec<u8> = vec![
			24, 0, 0, 0, 19, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, b'4', b'.', b'1', b'.', b'3', b'-', 0xCE, 0xB2, 0x78, 0x56, 0x34, 0x12,
		];
		assert_eq!(frame_hello(&hello).unwrap(), expected);
		assert_eq!(read_hello(&mut Cursor::new(expected)).unwrap(), hello);
	}

	#[test]
	fn a_hello_with_more_after_its_fields_is_still_read() {
		let hello = Hello {
			protocol: PROTOCOL_VERSION + 5,
			auxtools: "5.1.0".to_owned(),
			pid: 1234
		};
		let mut payload = hello.encode();
		payload.extend_from_slice(&516u32.to_le_bytes());
		payload.extend_from_slice(&1700u32.to_le_bytes());
		let mut wire = frame_payload(&payload).unwrap();
		write(&mut wire, &Response::Ack).unwrap();

		let mut cursor = Cursor::new(wire);
		assert_eq!(read_hello(&mut cursor).unwrap(), hello);
		assert!(matches!(read::<Response>(&mut cursor).unwrap(), Response::Ack));
	}

	#[test]
	fn malformed_hellos_are_rejected() {
		let truncated_header = frame_payload(&[1, 2, 3, 4, 5]).unwrap();
		assert_eq!(
			read_hello(&mut Cursor::new(truncated_header)).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);

		let mut oversized_len = Vec::new();
		oversized_len.extend_from_slice(&19u32.to_le_bytes());
		oversized_len.extend_from_slice(&u64::MAX.to_le_bytes());
		oversized_len.extend_from_slice(&1u32.to_le_bytes());
		assert_eq!(
			read_hello(&mut Cursor::new(frame_payload(&oversized_len).unwrap())).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);

		let mut past_frame = Vec::new();
		past_frame.extend_from_slice(&19u32.to_le_bytes());
		past_frame.extend_from_slice(&10u64.to_le_bytes());
		past_frame.extend_from_slice(b"abc");
		assert_eq!(
			read_hello(&mut Cursor::new(frame_payload(&past_frame).unwrap())).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);

		let mut bad_utf8 = Vec::new();
		bad_utf8.extend_from_slice(&19u32.to_le_bytes());
		bad_utf8.extend_from_slice(&2u64.to_le_bytes());
		bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
		bad_utf8.extend_from_slice(&1u32.to_le_bytes());
		assert_eq!(
			read_hello(&mut Cursor::new(frame_payload(&bad_utf8).unwrap())).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);

		let mut missing_pid = Vec::new();
		missing_pid.extend_from_slice(&19u32.to_le_bytes());
		missing_pid.extend_from_slice(&3u64.to_le_bytes());
		missing_pid.extend_from_slice(b"4.0");
		missing_pid.extend_from_slice(&[1, 2]);
		assert_eq!(
			read_hello(&mut Cursor::new(frame_payload(&missing_pid).unwrap())).unwrap_err().kind(),
			io::ErrorKind::InvalidData
		);

		let mut cut_frame = frame_hello(&Hello::new("4.0.0")).unwrap();
		cut_frame.pop();
		assert_eq!(read_hello(&mut Cursor::new(cut_frame)).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
	}

	#[test]
	fn the_socket_is_named_for_the_process_alone() {
		assert_eq!(world_socket_name(1234), "auxtools-debug-1234");
		assert_eq!(old_socket_name(LAST_NAMED_PROTOCOL, 1234), "auxtools-debug-v12-1234");
	}
}
