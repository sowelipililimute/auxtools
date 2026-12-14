use std::{
	ffi::c_void,
	sync::{
		atomic::{AtomicBool, AtomicUsize, Ordering},
		Mutex, OnceLock
	}
};

use byond_scan::Module;
use retour::RawDetour;

use crate::raw_types;

extern "C" {
	static mut execute_instruction_original: *const c_void;

	fn execute_instruction_hook();

	#[cfg(unix)]
	fn execute_instruction_hook_edi();
}

type Handler = fn(crate::Byond, *mut raw_types::procs::ExecutionContext);

static mut HANDLER: Option<Handler> = None;
static mut TIMED: bool = false;
static mut ENTERED: u64 = 0;
static mut LEFT: u64 = 0;
static mut CALLS_BYPASS_DETOUR: bool = false;
static mut DETOURED: bool = false;

/// Installs `handler` to run on BYOND's thread before the interpreter executes
/// an instruction.
///
/// Each library has a single handler, and calling `set_handler` again replaces
/// the previous one. The first call patches BYOND's interpreter (on Linux
/// before build 1664, library initialization already does this). Once
/// installed, the handler is never removed and remains active across shutdowns
/// and subsequent worlds.
///
/// Every opcode reaches `handler` until [`hear_only`] narrows the set. The
/// handler may redirect the frame to different bytecode or another offset, and
/// BYOND executes the instruction found there.
///
/// The handler runs without [`crate::catch_panic`]. A panic that unwinds out of
/// `handler` aborts the world process.
///
/// # Errors
///
/// Returns an error if BYOND's `execute_instruction` function cannot be found
/// or hooked on the running build.
pub fn set_handler(_: crate::Byond, handler: Handler) -> Result<(), String> {
	detour()?;
	unsafe {
		HANDLER = Some(handler);
	}
	Ok(())
}

const MOST_OPCODES: usize = 0x200;

#[repr(C)]
struct FrameStart {
	proc_instance: *mut c_void,
	parent: *mut c_void,
	filename: u32,
	line: u32,
	bytecode: *mut u32,
	offset: u16
}

struct Table {
	entries: *const AtomicUsize,
	count: usize,
	handler_stub: usize,
	first_stub: Option<usize>
}

unsafe impl Send for Table {}
unsafe impl Sync for Table {}

static TABLE: OnceLock<Table> = OnceLock::new();
static LISTENING: Mutex<()> = Mutex::new(());
static ALL: AtomicBool = AtomicBool::new(true);

static mut ORIGINAL_TABLE: [usize; MOST_OPCODES] = [0; MOST_OPCODES];
static mut DISPATCH_START: usize = 0;
static mut UNKNOWN_ORIGINAL: usize = 0;
static mut UNKNOWN_NEXT: usize = 0;
static mut PASS: u8 = 0;
static mut PASS_UNKNOWN: bool = false;

/// Routes every opcode to the instruction handler, undoing [`hear_only`].
///
/// Safe to call from any thread, for example to wake the handler at the next
/// instruction when another thread has queued work for it. Has no effect if
/// every opcode is already routed to the handler or if the opcode jump table
/// was not patched.
pub fn hear_all() {
	let Some(table) = TABLE.get() else {
		return;
	};
	if ALL.load(Ordering::SeqCst) {
		return;
	}
	let _writing = LISTENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	if ALL.load(Ordering::SeqCst) {
		return;
	}
	for opcode in 0..table.count {
		unsafe { (*table.entries.add(opcode)).store(table.handler_stub, Ordering::SeqCst) };
	}
	ALL.store(true, Ordering::SeqCst);
}

/// Returns whether every opcode is routed to the instruction handler.
///
/// Returns `true` initially, after [`hear_all`], and whenever the opcode jump
/// table was not patched (where [`hear_only`] has no effect). Returns `false`
/// while [`hear_only`] restricts the handler.
///
/// Safe to call from any thread.
pub fn hears_all() -> bool {
	ALL.load(Ordering::SeqCst)
}

/// Restricts the instruction handler to instructions whose opcode is in
/// `opcodes`, letting all other opcodes run at native BYOND speed.
///
/// An empty slice is allowed. Proc hooks continue to work on builds where they
/// rely on the instruction hook. Returns `false` without changing anything if
/// the opcode jump table was not patched, in which case every instruction still
/// reaches the handler.
///
/// Call on BYOND's thread, then re-check any pending cross-thread work in case
/// another thread called [`hear_all`] concurrently.
pub fn hear_only(opcodes: &[u32]) -> bool {
	let Some(table) = TABLE.get() else {
		return false;
	};
	let _writing = LISTENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
	ALL.store(false, Ordering::SeqCst);
	let originals = unsafe { &*std::ptr::addr_of!(ORIGINAL_TABLE) };
	for (opcode, original) in originals.iter().enumerate().take(table.count) {
		let entry = if opcodes.contains(&(opcode as u32)) {
			table.handler_stub
		} else if let Some(first_stub) = table.first_stub {
			first_stub
		} else {
			*original
		};
		unsafe { (*table.entries.add(opcode)).store(entry, Ordering::SeqCst) };
	}
	true
}

unsafe fn about_to_run(ctx: *mut raw_types::procs::ExecutionContext) -> (*mut u32, u16, usize) {
	unsafe {
		let frame = ctx as *const FrameStart;
		let (bytecode, offset) = ((*frame).bytecode, (*frame).offset);
		(bytecode, offset, *bytecode.add(offset as usize) as usize)
	}
}

unsafe fn opcode_at(ctx: *mut raw_types::procs::ExecutionContext) -> usize {
	unsafe { about_to_run(ctx).2 }
}

unsafe fn pass_next(table: &Table, ctx: *mut raw_types::procs::ExecutionContext) {
	unsafe {
		let opcode = opcode_at(ctx);
		if opcode >= table.count {
			PASS_UNKNOWN = true;
		} else {
			let entry = (*table.entries.add(opcode)).load(Ordering::SeqCst);
			if entry == table.handler_stub || (table.first_stub == Some(entry) && about_to_run(ctx).1 == 0) {
				PASS = 1;
			}
		}
	}
}

extern "C" fn instruction_dispatched(ctx: *mut raw_types::procs::ExecutionContext) -> u32 {
	unsafe {
		let before = about_to_run(ctx);
		handle_instruction(ctx);
		if about_to_run(ctx) == before {
			return 0;
		}
		if let Some(table) = TABLE.get() {
			pass_next(table, ctx);
		}
		1
	}
}

#[cfg(unix)]
extern "C" fn instruction_first(ctx: *mut raw_types::procs::ExecutionContext) -> u32 {
	unsafe {
		let before = about_to_run(ctx);
		crate::hooks::proc_starting(ctx);
		if about_to_run(ctx) == before {
			return 0;
		}
		if let Some(table) = TABLE.get() {
			pass_next(table, ctx);
		}
		1
	}
}

extern "C" fn instruction_unknown(ctx: *mut raw_types::procs::ExecutionContext) {
	unsafe {
		let Some(table) = TABLE.get() else {
			UNKNOWN_NEXT = UNKNOWN_ORIGINAL;
			return;
		};
		if std::mem::take(&mut PASS_UNKNOWN) || opcode_at(ctx) < table.count {
			UNKNOWN_NEXT = UNKNOWN_ORIGINAL;
			return;
		}
		handle_instruction(ctx);
		pass_next(table, ctx);
		UNKNOWN_NEXT = DISPATCH_START;
	}
}

macro_rules! table_stub {
	($name:ident, $opcode:literal, $frame:literal) => {
		table_stub!($name, $opcode, $frame, instruction_dispatched, "",);
	};
	($name:ident, $opcode:literal, $frame:literal, first $called:ident) => {
		table_stub!(
			$name,
			$opcode,
			$frame,
			$called,
			concat!("cmp word ptr [", $frame, " + {frame_offset}], 0\njne 3f"),
			frame_offset = const std::mem::offset_of!(FrameStart, offset)
		);
	};
	($name:ident, $opcode:literal, $frame:literal, $called:ident, $only:expr, $($operands:tt)*) => {
		#[unsafe(naked)]
		unsafe extern "C" fn $name() {
			core::arch::naked_asm!(
				$only,
				"cmp byte ptr [{pass}], 0",
				"jne 2f",
				"push eax",
				"push ecx",
				"push edx",
				concat!("push ", $frame),
				"call {dispatched}",
				"add esp, 4",
				"pop edx",
				"pop ecx",
				"test eax, eax",
				"pop eax",
				"jz 3f",
				"jmp dword ptr [{start}]",
				"2:",
				"mov byte ptr [{pass}], 0",
				"3:",
				concat!("jmp dword ptr [{original} + ", $opcode, "*4]"),
				pass = sym PASS,
				dispatched = sym $called,
				start = sym DISPATCH_START,
				original = sym ORIGINAL_TABLE,
				$($operands)*
			)
		}
	};
}

macro_rules! unknown_stub {
	($name:ident, $frame:literal) => {
		#[unsafe(naked)]
		unsafe extern "C" fn $name() {
			core::arch::naked_asm!(
				"push eax",
				"push ecx",
				"push edx",
				concat!("push ", $frame),
				"call {unknown}",
				"add esp, 4",
				"pop edx",
				"pop ecx",
				"pop eax",
				"jmp dword ptr [{next}]",
				unknown = sym instruction_unknown,
				next = sym UNKNOWN_NEXT
			)
		}
	};
}

#[cfg(unix)]
table_stub!(table_stub_ebx_esi, "ebx", "esi");
#[cfg(unix)]
table_stub!(first_stub_ebx_esi, "ebx", "esi", first instruction_first);
#[cfg(unix)]
unknown_stub!(unknown_stub_esi, "esi");
#[cfg(unix)]
table_stub!(table_stub_ecx_edi, "ecx", "edi");
#[cfg(unix)]
table_stub!(first_stub_ecx_edi, "ecx", "edi", first instruction_first);
#[cfg(windows)]
table_stub!(table_stub_edx_edi, "edx", "edi");
unknown_stub!(unknown_stub_edi, "edi");

#[cfg(unix)]
unsafe fn writable(start: usize, length: usize) -> bool {
	extern "C" {
		fn mprotect(address: *mut c_void, length: usize, protection: i32) -> i32;
	}
	const PAGE: usize = 4096;
	const READ_WRITE: i32 = 3;
	const EXECUTE: i32 = 4;
	let from = start & !(PAGE - 1);
	let to = (start + length + PAGE - 1) & !(PAGE - 1);
	let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
		return false;
	};
	let (mut mapped, mut executable) = (false, false);
	for line in maps.lines() {
		let mut fields = line.split_ascii_whitespace();
		let (Some(range), Some(access)) = (fields.next(), fields.next()) else {
			continue;
		};
		let Some((low, high)) = range.split_once('-') else {
			continue;
		};
		let (Ok(low), Ok(high)) = (usize::from_str_radix(low, 16), usize::from_str_radix(high, 16)) else {
			continue;
		};
		if low < to && from < high {
			mapped = true;
			executable |= access.contains('x');
		}
	}
	if !mapped {
		return false;
	}
	let protection = if executable { READ_WRITE | EXECUTE } else { READ_WRITE };
	unsafe { mprotect(from as *mut c_void, to - from, protection) == 0 }
}

#[cfg(windows)]
unsafe fn writable(start: usize, length: usize) -> bool {
	extern "system" {
		fn VirtualProtect(address: *mut c_void, size: usize, protection: u32, old: *mut u32) -> i32;
	}
	const PAGE_READONLY: u32 = 0x02;
	const PAGE_READWRITE: u32 = 0x04;
	const PAGE_WRITECOPY: u32 = 0x08;
	const PAGE_EXECUTE_READWRITE: u32 = 0x40;
	unsafe {
		let mut old = 0;
		if VirtualProtect(start as *mut c_void, length, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
			return false;
		}
		if matches!(old, PAGE_READONLY | PAGE_READWRITE | PAGE_WRITECOPY) {
			let mut ignored = 0;
			return VirtualProtect(start as *mut c_void, length, PAGE_READWRITE, &mut ignored) != 0;
		}
		true
	}
}

const CMP_IMM32: u8 = 0x81;
const CMP_IMM32_LENGTH: usize = 6;
const JA_REL32: [u8; 2] = [0x0F, 0x87];
const JA_REL32_LENGTH: usize = 6;
const JA_REL8: u8 = 0x77;
const JA_REL8_LENGTH: usize = 2;
const JMP_INDEXED: [u8; 2] = [0xFF, 0x24];
const JMP_INDEXED_LENGTH: usize = 3;
const FRAME_OFFSET_DISPLACEMENT: usize = 3;
const FRAME_BYTECODE_DISPLACEMENT: usize = 6;

#[derive(Clone, Copy)]
enum OpcodeRegister {
	#[cfg(unix)]
	Ebx,
	#[cfg(unix)]
	Ecx,
	#[cfg(windows)]
	Edx
}

impl OpcodeRegister {
	const ALL: &[Self] = &[
		#[cfg(unix)]
		Self::Ebx,
		#[cfg(unix)]
		Self::Ecx,
		#[cfg(windows)]
		Self::Edx
	];

	const fn cmp_modrm(self) -> u8 {
		match self {
			#[cfg(unix)]
			Self::Ebx => 0xFB,
			#[cfg(unix)]
			Self::Ecx => 0xF9,
			#[cfg(windows)]
			Self::Edx => 0xFA
		}
	}

	const fn scaled_index_sib(self) -> u8 {
		match self {
			#[cfg(unix)]
			Self::Ebx => 0x9D,
			#[cfg(unix)]
			Self::Ecx => 0x8D,
			#[cfg(windows)]
			Self::Edx => 0x95
		}
	}

	fn stubs(self) -> Stubs {
		match self {
			#[cfg(unix)]
			Self::Ebx => Stubs {
				table: table_stub_ebx_esi as *const () as usize,
				first: Some(first_stub_ebx_esi as *const () as usize),
				unknown: unknown_stub_esi as *const () as usize
			},
			#[cfg(unix)]
			Self::Ecx => Stubs {
				table: table_stub_ecx_edi as *const () as usize,
				first: Some(first_stub_ecx_edi as *const () as usize),
				unknown: unknown_stub_edi as *const () as usize
			},
			#[cfg(windows)]
			Self::Edx => Stubs {
				table: table_stub_edx_edi as *const () as usize,
				first: None,
				unknown: unknown_stub_edi as *const () as usize
			}
		}
	}
}

struct Stubs {
	table: usize,
	first: Option<usize>,
	unknown: usize
}

fn auxtools_stubs() -> Vec<usize> {
	OpcodeRegister::ALL
		.iter()
		.flat_map(|register| {
			let stubs = register.stubs();
			[Some(stubs.table), stubs.first, Some(stubs.unknown)]
		})
		.flatten()
		.collect()
}

struct FoundTable {
	entries: usize,
	count: usize,
	unknown: usize,
	stubs: Stubs
}

unsafe fn take_table(execute_instruction: usize) -> Result<(), &'static str> {
	unsafe {
		let code = std::slice::from_raw_parts(execute_instruction as *const u8, 96);
		let word = |at: usize| u32::from_le_bytes([code[at], code[at + 1], code[at + 2], code[at + 3]]) as usize;
		if code[FRAME_OFFSET_DISPLACEMENT] as usize != std::mem::offset_of!(FrameStart, offset)
			|| code[FRAME_BYTECODE_DISPLACEMENT] as usize != std::mem::offset_of!(FrameStart, bytecode)
		{
			return Err("frame layout differs from the stubs'");
		}
		let mut found = None;
		for at in 0..code.len() - 20 {
			let Some(&register) = OpcodeRegister::ALL
				.iter()
				.find(|register| code[at] == CMP_IMM32 && code[at + 1] == register.cmp_modrm())
			else {
				continue;
			};
			let count = word(at + 2) + 1;
			let ja = at + CMP_IMM32_LENGTH;
			let (unknown, jump) = if code[ja..ja + 2] == JA_REL32 {
				let next = ja + JA_REL32_LENGTH;
				((execute_instruction + next).wrapping_add(word(ja + 2)), next)
			} else if code[ja] == JA_REL8 {
				let next = ja + JA_REL8_LENGTH;
				((execute_instruction + next).wrapping_add(code[ja + 1] as i8 as usize), next)
			} else {
				continue;
			};
			if code[jump..jump + 2] != JMP_INDEXED || code[jump + 2] != register.scaled_index_sib() {
				continue;
			}
			found = Some(FoundTable {
				entries: word(jump + JMP_INDEXED_LENGTH),
				count,
				unknown,
				stubs: register.stubs()
			});
			break;
		}
		let FoundTable {
			entries,
			count,
			unknown,
			stubs
		} = found.ok_or("opcode jump table not found")?;
		if count > MOST_OPCODES {
			return Err("more opcodes than expected");
		}
		let entries = entries as *const AtomicUsize;
		let byond = Module::current().map_err(|_| "cannot locate BYOND's code")?;
		let own_stubs = auxtools_stubs();
		let originals = &mut *std::ptr::addr_of_mut!(ORIGINAL_TABLE);
		for (opcode, original) in originals.iter_mut().enumerate().take(count) {
			let entry = (*entries.add(opcode)).load(Ordering::Relaxed);
			if own_stubs.contains(&entry) {
				return Err("jump table already leads to auxtools' stubs");
			}
			if !byond.is_executable(entry) {
				return Err("jump-table entry is outside BYOND's code");
			}
			*original = entry;
		}
		if !writable(entries as usize, count * std::mem::size_of::<usize>()) {
			return Err("cannot make jump table writable");
		}

		let hook = RawDetour::new(unknown as *const (), stubs.unknown as *const ()).map_err(|_| "cannot create unknown-opcode detour")?;
		DISPATCH_START = execute_instruction;
		UNKNOWN_ORIGINAL = hook.trampoline() as *const () as usize;
		UNKNOWN_NEXT = UNKNOWN_ORIGINAL;
		hook.enable().map_err(|_| "cannot enable unknown-opcode detour")?;
		std::mem::forget(hook);

		let table = TABLE.get_or_init(|| Table {
			entries,
			count,
			handler_stub: stubs.table,
			first_stub: if CALLS_BYPASS_DETOUR { stubs.first } else { None }
		});
		let _writing = LISTENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
		ALL.store(true, Ordering::SeqCst);
		for opcode in 0..count {
			(*table.entries.add(opcode)).store(table.handler_stub, Ordering::SeqCst);
		}
		Ok(())
	}
}

/// Enables or disables CPU time-stamp counter sampling around instruction
/// handler calls.
///
/// Disabled by default. When enabled, the library reads the CPU's time-stamp
/// counter before and after each handler invocation so [`ticks_since_last`] can
/// report the interval spent inside BYOND.
pub fn time_instructions(_: crate::Byond, timed: bool) {
	unsafe {
		TIMED = timed;
	}
}

pub fn timestamp() -> u64 {
	unsafe { core::arch::x86::_rdtsc() }
}

/// Returns the number of CPU time-stamp-counter ticks elapsed between the end
/// of the previous handler call and the start of the current one.
///
/// Measures the approximate work BYOND spent on the previous instruction in the
/// same tick units as `timestamp()`, not wall-clock time. Meaningful only
/// inside the instruction handler while [`time_instructions`] is enabled.
///
/// Returns `None` if nested DM execution inside the handler overwrote the
/// recorded timestamps.
pub fn ticks_since_last(_: crate::Byond) -> Option<u64> {
	unsafe { ENTERED.checked_sub(LEFT) }
}

pub(crate) fn init() -> Result<(), String> {
	unsafe {
		CALLS_BYPASS_DETOUR = crate::hooks::calls_bypass_detour();
		if CALLS_BYPASS_DETOUR {
			detour()?;
		}
	}
	Ok(())
}

fn detour() -> Result<(), String> {
	unsafe {
		if DETOURED {
			return Ok(());
		}
	}
	let execute_instruction = crate::registry::find!("execute_instruction")?;

	if unsafe { take_table(execute_instruction) }.is_ok() {
		unsafe {
			DETOURED = true;
		}
		return Ok(());
	}

	#[cfg(windows)]
	let versioned_hook = execute_instruction_hook as *const ();
	#[cfg(unix)]
	let versioned_hook = if crate::version::get().1 < crate::registry::builds::LINUX_FRAMELESS {
		execute_instruction_hook_edi as *const ()
	} else {
		execute_instruction_hook as *const ()
	};

	unsafe {
		let hook = RawDetour::new(execute_instruction as *const (), versioned_hook).map_err(|_| "could not detour execute_instruction")?;

		hook.enable().map_err(|_| "could not enable execute_instruction detour")?;

		execute_instruction_original = hook.trampoline() as *const () as *const c_void;

		std::mem::forget(hook);
		DETOURED = true;
	}
	Ok(())
}

#[no_mangle]
extern "C" fn handle_instruction(ctx: *mut raw_types::procs::ExecutionContext) -> *const raw_types::procs::ExecutionContext {
	unsafe {
		if TIMED {
			ENTERED = timestamp();
		}
		if let Some(byond) = crate::Byond::entered_by_byond() {
			if CALLS_BYPASS_DETOUR && (*(ctx as *const FrameStart)).offset == 0 {
				crate::hooks::proc_starting(ctx);
			}
			if let Some(handler) = HANDLER {
				handler(byond, ctx);
			}
		}
		if TIMED {
			LEFT = timestamp();
		}
	}

	ctx
}
