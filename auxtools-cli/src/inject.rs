use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};

use winapi::{
	ctypes::c_void,
	shared::{minwindef::FALSE, ntdef::NT_SUCCESS},
	um::{
		handleapi::{CloseHandle, INVALID_HANDLE_VALUE},
		libloaderapi::{GetModuleHandleA, GetProcAddress},
		memoryapi::{ReadProcessMemory, VirtualAllocEx, VirtualProtectEx, WriteProcessMemory},
		processthreadsapi::{FlushInstructionCache, OpenThread, ResumeThread},
		tlhelp32::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32},
		winnt::{HANDLE, IMAGE_DOS_HEADER, IMAGE_NT_HEADERS32, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, THREAD_SUSPEND_RESUME}
	}
};

use crate::entry_stub::{entry_patch, Stub, CODE_LEN, PATCH_LEN};

const ATTACH_EXPORT: &[u8] = b"auxtools_debug_attach\0";

const PROCESS_BASIC_INFORMATION_CLASS: u32 = 0;

fn last_error(what: &str) -> String {
	format!("{}: {}", what, std::io::Error::last_os_error())
}

fn read<T: Copy>(process: HANDLE, address: usize) -> Result<T, String> {
	let mut value = std::mem::MaybeUninit::<T>::uninit();
	let ok = unsafe {
		ReadProcessMemory(
			process,
			address as *const c_void,
			value.as_mut_ptr() as *mut c_void,
			size_of::<T>(),
			null_mut()
		)
	};
	if ok == FALSE {
		return Err(last_error("could not read target process memory"));
	}
	Ok(unsafe { value.assume_init() })
}

fn write(process: HANDLE, address: usize, bytes: &[u8]) -> Result<(), String> {
	let ok = unsafe { WriteProcessMemory(process, address as *mut c_void, bytes.as_ptr() as *const c_void, bytes.len(), null_mut()) };
	if ok == FALSE {
		return Err(last_error("could not write target process memory"));
	}
	Ok(())
}

#[repr(C)]
struct ProcessBasicInformation {
	exit_status: i32,
	peb_base_address: usize,
	affinity_mask: usize,
	base_priority: i32,
	unique_process_id: usize,
	inherited_from_unique_process_id: usize
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Peb32Start {
	flags: [u8; 4],
	mutant: u32,
	image_base_address: u32
}

type NtQueryInformationProcess = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

fn entry_point(process: HANDLE) -> Result<usize, String> {
	let query: NtQueryInformationProcess = unsafe {
		let function = GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr()), c"NtQueryInformationProcess".as_ptr());
		if function.is_null() {
			return Err(last_error("could not locate NtQueryInformationProcess in ntdll.dll"));
		}
		std::mem::transmute(function)
	};

	let mut info: ProcessBasicInformation = unsafe { std::mem::zeroed() };
	let status = unsafe {
		query(
			process,
			PROCESS_BASIC_INFORMATION_CLASS,
			&mut info as *mut _ as *mut c_void,
			size_of::<ProcessBasicInformation>() as u32,
			null_mut()
		)
	};
	if !NT_SUCCESS(status) {
		return Err(format!("could not find process PEB (NTSTATUS {:#x})", status));
	}

	let peb: Peb32Start = read(process, info.peb_base_address)?;
	let image_base = peb.image_base_address as usize;
	let dos: IMAGE_DOS_HEADER = read(process, image_base)?;
	let nt: IMAGE_NT_HEADERS32 = read(process, image_base + dos.e_lfanew as usize)?;
	Ok(image_base + nt.OptionalHeader.AddressOfEntryPoint as usize)
}

fn kernel32(name: &[u8]) -> Result<u32, String> {
	unsafe {
		let module = GetModuleHandleA(c"kernel32.dll".as_ptr());
		let function = GetProcAddress(module, name.as_ptr() as *const i8);
		if function.is_null() {
			return Err(last_error("could not resolve kernel32.dll export"));
		}
		Ok(function as usize as u32)
	}
}

pub fn attach_on_entry(process: HANDLE, library: &Path) -> Result<(), String> {
	let entry = entry_point(process)?;
	let original: [u8; PATCH_LEN] = read(process, entry)?;

	let load_library = kernel32(b"LoadLibraryW\0")?;
	let get_proc_address = kernel32(b"GetProcAddress\0")?;

	let path: Vec<u8> = OsStr::new(library).encode_wide().chain([0]).flat_map(u16::to_le_bytes).collect();

	let size = CODE_LEN + PATCH_LEN + path.len() + ATTACH_EXPORT.len();
	let stub = unsafe { VirtualAllocEx(process, null_mut(), size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as usize;
	if stub == 0 {
		return Err(last_error("could not allocate memory in target process"));
	}
	let saved = stub + CODE_LEN;
	let path_at = saved + PATCH_LEN;
	let name_at = path_at + path.len();

	let mut code = Stub {
		load_library,
		get_proc_address,
		library_path: path_at as u32,
		export_name: name_at as u32,
		saved_entry: saved as u32,
		entry: entry as u32
	}
	.code();
	code.extend(original);
	code.extend(&path);
	code.extend(ATTACH_EXPORT);
	write(process, stub, &code)?;

	let mut old = 0;
	if unsafe { VirtualProtectEx(process, entry as *mut c_void, PATCH_LEN, PAGE_EXECUTE_READWRITE, &mut old) } == FALSE {
		return Err(last_error("could not make target process entry point writable"));
	}
	write(process, entry, &entry_patch(stub as u32))?;

	unsafe {
		FlushInstructionCache(process, entry as *const c_void, PATCH_LEN);
		FlushInstructionCache(process, stub as *const c_void, size);
	}
	Ok(())
}

pub fn resume(pid: u32) -> Result<(), String> {
	unsafe {
		let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
		if snapshot == INVALID_HANDLE_VALUE {
			return Err(last_error("could not enumerate process threads"));
		}

		let mut entry: THREADENTRY32 = std::mem::zeroed();
		entry.dwSize = size_of::<THREADENTRY32>() as u32;
		let mut resumed = 0;
		let mut more = Thread32First(snapshot, &mut entry) != FALSE;
		while more {
			if entry.th32OwnerProcessID == pid {
				let thread = OpenThread(THREAD_SUSPEND_RESUME, FALSE, entry.th32ThreadID);
				if !thread.is_null() {
					if ResumeThread(thread) != u32::MAX {
						resumed += 1;
					}
					CloseHandle(thread);
				}
			}
			more = Thread32Next(snapshot, &mut entry) != FALSE;
		}
		CloseHandle(snapshot);

		if resumed == 0 {
			return Err(last_error("could not resume target process"));
		}
	}
	Ok(())
}
