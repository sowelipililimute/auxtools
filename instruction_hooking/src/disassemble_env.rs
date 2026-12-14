use auxtools::{
	internals::{
		procs,
		raw_types::{
			strings::{variable_name, VariableId},
			values::{ValueData, ValueTag}
		}
	},
	*
};

pub struct DisassembleEnv {
	pub byond: Byond
}

impl dmasm_bytecode::disassembler::DisassembleEnv for DisassembleEnv {
	fn get_string_data(&mut self, index: u32) -> Option<Vec<u8>> {
		unsafe { Some(StringRef::from_id(StringId::new(index)).to_bytes()) }
	}

	fn get_variable_name(&mut self, index: u32) -> Option<Vec<u8>> {
		variable_name(self.byond, VariableId(index)).map(|name| name.to_bytes())
	}

	fn get_proc_name(&mut self, index: u32) -> Option<String> {
		procs::from_id(self.byond, ProcId::new(index)).map(|x| x.path().to_owned())
	}

	fn value_to_string_data(&mut self, tag: u32, data: u32) -> Option<Vec<u8>> {
		unsafe {
			let value = Value::new(ValueTag(tag as u8), ValueData { id: data });
			match value.to_dmstring() {
				Ok(s) => Some(s.to_bytes()),
				_ => None
			}
		}
	}

	fn has_caller_and_callee(&self) -> bool {
		dmasm_bytecode::has_caller_and_callee(auxtools::internals::version::get().1)
	}
}
