use std::{
	cell::Cell,
	collections::{BTreeMap, HashMap},
	sync::{
		atomic::{AtomicBool, Ordering},
		Mutex, OnceLock
	}
};

use auxtools::{byond_string, internals::procs::ProcInternals, Byond, ByondCell, DMResult, HookCall, Proc, ProcHook, ProcId, Starting, WorldLoad};
use auxtools_protocol::{HotReloadRequest, DEBUG_VAR, HELPER_FILE, WAIT_FOR_DEBUGGER};
use dmasm::reload::{NewProc, ProcKey, Snapshot};

use crate::{connection, hot_reload, server::Server, waker};

const HELPER_PROCS: &str = r#"
/proc/auxtools_expr_stub()
	CRASH("auxtools_expr_stub is reserved for debugger expression evaluation")

/proc/auxtools_stack_trace(msg)
	CRASH(msg)

/proc/auxtools_keepalive()
	set waitfor = FALSE
	var/list/inbox = auxtools_spawn_inbox()
	while(TRUE)
		if(inbox && inbox.len)
			inbox.len = 0
			var/list/next = auxtools_spawn_next()
			while(next)
				auxtools_spawned(next[1], next[2])
				next = auxtools_spawn_next()
		sleep(world.tick_lag)

/proc/auxtools_spawn_inbox()
	return null

/proc/auxtools_spawn_next()
	return null

/proc/auxtools_spawn_stub()
	CRASH("auxtools_spawn_stub is reserved for running spawned debugger code")

/proc/auxtools_spawned(number, list/given)
	set waitfor = FALSE
	auxtools_spawn_done(number, auxtools_spawn_stub(arglist(given)))

/proc/auxtools_spawn_done(number, result)
	CRASH("the auxtools debug library is not loaded")

/proc/auxtools_kept()
	var/static/list/kept = list()
	return kept

/proc/auxtools_launched_world_del(failed)
	CRASH("the auxtools debug library is not loaded")

/proc/auxtools_launched_world_reboot()
	CRASH("the auxtools debug library is not loaded")

/proc/auxtools_launched_world_reboot_declined()
	CRASH("the auxtools debug library is not loaded")

/world/Reboot()
	auxtools_launched_world_reboot()
	try
		. = ..()
	catch(var/exception/e)
		auxtools_launched_world_reboot_declined()
		throw e
	auxtools_launched_world_reboot_declined()

/proc/auxtools_launched_world_new()
	CRASH("the auxtools debug library is not loaded")

/world/New()
	auxtools_launched_world_new()
	return ..()

/world/Del()
	try
		..()
	catch(var/exception/e)
		auxtools_launched_world_del(TRUE)
		throw e
	auxtools_launched_world_del()
"#;

const HELPER_OVERRIDES: [&str; 3] = ["/world/Del", "/world/Reboot", "/world/New"];

static REBOOTING: AtomicBool = AtomicBool::new(false);

static KEEPALIVE_OURS: AtomicBool = AtomicBool::new(false);

static SPAWNS_AVAILABLE: AtomicBool = AtomicBool::new(false);

pub fn can_spawn() -> Result<(), String> {
	if SPAWNS_AVAILABLE.load(Ordering::Relaxed) {
		return Ok(());
	}
	if !KEEPALIVE_OURS.load(Ordering::Relaxed) && crate::byond().proc("/proc/auxtools_keepalive").is_some() {
		return Err("cannot run spawned code: this world defines its own /proc/auxtools_keepalive".to_owned());
	}
	Err("cannot run spawned code: the auxtools spawn helper procs are missing or not hooked".to_owned())
}

pub fn runs_spawns(proc: &Proc) -> bool {
	KEEPALIVE_OURS.load(Ordering::Relaxed) && matches!(proc.path(), "/auxtools_keepalive" | "/auxtools_spawned")
}

static INSTALLED_HELPERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn is_installed_helper(id: ProcId) -> bool {
	INSTALLED_HELPERS.lock().unwrap().contains(&id.index())
}

pub fn is_helper(proc: &Proc) -> bool {
	proc.path().trim_start_matches("/proc").starts_with("/auxtools_")
}

static WORLD_LOAD: WorldLoad = WorldLoad {
	prepare,
	ready,
	failed: |_, error| failed(error)
};

pub fn launched() -> bool {
	std::env::var_os(DEBUG_VAR).is_some()
}

#[cfg(unix)]
#[auxtools::internals::ctor::ctor]
fn on_load() {
	if !launched() {
		return;
	}

	std::env::remove_var("LD_PRELOAD");
	attach();
}

#[cfg(windows)]
#[no_mangle]
pub extern "C" fn auxtools_debug_attach() {
	if launched() {
		if std::env::var(crate::socket_hold_windows::HOLD_VAR).is_ok_and(|value| value == "0") {
			eprintln!("auxtools: socket reuse workaround disabled by {}=0", crate::socket_hold_windows::HOLD_VAR);
		} else {
			match crate::socket_hold_windows::install() {
				Ok(_) => eprintln!(
					"auxtools: socket reuse workaround enabled. Set {}=0 to disable it.",
					crate::socket_hold_windows::HOLD_VAR
				),
				Err(e) => eprintln!("auxtools: socket reuse workaround failed: {}", e)
			}
		}
		attach();
	}
}

static COMMAND_LINE: OnceLock<(Vec<String>, String)> = OnceLock::new();

pub fn command_line() -> (Vec<String>, String) {
	COMMAND_LINE.get().cloned().unwrap_or_else(read_command_line)
}

fn read_command_line() -> (Vec<String>, String) {
	let cwd = std::env::current_dir().map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default();
	(std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect(), cwd)
}

fn attach() {
	let attached = crate::guard(|| {
		let _ = COMMAND_LINE.set(read_command_line());
		auxtools::init_on_world_load(&WORLD_LOAD)
	});
	if let Err(e) = attached.and_then(|initialised| initialised) {
		let _ = crate::guard(|| failed(&e));
	}
}

fn prepare(_: Byond) -> Result<(), String> {
	crate::guard(add_helper_procs)?
}

fn add_helper_procs() -> Result<(), String> {
	INSTALLED_HELPERS.lock().unwrap().clear();
	crate::world_resources::loading();
	let request = helper_procs()?;
	KEEPALIVE_OURS.store(
		request
			.plan
			.new_procs
			.iter()
			.any(|proc| proc.type_path.is_empty() && proc.name == "auxtools_keepalive"),
		Ordering::Relaxed
	);
	if request.is_empty() {
		return Ok(());
	}

	let mut warnings = vec![];
	let appended = hot_reload::prepare(&request, &[], true, &mut warnings, &mut vec![])
		.and_then(hot_reload::append)
		.map_err(|errors| errors.join("; "))?;
	let mut failures = vec![];
	hot_reload::apply(appended, &mut HashMap::<_, BTreeMap<(), ()>>::new(), &mut warnings, &mut failures);
	{
		let mut installed = INSTALLED_HELPERS.lock().unwrap();
		for new_proc in &request.plan.new_procs {
			if let Some(proc) = crate::byond().proc_override(&new_proc.code.proc.path, new_proc.code.proc.override_id) {
				installed.push(proc.id().index());
			}
		}
	}
	for warning in warnings {
		eprintln!("auxtools: {}", warning);
	}
	for failure in failures {
		eprintln!("auxtools: could not add some debugger helper procs: {}", failure);
	}
	Ok(())
}

fn helper_procs() -> Result<HotReloadRequest, String> {
	let ctx = dreammaker::Context::default();
	crate::world_byond().read_as(&ctx);
	let pp = dreammaker::Preprocessor::from_buffer(&ctx, HELPER_FILE.into(), HELPER_PROCS);
	let mut parser = dreammaker::Parser::new(&ctx, pp);
	parser.enable_procs();
	let tree = parser.parse_object_tree();
	let mut snapshot = Snapshot::from_tree(ctx, tree);
	snapshot.set_byond(crate::world_byond());

	let mut request = HotReloadRequest::default();
	let keys: Vec<ProcKey> = snapshot.procs().cloned().collect();
	for key in keys {
		let (type_path, name) = key.path.rsplit_once('/').ok_or_else(|| format!("{} has no name", key.path))?;
		let (type_path, name) = (type_path.to_owned(), name.to_owned());

		let declared = type_path.is_empty();
		if declared && crate::byond().proc(&key.path).is_some() {
			continue;
		}

		let mut code = snapshot.compile_reload(&key).map_err(|e| format!("{}: {}", key.path, e))?;
		code.proc.override_id = if declared { 0 } else { definition_count(&key.path) };
		request.plan.new_procs.push(NewProc {
			type_path,
			name,
			declared,
			verb: false,
			code
		});
	}
	Ok(request)
}

fn definition_count(path: &str) -> u32 {
	(0..).take_while(|&id| crate::byond().proc_override(path, id).is_some()).count() as u32
}

struct StartingCall {
	proc: Cell<Option<ProcId>>,
	runs_new_code: Cell<bool>
}

static STARTING: ByondCell<StartingCall> = ByondCell::new(|| StartingCall {
	proc: Cell::new(None),
	runs_new_code: Cell::new(false)
});

pub fn starting_call(byond: Byond) -> Option<ProcId> {
	STARTING.get(byond).ok()?.proc.get()
}

pub fn start_runs_new_code(byond: Byond, proc: ProcId) {
	let Ok(starting) = STARTING.get(byond) else {
		return;
	};
	if starting.proc.get() == Some(proc) {
		starting.runs_new_code.set(true);
	}
}

fn ready(byond: Byond, starting: &Starting) {
	let Ok(call) = STARTING.get(byond) else {
		return;
	};
	call.proc.set(Some(starting.proc_id()));
	call.runs_new_code.set(false);
	if let Err(e) = crate::guard(|| start(byond)) {
		failed(&e);
	}
	call.proc.set(None);
	if call.runs_new_code.replace(false) {
		starting.run_new_code();
	}
}

fn start(byond: Byond) {
	if let Some(proc) = byond.proc("/proc/auxtools_launched_world_del") {
		let _ = proc.hook(world_del);
	}
	if let Some(proc) = byond.proc("/proc/auxtools_launched_world_reboot") {
		let _ = proc.hook(world_reboot);
	}
	if let Some(proc) = byond.proc("/proc/auxtools_launched_world_reboot_declined") {
		let _ = proc.hook(world_reboot_declined);
	}
	if !byond
		.proc("/proc/auxtools_launched_world_new")
		.is_some_and(|proc| proc.hook(world_new).is_ok())
	{
		crate::world_resources::loaded();
	}
	REBOOTING.store(false, Ordering::Relaxed);
	let hooked = |path: &str, hook: ProcHook| byond.proc(path).is_some_and(|proc| proc.hook(hook).is_ok());
	let spawns = KEEPALIVE_OURS.load(Ordering::Relaxed)
		& hooked("/proc/auxtools_spawn_inbox", spawn_inbox)
		& hooked("/proc/auxtools_spawn_next", spawn_next)
		& hooked("/proc/auxtools_spawn_done", spawn_done)
		&& ["/proc/auxtools_spawn_stub", "/proc/auxtools_spawned"]
			.into_iter()
			.all(|path| byond.proc(path).is_some());
	SPAWNS_AVAILABLE.store(spawns, Ordering::Relaxed);
	for path in HELPER_OVERRIDES {
		if let Some(proc) = definition_count(path).checked_sub(1).and_then(|last| byond.proc_override(path, last)) {
			proc.set_apart();
			hot_reload::pin_world_proc(proc.id().index());
		}
	}

	if let Ok(port) = byond.world().get_number(byond_string!("port")) {
		waker::set_port(port as u16);
	}
	crate::journal::world_loaded();
	let mut server = match Server::listen() {
		Ok(server) => server,
		Err(e) => {
			eprintln!("auxtools: could not listen for debuggers at {}: {}", connection::world_name(), e);
			return;
		}
	};
	if std::env::var(DEBUG_VAR).is_ok_and(|value| value == WAIT_FOR_DEBUGGER) {
		let world = crate::WorldWatch::start();
		let _ = crate::guard_server(&mut server, Server::process_until_configured);
		if world.ended() {
			Server::stop_accepting();
			Box::new(server).abandon();
			return;
		}
	}
	crate::install_server(byond, server);

	if let Some(proc) = byond.proc("/proc/auxtools_keepalive") {
		let _ = proc.call(());
	}
}

fn world_new(byond: Byond, _: &HookCall) -> DMResult {
	crate::world_resources::loaded();
	crate::on_server(Server::world_data_loaded);
	Ok(byond.null())
}

fn world_del(byond: Byond, call: &HookCall) -> DMResult {
	let args = call.args();
	let failed = args.first().is_some_and(|failed| failed.as_number().is_ok_and(|failed| failed != 0.0));
	if REBOOTING.swap(false, Ordering::Relaxed) {
		crate::on_server(Server::world_may_end);
		let ours = byond.proc_override("/world/Del", auxtools::internals::procs::APART);
		byond.shut_down_until_next_world_load(ours.as_ref());
	} else if !failed {
		crate::on_server(Server::world_shutting_down);
		byond.shut_down_with_world();
	} else {
		crate::on_server(|server| {
			server.world_carries_on();
			server.world_may_end();
		});
	}
	Ok(byond.null())
}

fn world_reboot(byond: Byond, _: &HookCall) -> DMResult {
	REBOOTING.store(true, Ordering::Relaxed);
	Ok(byond.null())
}

fn world_reboot_declined(byond: Byond, _: &HookCall) -> DMResult {
	REBOOTING.store(false, Ordering::Relaxed);
	crate::on_server(Server::world_carries_on);
	Ok(byond.null())
}

fn spawn_inbox(byond: Byond, _: &HookCall) -> DMResult {
	Ok(crate::on_server(Server::spawn_inbox).unwrap_or(byond.null()))
}

fn spawn_next(byond: Byond, _: &HookCall) -> DMResult {
	crate::on_server(Server::next_spawn).unwrap_or(Ok(byond.null()))
}

fn spawn_done(byond: Byond, call: &HookCall) -> DMResult {
	let args = call.args();
	let number = args.first().and_then(|number| number.to_string_lossy().ok()?.parse::<u64>().ok());
	if let Some(number) = number {
		crate::on_server(|server| server.spawn_done(number, args.get(1).unwrap_or(&byond.null())));
	}
	Ok(byond.null())
}

fn failed(error: &str) {
	eprintln!("auxtools: could not start the debugger: {}", error);
	Server::refuse(error.to_owned());
}
