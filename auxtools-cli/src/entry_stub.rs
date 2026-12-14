use std::mem::size_of;

#[derive(Clone, Copy)]
enum Register {
	Eax = 0,
	Ecx = 1,
	Esi = 6,
	Edi = 7
}

struct Jump {
	displacement_at: usize
}

#[derive(Default)]
struct X86 {
	bytes: Vec<u8>
}

impl X86 {
	const PUSH_IMM32_LEN: usize = 1 + size_of::<u32>();
	const RET_LEN: usize = 1;

	fn pushad(&mut self) {
		self.bytes.push(0x60);
	}

	fn pushfd(&mut self) {
		self.bytes.push(0x9C);
	}

	fn popfd(&mut self) {
		self.bytes.push(0x9D);
	}

	fn popad(&mut self) {
		self.bytes.push(0x61);
	}

	fn push_imm32(&mut self, value: u32) {
		self.bytes.push(0x68);
		self.bytes.extend(value.to_le_bytes());
	}

	fn push_eax(&mut self) {
		self.bytes.push(0x50);
	}

	fn mov_imm32(&mut self, register: Register, value: u32) {
		self.bytes.push(0xB8 + register as u8);
		self.bytes.extend(value.to_le_bytes());
	}

	fn call_eax(&mut self) {
		self.bytes.extend([0xFF, 0xD0]);
	}

	fn test_eax_eax(&mut self) {
		self.bytes.extend([0x85, 0xC0]);
	}

	fn jz(&mut self) -> Jump {
		self.bytes.extend([0x74, 0x00]);
		Jump {
			displacement_at: self.bytes.len() - 1
		}
	}

	fn land(&mut self, jump: Jump) {
		let distance = self.bytes.len() - (jump.displacement_at + 1);
		self.bytes[jump.displacement_at] = i8::try_from(distance).expect("a short jump reaches at most 127 bytes ahead") as u8;
	}

	fn cld(&mut self) {
		self.bytes.push(0xFC);
	}

	fn rep_movsb(&mut self) {
		self.bytes.extend([0xF3, 0xA4]);
	}

	fn ret(&mut self) {
		self.bytes.push(0xC3);
	}

	fn pad_with_int3(&mut self, len: usize) {
		assert!(self.bytes.len() <= len, "{} bytes of code do not fit in {}", self.bytes.len(), len);
		self.bytes.resize(len, 0xCC);
	}

	fn jump_through_ret(&mut self, target: u32) {
		self.push_imm32(target);
		self.ret();
	}
}

pub const PATCH_LEN: usize = X86::PUSH_IMM32_LEN + X86::RET_LEN;
pub const CODE_LEN: usize = 64;

pub fn entry_patch(stub: u32) -> [u8; PATCH_LEN] {
	let mut code = X86::default();
	code.jump_through_ret(stub);
	code.bytes.try_into().expect("the entry patch is PATCH_LEN bytes")
}

pub struct Stub {
	pub load_library: u32,
	pub get_proc_address: u32,
	pub library_path: u32,
	pub export_name: u32,
	pub saved_entry: u32,
	pub entry: u32
}

impl Stub {
	pub fn code(&self) -> Vec<u8> {
		let mut code = X86::default();
		code.pushad();
		code.pushfd();
		code.push_imm32(self.library_path);
		code.mov_imm32(Register::Eax, self.load_library);
		code.call_eax();
		code.test_eax_eax();
		let not_loaded = code.jz();
		code.push_imm32(self.export_name);
		code.push_eax();
		code.mov_imm32(Register::Eax, self.get_proc_address);
		code.call_eax();
		code.test_eax_eax();
		let not_exported = code.jz();
		code.call_eax();
		code.land(not_exported);
		code.land(not_loaded);
		code.mov_imm32(Register::Esi, self.saved_entry);
		code.mov_imm32(Register::Edi, self.entry);
		code.mov_imm32(Register::Ecx, PATCH_LEN as u32);
		code.cld();
		code.rep_movsb();
		code.popfd();
		code.popad();
		code.jump_through_ret(self.entry);
		code.pad_with_int3(CODE_LEN);
		code.bytes
	}
}

#[cfg(test)]
mod tests {
	use super::{entry_patch, Register, Stub, CODE_LEN, PATCH_LEN, X86};

	#[test]
	fn the_entry_patch_pushes_the_stub_and_returns_to_it() {
		assert_eq!(entry_patch(0x1234_5678), [0x68, 0x78, 0x56, 0x34, 0x12, 0xC3]);
	}

	#[test]
	fn a_short_jump_lands_after_what_it_skips() {
		let mut code = X86::default();
		let skip = code.jz();
		code.call_eax();
		code.mov_imm32(Register::Ecx, 7);
		code.land(skip);
		assert_eq!(code.bytes, [0x74, 0x07, 0xFF, 0xD0, 0xB9, 0x07, 0x00, 0x00, 0x00]);
	}

	#[test]
	fn the_stub_restores_the_entry_point_and_returns_to_it() {
		let stub = Stub {
			load_library: 0x7000_0001,
			get_proc_address: 0x7000_0002,
			library_path: 0x1000_0050,
			export_name: 0x1000_0080,
			saved_entry: 0x1000_0040,
			entry: 0x0040_1000
		};
		let code = stub.code();
		let mut restore = X86::default();
		restore.mov_imm32(Register::Esi, stub.saved_entry);
		restore.mov_imm32(Register::Edi, stub.entry);
		restore.mov_imm32(Register::Ecx, PATCH_LEN as u32);
		restore.cld();
		restore.rep_movsb();
		restore.popfd();
		restore.popad();
		restore.jump_through_ret(stub.entry);
		assert_eq!(code.len(), CODE_LEN);
		let restore_at = code.windows(restore.bytes.len()).position(|bytes| bytes == restore.bytes).unwrap();
		assert!(code[restore_at + restore.bytes.len()..].iter().all(|&byte| byte == 0xCC));
		let jumps: Vec<usize> = (0..code.len() - 1)
			.filter(|&at| code[at..].starts_with(&[0x85, 0xC0, 0x74]))
			.map(|at| at + 4 + code[at + 3] as usize)
			.collect();
		assert_eq!(jumps, [restore_at, restore_at]);
	}
}
