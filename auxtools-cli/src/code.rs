use std::{
	cell::{Cell, RefCell},
	collections::{HashMap, HashSet},
	ffi::{OsStr, OsString},
	path::{Path, PathBuf},
	sync::{mpsc, Arc, OnceLock},
	time::{Duration, Instant, SystemTime}
};

use auxtools_cli::reload::{self, merge, refuse_hidden, refuse_other_maps, refuse_other_scripts};
use auxtools_protocol::{BuiltStatics, HotReloadRequest, HotReloadResource, Macro, ReloadedResource, ScriptRequest, SkinRequest, SourceGlobals};
use dmasm::{
	diagnostic::{Diagnostic, Id},
	reload::{diff, Changes, ParseOptions, Refusal, Snapshot, Until}
};

use crate::{adapter::Input, dap::Output, resources::Resources, script::Script, skin::Skin};

const LOOK_INTERVAL: Duration = Duration::from_millis(500);
const SETTLE: Duration = Duration::from_millis(200);
const INTERVAL_VAR: &str = "AUXTOOLS_WATCH_INTERVAL";
const LOOKING_SHARE: u32 = 5;
const STAMP_LAG: Duration = Duration::from_millis(50);
const MOST_ALONE: usize = 8;
const SCRIPT_EDITED: &str = "edits to .dms scripts cannot be reloaded";
const NEW_SKIN_IMAGE: &str = "not in the built skin";

fn interval(usual: Duration) -> Duration {
	static GIVEN: OnceLock<Option<Duration>> = OnceLock::new();
	let given = GIVEN.get_or_init(|| std::env::var(INTERVAL_VAR).ok()?.parse().ok().map(Duration::from_millis));
	given.map_or(usual, |given| given.min(usual))
}

pub struct Options {
	pub dme: PathBuf,
	pub dmb: PathBuf,
	pub defines: Vec<(String, Option<String>)>,
	pub hot_reload: bool
}

pub type Texts = HashMap<PathBuf, Option<Vec<String>>>;

#[derive(Default)]
struct Read<'a> {
	defines: Option<Vec<(String, Option<String>)>>,
	texts: Option<Texts>,
	source: Option<&'a Snapshot>,
	globals: SourceGlobals
}

pub enum Event {
	Changed(Option<Texts>),
	Failed(String),
	Ready,
	Watching,
	Reloading,
	Looked,
	Refusals(Vec<Refusal>),
	Outdated(Vec<String>),
	Reload {
		request: Box<HotReloadRequest>,
		summary: Summary,
		notes: Vec<Diagnostic>,
		world: u64,
		texts: Option<Texts>,
		macros: Option<Vec<Macro>>
	},
	NotReloaded {
		summary: String,
		errors: Vec<String>,
		refused: Vec<Refusal>,
		warnings: Vec<Diagnostic>,
		built: Vec<PathBuf>
	},
	NothingChanged {
		warnings: Vec<Diagnostic>,
		texts: Option<Texts>,
		macros: Option<Vec<Macro>>
	},
	Macros(Vec<Macro>),
	MacrosFailed,
	SourceGlobals(SourceGlobals),
	BuiltStatics(BuiltStatics),
	Skin {
		request: SkinRequest,
		file: PathBuf,
		images: Vec<String>,
		restored: bool,
		world: u64
	},
	Script {
		request: ScriptRequest,
		restored: bool,
		world: u64
	}
}

pub enum Command {
	Connected { byond: (u32, u32), world: u64 },
	Reloaded(bool),
	Resources(Vec<ReloadedResource>),
	Defines(Vec<(String, Option<String>)>)
}

pub fn start(mut options: Options, out: Arc<Output>, inputs: mpsc::Sender<Input>, worker: u64) -> mpsc::Sender<Command> {
	if let Ok(dme) = std::path::absolute(&options.dme) {
		options.dme = dme;
	}
	let (commands, receiver) = mpsc::channel();
	std::thread::Builder::new()
		.name("code".to_owned())
		.spawn(move || {
			let code = Code {
				root: options.dme.parent().map(Path::to_owned).unwrap_or_default(),
				parse_options: RefCell::new(ParseOptions {
					defines: options.defines.clone(),
					byond: None
				}),
				wanted_defines: RefCell::new(None),
				defines_moved: Cell::new(false),
				running_defines: RefCell::new(options.defines.clone()),
				options,
				out,
				inputs,
				worker,
				commands: receiver,
				reconnected: Cell::new(false),
				world: Cell::new(0),
				parsed_since_trim: Cell::new(false),
				parse_started: Cell::new(SystemTime::UNIX_EPOCH),
				given_macros: RefCell::new(None),
				running_globals: RefCell::new(SourceGlobals::default()),
				resource_dirs: RefCell::new(vec![]),
				reloaded_resources: RefCell::new(vec![]),
				named_resources: RefCell::new(vec![]),
				refusals: RefCell::new(vec![]),
				standing: RefCell::new(vec![]),
				reported: RefCell::new(vec![])
			};
			code.run();
		})
		.expect("could not start code watcher thread");
	commands
}

type AdapterConnected = bool;

struct Code {
	options: Options,
	parse_options: RefCell<ParseOptions>,
	wanted_defines: RefCell<Option<Vec<(String, Option<String>)>>>,
	defines_moved: Cell<bool>,
	running_defines: RefCell<Vec<(String, Option<String>)>>,
	root: PathBuf,
	out: Arc<Output>,
	inputs: mpsc::Sender<Input>,
	worker: u64,
	commands: mpsc::Receiver<Command>,
	reconnected: Cell<bool>,
	world: Cell<u64>,
	parsed_since_trim: Cell<bool>,
	parse_started: Cell<SystemTime>,
	given_macros: RefCell<Option<Vec<Macro>>>,
	running_globals: RefCell<SourceGlobals>,
	resource_dirs: RefCell<Vec<String>>,
	reloaded_resources: RefCell<Vec<ReloadedResource>>,
	named_resources: RefCell<Vec<String>>,
	refusals: RefCell<Vec<Refusal>>,
	standing: RefCell<Vec<Refusal>>,
	reported: RefCell<Vec<Refusal>>
}

struct Watching {
	built: Snapshot,
	built_statics: BuiltStatics,
	edited_since_built: HashSet<PathBuf>,
	edited_since_applied: HashSet<PathBuf>,
	dmb_modified: Option<SystemTime>,
	applied: Option<Snapshot>,
	applied_as: Option<Vec<(String, Option<String>)>>,
	files: Watched,
	skin: Skin,
	script: Script,
	scripts: Scripts,
	resources: Resources,
	built_resources: Resources
}

impl Code {
	fn log(&self, message: impl Into<String>) {
		self.out.console(format!("Hot reload: {}", message.into()));
	}

	fn connected(&self, world: u64) {
		self.world.set(world);
		self.reconnected.set(true);
	}

	fn send(&self, event: Event) -> AdapterConnected {
		self.inputs.send(Input::Code { worker: self.worker, event }).is_ok()
	}

	fn parse(&self) -> Result<Snapshot, String> {
		let defines = self.parse_options.borrow().defines.clone();
		self.parse_with(defines)
	}

	fn parse_with(&self, defines: Vec<(String, Option<String>)>) -> Result<Snapshot, String> {
		#[cfg(test)]
		tests::count_parse(&self.options.dme);
		self.parsed_since_trim.set(true);
		self.parse_started.set(SystemTime::now());
		let byond = self.parse_options.borrow().byond;
		Snapshot::parse(&self.options.dme, &ParseOptions { defines, byond })
	}

	fn selected_defines(&self) -> Vec<(String, Option<String>)> {
		match &*self.wanted_defines.borrow() {
			Some(defines) => defines.clone(),
			None => self.parse_options.borrow().defines.clone()
		}
	}

	fn run(self) {
		let byond = loop {
			match self.commands.recv() {
				Ok(Command::Connected { byond, world }) => {
					self.world.set(world);
					break byond;
				}
				Ok(Command::Defines(defines)) => self.defines_wanted(defines),
				Ok(Command::Reloaded(_) | Command::Resources(_)) => {}
				Err(_) => return
			}
		};
		self.parse_options.borrow_mut().byond = Some(byond);
		let dmb_modified = self.dmb_modified();

		let built = match self.parse() {
			Ok(snapshot) => snapshot,
			Err(e) => {
				self.send(Event::Failed(e));
				return;
			}
		};
		let built_statics = reload::built_statics(&built);
		if !self.give_globals(&built, &built_statics) || !self.give_macros(Some(&built)) {
			return;
		}
		if !self.send(Event::Changed(None)) || !self.send(Event::Ready) || !self.options.hot_reload {
			return;
		}

		self.warn_of_errors(&built);
		let files = files(&built, &self.options.dme);
		let resources = self.read_resources(&files);
		if !self.warn_of_later_edits(&files, &resources, dmb_modified) {
			return;
		}
		let script = Script::built(built.client_script());
		let mut watched = files.clone();
		watched.extend(resources.files.keys().cloned());
		let mut watching = Watching {
			files: Watched::new(&self.root, &watched, self.parse_started.get()),
			skin: Skin::built(&self.root, built.skin()),
			script,
			scripts: Scripts::built(&self.root, built.scripts()),
			dmb_modified,
			edited_since_built: HashSet::new(),
			edited_since_applied: HashSet::new(),
			applied: None,
			applied_as: None,
			built,
			built_statics,
			built_resources: Resources {
				files: resources.files.clone(),
				dirs: resources.dirs.clone()
			},
			resources
		};
		self.out.console("Hot reload active");
		if !self.send(Event::Watching) {
			return;
		}
		self.watch(&mut watching);
	}

	fn dmb_modified(&self) -> Option<SystemTime> {
		std::fs::metadata(&self.options.dmb).and_then(|m| m.modified()).ok()
	}

	fn watch(&self, watching: &mut Watching) {
		loop {
			let wait = interval(LOOK_INTERVAL).max(watching.files.last_poll_took * (LOOKING_SHARE - 1));
			match self.commands.recv_timeout(wait) {
				Ok(Command::Connected { world, .. }) => self.connected(world),
				Ok(Command::Defines(defines)) => self.defines_wanted(defines),
				Ok(Command::Reloaded(_) | Command::Resources(_)) => {}
				Err(mpsc::RecvTimeoutError::Disconnected) => return,
				Err(mpsc::RecvTimeoutError::Timeout) => {
					if !self.look(watching) {
						return;
					}
				}
			}
			while self.reconnected.take() {
				if !self.catch_up(watching) || !self.stand(watching) {
					return;
				}
			}
			if self.defines_moved.take() {
				let edited = watching.edited_since_built.clone();
				if !self.send(Event::Reloading) || !self.reload_code(watching, edited) || !self.send(Event::Looked) {
					return;
				}
			}
			if self.parsed_since_trim.take() {
				give_back_memory();
			}
		}
	}

	fn look(&self, watching: &mut Watching) -> AdapterConnected {
		let mut changed = watching.files.changed(&self.root);
		if changed.is_empty() {
			return true;
		}

		loop {
			std::thread::sleep(interval(SETTLE));
			let more = watching.files.changed(&self.root);
			if more.is_empty() {
				break;
			}
			changed.extend(more);
		}

		if !self.send(Event::Reloading) {
			return false;
		}
		watching.skin.take_edit(&mut changed);
		changed.retain(|file| !is_script(file));
		let resource_files: Vec<PathBuf> = changed.iter().filter(|f| watching.resources.files.contains_key(*f)).cloned().collect();
		if !resource_files.is_empty() {
			changed.retain(|f| !watching.resources.files.contains_key(f));
			if !self.reload_resources(watching, &resource_files) {
				return false;
			}
		}
		if !changed.is_empty() && !self.reload_code(watching, changed) {
			return false;
		}
		self.reload_skin(watching, false) && self.reload_script(watching, false) && self.stand(watching) && self.send(Event::Looked)
	}

	fn reload_code(&self, watching: &mut Watching, changed: HashSet<PathBuf>) -> AdapterConnected {
		watching.edited_since_applied.extend(changed);
		let changed = watching.edited_since_applied.clone();
		let read = self.read_texts(&changed);
		let selected = self.selected_defines();
		let other_defines = selected != *self.running_defines.borrow();
		let held = !self.refusals.borrow().is_empty() || self.defines_refusal().is_some();
		watching.applied_as = None;
		if !held && !other_defines && (1..=MOST_ALONE).contains(&changed.len()) {
			let current = match watching.applied.as_mut() {
				Some(applied) => applied,
				None => &mut watching.built
			};
			let mut files: Vec<&Path> = changed.iter().map(PathBuf::as_path).collect();
			files.sort();
			if let Ok(reload) = current.reload_files(&self.root, &files) {
				let texts = self.still_read(read);
				watching.edited_since_built.extend(changed);
				let read = Read {
					defines: None,
					texts: Some(texts),
					source: None,
					globals: current.with_kept(&reload, reload::source_globals)
				};
				return match self.reload(&reload.changes, current, vec![], false, true, read) {
					None => false,
					Some(true) => {
						let current = match watching.applied.as_mut() {
							Some(applied) => applied,
							None => &mut watching.built
						};
						current.keep(reload);
						watching.edited_since_applied.clear();
						self.watch_named(watching);
						true
					}
					Some(false) => true
				};
			}
		}

		let new = match self.parse_with(selected.clone()) {
			Ok(new) => new,
			Err(e) => {
				self.log(format!("could not read source code: {}", e));
				return self.not_reloaded(e, vec![]);
			}
		};
		let texts = self.still_read(read);
		watching.skin.parsed(new.skin());
		watching.script.parsed(new.client_script());
		let current = watching.applied.as_ref().unwrap_or(&watching.built);
		let mut changes = diff(current, &new, (!other_defines).then_some(&changed));
		refuse_hidden(current, &new, &mut changes);
		refuse_other_maps(&watching.built, &new, &mut changes);
		refuse_other_scripts(&watching.built, &new, &mut changes);
		changes.settings_as_built(&watching.built, &new);
		watching.edited_since_built.extend(changed.iter().cloned());

		for file in files(&new, &self.options.dme) {
			watching.files.add(&self.root, &file, self.parse_started.get());
		}

		let read_with = other_defines.then(|| selected.clone());
		match self.reload(
			&changes,
			watching.applied.as_ref().unwrap_or(&watching.built),
			vec![],
			false,
			true,
			Read {
				defines: read_with,
				texts: Some(texts),
				source: Some(&new),
				globals: reload::source_globals(&new)
			}
		) {
			None => false,
			Some(true) => {
				self.watch_named(watching);
				let given = self.give_macros(Some(&new));
				watching.edited_since_applied.clear();
				watching.applied = Some(new);
				watching.applied_as = Some(selected);
				watching.built.clear_patches();
				given
			}
			Some(false) => true
		}
	}

	fn read_texts(&self, files: &HashSet<PathBuf>) -> Texts {
		files
			.iter()
			.map(|file| {
				let path = self.root.join(file);
				let text = crate::lines::read(&path.to_string_lossy());
				(path, text)
			})
			.collect()
	}

	fn still_read(&self, mut read: Texts) -> Texts {
		for (path, text) in &mut read {
			if text.is_some() && crate::lines::read(&path.to_string_lossy()) != *text {
				*text = None;
			}
		}
		read
	}

	fn catch_up(&self, watching: &mut Watching) -> AdapterConnected {
		let dmb_modified = self.dmb_modified();
		if dmb_modified != watching.dmb_modified {
			self.log("using the rebuilt .dmb");
			if let Some(defines) = self.wanted_defines.take() {
				self.parse_options.borrow_mut().defines = defines;
			}
			*self.running_defines.borrow_mut() = self.parse_options.borrow().defines.clone();
			watching.files.changed(&self.root);
			let parsed = self.parse();
			let read = parsed.is_ok();
			match parsed {
				Ok(built) => {
					self.warn_of_errors(&built);
					let files = files(&built, &self.options.dme);
					let resources = self.read_resources(&files);
					if !self.warn_of_later_edits(&files, &resources, dmb_modified) {
						return false;
					}
					for file in files.iter().chain(resources.files.keys()) {
						watching.files.add(&self.root, file, self.parse_started.get());
					}
					watching.skin = Skin::built(&self.root, built.skin());
					watching.script = Script::built(built.client_script());
					watching.scripts = Scripts::built(&self.root, built.scripts());
					watching.built_resources = Resources {
						files: resources.files.clone(),
						dirs: resources.dirs.clone()
					};
					watching.resources = resources;
					watching.built_statics = reload::built_statics(&built);
					watching.built = built;
					watching.dmb_modified = dmb_modified;
					self.refresh_standing(watching);
					if !self.rebuilt() || !self.give_globals(&watching.built, &watching.built_statics) {
						return false;
					}
				}
				Err(e) => self.log(format!("could not read source code: {}", e))
			}
			watching.applied = None;
			watching.applied_as = None;
			watching.edited_since_built.clear();
			watching.edited_since_applied.clear();
			return self.send(Event::Changed(None)) && self.give_macros(read.then_some(&watching.built)) && self.ready();
		}

		let applied = watching.applied.take();
		let applied_as = watching.applied_as.take();
		watching.edited_since_applied.extend(watching.edited_since_built.iter().cloned());
		*self.running_defines.borrow_mut() = self.parse_options.borrow().defines.clone();
		let selected = self.selected_defines();
		let other_defines = selected != *self.running_defines.borrow();
		watching.built.clear_patches();
		if !self.give_globals(&watching.built, &watching.built_statics) {
			return false;
		}
		watching.skin.rebooted();
		if !self.reload_skin(watching, true) {
			return false;
		}
		watching.resources.restarted(&watching.built_resources);
		watching.script.rebooted();
		if !self.reload_script(watching, true) {
			return false;
		}
		let resource_files: Vec<PathBuf> = watching
			.resources
			.edited_since_built(&self.root)
			.into_iter()
			.map(|(path, _)| path)
			.collect();
		if watching.edited_since_built.is_empty() && !other_defines {
			return self.restore_resources(watching, &resource_files) && self.ready();
		}

		let mut unseen = watching.files.unseen(&self.root);
		watching.skin.take_edit(&mut unseen);
		unseen.retain(|file| !is_script(file) && !watching.resources.files.contains_key(file));
		let looked_at = unseen.is_empty();
		watching.edited_since_built.extend(unseen.iter().cloned());
		watching.edited_since_applied.extend(unseen);
		let read = self.read_texts(&watching.edited_since_built);
		if looked_at && !other_defines && watching.edited_since_built.len() <= MOST_ALONE {
			let mut files: Vec<&Path> = watching.edited_since_built.iter().map(PathBuf::as_path).collect();
			files.sort();
			if let Ok(reload) = watching.built.reload_files(&self.root, &files) {
				let texts = Some(self.still_read(read));
				let globals = watching.built.with_kept(&reload, reload::source_globals);
				let Some(applied) = self.reload(&reload.changes, &watching.built, vec![], true, true, Read {
					defines: None,
					texts,
					source: Some(&watching.built),
					globals
				}) else {
					return false;
				};
				if applied {
					watching.built.keep(reload);
					watching.edited_since_applied.clear();
					self.watch_named(watching);
				}
				if !self.restore_resources(watching, &resource_files) || !self.ready() {
					return false;
				}
				return !applied || self.give_macros(Some(&watching.built));
			}
		}
		let current = match applied.filter(|applied| looked_at && applied_as.as_ref() == Some(&selected) && !applied.has_patches()) {
			Some(applied) => {
				self.parsed_since_trim.set(true);
				applied
			}
			None => match self.parse_with(selected.clone()) {
				Ok(current) => current,
				Err(e) => {
					self.log(format!("could not read source code: {}", e));
					let built = watching.edited_since_built.iter().map(|file| self.root.join(file)).collect();
					return self.not_reloaded(e, built) && self.ready();
				}
			}
		};
		let mut changes = diff(&watching.built, &current, (!other_defines).then_some(&watching.edited_since_built));
		refuse_hidden(&watching.built, &current, &mut changes);
		refuse_other_maps(&watching.built, &current, &mut changes);
		refuse_other_scripts(&watching.built, &current, &mut changes);
		let read_with = other_defines.then(|| selected.clone());
		let texts = Some(self.still_read(read));
		let read = Read {
			defines: read_with,
			texts,
			source: Some(&current),
			globals: reload::source_globals(&current)
		};
		let Some(applied) = self.reload(&changes, &watching.built, vec![], true, true, read) else {
			return false;
		};
		if applied {
			watching.applied = Some(current);
			watching.applied_as = Some(selected);
			watching.edited_since_applied.clear();
			watching.built.clear_patches();
			self.watch_named(watching);
		}
		if !self.restore_resources(watching, &resource_files) || !self.ready() {
			return false;
		}
		!applied || self.give_macros(watching.applied.as_ref())
	}

	fn read_resources(&self, sources: &[PathBuf]) -> Resources {
		let resources = match Resources::read(&self.root, &self.options.dmb, sources) {
			Ok(resources) => resources,
			Err(e) => {
				self.log(format!("resource watching unavailable: {}", e));
				Resources::default()
			}
		};
		*self.resource_dirs.borrow_mut() = resources.dirs.clone();
		resources
	}

	fn restore_resources(&self, watching: &mut Watching, files: &[PathBuf]) -> AdapterConnected {
		if files.is_empty() {
			return true;
		}
		self.reload_resources(watching, files)
	}

	fn reload_resources(&self, watching: &mut Watching, files: &[PathBuf]) -> AdapterConnected {
		let changed = watching.resources.changed(&self.root, files);
		if changed.is_empty() {
			return true;
		}
		let current = watching.applied.as_ref().unwrap_or(&watching.built);
		let mut changes = Changes::default();
		let mut resources = vec![];
		for (path, _) in &changed {
			let file = &watching.resources.files[path];
			merge(&mut changes, current.resource_users(&file.names));
			let (ids, sharing) = watching.resources.replaced(path);
			if !sharing.is_empty() {
				let sharing: Vec<String> = sharing.iter().map(|other| other.display().to_string()).collect();
				self.log(format!(
					"{} has the same contents as {}, so appearances using it will not update. Rebuild to separate them.",
					path.display(),
					sharing.join(", ")
				));
			}
			resources.push(HotReloadResource {
				path: path.to_string_lossy().replace('\\', "/"),
				ids
			});
		}
		self.reloaded_resources.borrow_mut().clear();
		let read = Read {
			defines: None,
			texts: Some(Texts::new()),
			source: None,
			globals: self.running_globals.borrow().clone()
		};
		match self.reload(&changes, current, resources, false, false, read) {
			None => false,
			Some(true) => {
				let reloaded = self.reloaded_resources.take();
				for (path, crc) in &changed {
					let name = path.to_string_lossy().replace('\\', "/");
					match reloaded.iter().find(|r| r.path == name) {
						Some(r) => watching.resources.reloaded(path, r.id, *crc),
						None => watching.resources.shown(path, *crc)
					}
				}
				true
			}
			Some(false) => true
		}
	}

	fn watch_named(&self, watching: &mut Watching) {
		for name in self.named_resources.take() {
			if let Some(file) = watching.resources.named(&self.root, &name) {
				watching.files.add(&self.root, &file, self.parse_started.get());
			}
		}
	}

	fn warn_of_errors(&self, built: &Snapshot) {
		let errors = built.parse_errors();
		if errors.is_empty() {
			return;
		}
		self.out
			.console("The source has parse errors. Fix them and rebuild before reloading the affected code:");
		for error in errors.iter().take(5) {
			self.out
				.console_at(format!("    {}", error.description), &self.root.join(&error.file), Some(error.line));
		}
		if errors.len() > 5 {
			self.out.console(format!("    and {} more", errors.len() - 5));
		}
	}

	fn warn_of_later_edits(&self, files: &[PathBuf], resources: &Resources, built: Option<SystemTime>) -> AdapterConnected {
		let later = later_edits(&self.root, files, resources, built);
		later.is_empty() || self.send(Event::Outdated(later))
	}

	fn ready(&self) -> AdapterConnected {
		while let Ok(command) = self.commands.try_recv() {
			match command {
				Command::Connected { world, .. } => self.connected(world),
				Command::Defines(defines) => self.defines_wanted(defines),
				Command::Reloaded(_) | Command::Resources(_) => {}
			}
		}
		self.reconnected.get() || self.send(Event::Ready)
	}

	fn changed_macros(&self, source: Option<&Snapshot>) -> Option<Vec<Macro>> {
		let macros = source_macros(source?.macro_history()?);
		(self.given_macros.borrow().as_ref() != Some(&macros)).then_some(macros)
	}

	fn give_macros(&self, parsed: Option<&Snapshot>) -> AdapterConnected {
		let macros = match parsed.and_then(Snapshot::macro_history) {
			Some(history) => source_macros(history),
			None => {
				let options = ParseOptions {
					defines: self.running_defines.borrow().clone(),
					byond: self.parse_options.borrow().byond
				};
				match preprocessed_macros(&self.options.dme, &options) {
					Ok(macros) => macros,
					Err(e) => {
						self.log(format!("source macros unavailable for evaluation: {}", e));
						return self.send(Event::MacrosFailed);
					}
				}
			}
		};
		if self.given_macros.borrow().as_ref() == Some(&macros) {
			return true;
		}
		*self.given_macros.borrow_mut() = Some(macros.clone());
		self.send(Event::Macros(macros))
	}

	fn give_globals(&self, source: &Snapshot, statics: &BuiltStatics) -> AdapterConnected {
		let globals = reload::source_globals(source);
		*self.running_globals.borrow_mut() = globals.clone();
		self.send(Event::BuiltStatics(statics.clone())) && self.send(Event::SourceGlobals(globals))
	}

	fn not_reloaded(&self, error: String, built: Vec<PathBuf>) -> AdapterConnected {
		self.send(Event::NotReloaded {
			summary: "could not read source code".to_owned(),
			errors: vec![error],
			refused: vec![],
			warnings: vec![],
			built
		})
	}

	fn reload(
		&self,
		changes: &Changes,
		before: &Snapshot,
		resources: Vec<HotReloadResource>,
		restarted: bool,
		whole: bool,
		read: Read
	) -> Option<bool> {
		let Read {
			defines: read_with,
			texts,
			source,
			globals
		} = read;
		let applies_now = |deferred: &&Refusal| restarted && deferred.until == Until::Reboot;
		let changes_nothing = changes.refused.is_empty()
			&& changes.deferred.is_empty()
			&& changes.plan.is_empty()
			&& changes.plan.removed_vars.is_empty()
			&& resources.is_empty();
		let defines = self
			.defines_refusal()
			.filter(|refusal| !applies_now(&refusal) && !(read_with.is_some() && changes_nothing));
		let unmatched = reload::unmatched_locals(changes, before);
		if !changes.refused.is_empty() || !unmatched.is_empty() || !changes.deferred.iter().all(|d| applies_now(&d)) || defines.is_some() {
			let refused = changes
				.refused
				.iter()
				.chain(&unmatched)
				.chain(&changes.deferred)
				.map(|refusal| Refusal {
					file: refusal.file.as_ref().map(|file| self.root.join(file).display().to_string()),
					..refusal.clone()
				})
				.collect::<Vec<_>>();
			let summary = if refused.iter().chain(&defines).all(|refusal| refusal.until == Until::Reboot) {
				"reboot required"
			} else {
				"rebuild required"
			};
			let event = Event::NotReloaded {
				summary: summary.to_owned(),
				errors: vec![],
				refused: refused.iter().cloned().chain(defines).collect(),
				warnings: changes.warnings.clone(),
				built: match (restarted, texts) {
					(true, Some(texts)) => texts.into_keys().collect(),
					_ => vec![]
				}
			};
			return (self.send(event) && self.refused_by(refused, whole)).then_some(false);
		}
		let mut request = reload::request(
			changes,
			before,
			self.running_globals.borrow().shadowing_procs.clone(),
			globals.clone(),
			restarted
		);
		*self.named_resources.borrow_mut() = reload::resource_names(&request);
		let files: Vec<String> = resources.iter().map(|r| r.path.clone()).collect();
		request.resources = resources;
		request.resource_dirs = self.resource_dirs.borrow().clone();
		let notes: Vec<Diagnostic> = changes
			.warnings
			.iter()
			.filter(|note| note.id != Id::RemovedVarRetained)
			.cloned()
			.collect();
		if request.is_empty() && request.plan.removed_vars.is_empty() {
			for why in &notes {
				self.out.console(format!("    note: {}", why));
			}
			self.log("no changes to the running code");
			if let Some(defines) = read_with {
				*self.running_defines.borrow_mut() = defines;
			}
			if globals != *self.running_globals.borrow() {
				*self.running_globals.borrow_mut() = globals.clone();
				if !self.send(Event::SourceGlobals(globals)) {
					return None;
				}
			}
			let macros = self.changed_macros(source);
			let sent = self.send(Event::NothingChanged {
				warnings: changes.warnings.clone(),
				texts,
				macros: macros.clone()
			});
			if sent && macros.is_some() {
				*self.given_macros.borrow_mut() = macros;
			}
			return (sent && self.refused_by(vec![], whole)).then_some(true);
		}

		let macros = self.changed_macros(source);
		if !self.send(Event::Reload {
			request: Box::new(request),
			summary: Summary::of(changes).with_resources(files),
			notes,
			world: self.world.get(),
			texts,
			macros: macros.clone()
		}) {
			return None;
		}
		let applied = loop {
			match self.commands.recv() {
				Ok(Command::Reloaded(applied)) => break applied,
				Ok(Command::Resources(reloaded)) => *self.reloaded_resources.borrow_mut() = reloaded,
				Ok(Command::Connected { world, .. }) => self.connected(world),
				Ok(Command::Defines(defines)) => self.defines_wanted(defines),
				Err(_) => return None
			}
		};
		if applied {
			*self.running_globals.borrow_mut() = globals;
			if macros.is_some() {
				*self.given_macros.borrow_mut() = macros;
			}
			if let Some(defines) = read_with {
				*self.running_defines.borrow_mut() = defines;
			}
			if !self.refused_by(vec![], whole) {
				return None;
			}
		}
		Some(applied)
	}

	fn refused_by(&self, refused: Vec<Refusal>, whole: bool) -> AdapterConnected {
		let mut now = if whole { vec![] } else { self.refusals.borrow().clone() };
		for refusal in refused {
			if !now.contains(&refusal) {
				now.push(refusal);
			}
		}
		*self.refusals.borrow_mut() = now;
		self.report()
	}

	fn report(&self) -> AdapterConnected {
		let now = self.outstanding();
		if *self.reported.borrow() == now {
			return true;
		}
		*self.reported.borrow_mut() = now.clone();
		self.send(Event::Refusals(now))
	}

	fn rebuilt(&self) -> AdapterConnected {
		self.refusals.borrow_mut().clear();
		self.report() && self.send(Event::Watching)
	}

	fn outstanding(&self) -> Vec<Refusal> {
		let mut outstanding = self.refusals.borrow().clone();
		outstanding.extend(self.standing.borrow().iter().cloned());
		outstanding.extend(self.defines_refusal());
		outstanding
	}

	fn stand(&self, watching: &Watching) -> AdapterConnected {
		self.refresh_standing(watching);
		self.report()
	}

	fn refresh_standing(&self, watching: &Watching) {
		let root = |file: &Path| self.root.join(file).display().to_string();
		let mut standing = vec![];
		for script in watching.scripts.edited(&self.root) {
			standing.push(Refusal {
				file: Some(root(script)),
				..Refusal::new(Id::ScriptEdited, "", SCRIPT_EDITED).named(script.display().to_string())
			});
		}
		for (skin, image, line) in watching.skin.added_images() {
			standing.push(Refusal {
				file: Some(root(skin)),
				line: Some(line),
				..Refusal::new(Id::SkinImagesAdded, "", NEW_SKIN_IMAGE).named(format!("'{}'", image))
			});
		}
		if let Some(why) = watching.script.refusal() {
			standing.push(Refusal::new(Id::ClientScriptNotReloadable, "", why));
		}
		for edited in standing
			.iter()
			.filter(|refusal| refusal.id == Id::ScriptEdited && !self.standing.borrow().contains(refusal))
		{
			self.log(format!("{:#}", edited));
		}
		*self.standing.borrow_mut() = standing;
	}

	fn defines_wanted(&self, defines: Vec<(String, Option<String>)>) {
		if self.wanted_defines.borrow().as_ref() != Some(&defines) {
			*self.wanted_defines.borrow_mut() = Some(defines);
			self.defines_moved.set(true);
		}
	}

	fn defines_refusal(&self) -> Option<Refusal> {
		let wanted = self.wanted_defines.borrow();
		let wanted = wanted.as_ref()?;
		let built = &*self.running_defines.borrow();
		let listed = |defines: &[(String, Option<String>)], others: &[(String, Option<String>)]| {
			defines
				.iter()
				.filter(|define| !others.contains(define))
				.map(|(name, value)| match value {
					Some(value) => format!("{}={}", name, value),
					None => name.clone()
				})
				.collect::<Vec<_>>()
		};
		let (added, removed) = (listed(wanted, built), listed(built, wanted));
		let mut changed = vec![];
		if !added.is_empty() {
			changed.push(format!("added {}", added.join(", ")));
		}
		if !removed.is_empty() {
			changed.push(format!("removed {}", removed.join(", ")));
		}
		(!changed.is_empty()).then(|| Refusal {
			until: Until::Reboot,
			..Refusal::new(Id::BuildFlagsChanged, "", format!("build flags changed: {}", changed.join("; ")))
		})
	}

	fn reload_skin(&self, watching: &mut Watching, restored: bool) -> AdapterConnected {
		let Some(change) = watching.skin.change(&self.root) else {
			return true;
		};
		if !self.send(Event::Skin {
			request: change.request.clone(),
			file: change.file.clone(),
			images: change.images.clone(),
			restored,
			world: self.world.get()
		}) {
			return false;
		}
		loop {
			match self.commands.recv() {
				Ok(Command::Reloaded(applied)) => {
					if applied {
						watching.skin.applied(change);
					}
					return true;
				}
				Ok(Command::Resources(_)) => {}
				Ok(Command::Connected { world, .. }) => self.connected(world),
				Ok(Command::Defines(defines)) => self.defines_wanted(defines),
				Err(_) => return false
			}
		}
	}

	fn reload_script(&self, watching: &mut Watching, restored: bool) -> AdapterConnected {
		if let Some(why) = watching.script.problem() {
			self.log(format!("client script not reloaded: {}", why));
		}
		let Some(change) = watching.script.change() else {
			return true;
		};
		if !self.send(Event::Script {
			request: change.request.clone(),
			restored,
			world: self.world.get()
		}) {
			return false;
		}
		loop {
			match self.commands.recv() {
				Ok(Command::Reloaded(applied)) => {
					if applied {
						watching.script.applied(change);
					}
					return true;
				}
				Ok(Command::Resources(_)) => {}
				Ok(Command::Connected { world, .. }) => self.connected(world),
				Ok(Command::Defines(defines)) => self.defines_wanted(defines),
				Err(_) => return false
			}
		}
	}
}

pub struct Summary {
	parts: Vec<(&'static str, Vec<(String, Option<String>)>, &'static str)>,
	line_moves: usize
}

impl Summary {
	fn of(changes: &Changes) -> Self {
		let named = |names: Vec<String>| names.into_iter().map(|name| (name, None)).collect();
		let var = |type_path: &str, var: &str| format!("{}/var/{}", type_path, var);
		let parts = vec![
			("added", named(changes.plan.new_types.iter().map(|t| t.path.clone()).collect()), "types"),
			(
				"reparented",
				named(
					changes
						.plan
						.reparented
						.iter()
						.map(|r| format!("{} (now under {})", r.type_path, r.parent))
						.collect()
				),
				"types"
			),
			(
				"recompiled users of",
				named(changes.consts.iter().chain(&changes.retyped).cloned().collect()),
				"names"
			),
			(
				"reloaded",
				named(changes.plan.reloads.iter().map(|r| r.proc.to_string()).collect()),
				"procs"
			),
			(
				"updated settings for",
				named(changes.plan.settings.iter().map(|c| c.proc.to_string()).collect()),
				"procs"
			),
			(
				"added",
				named(changes.plan.new_procs.iter().map(|p| p.code.proc.to_string()).collect()),
				"procs"
			),
			(
				"unlinked",
				changes
					.plan
					.removed_procs
					.iter()
					.map(|p| (p.proc.to_string(), Some(p.proc.path.clone())))
					.collect(),
				"procs"
			),
			(
				"added",
				named(changes.plan.new_vars.iter().map(|v| var(&v.type_path, &v.var)).collect()),
				"variables"
			),
			(
				"updated declarations for",
				named(changes.plan.redeclared.iter().map(|v| var(&v.type_path, &v.var)).collect()),
				"variables"
			),
			(
				"updated defaults for",
				named(
					changes
						.plan
						.var_defaults
						.iter()
						.chain(&changes.plan.builtin_defaults)
						.map(|d| var(&d.types[0], &d.var))
						.collect()
				),
				"variables"
			),
			(
				"restored inherited defaults for",
				named(changes.plan.builtin_inherited.iter().map(|d| var(&d.types[0], &d.var)).collect()),
				"variables"
			),
			(
				"rebuilt init procs for",
				named(changes.plan.init_procs.iter().map(|i| i.type_path.clone()).collect()),
				"types"
			),
		];
		Summary {
			parts,
			line_moves: changes.plan.line_moves.len()
		}
	}

	fn with_resources(mut self, files: Vec<String>) -> Self {
		if !files.is_empty() {
			self.parts
				.insert(0, ("reloaded", files.into_iter().map(|f| (f, None)).collect(), "resource files"));
		}
		self
	}

	pub fn text(&self, skipped: &[String]) -> String {
		let mut said: Vec<String> = self
			.parts
			.iter()
			.filter_map(|(done, names, what)| {
				let names: Vec<&str> = names
					.iter()
					.filter(|(_, path)| path.as_ref().is_none_or(|path| !skipped.contains(path)))
					.map(|(name, _)| name.as_str())
					.collect();
				match names.len() {
					0 => None,
					1..=5 => Some(format!("{} {}", done, names.join(", "))),
					n => Some(format!("{} {} {}", done, n, what))
				}
			})
			.collect();
		if self.line_moves > 0 {
			said.push(match self.line_moves {
				1 => "updated line numbers for 1 other proc".to_owned(),
				n => format!("updated line numbers for {} other procs", n)
			});
		}
		if said.is_empty() {
			return "no runtime changes".to_owned();
		}
		said.join("; ")
	}
}

fn files(snapshot: &Snapshot, dme: &Path) -> Vec<PathBuf> {
	let mut files = snapshot.files();
	files.push(dme.to_owned());
	files.extend(snapshot.skin().map(Path::to_owned));
	files.extend(snapshot.scripts().iter().cloned());
	files
}

fn later_edits(root: &Path, files: &[PathBuf], resources: &Resources, built: Option<SystemTime>) -> Vec<String> {
	let mut later: Vec<String> = resources
		.edited_since_built(root)
		.into_iter()
		.map(|(path, _)| path.display().to_string())
		.collect();
	if let Some(built) = built {
		later.extend(
			files
				.iter()
				.filter(|file| modified_time(root, file).is_some_and(|time| time > built))
				.map(|file| file.display().to_string())
		);
	}
	later.sort();
	later.dedup();
	later
}

pub fn look_for_later_edits(options: Options, byond: (u32, u32), parse_scopes: bool, inputs: mpsc::Sender<Input>, worker: u64) {
	std::thread::Builder::new()
		.name("later edits".to_owned())
		.spawn(move || {
			let dme = std::path::absolute(&options.dme).unwrap_or(options.dme);
			let root = dme.parent().map(Path::to_owned).unwrap_or_default();
			let built = std::fs::metadata(&options.dmb).and_then(|m| m.modified()).ok();
			let parse = ParseOptions {
				defines: options.defines,
				byond: Some(byond)
			};
			if parse_scopes {
				#[cfg(test)]
				tests::count_parse(&dme);
				if let Ok(snapshot) = Snapshot::parse(&dme, &parse) {
					let globals = reload::source_globals(&snapshot);
					let macros = match snapshot.macro_history() {
						Some(history) => Ok(source_macros(history)),
						None => preprocessed_macros(&dme, &parse)
					};
					let project_files = files(&snapshot, &dme);
					drop(snapshot);
					give_back_memory();
					if inputs
						.send(Input::Code {
							worker,
							event: Event::SourceGlobals(globals)
						})
						.is_err()
					{
						return;
					}
					let macros_event = match macros {
						Ok(macros) => Event::Macros(macros),
						Err(_) => Event::MacrosFailed
					};
					if inputs.send(Input::Code { worker, event: macros_event }).is_err() {
						return;
					}
					let resources = Resources::read(&root, &options.dmb, &project_files).unwrap_or_default();
					let later = later_edits(&root, &project_files, &resources, built);
					if !later.is_empty() {
						let _ = inputs.send(Input::Code {
							worker,
							event: Event::Outdated(later)
						});
					}
					return;
				}
				give_back_memory();
			}
			let preprocessed = match preprocess_project(&dme, &parse) {
				Ok(preprocessed) => preprocessed,
				Err(_) => {
					let _ = inputs.send(Input::Code {
						worker,
						event: Event::MacrosFailed
					});
					return;
				}
			};
			if inputs
				.send(Input::Code {
					worker,
					event: Event::Macros(preprocessed.macros)
				})
				.is_err()
			{
				return;
			}
			let resources = Resources::read(&root, &options.dmb, &preprocessed.files).unwrap_or_default();
			let later = later_edits(&root, &preprocessed.files, &resources, built);
			if !later.is_empty() {
				let _ = inputs.send(Input::Code {
					worker,
					event: Event::Outdated(later)
				});
			}
		})
		.expect("could not start a thread");
}

fn is_script(file: &Path) -> bool {
	file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dms"))
}

struct Scripts {
	built: Vec<(PathBuf, Option<Vec<u8>>)>
}

impl Scripts {
	fn built(root: &Path, scripts: &[PathBuf]) -> Self {
		Self {
			built: scripts
				.iter()
				.map(|script| (script.clone(), std::fs::read(root.join(script)).ok()))
				.collect()
		}
	}

	fn edited<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a PathBuf> + 'a {
		self.built
			.iter()
			.filter(move |(script, text)| std::fs::read(root.join(script)).ok() != *text)
			.map(|(script, _)| script)
	}
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_back_memory() {
	unsafe {
		libc::malloc_trim(0);
	}
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
const fn give_back_memory() {}

fn modified_time(root: &Path, file: &Path) -> Option<SystemTime> {
	std::fs::metadata(root.join(file)).and_then(|m| m.modified()).ok()
}

#[derive(Default)]
struct Watched {
	dirs: HashMap<PathBuf, HashMap<OsString, Vec<PathBuf>>>,
	times: HashMap<PathBuf, Option<SystemTime>>,
	last_poll_took: Duration
}

impl Watched {
	fn new(root: &Path, files: &[PathBuf], read: SystemTime) -> Self {
		let mut watched = Self::default();
		for file in files {
			watched.insert(file);
		}
		watched.changed(root);
		for time in watched.times.values_mut() {
			*time = unless_saved_since(*time, read);
		}
		watched
	}

	fn add(&mut self, root: &Path, file: &Path, read: SystemTime) {
		let Some((dir, name)) = self.insert(file) else {
			return;
		};
		let names = &self.dirs[&dir];
		let time = listed_times(&root.join(&dir), names)
			.get(&name)
			.copied()
			.unwrap_or_else(|| modified_time(root, file));
		self.times.insert(file.to_owned(), unless_saved_since(time, read));
	}

	fn insert(&mut self, file: &Path) -> Option<(PathBuf, OsString)> {
		if self.times.contains_key(file) {
			return None;
		}
		let dir = file.parent().map(Path::to_owned).unwrap_or_default();
		let name = file.file_name().map(listed).unwrap_or_default();
		self.dirs
			.entry(dir.clone())
			.or_default()
			.entry(name.clone())
			.or_default()
			.push(file.to_owned());
		self.times.insert(file.to_owned(), None);
		Some((dir, name))
	}

	fn unseen(&self, root: &Path) -> HashSet<PathBuf> {
		self.now(root)
			.filter(|(file, time)| self.times.get(*file).is_some_and(|was| was != time))
			.map(|(file, _)| file.clone())
			.collect()
	}

	fn changed(&mut self, root: &Path) -> HashSet<PathBuf> {
		let started = Instant::now();
		let now: Vec<(PathBuf, Option<SystemTime>)> = self
			.now(root)
			.filter(|(file, time)| self.times.get(*file).is_some_and(|was| was != time))
			.map(|(file, time)| (file.clone(), time))
			.collect();
		let mut changed = HashSet::new();
		for (file, time) in now {
			self.times.insert(file.clone(), time);
			changed.insert(file);
		}
		self.last_poll_took = started.elapsed();
		changed
	}

	fn now<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = (&'a PathBuf, Option<SystemTime>)> + 'a {
		self.dirs.iter().flat_map(move |(dir, names)| {
			let listed = listed_times(&root.join(dir), names);
			names.iter().flat_map(move |(name, files)| {
				let listed = listed.get(name).copied();
				files.iter().map(move |file| (file, listed.unwrap_or_else(|| modified_time(root, file))))
			})
		})
	}
}

fn unless_saved_since(time: Option<SystemTime>, read: SystemTime) -> Option<SystemTime> {
	time.filter(|time| *time + STAMP_LAG < read)
}

fn listed_times<'a>(dir: &Path, names: &'a HashMap<OsString, Vec<PathBuf>>) -> HashMap<&'a OsString, Option<SystemTime>> {
	let Some(entries) = cfg!(windows).then(|| std::fs::read_dir(dir).ok()).flatten() else {
		return HashMap::new();
	};
	entries
		.flatten()
		.filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink()))
		.filter_map(|entry| {
			let (name, _) = names.get_key_value(&listed(&entry.file_name()))?;
			Some((name, entry.metadata().and_then(|m| m.modified()).ok()))
		})
		.collect()
}

fn listed(name: &OsStr) -> OsString {
	if cfg!(windows) {
		name.to_string_lossy().to_lowercase().into()
	} else {
		name.to_owned()
	}
}

const BUILT_IN_MACROS: [&str; 4] = ["DM_VERSION", "DM_BUILD", "FILE_DIR", "SPACEMAN_DMM"];

const DEFINES_FILE: &str = "<auxtools defines>";

struct Preprocessed {
	files: Vec<PathBuf>,
	macros: Vec<Macro>
}

fn preprocessed_macros(dme: &Path, options: &ParseOptions) -> Result<Vec<Macro>, String> {
	preprocess_project(dme, options).map(|preprocessed| preprocessed.macros)
}

fn preprocess_project(dme: &Path, options: &ParseOptions) -> Result<Preprocessed, String> {
	let ctx = dreammaker::Context::default();
	let mut pp = preprocessor(&ctx, dme, options)?;
	pp.by_ref().for_each(drop);
	let mut files = vec![dme.to_owned()];
	ctx.files().for_each(|file| {
		if file != Path::new(DEFINES_FILE) {
			files.push(file.to_owned());
		}
	});
	files.extend(pp.skins().last().cloned());
	files.extend(pp.scripts().iter().cloned());
	let root = dme.parent().unwrap_or(Path::new(""));
	let files = files
		.into_iter()
		.map(|file| file.strip_prefix(root).map(Path::to_owned).unwrap_or(file))
		.collect();
	let macros = source_macros(&pp.finalize());
	Ok(Preprocessed { files, macros })
}

fn preprocessor<'ctx>(ctx: &'ctx dreammaker::Context, dme: &Path, options: &ParseOptions) -> Result<dreammaker::Preprocessor<'ctx>, String> {
	let mut pp = dreammaker::Preprocessor::new(ctx, dme.to_owned()).map_err(|e| format!("could not read {}: {}", dme.display(), e))?;
	let mut prelude = String::from("#undef SPACEMAN_DMM\n");
	if let Some((version, build)) = options.byond {
		prelude += &format!(
			"#undef DM_VERSION\n#define DM_VERSION {}\n#undef DM_BUILD\n#define DM_BUILD {}\n",
			version, build
		);
	}
	for (name, value) in &options.defines {
		prelude += &format!("#define {} {}\n", name, value.as_deref().unwrap_or(""));
	}
	pp.push_file(PathBuf::from(DEFINES_FILE), std::io::Cursor::new(prelude.into_bytes()))
		.map_err(|e| e.to_string())?;
	Ok(pp)
}

fn source_macros(history: &dreammaker::preprocessor::DefineHistory) -> Vec<Macro> {
	let mut defined: HashMap<String, (u16, Macro)> = HashMap::new();
	for (range, (name, define)) in history.iter() {
		let at_end = range.end.file == dreammaker::FileId::UNKNOWN && range.end.line == !0;
		if !at_end || define.location.file == dreammaker::FileId::BUILTINS || BUILT_IN_MACROS.contains(&name.as_str()) {
			continue;
		}
		if defined.get(name.as_str()).is_some_and(|(order, _)| *order > range.end.column) {
			continue;
		}
		let mut params: Vec<String> = define.params.iter().map(|param| param.to_string()).collect();
		if define.variadic {
			if let Some(last) = params.last_mut() {
				last.push_str("...");
			}
		}
		let text = auxtools_dm::text_of(&define.subst);
		defined.insert(
			name.to_string(),
			(range.end.column, Macro {
				name: name.to_string(),
				params,
				text
			})
		);
	}
	let mut macros: Vec<Macro> = defined.into_values().map(|(_, define)| define).collect();
	macros.sort_by(|a, b| a.name.cmp(&b.name));
	macros
}

pub fn parse_define(define: &str) -> (String, Option<String>) {
	match define.split_once('=') {
		Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
		None => (define.to_owned(), None)
	}
}

#[cfg(test)]
mod tests {
	use std::{
		sync::Mutex,
		time::{Duration, SystemTime}
	};

	use super::*;

	struct Project {
		root: PathBuf
	}

	impl Project {
		fn new(name: &str, files: &[(&str, &str)]) -> Self {
			let root = std::env::temp_dir().join(format!("auxtools-code-{}-{}", name, std::process::id()));
			let _ = std::fs::remove_dir_all(&root);
			let project = Project { root };
			for (file, text) in files {
				project.write(file, text);
			}
			project
		}

		fn write(&self, file: &str, text: &str) {
			let path = self.root.join(file);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(path, text).unwrap();
		}

		fn dme(&self) -> PathBuf {
			self.root.join("world.dme")
		}
	}

	impl Drop for Project {
		fn drop(&mut self) {
			let _ = std::fs::remove_dir_all(&self.root);
		}
	}

	static PARSES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

	pub(super) fn count_parse(dme: &Path) {
		PARSES.lock().unwrap().push(dme.to_owned());
	}

	struct Worker {
		project: Project,
		commands: mpsc::Sender<Command>,
		events: mpsc::Receiver<Input>,
		world: u64
	}

	struct Prepared {
		summary: String,
		plan: String,
		line_moves: Vec<(String, Vec<(u32, u32)>)>,
		world: u64,
		texts: Option<Texts>,
		macros: Option<Vec<String>>
	}

	fn names(macros: &[Macro]) -> Vec<String> {
		macros.iter().map(|define| define.name.clone()).collect()
	}

	const BYOND: (u32, u32) = (516, 1689);
	const FILES: [&str; 9] = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];

	impl Worker {
		fn start(name: &str) -> Worker {
			Self::start_with(name, &[])
		}

		fn start_with(name: &str, more: &[(&str, &str)]) -> Worker {
			let project = Project::new(name, more);
			let mut dme = String::new();
			for file in FILES {
				dme += &format!("#include \"code/{file}.dm\"\n");
				project.write(&format!("code/{file}.dm"), &body(file, "return 1"));
			}
			for (file, _) in more {
				dme += &format!("#include \"{file}\"\n");
			}
			project.write("world.dme", &dme);
			let before = SystemTime::now() - Duration::from_secs(60);
			let more = more.iter().map(|(file, _)| file.to_string());
			for file in FILES
				.iter()
				.map(|file| format!("code/{file}.dm"))
				.chain(more)
				.chain(["world.dme".to_owned()])
			{
				let file = std::fs::File::options().write(true).open(project.root.join(file)).unwrap();
				file.set_modified(before).unwrap();
			}
			let (inputs, events) = mpsc::channel();
			let options = Options {
				dme: project.dme(),
				dmb: project.root.join("world.dmb"),
				defines: vec![],
				hot_reload: true
			};
			let commands = start(options, Arc::new(Output::plain(|_| {})), inputs, 1);
			let worker = Worker {
				project,
				commands,
				events,
				world: 0
			};
			worker.connect();
			worker.next("watching", |event| matches!(event, Event::Watching).then_some(()));
			worker
		}

		fn connect(&self) {
			self.commands
				.send(Command::Connected {
					byond: BYOND,
					world: self.world
				})
				.unwrap();
		}

		fn reboot(&mut self) {
			self.world += 1;
			self.connect();
		}

		fn next<T>(&self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
			loop {
				match self.events.recv_timeout(Duration::from_secs(30)) {
					Ok(Input::Code { event, .. }) => {
						if let Event::Failed(why) = &event {
							panic!("the worker failed waiting for {what}: {why}");
						}
						if let Some(found) = wanted(&event) {
							return found;
						}
					}
					Ok(_) => {}
					Err(_) => panic!("no {what} from the worker")
				}
			}
		}

		fn prepared(&self) -> Prepared {
			self.next("reload", |event| match event {
				Event::Reload {
					request,
					summary,
					world,
					texts,
					macros,
					..
				} => Some(Prepared {
					summary: summary.text(&[]),
					plan: format!("{:#?}", request.plan),
					line_moves: request
						.plan
						.line_moves
						.iter()
						.map(|moved| (moved.proc.to_string(), moved.lines.clone()))
						.collect(),
					world: *world,
					texts: texts.clone(),
					macros: macros.as_deref().map(names)
				}),
				Event::NotReloaded { summary, refused, .. } => panic!("not reloaded: {summary}: {refused:?}"),
				Event::NothingChanged { .. } => panic!("nothing changed"),
				_ => None
			})
		}

		fn applied(&self, restored: bool) {
			self.commands.send(Command::Reloaded(true)).unwrap();
			if restored {
				self.next("ready", |event| matches!(event, Event::Ready).then_some(()));
			} else {
				self.next("looked", |event| matches!(event, Event::Looked).then_some(()));
			}
		}

		fn nothing_changed(&self) -> Option<Texts> {
			let texts = self.next("no changes", |event| match event {
				Event::NothingChanged { texts, .. } => Some(texts.clone()),
				Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
				Event::NotReloaded { summary, refused, .. } => panic!("not reloaded: {summary}: {refused:?}"),
				_ => None
			});
			self.next("looked", |event| matches!(event, Event::Looked).then_some(()));
			texts
		}

		fn write(&self, file: &str, text: &str) {
			self.project.write(&format!("code/{file}.dm"), text);
		}

		fn parses(&self) -> usize {
			let dme = self.project.dme();
			PARSES.lock().unwrap().iter().filter(|parsed| **parsed == dme).count()
		}

		fn full_plan(&self, before: &[(&str, &str)], changed: &[&str], restarted: bool) -> String {
			let options = ParseOptions {
				defines: vec![],
				byond: Some(BYOND)
			};
			let now: Vec<(String, String)> = FILES
				.iter()
				.map(|file| {
					(
						file.to_string(),
						std::fs::read_to_string(self.project.root.join(format!("code/{file}.dm"))).unwrap()
					)
				})
				.collect();
			let aside = Project::new(&format!("aside-{}", self.project.root.file_name().unwrap().to_string_lossy()), &[]);
			aside.write("world.dme", &std::fs::read_to_string(self.project.dme()).unwrap());
			for (file, text) in &now {
				let was = before.iter().find(|(name, _)| name == file).map_or(text.as_str(), |(_, text)| text);
				aside.write(&format!("code/{file}.dm"), was);
			}
			let old = Snapshot::parse(&aside.dme(), &options).unwrap();
			for (file, text) in &now {
				aside.write(&format!("code/{file}.dm"), text);
			}
			let new = Snapshot::parse(&aside.dme(), &options).unwrap();
			let changed: HashSet<PathBuf> = changed.iter().map(|file| PathBuf::from(format!("code/{file}.dm"))).collect();
			let changes = diff(&old, &new, Some(&changed));
			format!("{:#?}", reload::request(&changes, &old, vec![], SourceGlobals::default(), restarted).plan)
		}
	}

	fn body(name: &str, statement: &str) -> String {
		format!("/proc/{name}()\n\t{statement}\n/proc/below_{name}()\n\treturn 0\n")
	}

	#[test]
	fn files_saved_together_are_each_parsed_on_their_own() {
		let worker = Worker::start("together");
		assert_eq!(worker.parses(), 1);
		let original = body("a", "return 1");

		worker.write("a", &body("a", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.write("b", &body("b", "world.log << 1\n\treturn 2"));
		worker.write("c", &body("c", "return 2"));
		worker.applied(false);
		let reload = worker.prepared();
		assert_eq!(reload.summary, "reloaded /b, /c; updated line numbers for 1 other proc");
		assert_eq!(
			reload.plan,
			worker.full_plan(&[("b", &body("b", "return 1")), ("c", &body("c", "return 1"))], &["b", "c"], false)
		);
		assert_eq!(worker.parses(), 1);

		worker.write("b", &body("b", "return 3"));
		worker.write("c", &(body("c", "return 2") + "/proc/more()\n\treturn 1\n"));
		worker.applied(false);
		assert_eq!(
			worker.prepared().summary,
			"reloaded /b; added /more; updated line numbers for 1 other proc"
		);
		assert_eq!(worker.parses(), 2);

		for file in FILES {
			let more = if file == "c" { "/proc/more()\n\treturn 1\n" } else { "" };
			worker.write(file, &(body(file, "return 4") + more));
		}
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "reloaded 9 procs");
		assert_eq!(worker.parses(), 3);
		for file in &FILES[..MOST_ALONE] {
			let more = if *file == "c" { "/proc/more()\n\treturn 1\n" } else { "" };
			worker.write(file, &(body(file, "return 5") + more));
		}
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "reloaded 8 procs");
		assert_eq!(worker.parses(), 3);

		worker.write("a", &body("a", "switch(1)\n\t\tif(rand())\n\t\t\treturn 1"));
		worker.applied(false);
		let refused = |worker: &Worker| {
			worker.next("refusal", |event| match event {
				Event::NotReloaded { refused, .. } => Some(refused.iter().map(|refusal| refusal.path.clone()).collect::<Vec<_>>()),
				Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
				_ => None
			})
		};
		assert_eq!(refused(&worker), ["/a"]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		assert_eq!(worker.parses(), 3);
		worker.write("b", &body("b", "return 6"));
		assert_eq!(refused(&worker), ["/a"]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		assert_eq!(worker.parses(), 4);
		worker.write("a", &original);
		assert_eq!(worker.prepared().summary, "reloaded /a, /b");
		assert_eq!(worker.parses(), 5);

		worker.commands.send(Command::Defines(vec![("FLAG".to_owned(), None)])).unwrap();
		worker.applied(false);
		let macros = worker.next("macros", |event| match event {
			Event::Reload { macros: Some(macros), .. } | Event::NothingChanged { macros: Some(macros), .. } => Some(names(macros)),
			_ => None
		});
		assert_eq!(macros, ["FLAG"]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		assert_eq!(worker.parses(), 6);
		worker.write("a", &body("a", "return 7"));
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.write("b", &body("b", "return 7"));
		worker.write("c", &(body("c", "return 7") + "/proc/more()\n\treturn 1\n"));
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "reloaded /b, /c");
		worker.applied(false);
		assert_eq!(worker.parses(), 6);
	}

	#[test]
	fn a_reload_brings_the_macros_its_source_changed() {
		let worker = Worker::start("reload-macros");
		worker.write("a", &format!("#define ADDED 2\n{}", body("a", "return ADDED")));
		assert_eq!(worker.prepared().macros, Some(vec!["ADDED".to_owned()]));
		worker.applied(false);
		worker.write("a", &format!("#define ADDED 2\n{}", body("a", "return ADDED + 1")));
		assert_eq!(worker.prepared().macros, None);
		worker.applied(false);
		worker.write("b", &format!("{}#define UNUSED 3\n", body("b", "return 1")));
		let unused = worker.next("no changes", |event| match event {
			Event::NothingChanged { macros, .. } => Some(macros.as_deref().map(names)),
			Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
			_ => None
		});
		assert_eq!(unused, Some(vec!["ADDED".to_owned(), "UNUSED".to_owned()]));
	}

	#[test]
	fn a_reload_says_what_text_it_read() {
		let worker = Worker::start("texts");
		let path = worker.project.root.join("code/a.dm");
		let lines = |text: &str| Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		let read = body("a", "world.log << 2\n\treturn 2");
		worker.write("a", &read);
		let first = worker.prepared();
		let again = body("a", "world.log << 3\n\tworld.log << 3\n\treturn 3");
		worker.write("a", &again);
		assert_eq!(first.texts, Some(Texts::from([(path.clone(), lines(&read))])));
		worker.applied(false);
		assert_eq!(worker.prepared().texts, Some(Texts::from([(path, lines(&again))])));
	}

	#[test]
	fn a_save_with_nothing_to_reload_says_what_text_it_read() {
		let worker = Worker::start("texts-unchanged");
		let path = worker.project.root.join("code/a.dm");
		let text = body("a", "return 1 // one");
		worker.write("a", &text);
		let lines = Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		assert_eq!(worker.nothing_changed(), Some(Texts::from([(path, lines)])));
	}

	fn refused(worker: &Worker) -> Vec<String> {
		worker.next("refusal", |event| match event {
			Event::NotReloaded { refused, .. } => Some(refused.iter().map(|refusal| refusal.path.clone()).collect()),
			Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
			_ => None
		})
	}

	#[test]
	fn a_save_after_a_refusal_reads_the_files_saved_with_it() {
		let worker = Worker::start("after-refusal");
		let lines = |text: &str| Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		let original = |file: &str| body(file, "return 1");
		let a = format!("// above\n{}", original("a"));
		worker.write("a", &a);
		worker.write("b", &body("b", "return ("));
		assert_eq!(refused(&worker), [""]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.write("b", &original("b"));
		let reload = worker.prepared();
		assert_eq!(
			reload.plan,
			worker.full_plan(&[("a", &original("a")), ("b", &original("b"))], &["a", "b"], false)
		);
		let root = &worker.project.root;
		assert_eq!(
			reload.texts,
			Some(Texts::from([
				(root.join("code/a.dm"), lines(&a)),
				(root.join("code/b.dm"), lines(&original("b")))
			]))
		);
	}

	#[test]
	fn a_refused_reboot_names_the_files_the_world_runs_as_built() {
		let mut worker = Worker::start("refused-reboot-built");
		let built = |worker: &Worker| {
			let mut built = worker.next("refusal", |event| match event {
				Event::NotReloaded { built, .. } => Some(built.clone()),
				Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
				_ => None
			});
			built.sort();
			built
		};
		worker.write("a", &format!("// above\n{}", body("a", "return 1")));
		worker.prepared();
		worker.write("b", &body("b", "switch(1)\n\t\tif(rand())\n\t\t\treturn 1"));
		worker.applied(false);
		assert_eq!(built(&worker), Vec::<PathBuf>::new());
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.reboot();
		let root = &worker.project.root;
		assert_eq!(built(&worker), [root.join("code/a.dm"), root.join("code/b.dm")]);
	}

	#[test]
	fn a_save_after_a_refused_reboot_reads_the_files_saved_before_it() {
		let mut worker = Worker::start("after-refused-reboot");
		let lines = |text: &str| Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		let original = |file: &str| body(file, "return 1");
		let a = format!("// above\n{}", original("a"));
		worker.write("a", &a);
		assert_eq!(worker.prepared().summary, "updated line numbers for 2 other procs");
		worker.write("b", &body("b", "switch(1)\n\t\tif(rand())\n\t\t\treturn 1"));
		worker.applied(false);
		assert_eq!(refused(&worker), ["/b"]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.reboot();
		assert_eq!(refused(&worker), ["/b"]);
		worker.next("ready", |event| matches!(event, Event::Ready).then_some(()));
		worker.write("b", &original("b"));
		let reload = worker.prepared();
		assert_eq!(
			reload.plan,
			worker.full_plan(&[("a", &original("a")), ("b", &original("b"))], &["a", "b"], false)
		);
		let root = &worker.project.root;
		assert_eq!(
			reload.texts,
			Some(Texts::from([
				(root.join("code/a.dm"), lines(&a)),
				(root.join("code/b.dm"), lines(&original("b")))
			]))
		);
	}

	#[test]
	fn a_reboot_restores_edits_to_bodies_from_their_files() {
		let mut worker = Worker::start("reboot");
		let original = |file: &str| body(file, "return 1");

		worker.write("a", &body("a", "world.log << 1\n\treturn 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a; updated line numbers for 1 other proc");
		worker.write("b", &body("b", "return 2"));
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "reloaded /b");
		worker.applied(false);
		worker.reboot();
		let restored = worker.prepared();
		assert_eq!(restored.world, 1);
		assert_eq!(restored.summary, "reloaded /a, /b; updated line numbers for 1 other proc");
		assert_eq!(
			restored.plan,
			worker.full_plan(&[("a", &original("a")), ("b", &original("b"))], &["a", "b"], true)
		);
		worker.applied(true);
		assert_eq!(worker.parses(), 1);
		worker.write("a", &body("a", "world.log << 1\n\treturn 3"));
		assert_eq!(worker.prepared().summary, "reloaded /a");
		assert_eq!(worker.parses(), 1);

		worker.write("c", &(original("c") + "/proc/more()\n\treturn 1\n"));
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "added /more");
		worker.applied(false);
		assert_eq!(worker.parses(), 2);
		worker.write("d", &body("d", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /d");
		worker.applied(false);
		worker.reboot();
		let restored = worker.prepared();
		assert_eq!(
			restored.summary,
			"reloaded /a, /b, /d; added /more; updated line numbers for 1 other proc"
		);
		let before = [("a", original("a")), ("b", original("b")), ("c", original("c")), ("d", original("d"))];
		let before: Vec<(&str, &str)> = before.iter().map(|(file, text)| (*file, text.as_str())).collect();
		assert_eq!(restored.plan, worker.full_plan(&before, &["a", "b", "c", "d"], true));
		worker.applied(true);
		assert_eq!(worker.parses(), 3);
	}

	#[test]
	fn a_reboot_refuses_a_body_as_its_files_parse_did() {
		let mut worker = Worker::start("reboot-refused");
		worker.write("a", &body("a", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.write("b", &body("b", "switch(1)\n\t\tif(rand())\n\t\t\treturn 1"));
		worker.applied(false);
		let refused = |worker: &Worker| {
			worker.next("refusal", |event| match event {
				Event::NotReloaded { refused, .. } => Some(refused.iter().map(|refusal| refusal.path.clone()).collect::<Vec<_>>()),
				Event::Reload { summary, .. } => panic!("reloaded: {}", summary.text(&[])),
				_ => None
			})
		};
		assert_eq!(refused(&worker), ["/b"]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.reboot();
		assert_eq!(refused(&worker), ["/b"]);
		worker.next("ready", |event| matches!(event, Event::Ready).then_some(()));
		assert_eq!(worker.parses(), 1);
		worker.write("b", &body("b", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a, /b");
		assert_eq!(worker.parses(), 2);
	}

	#[test]
	fn a_reboot_uses_the_last_full_parse_while_no_file_has_changed() {
		let mut worker = Worker::start("reuse");
		let original = |file: &str| body(file, "return 1");
		worker.write("a", &body("a", "world.log << 1\n\treturn 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a; updated line numbers for 1 other proc");
		worker.write("c", &(original("c") + "/proc/more()\n\treturn 1\n"));
		worker.applied(false);
		assert_eq!(worker.prepared().summary, "added /more");
		worker.applied(false);
		assert_eq!(worker.parses(), 2);
		let before = [("a", original("a")), ("c", original("c"))];
		let before: Vec<(&str, &str)> = before.iter().map(|(file, text)| (*file, text.as_str())).collect();
		for world in 1..=2 {
			worker.reboot();
			let restored = worker.prepared();
			assert_eq!(restored.world, world);
			assert_eq!(restored.summary, "reloaded /a; added /more; updated line numbers for 1 other proc");
			assert_eq!(restored.plan, worker.full_plan(&before, &["a", "c"], true));
			worker.applied(true);
			assert_eq!(worker.parses(), 2);
		}

		worker.write("d", &body("d", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /d");
		worker.applied(false);
		assert_eq!(worker.parses(), 2);
		worker.reboot();
		let restored = worker.prepared();
		assert_eq!(restored.summary, "reloaded /a, /d; added /more; updated line numbers for 1 other proc");
		assert_eq!(worker.parses(), 3);

		worker.write("e", &body("e", "return 2"));
		worker.reboot();
		worker.commands.send(Command::Reloaded(true)).unwrap();
		let restored = worker.prepared();
		assert_eq!(restored.world, 4);
		assert_eq!(
			restored.summary,
			"reloaded /a, /d, /e; added /more; updated line numbers for 1 other proc"
		);
		assert_eq!(worker.parses(), 4);

		worker.commands.send(Command::Defines(vec![("FLAG".to_owned(), None)])).unwrap();
		worker.reboot();
		worker.commands.send(Command::Reloaded(true)).unwrap();
		let restored = worker.prepared();
		assert_eq!(restored.world, 5);
		assert_eq!(worker.parses(), 5);
		worker.applied(true);
		worker.nothing_changed();
		worker.nothing_changed();
		assert_eq!(worker.parses(), 5);

		worker.commands.send(Command::Defines(vec![("OTHER".to_owned(), None)])).unwrap();
		worker.nothing_changed();
		assert_eq!(worker.parses(), 6);
		worker.reboot();
		let restored = worker.prepared();
		assert_eq!(restored.world, 6);
		assert_eq!(
			restored.summary,
			"reloaded /a, /d, /e; added /more; updated line numbers for 1 other proc"
		);
		worker.applied(true);
		assert_eq!(worker.parses(), 6);
	}

	#[test]
	fn a_reboot_parses_for_a_file_saved_and_not_looked_at() {
		let mut worker = Worker::start("unseen");
		let lines = |text: &str| Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		let a = body("a", "return 2");
		let b = body("b", "world.log << 1\n\treturn 2");
		worker.write("a", &a);
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.applied(false);
		worker.reboot();
		assert_eq!(worker.prepared().summary, "reloaded /a");
		assert_eq!(worker.parses(), 1);
		worker.write("b", &b);
		worker.reboot();
		worker.commands.send(Command::Reloaded(true)).unwrap();
		let restored = worker.prepared();
		assert_eq!(restored.world, 2);
		assert_eq!(restored.summary, "reloaded /a, /b; updated line numbers for 1 other proc");
		let root = &worker.project.root;
		assert_eq!(
			restored.texts,
			Some(Texts::from([(root.join("code/a.dm"), lines(&a)), (root.join("code/b.dm"), lines(&b))]))
		);
		assert_eq!(worker.parses(), 2);
		worker.applied(true);
	}

	#[test]
	fn a_reboot_shifts_lines_for_an_unseen_proc_insertion() {
		let stepping = "/proc/leaf(x)\n\tvar/y = x + 1\n\treturn y * 2\n\n/proc/middle(a)\n\tvar/r = leaf(a)\n\treturn r\n";
		let mut worker = Worker::start_with("unseen-insert", &[("stepping.dm", stepping)]);
		let lines = |text: &str| Some(text.lines().map(str::to_owned).collect::<Vec<_>>());
		let a = body("a", "return 2");
		let inserted = format!("/proc/above()\n\treturn 1\n\n{stepping}");
		worker.write("a", &a);
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.applied(false);
		worker.reboot();
		assert_eq!(worker.prepared().summary, "reloaded /a");
		assert_eq!(worker.parses(), 1);
		worker.project.write("stepping.dm", &inserted);
		worker.reboot();
		worker.commands.send(Command::Reloaded(true)).unwrap();
		let restored = worker.prepared();
		assert_eq!(restored.world, 2);
		assert_eq!(restored.summary, "reloaded /a; added /above; updated line numbers for 2 other procs");
		let mut moves = restored.line_moves;
		moves.sort_by(|left, right| left.0.cmp(&right.0));
		assert_eq!(moves, [
			("/leaf".to_owned(), vec![(2, 5), (3, 6)]),
			("/middle".to_owned(), vec![(6, 9), (7, 10)])
		]);
		let root = &worker.project.root;
		assert_eq!(
			restored.texts,
			Some(Texts::from([
				(root.join("code/a.dm"), lines(&a)),
				(root.join("stepping.dm"), lines(&inserted))
			]))
		);
		assert_eq!(worker.parses(), 2);
		worker.applied(true);
	}

	#[test]
	fn a_type_edit_with_no_code_to_compile_is_sent() {
		let worker = Worker::start("types");
		let types = "/obj/layered\n\tlayer = 7\n/datum/pa\n\tvar/x = 1\n/datum/pb\n\tvar/x = 2\n/datum/pt\n\tparent_type = /datum/pa\n";
		let a = |types: &str| body("a", "return 1") + types;
		worker.write("a", &a(types));
		worker.prepared();
		worker.applied(false);
		let edits = [
			(types.to_owned(), types.replace("\tlayer = 7\n", "\t// layer = 7\n"), "builtin_inherited"),
			(
				types.replace("\tlayer = 7\n", "\t// layer = 7\n"),
				types
					.replace("\tlayer = 7\n", "\t// layer = 7\n")
					.replace("= /datum/pa\n", "= /datum/pb\n"),
				"reparented"
			)
		];
		for (before, after, field) in edits {
			let before = a(&before);
			worker.write("a", &a(&after));
			let reload = worker.prepared();
			assert_eq!(reload.plan, worker.full_plan(&[("a", &before)], &["a"], false));
			assert!(reload.plan.contains(&format!("{field}: [\n")), "no {field} in the plan: {}", reload.plan);
			worker.applied(false);
		}
	}

	#[test]
	fn the_parse_gives_the_macros_a_preprocessor_pass_gives() {
		let project = Project::new("macros", &[
			(
				"world.dme",
				"#define FIRST 1\n#define TWICE(x) ((x) * 2)\n#define GONE 3\n#undef GONE\n#define FIRST 2\n#define MANY(a, rest...) list(a, \
				 rest)\n#include \"code/code.dm\"\n"
			),
			(
				"code/code.dm",
				"#ifdef FLAG\n#define FLAGGED FLAG\n#endif\n#ifdef ABSENT\n#define NEVER 1\n#endif\n/proc/f()\n\treturn FIRST\n#define LAST \
				 \"text\"\n"
			)
		]);
		for byond in [None, Some((516, 1689)), Some((515, 1637))] {
			let options = ParseOptions {
				defines: vec![("FLAG".to_owned(), Some("7".to_owned())), ("BARE".to_owned(), None)],
				byond
			};
			let snapshot = Snapshot::parse(&project.dme(), &options).unwrap();
			let macros = source_macros(snapshot.macro_history().expect("the parse read all the code"));
			assert_eq!(macros, preprocessed_macros(&project.dme(), &options).unwrap());
			let texts: Vec<(&str, &str)> = macros.iter().map(|define| (define.name.as_str(), define.text.as_str())).collect();
			assert_eq!(texts, [
				("BARE", ""),
				("FIRST", "2"),
				("FLAG", "7"),
				("FLAGGED", "FLAG"),
				("LAST", "\"text\""),
				("MANY", "list(a, rest)"),
				("TWICE", "((x) * 2)")
			]);
			assert_eq!(macros[5].params, ["a", "rest..."]);
		}
	}

	#[test]
	fn a_parse_that_stopped_early_leaves_the_macros_to_a_preprocessor_pass() {
		let project = Project::new("macros-stopped", &[
			("world.dme", "#define BEFORE 1\n#include \"code/code.dm\"\n"),
			(
				"code/code.dm",
				"/proc/f()\n\treturn BEFORE\n)\n#define AFTER 2\n/proc/g()\n\treturn AFTER\n"
			)
		]);
		let options = ParseOptions::default();
		let snapshot = Snapshot::parse(&project.dme(), &options).unwrap();
		assert!(!snapshot.parse_errors().is_empty());
		assert!(snapshot.macro_history().is_none());
		let names: Vec<String> = preprocessed_macros(&project.dme(), &options)
			.unwrap()
			.into_iter()
			.map(|define| define.name)
			.collect();
		assert_eq!(names, ["AFTER", "BEFORE"]);
	}

	#[test]
	fn changed_files_are_found_by_their_directories() {
		let root = std::env::temp_dir().join(format!("auxtools-watched-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&root);
		let at = |seconds: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds);
		let write = |path: &str, time: SystemTime| {
			let path = root.join(path);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(&path, "").unwrap();
			std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
		};
		for file in ["world.dme", "code/a.dm", "code/b.dm", "code/sub/c.dm"] {
			write(file, at(0));
		}
		let files: Vec<PathBuf> = ["world.dme", "code/a.dm", "code/b.dm", "code/sub/c.dm", "code/new.dm"]
			.iter()
			.map(PathBuf::from)
			.collect();
		let mut watched = Watched::new(&root, &files, at(1));
		let changed = |watched: &mut Watched| {
			let mut changed: Vec<String> = watched.changed(&root).iter().map(|f| f.to_string_lossy().into_owned()).collect();
			changed.sort();
			changed
		};
		assert_eq!(changed(&mut watched), Vec::<String>::new());

		write("code/b.dm", at(5));
		write("code/sub/c.dm", at(5));
		write("code/new.dm", at(5));
		assert_eq!(changed(&mut watched), ["code/b.dm", "code/new.dm", "code/sub/c.dm"]);
		assert_eq!(changed(&mut watched), Vec::<String>::new());
		std::fs::remove_file(root.join("code/a.dm")).unwrap();
		assert_eq!(changed(&mut watched), ["code/a.dm"]);

		write("code/later.dm", at(0));
		watched.add(&root, Path::new("code/later.dm"), at(1));
		assert_eq!(changed(&mut watched), Vec::<String>::new());
		write("code/later.dm", at(9));
		assert_eq!(changed(&mut watched), ["code/later.dm"]);

		if cfg!(windows) {
			watched.add(&root, Path::new("code/SUB/C.dm"), at(1));
			write("code/sub/c.dm", at(12));
			assert_eq!(changed(&mut watched), ["code/SUB/C.dm", "code/sub/c.dm"]);
		}

		write("code/b.dm", at(20));
		write("code/during.dm", at(20));
		let mut watched = Watched::new(&root, &files[..3], at(19));
		watched.add(&root, Path::new("code/during.dm"), at(19));
		assert_eq!(changed(&mut watched), ["code/b.dm", "code/during.dm"]);
		assert_eq!(changed(&mut watched), Vec::<String>::new());
		let _ = std::fs::remove_dir_all(&root);
	}

	fn refusals(worker: &Worker) -> Vec<(Id, String)> {
		worker.next("refusals", |event| match event {
			Event::Refusals(refused) => Some(
				refused
					.iter()
					.map(|refusal| (refusal.id, refusal.file.clone().unwrap_or_default()))
					.collect()
			),
			_ => None
		})
	}

	#[test]
	fn an_edited_script_needs_a_rebuild_until_it_is_put_back() {
		let worker = Worker::start_with("script", &[("ui/macros.dms", "macro\n")]);
		let script = worker.project.root.join("ui/macros.dms");
		std::fs::write(&script, "macro\n\tF1 return \"say\"\n").unwrap();
		assert_eq!(refusals(&worker), [(Id::ScriptEdited, script.display().to_string())]);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		std::fs::write(&script, "macro\n").unwrap();
		assert_eq!(refusals(&worker), []);
	}

	#[test]
	fn saves_beside_an_edited_script_are_each_parsed_on_their_own() {
		let worker = Worker::start_with("script-beside", &[("ui/macros.dms", "macro\n")]);
		std::fs::write(worker.project.root.join("ui/macros.dms"), "macro\n\tF1 return \"say\"\n").unwrap();
		assert_eq!(refusals(&worker).len(), 1);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.write("a", &body("a", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /a");
		worker.applied(false);
		worker.write("b", &body("b", "return 2"));
		assert_eq!(worker.prepared().summary, "reloaded /b");
		worker.applied(false);
		assert_eq!(worker.parses(), 1);
	}

	#[test]
	fn a_rebuild_reports_only_the_problems_it_leaves() {
		let mut worker = Worker::start_with("script-rebuilt", &[("ui/macros.dms", "macro\n")]);
		std::fs::write(worker.project.root.join("ui/macros.dms"), "macro\n\tF1 return \"say\"\n").unwrap();
		assert_eq!(refusals(&worker).len(), 1);
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));
		worker.project.write("ui/more.dms", "macro\n");
		let dme = std::fs::read_to_string(worker.project.dme()).unwrap();
		worker.project.write("world.dme", &(dme + "#include \"ui/more.dms\"\n"));
		let both: Vec<Id> = refusals(&worker).into_iter().map(|(id, _)| id).collect();
		assert_eq!(both, [Id::ScriptsChanged, Id::ScriptEdited]);
		worker.project.write("world.dmb", "");
		worker.reboot();
		assert_eq!(refusals(&worker), []);
	}

	#[test]
	fn files_edited_after_the_build_are_found_without_hot_reload() {
		let project = Project::new("later", &[
			(
				"world.dme",
				"#include \"code/a.dm\"\n#include \"code/b.dm\"\n#include \"ui/macros.dms\"\n"
			),
			("code/a.dm", &body("a", "return 1")),
			("code/b.dm", &body("b", "return 1")),
			("ui/macros.dms", "macro\n"),
			("world.dmb", "")
		]);
		let now = SystemTime::now();
		for (file, ago) in [
			("world.dme", 60),
			("code/a.dm", 0),
			("code/b.dm", 60),
			("ui/macros.dms", 0),
			("world.dmb", 30)
		] {
			let file = std::fs::File::options().write(true).open(project.root.join(file)).unwrap();
			file.set_modified(now - Duration::from_secs(ago)).unwrap();
		}
		let (inputs, events) = mpsc::channel();
		let options = Options {
			dme: project.dme(),
			dmb: project.root.join("world.dmb"),
			defines: vec![],
			hot_reload: false
		};
		look_for_later_edits(options, BYOND, false, inputs, 7);
		match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 7,
				event: Event::Macros(macros)
			}) => assert!(macros.is_empty(), "expected no macros, got {:?}", macros),
			_ => panic!("expected empty macro table before outdated files")
		}
		match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 7,
				event: Event::Outdated(files)
			}) => assert_eq!(files, ["code/a.dm", "ui/macros.dms"]),
			_ => panic!("no files reported as edited after the build")
		}
	}

	#[test]
	fn later_edits_pass_delivers_project_macros_with_defines() {
		let project = Project::new("later_edits_macros", &[
			(
				"world.dme",
				concat!(
					"#define TWICE(x) ((x) * 2)\n",
					"#define REMOVED 1\n",
					"#undef REMOVED\n",
					"#ifdef EXTRA\n",
					"#include \"code/extra.dm\"\n",
					"#endif\n",
					"#if DM_VERSION == 516 && DM_BUILD == 1689\n",
					"#define BUILD_OK 1\n",
					"#endif\n",
					"#include \"code/a.dm\"\n"
				)
			),
			("code/a.dm", &body("a", "return 1")),
			("code/extra.dm", "#define FROM_EXTRA EXTRA\n"),
			("world.dmb", "")
		]);
		let now = SystemTime::now();
		for (file, ago) in [("world.dme", 60), ("code/a.dm", 60), ("code/extra.dm", 60), ("world.dmb", 0)] {
			let file = std::fs::File::options().write(true).open(project.root.join(file)).unwrap();
			file.set_modified(now - Duration::from_secs(ago)).unwrap();
		}
		let (inputs, events) = mpsc::channel();
		let options = Options {
			dme: project.dme(),
			dmb: project.root.join("world.dmb"),
			defines: vec![("EXTRA".to_owned(), Some("9".to_owned()))],
			hot_reload: false
		};
		look_for_later_edits(options, BYOND, false, inputs, 11);
		let macros = match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 11,
				event: Event::Macros(macros)
			}) => macros,
			_ => panic!("expected macros from later_edits pass")
		};
		let names: Vec<&str> = macros.iter().map(|m| m.name.as_str()).collect();
		assert!(names.contains(&"TWICE"), "missing TWICE: {:?}", names);
		assert!(names.contains(&"BUILD_OK"), "missing BUILD_OK: {:?}", names);
		assert!(names.contains(&"FROM_EXTRA"), "missing FROM_EXTRA: {:?}", names);
		assert!(!names.contains(&"REMOVED"), "unexpected REMOVED: {:?}", names);
		assert!(events.recv_timeout(Duration::from_millis(100)).is_err());
	}

	#[test]
	fn reboot_reuses_cached_built_statics_until_rebuild() {
		let project = Project::new("cached_built_statics", &[
			("world.dme", "#include \"code/one.dm\"\n#include \"code/two.dm\"\n"),
			("code/one.dm", "var/s = 1\n/proc/p_one()\n\tvar/static/s = 10\n\treturn s\n"),
			(
				"code/two.dm",
				"/datum/d\n\tvar/static/s = 2\n/proc/p_two()\n\tvar/static/s = 20\n\treturn s\n"
			),
			("world.dmb", "v1")
		]);
		let before = SystemTime::now() - Duration::from_secs(60);
		for file in ["world.dme", "code/one.dm", "code/two.dm", "world.dmb"] {
			let f = std::fs::File::options().write(true).open(project.root.join(file)).unwrap();
			f.set_modified(before).unwrap();
		}
		let (inputs, events) = mpsc::channel();
		let options = Options {
			dme: project.dme(),
			dmb: project.root.join("world.dmb"),
			defines: vec![],
			hot_reload: true
		};
		let commands = start(options, Arc::new(Output::plain(|_| {})), inputs, 1);
		let next_manifest = || loop {
			match events.recv_timeout(Duration::from_secs(30)) {
				Ok(Input::Code {
					event: Event::BuiltStatics(manifest),
					..
				}) => return manifest,
				Ok(Input::Code {
					event: Event::Failed(why), ..
				}) => panic!("worker failed: {why}"),
				Ok(_) => {}
				Err(_) => panic!("timed out waiting for BuiltStatics")
			}
		};
		let wait_watching = || loop {
			match events.recv_timeout(Duration::from_secs(30)) {
				Ok(Input::Code { event: Event::Watching, .. }) => return,
				Ok(Input::Code {
					event: Event::Failed(why), ..
				}) => panic!("worker failed: {why}"),
				Ok(_) => {}
				Err(_) => panic!("timed out waiting for Watching")
			}
		};

		commands.send(Command::Connected { byond: BYOND, world: 0 }).unwrap();
		let initial = next_manifest();
		wait_watching();

		project.write("world.dme", "#include \"code/two.dm\"\n#include \"code/one.dm\"\n");
		commands.send(Command::Connected { byond: BYOND, world: 1 }).unwrap();
		let on_reboot = next_manifest();
		assert_eq!(on_reboot, initial, "reboot without rebuild must reuse cached BuiltStatics");

		std::fs::write(project.root.join("world.dmb"), "v2").unwrap();
		let rebuilt_time = SystemTime::now() + Duration::from_secs(2);
		std::fs::File::options()
			.write(true)
			.open(project.root.join("world.dmb"))
			.unwrap()
			.set_modified(rebuilt_time)
			.unwrap();
		std::fs::remove_file(project.dme()).unwrap();
		commands.send(Command::Connected { byond: BYOND, world: 2 }).unwrap();
		loop {
			match events.recv_timeout(Duration::from_secs(30)) {
				Ok(Input::Code {
					event: Event::Changed(None), ..
				}) => break,
				Ok(Input::Code {
					event: Event::BuiltStatics(_),
					..
				}) => panic!("failed rebuild parse must not resend old BuiltStatics"),
				Ok(_) => {}
				Err(_) => panic!("timed out waiting for Changed(None) after failed rebuild parse")
			}
		}

		project.write("world.dme", "#include \"code/two.dm\"\n#include \"code/one.dm\"\n");
		commands.send(Command::Connected { byond: BYOND, world: 3 }).unwrap();
		let on_rebuild = next_manifest();
		assert_ne!(on_rebuild, initial, "rebuilt dmb must refresh BuiltStatics once parse succeeds");
	}

	#[test]
	fn passive_debugging_parses_local_scopes_while_non_debug_stays_preprocessor_only() {
		let project = Project::new("passive_scopes", &[
			("world.dme", "#define FLAG 1\n#include \"code/a.dm\"\n"),
			(
				"code/a.dm",
				"/proc/dup(a)\n\tif (a)\n\t\tvar/x = 1\n\t\treturn x\n\tif (!a)\n\t\tvar/x = 2\n\t\treturn x\n"
			),
			("world.dmb", "")
		]);
		let now = SystemTime::now();
		for (file, ago) in [("world.dme", 60), ("code/a.dm", 60), ("world.dmb", 0)] {
			let file = std::fs::File::options().write(true).open(project.root.join(file)).unwrap();
			file.set_modified(now - Duration::from_secs(ago)).unwrap();
		}
		let dme = std::path::absolute(project.dme()).unwrap();
		let parses_before = PARSES.lock().unwrap().iter().filter(|path| **path == dme).count();

		let (inputs, events) = mpsc::channel();
		let options = Options {
			dme: project.dme(),
			dmb: project.root.join("world.dmb"),
			defines: vec![],
			hot_reload: false
		};
		look_for_later_edits(options, BYOND, false, inputs, 1);
		match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 1,
				event: Event::Macros(macros)
			}) => assert!(names(&macros).contains(&"FLAG".to_owned())),
			_ => panic!("expected macros without SourceGlobals when parse_scopes is false")
		}
		assert!(events.recv_timeout(Duration::from_millis(100)).is_err());
		assert_eq!(PARSES.lock().unwrap().iter().filter(|path| **path == dme).count(), parses_before);

		let (inputs, events) = mpsc::channel();
		let options = Options {
			dme: project.dme(),
			dmb: project.root.join("world.dmb"),
			defines: vec![],
			hot_reload: false
		};
		look_for_later_edits(options, BYOND, true, inputs, 2);
		match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 2,
				event: Event::SourceGlobals(globals)
			}) => {
				assert_eq!(globals.local_scopes.len(), 1);
				assert_eq!(globals.local_scopes[0].proc.path, "/dup");
			}
			_ => panic!("expected SourceGlobals before Macros when parse_scopes is true")
		}
		match events.recv_timeout(Duration::from_secs(30)) {
			Ok(Input::Code {
				worker: 2,
				event: Event::Macros(macros)
			}) => assert!(names(&macros).contains(&"FLAG".to_owned())),
			_ => panic!("expected Macros after SourceGlobals when parse_scopes is true")
		}
		assert_eq!(PARSES.lock().unwrap().iter().filter(|path| **path == dme).count(), parses_before + 1);
	}

	#[test]
	fn worker_delivers_updated_local_scopes_across_save_line_move_and_reboot() {
		let initial = "/proc/dup(a)\n\tif (a)\n\t\tvar/x = 1\n\t\treturn x\n\tif (!a)\n\t\tvar/x = 2\n\t\treturn x\n";
		let mut worker = Worker::start_with("scopes-lifecycle", &[("code/dup.dm", initial)]);

		worker.project.write("code/dup.dm", &format!("\n\n{}", initial));
		let line_only = worker.next("line-only reload", |event| match event {
			Event::Reload { request, .. } => Some(request.source_globals.local_scopes.clone()),
			_ => None
		});
		let lines: Vec<u32> = line_only
			.iter()
			.find(|entry| entry.proc.path == "/dup")
			.unwrap()
			.declarations
			.iter()
			.map(|decl| decl.line)
			.collect();
		assert_eq!(lines, [5, 8]);
		worker.commands.send(Command::Reloaded(true)).unwrap();
		worker.next("looked", |event| matches!(event, Event::Looked).then_some(()));

		worker.reboot();
		let built_scopes = worker.next("built scopes on reboot", |event| match event {
			Event::SourceGlobals(globals) => Some(globals.local_scopes.clone()),
			_ => None
		});
		let built_lines: Vec<u32> = built_scopes
			.iter()
			.find(|entry| entry.proc.path == "/dup")
			.unwrap()
			.declarations
			.iter()
			.map(|decl| decl.line)
			.collect();
		assert_eq!(built_lines, [3, 6]);

		let restored_scopes = worker.next("restored reload on reboot", |event| match event {
			Event::Reload { request, .. } => Some(request.source_globals.local_scopes.clone()),
			_ => None
		});
		let restored_lines: Vec<u32> = restored_scopes
			.iter()
			.find(|entry| entry.proc.path == "/dup")
			.unwrap()
			.declarations
			.iter()
			.map(|decl| decl.line)
			.collect();
		assert_eq!(restored_lines, [5, 8]);
		worker.commands.send(Command::Reloaded(true)).unwrap();
		worker.next("ready", |event| matches!(event, Event::Ready).then_some(()));
	}

	#[test]
	fn rebuild_sends_local_scopes_and_macros_before_ready() {
		let mut worker = Worker::start_with("rebuild-scopes-order", &[(
			"code/a.dm",
			"/proc/dup(c)\n\tif (c)\n\t\tvar/x = 1\n\tif (!c)\n\t\tvar/x = 2\n\treturn 0\n"
		)]);
		worker.project.write(
			"code/a.dm",
			"#define REBUILT_MACRO 1\n\n/proc/dup(c)\n\tif (c)\n\t\tvar/x = 1\n\tif (!c)\n\t\tvar/x = 2\n\treturn 0\n"
		);
		worker.project.write("world.dmb", "rebuilt");
		worker.reboot();

		let mut saw_globals = false;
		let mut saw_macros = false;
		loop {
			match worker.events.recv_timeout(Duration::from_secs(30)).unwrap() {
				Input::Code {
					event: Event::SourceGlobals(globals),
					..
				} => {
					let lines: Vec<u32> = globals
						.local_scopes
						.iter()
						.find(|entry| entry.proc.path == "/dup")
						.unwrap()
						.declarations
						.iter()
						.map(|decl| decl.line)
						.collect();
					assert_eq!(lines, [5, 7]);
					saw_globals = true;
				}
				Input::Code { event: Event::Macros(_), .. } => {
					assert!(saw_globals, "expected SourceGlobals before Macros on rebuild");
					saw_macros = true;
				}
				Input::Code { event: Event::Ready, .. } => {
					assert!(saw_globals, "expected SourceGlobals before Ready on rebuild");
					assert!(saw_macros, "expected Macros before Ready on rebuild");
					break;
				}
				_ => {}
			}
		}
	}
}
