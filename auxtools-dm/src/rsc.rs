#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceName {
	pub crc: u32,
	pub name: String
}

const LENGTH_LEN: usize = 4;
const PREFIX_LEN: usize = 5;
const IN_USE_OFFSET: usize = 0;
const CRC_OFFSET: usize = 2;
const CRC_END: usize = 6;
const NAME_OFFSET: usize = 18;
const MIN_RECORD_LEN: usize = NAME_OFFSET + 1;

pub fn names(data: &[u8]) -> Vec<ResourceName> {
	let mut found = vec![];
	let mut at: usize = 0;
	while let Some(header_end) = at.checked_add(PREFIX_LEN).filter(|&end| end <= data.len()) {
		let length = u32::from_le_bytes(data[at..at + LENGTH_LEN].try_into().unwrap()) as usize;
		let next = header_end.checked_add(length);
		let record_end = next.map_or(data.len(), |end| end.min(data.len()));
		let record = &data[at + LENGTH_LEN..record_end];
		if record.len() >= MIN_RECORD_LEN && record[IN_USE_OFFSET] != 0 {
			let crc = u32::from_le_bytes(record[CRC_OFFSET..CRC_END].try_into().unwrap());
			if let Some(end) = record[NAME_OFFSET..].iter().position(|&b| b == 0) {
				let name = String::from_utf8_lossy(&record[NAME_OFFSET..NAME_OFFSET + end]).into_owned();
				if !name.is_empty() {
					found.push(ResourceName { crc, name });
				}
			}
		}
		let Some(next) = next else {
			break;
		};
		at = next;
	}
	found
}

#[cfg(test)]
mod tests {
	use super::{names, ResourceName};

	fn record(used: u8, crc: u32, name: &[u8], payload: &[u8]) -> Vec<u8> {
		let mut body = vec![used, 3];
		body.extend(crc.to_le_bytes());
		body.extend([0; 12]);
		body.extend(name);
		body.push(0);
		body.extend(payload);
		let mut out = ((body.len() - 1) as u32).to_le_bytes().to_vec();
		out.extend(body);
		out
	}

	#[test]
	fn in_use_records_keep_spelling_duplicates_and_lossy_utf8() {
		let mut rsc = record(1, 7, b"icons\\a.dmi", &[1, 2, 3]);
		rsc.extend(record(0, 8, b"free.dmi", &[1]));
		rsc.extend(record(1, 7, b"icons/a.dmi", &[4]));
		rsc.extend(record(1, 7, b"icons\\a.dmi", &[5]));
		rsc.extend(record(1, 9, b"", &[6]));
		rsc.extend(record(1, 10, b"bad\xffname.dmi", &[7]));
		assert_eq!(names(&rsc), [
			ResourceName {
				crc: 7,
				name: "icons\\a.dmi".to_owned()
			},
			ResourceName {
				crc: 7,
				name: "icons/a.dmi".to_owned()
			},
			ResourceName {
				crc: 7,
				name: "icons\\a.dmi".to_owned()
			},
			ResourceName {
				crc: 10,
				name: "bad\u{FFFD}name.dmi".to_owned()
			}
		]);
	}

	#[test]
	fn short_unterminated_truncated_and_oversized_records_are_handled_safely() {
		let mut short = 5u32.to_le_bytes().to_vec();
		short.extend([1, 3, 1, 2, 3, 4]);

		let mut unterminated = vec![1, 3];
		unterminated.extend(11u32.to_le_bytes());
		unterminated.extend([0; 12]);
		unterminated.extend(b"no_nul");
		let mut unterminated_record = ((unterminated.len() - 1) as u32).to_le_bytes().to_vec();
		unterminated_record.extend(unterminated);

		let mut truncated = record(1, 12, b"tail.dmi", &[1, 2, 3, 4]);
		truncated.truncate(truncated.len() - 2);

		let mut rsc = short;
		rsc.extend(unterminated_record);
		rsc.extend(truncated);
		assert_eq!(names(&rsc), [ResourceName {
			crc: 12,
			name: "tail.dmi".to_owned()
		}]);

		let mut oversized = u32::MAX.to_le_bytes().to_vec();
		oversized.extend([1, 3]);
		oversized.extend(13u32.to_le_bytes());
		oversized.extend([0; 12]);
		oversized.extend(b"huge.dmi\0");
		assert_eq!(names(&oversized), [ResourceName {
			crc: 13,
			name: "huge.dmi".to_owned()
		}]);
	}
}
