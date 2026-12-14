pub type Error = String;

struct Reader<'a> {
	data: &'a [u8],
	at: usize,
	large: bool
}

impl<'a> Reader<'a> {
	fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
		let end = self.at.checked_add(n).filter(|&end| end <= self.data.len());
		let Some(end) = end else {
			return Err(format!("unexpected end of table at byte {}", self.at));
		};
		let bytes = &self.data[self.at..end];
		self.at = end;
		Ok(bytes)
	}

	fn u8(&mut self) -> Result<u8, Error> {
		Ok(self.take(1)?[0])
	}

	fn u16(&mut self) -> Result<u16, Error> {
		Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
	}

	fn u32(&mut self) -> Result<u32, Error> {
		Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
	}

	fn word(&mut self) -> Result<u32, Error> {
		if self.large {
			self.u32()
		} else {
			self.u16().map(u32::from)
		}
	}

	fn words(&mut self, n: usize) -> Result<(), Error> {
		let width = if self.large { 4 } else { 2 };
		let Some(bytes) = n.checked_mul(width) else {
			return Err(format!("table of {} IDs at byte {} is too large to read", n, self.at));
		};
		self.take(bytes).map(|_| ())
	}

	fn skip_bytes(&mut self, _field: &str, n: usize) -> Result<(), Error> {
		self.take(n).map(|_| ())
	}

	fn skip_ids(&mut self, fields: &[&str]) -> Result<(), Error> {
		self.words(fields.len())
	}

	fn skip_id_count(&mut self, _field: &str, count: usize) -> Result<(), Error> {
		self.words(count)
	}

	fn skip_u8(&mut self, _field: &str) -> Result<(), Error> {
		self.u8().map(|_| ())
	}

	fn skip_u16(&mut self, _field: &str) -> Result<(), Error> {
		self.u16().map(|_| ())
	}

	fn skip_u32(&mut self, _field: &str) -> Result<(), Error> {
		self.u32().map(|_| ())
	}
}

fn header(data: &[u8]) -> Result<(u32, u32, usize, usize), Error> {
	let bad = || "missing world header".to_owned();
	let line = |from: usize| -> Result<(&str, usize), Error> {
		let end = from + data[from..].iter().position(|&b| b == b'\n').ok_or_else(bad)?;
		Ok((std::str::from_utf8(&data[from..end]).map_err(|_| bad())?, end + 1))
	};
	let start = if data.starts_with(b"#!") { line(0)?.1 } else { 0 };
	let (first, next) = line(start)?;
	let (second, body) = line(next)?;
	let major = first.strip_prefix("world bin v").and_then(|v| v.trim().parse().ok()).ok_or_else(bad)?;
	let lhs = second
		.strip_prefix("min compatibility v")
		.and_then(|v| v.split(' ').next()?.trim().parse().ok())
		.ok_or_else(bad)?;
	Ok((major, lhs, start, body))
}

fn skip_map(r: &mut Reader<'_>) -> Result<u32, Error> {
	let x = u64::from(r.u16()?);
	let y = u64::from(r.u16()?);
	let z = u64::from(r.u16()?);
	let mut left = x * y * z;
	while left > 0 {
		r.skip_ids(&["turf", "area", "extra_turfs"])?;
		let copies = r.u8()?;
		if copies == 0 {
			return Err(format!("empty map run at byte {}", r.at));
		}
		left = left.saturating_sub(u64::from(copies));
	}
	r.u32()
}

fn skip_types(r: &mut Reader<'_>, major: u32, lhs: u32) -> Result<(), Error> {
	for _ in 0..r.word()? {
		r.skip_ids(&["path", "parent", "name", "desc", "icon", "icon_state"])?;
		r.skip_u8("dir")?;
		if major >= 307 && r.u8()? == 0x0F {
			r.skip_u32("unnamed_307_extra")?;
		}
		r.skip_ids(&["text"])?;
		if lhs >= 494 {
			r.skip_ids(&["maptext"])?;
			r.skip_bytes("maptext_width_height", 4)?;
		}
		if lhs >= 508 {
			r.skip_bytes("maptext_x_y", 4)?;
		}
		r.skip_ids(&["suffix"])?;
		if major >= 306 {
			r.skip_u32("unnamed_306")?;
			if lhs >= 514 {
				r.skip_u32("unnamed_514")?;
			}
		} else {
			r.skip_u8("unnamed_pre_306")?;
		}
		r.skip_ids(&["verbs", "procs", "init_proc", "initialized_vars", "vars"])?;
		if lhs >= 514 {
			r.skip_ids(&["unnamed_514_id"])?;
		}
		if major >= 267 {
			r.skip_u32("layer")?;
		}
		if lhs >= 500 && r.u8()? != 0 {
			r.skip_bytes("transform", 6 * 4)?;
		}
		if lhs >= 509 && r.u8()? != 0 {
			r.skip_bytes("color_matrix", 20 * 4)?;
		}
		if major >= 306 {
			r.skip_ids(&["overriding_vars"])?;
		}
	}
	Ok(())
}

fn skip_mobs(r: &mut Reader<'_>) -> Result<(), Error> {
	for _ in 0..r.word()? {
		r.skip_ids(&["path", "key"])?;
		if r.u8()? >= 0x80 {
			r.skip_bytes("sight_see_in_dark_see_invisible", 6)?;
		}
	}
	Ok(())
}

fn verify_strings(r: &mut Reader<'_>, start: usize, major: u32, string_bytes: u32) -> Result<(), Error> {
	let strings = r.word()?;
	let mut hash = 0xFFFF_FFFFu32;
	let mut total = 0u64;
	for _ in 0..strings {
		let mut length = 0usize;
		loop {
			let at = r.at - start;
			let part = r.u16()? ^ (at as u16);
			length = length
				.checked_add(usize::from(part))
				.ok_or_else(|| format!("string length at byte {} is too large to read", at))?;
			if part != 0xFFFF {
				break;
			}
		}
		let mut key = (r.at - start) as u8;
		for &byte in r.take(length)? {
			hash = crc_byte(hash, byte ^ key);
			key = key.wrapping_add(9);
		}
		hash = crc_byte(hash, 0);
		total += length as u64 + 1;
	}
	if major >= 468 && r.u32()? != hash {
		return Err("string-table checksum mismatch (unsupported .dmb layout)".to_owned());
	}
	if total != u64::from(string_bytes) {
		return Err("string-table size mismatch (unsupported .dmb layout)".to_owned());
	}
	Ok(())
}

fn skip_misc(r: &mut Reader<'_>) -> Result<(), Error> {
	for _ in 0..r.word()? {
		let count = usize::from(r.u16()?);
		r.skip_id_count("misc_entry", count)?;
	}
	Ok(())
}

fn skip_procs(r: &mut Reader<'_>, major: u32) -> Result<(), Error> {
	for _ in 0..r.word()? {
		if r.large || major >= 224 {
			r.skip_ids(&["path"])?;
		}
		r.skip_ids(&["name", "desc", "category"])?;
		r.skip_bytes("verb_src", 2)?;
		if r.u8()? & 0x80 != 0 {
			r.skip_bytes("unnamed_proc_extra", 5)?;
		}
		r.skip_ids(&["bytecode", "locals", "parameters"])?;
	}
	Ok(())
}

fn skip_vars(r: &mut Reader<'_>, lhs: u32) -> Result<(), Error> {
	for _ in 0..r.word()? {
		r.skip_bytes("tag_and_value", 5)?;
		r.skip_ids(&["name"])?;
	}
	if lhs >= 512 {
		r.skip_u32("unnamed_vars_tail")?;
	}
	Ok(())
}

fn skip_world_init_procs(r: &mut Reader<'_>) -> Result<(), Error> {
	let init_procs = r.word()? as usize;
	r.skip_id_count("world_init_procs", init_procs)
}

fn skip_instances(r: &mut Reader<'_>) -> Result<(), Error> {
	for _ in 0..r.word()? {
		r.skip_bytes("tag_and_value", 5)?;
		r.skip_ids(&["init_proc"])?;
	}
	Ok(())
}

fn skip_map_extra_turfs(r: &mut Reader<'_>) -> Result<(), Error> {
	for _ in 0..r.u32()? {
		r.skip_u16("cells_since_last")?;
		r.skip_ids(&["turf"])?;
	}
	Ok(())
}

fn skip_world_settings(r: &mut Reader<'_>, lhs: u32) -> Result<(), Error> {
	r.skip_id_count("world_settings_head_ids", 7)?;
	r.skip_u32("world_settings_u32")?;
	r.skip_id_count("world_settings_mid_ids", 2)?;
	if lhs > 514 {
		r.skip_bytes("world_settings_post_514", 4)?;
	}
	r.skip_bytes("world_settings_bytes_a", 4)?;
	r.skip_u8("world_settings_byte")?;
	r.skip_id_count("world_settings_single_id", 1)?;
	let list_len = usize::from(r.u16()?);
	r.skip_id_count("world_settings_id_list", list_len)?;
	r.skip_u16("world_settings_u16_a")?;
	r.skip_id_count("world_settings_pair_ids", 2)?;
	r.skip_bytes("world_settings_bytes_b", 8)?;
	r.skip_u16("world_settings_u16_b")?;
	r.skip_id_count("world_settings_tail_ids", 5)?;
	r.skip_bytes("world_settings_tail_bytes", 6)
}

pub fn resource_crcs(data: &[u8]) -> Result<Vec<u32>, Error> {
	let (major, lhs, start, body) = header(data)?;
	let mut r = Reader {
		data,
		at: body,
		large: false
	};
	let flags = r.u32()?;
	if flags & 0x8000_0000 != 0 {
		r.skip_u32("unnamed_extended_flags")?;
	}
	r.large = flags & 0x4000_0000 != 0;

	let string_bytes = skip_map(&mut r)?;
	skip_types(&mut r, major, lhs)?;
	skip_mobs(&mut r)?;
	verify_strings(&mut r, start, major, string_bytes)?;
	skip_misc(&mut r)?;
	skip_procs(&mut r, major)?;
	skip_vars(&mut r, lhs)?;
	skip_world_init_procs(&mut r)?;
	skip_instances(&mut r)?;
	skip_map_extra_turfs(&mut r)?;
	skip_world_settings(&mut r, lhs)?;

	let count = r.word()? as usize;
	let table = r.take(count.checked_mul(5).ok_or("too many resources")?)?;
	if r.at != data.len() {
		return Err(format!(
			"{} trailing bytes after the resource table (unsupported .dmb layout)",
			data.len() - r.at
		));
	}
	Ok(table
		.as_chunks::<5>()
		.0
		.iter()
		.map(|entry| u32::from_le_bytes(entry[..4].try_into().unwrap()))
		.collect())
}

fn crc_table() -> &'static [u32; 256] {
	static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
	TABLE.get_or_init(|| {
		let mut table = [0u32; 256];
		for (i, entry) in table.iter_mut().enumerate() {
			let mut crc = (i as u32) << 24;
			for _ in 0..8 {
				crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0xAF } else { crc << 1 };
			}
			*entry = crc;
		}
		table
	})
}

fn crc_byte(crc: u32, byte: u8) -> u32 {
	(crc << 8) ^ crc_table()[((crc >> 24) as u8 ^ byte) as usize]
}

pub fn byond_crc(data: &[u8]) -> u32 {
	data.iter().fold(0xFFFF_FFFF, |crc, &byte| crc_byte(crc, byte))
}

#[cfg(test)]
mod tests {
	use super::*;

	struct DmbFixture {
		large: bool,
		bytes: Vec<u8>
	}

	impl DmbFixture {
		fn new(large: bool) -> Self {
			Self {
				large,
				bytes: b"world bin v516\nmin compatibility v514 468\n".to_vec()
			}
		}

		fn id(&mut self, value: u32) {
			if self.large {
				self.bytes.extend(value.to_le_bytes());
			} else {
				self.bytes.extend((value as u16).to_le_bytes());
			}
		}

		fn zero_ids(&mut self, count: usize) {
			for _ in 0..count {
				self.id(0);
			}
		}

		fn u32(&mut self, value: u32) {
			self.bytes.extend(value.to_le_bytes());
		}

		fn zero_bytes(&mut self, count: usize) {
			self.bytes.extend(std::iter::repeat_n(0, count));
		}

		fn flags(&mut self) {
			self.u32(if self.large { 0x4000_0000 } else { 0 });
		}

		fn empty_map(&mut self) {
			self.zero_bytes(6);
			self.u32(0);
		}

		fn empty_types_and_mobs(&mut self) {
			self.id(0);
			self.id(0);
		}

		fn raw_string_length_parts(&mut self, parts: &[u16]) {
			self.id(1);
			for &part in parts {
				let at = self.bytes.len() as u16;
				self.bytes.extend((part ^ at).to_le_bytes());
			}
		}

		fn empty_strings(&mut self) {
			self.id(0);
			self.u32(0xFFFF_FFFF);
		}

		fn empty_misc_procs_vars(&mut self) {
			self.id(0);
			self.id(0);
			self.id(0);
			self.u32(0);
		}

		fn world_init_procs_count(&mut self, count: u32) {
			self.id(count);
		}

		fn empty_instances_and_extra_turfs(&mut self) {
			self.id(0);
			self.u32(0);
		}

		fn world_settings(&mut self) {
			self.zero_ids(7);
			self.u32(100);
			self.zero_ids(2);
			self.zero_bytes(4 + 1);
			self.zero_ids(1);
			self.zero_bytes(2);
			self.zero_bytes(2);
			self.zero_ids(2);
			self.zero_bytes(8 + 2);
			self.zero_ids(5);
			self.zero_bytes(6);
		}

		fn resources(&mut self, resources: &[(u32, u8)]) {
			self.id(resources.len() as u32);
			for &(crc, kind) in resources {
				self.u32(crc);
				self.bytes.push(kind);
			}
		}
	}

	#[derive(Default)]
	struct World {
		large: bool,
		string_length: Vec<u16>,
		init_procs: u32,
		resources: Vec<(u32, u8)>
	}

	impl World {
		fn dmb(&self) -> Vec<u8> {
			let mut out = DmbFixture::new(self.large);
			out.flags();
			out.empty_map();
			out.empty_types_and_mobs();
			if !self.string_length.is_empty() {
				out.raw_string_length_parts(&self.string_length);
				return out.bytes;
			}
			out.empty_strings();
			out.empty_misc_procs_vars();
			out.world_init_procs_count(self.init_procs);
			out.empty_instances_and_extra_turfs();
			out.world_settings();
			out.resources(&self.resources);
			out.bytes
		}
	}

	fn world(resources: &[(u32, u8)]) -> Vec<u8> {
		World {
			resources: resources.to_vec(),
			..World::default()
		}
		.dmb()
	}

	#[test]
	fn the_resource_table_follows_the_world_settings() {
		let dmb = world(&[(0x3B83BAEA, 3), (0xCA381640, 2)]);
		assert_eq!(resource_crcs(&dmb), Ok(vec![0x3B83BAEA, 0xCA381640]));
	}

	#[test]
	fn a_table_that_doesnt_end_the_file_isnt_read() {
		let mut dmb = world(&[(0x3B83BAEA, 3)]);
		dmb.push(0);
		assert!(resource_crcs(&dmb).unwrap_err().contains("1 trailing bytes after the resource table"));
		let mut dmb = world(&[(0x3B83BAEA, 3)]);
		dmb.pop();
		assert!(resource_crcs(&dmb).is_err());
	}

	#[test]
	fn a_world_with_large_ids_is_read() {
		let dmb = World {
			large: true,
			resources: vec![(0x3B83BAEA, 3)],
			..World::default()
		};
		assert_eq!(resource_crcs(&dmb.dmb()), Ok(vec![0x3B83BAEA]));
	}

	#[test]
	fn a_count_too_large_for_the_address_space_is_an_error() {
		let dmb = World {
			large: true,
			init_procs: 0x4000_0000,
			..World::default()
		};
		let error = resource_crcs(&dmb.dmb()).unwrap_err();
		let expected = if cfg!(target_pointer_width = "32") {
			"table of 1073741824 IDs at byte"
		} else {
			"unexpected end of table"
		};
		assert!(error.contains(expected), "{}", error);
	}

	#[test]
	fn a_string_length_too_large_for_the_address_space_is_an_error() {
		let dmb = World {
			string_length: vec![0xFFFF; 65538],
			..World::default()
		};
		let error = resource_crcs(&dmb.dmb()).unwrap_err();
		let expected = if cfg!(target_pointer_width = "32") {
			"string length at byte"
		} else {
			"unexpected end of table"
		};
		assert!(error.contains(expected), "{}", error);
	}

	#[test]
	fn the_crc_is_byonds() {
		assert_eq!(byond_crc(b""), 0xFFFF_FFFF);
		assert_eq!(crc_table()[1], 0xAF);
	}
}
