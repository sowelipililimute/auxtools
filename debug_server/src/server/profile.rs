use auxtools::{
	internals::{procs::ProcInternals, raw_types},
	*
};

use super::{Codes, Server};
use auxtools_protocol::*;

use crate::{profiler, unnamed};

impl Server {
	pub(super) fn profile(&mut self, request: ProfileRequest) -> Result<ProfileReply, String> {
		match request {
			ProfileRequest::Start { procs } => {
				let only: Vec<u32> = procs
					.iter()
					.map(|proc| Codes::proc_info(proc).map(|info| info.code.proc))
					.collect::<Result<_, _>>()?;
				if profiler::running(crate::byond()) {
					return Err("another profile is already running".to_owned());
				}
				profiler::start(crate::byond(), (!only.is_empty()).then_some(only));
				self.sessions.profiling = self.sessions.requester();
				Ok(ProfileReply::Started)
			}
			ProfileRequest::Stop => {
				self.own_profile()?;
				profiler::stop(crate::byond());
				self.profile_totals()
			}
			ProfileRequest::Totals => {
				self.own_profile()?;
				self.profile_totals()
			}
			ProfileRequest::Code { code } => {
				self.own_profile()?;
				let proc =
					crate::proc_by_id(raw_types::procs::ProcId::new(code.proc)).ok_or_else(|| format!("the world has no proc {:#x}", code.proc))?;
				let bytecode = match code.old {
					CURRENT_CODE => unsafe { proc.bytecode_mut_ptr() }.0 as usize,
					old => self.codes.old_code(proc.path(), old)?
				};
				if !profiler::exists(crate::byond()) {
					return Err(NO_PROFILE.to_owned());
				}
				profiler::instructions(crate::byond(), proc.id().index(), bytecode)
					.map(ProfileReply::Code)
					.ok_or_else(|| format!("{} was not profiled", proc.path()))
			}
		}
	}

	fn own_profile(&self) -> Result<(), String> {
		if profiler::exists(crate::byond()) && self.sessions.profiling != self.sessions.requester() {
			return Err("the profile belongs to another client".to_owned());
		}
		Ok(())
	}

	fn profile_totals(&self) -> Result<ProfileReply, String> {
		let totals = profiler::totals(crate::byond()).ok_or(NO_PROFILE)?;
		let codes = totals
			.codes
			.into_iter()
			.filter_map(|(proc, bytecode, total)| {
				let proc = crate::proc_by_id(raw_types::procs::ProcId::new(proc))?;
				let current = unsafe { proc.bytecode_mut_ptr() }.0 as usize;
				let old = if bytecode == current {
					CURRENT_CODE
				} else {
					self.codes.old_code_number(bytecode)
				};
				let (file, line) = start_of(bytecode, &proc);
				Some(ProfiledCode {
					proc: unnamed::proc_ref(&proc),
					code: CodeRef {
						proc: proc.id().index(),
						old
					},
					file,
					line,
					total
				})
			})
			.collect();
		Ok(ProfileReply::Totals(ProfileTotals {
			seconds: totals.seconds,
			running: totals.running,
			overhead_ns: totals.overhead,
			codes
		}))
	}
}

const NO_PROFILE: &str = "no profile has been started";

fn start_of(bytecode: usize, proc: &Proc) -> (Option<String>, Option<u32>) {
	let (dbg_file, dbg_line) = (dmasm::Opcode::DbgFile.word(), dmasm::Opcode::DbgLine.word());
	let (current, len) = unsafe { proc.bytecode_mut_ptr() };
	let hooked = if current as usize == bytecode && !current.is_null() {
		unsafe { std::slice::from_raw_parts(current, len as usize) }.to_vec()
	} else {
		auxtools::internals::bytecode::bytecode_at(crate::byond(), bytecode as *const u32).unwrap_or_default()
	};
	let words = crate::instruction_hooking::original_words(bytecode as *const u32, hooked);
	match words.as_slice() {
		[file_op, file, rest @ ..] if *file_op == dbg_file => {
			let name = unsafe { StringRef::from_id(raw_types::strings::StringId::new(*file)) };
			let line = match rest {
				[line_op, line, ..] if *line_op == dbg_line => Some(*line),
				_ => None
			};
			(Some(String::from_utf8_lossy(&name.to_bytes()).into_owned()), line)
		}
		_ => (None, None)
	}
}
