pub mod disassemble_env;

use std::{cell::RefCell, rc::Rc};

use auxtools::{internals::raw_types::procs::ExecutionContext, *};

pub trait InstructionHook {
	fn handle_instruction(&self, byond: Byond, ctx: *mut ExecutionContext);
}

type Hooks = Rc<[Rc<dyn InstructionHook>]>;

static INSTRUCTION_HOOKS: ByondCell<RefCell<Option<Hooks>>> = ByondCell::new(|| RefCell::new(None));

fn current(byond: Byond) -> Option<Hooks> {
	INSTRUCTION_HOOKS.get(byond).ok()?.try_borrow().ok()?.clone()
}

fn replace(byond: Byond, hooks: Option<Hooks>) {
	let Ok(slot) = INSTRUCTION_HOOKS.get(byond) else {
		return;
	};
	let replaced = slot.try_borrow_mut().map(|mut slot| std::mem::replace(&mut *slot, hooks));
	drop(replaced);
}

pub fn add_hook(byond: Byond, hook: Rc<dyn InstructionHook>) {
	let mut hooks: Vec<Rc<dyn InstructionHook>> = current(byond).map(|hooks| hooks.to_vec()).unwrap_or_default();
	hooks.push(hook);
	replace(byond, Some(hooks.into()));
}

pub fn hook_count(byond: Byond) -> usize {
	current(byond).map_or(0, |hooks| hooks.len())
}

#[init(library)]
fn instruction_hooking_init(byond: Byond) -> Result<(), String> {
	auxtools::internals::instruction_hook::set_handler(byond, handle_instruction)
}

#[shutdown(world)]
fn instruction_hooking_shutdown(byond: Byond) {
	replace(byond, None);
}

fn handle_instruction(byond: Byond, ctx: *mut ExecutionContext) {
	let Some(hooks) = current(byond) else {
		return;
	};
	for hook in hooks.iter() {
		hook.handle_instruction(byond, ctx);
	}
}
