"use strict";

const childProcess = require("child_process");
const crypto = require("crypto");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");
const { evaluatableExpression } = require("./expression");
const { UnsavedFiles } = require("./unsaved");
const buildFlags = require("./buildflags");
const langclient = require("./langclient");
const { confined } = require("./report");
const { logFailure } = require("./requests");

const DEBUG_TYPE = "auxtools";

function settings() {
	return vscode.workspace.getConfiguration("auxtools");
}

function notifies(kind) {
	const chosen = settings().get("notifications") || {};
	return chosen[kind] !== false;
}

function launcherPath(context) {
	const configured = settings().get("launcherPath");
	if (configured) {
		return configured;
	}
	const exe = process.platform === "win32" ? "auxtools.exe" : "auxtools";
	return path.join(context.extensionPath, "bin", process.platform, exe);
}

function ensureExecutable(file) {
	if (process.platform === "win32") {
		return;
	}
	try {
		fs.accessSync(file, fs.constants.X_OK);
	} catch {
		try {
			fs.chmodSync(file, 0o755);
		} catch {
		}
	}
}

function exposeLauncher(context) {
	const collection = context.environmentVariableCollection;
	collection.clear();
	if (!settings().get("addToTerminalPath")) {
		return;
	}
	const launcher = launcherPath(context);
	if (!fs.existsSync(launcher)) {
		return;
	}
	ensureExecutable(launcher);
	collection.description = "Adds the auxtools launcher directory to PATH.";
	collection.prepend("PATH", path.dirname(launcher) + path.delimiter);
}

async function findFiles(extension, folder) {
	const glob = `**/*${extension}`;
	const pattern = folder ? new vscode.RelativePattern(folder, glob) : glob;
	const found = await vscode.workspace.findFiles(pattern, "**/node_modules/**", 50);
	const score = (uri) => {
		const owner = vscode.workspace.getWorkspaceFolder(uri);
		const named = owner && path.basename(uri.fsPath, extension) === owner.name ? 0 : 1;
		return [named, uri.fsPath.split(/[\\/]/).length];
	};
	return found.sort((a, b) => {
		const [x, y] = [score(a), score(b)];
		return x[0] - y[0] || x[1] - y[1] || a.fsPath.localeCompare(b.fsPath);
	});
}

async function pickWorldFile(folder) {
	const current = await langclient.environment(vscode, folder);
	if (current && fs.existsSync(current.dmb)) {
		return vscode.Uri.file(current.dmb);
	}
	const found = await findFiles(".dmb", folder);
	if (found.length === 0) {
		vscode.window.showErrorMessage("No .dmb file found in the workspace. Build the world first with Tasks: Run Build Task.");
		return undefined;
	}
	if (found.length === 1) {
		return found[0];
	}
	const picked = await vscode.window.showQuickPick(
		found.map((uri) => ({ label: vscode.workspace.asRelativePath(uri), uri })),
		{ placeHolder: "Select a world" }
	);
	return picked && picked.uri;
}

function listWorlds(context) {
	const launcher = launcherPath(context);
	ensureExecutable(launcher);
	return new Promise((resolve, reject) => {
		childProcess.execFile(launcher, ["list", "--json"], { timeout: 30000 }, (error, stdout) => {
			if (error) {
				reject(error);
				return;
			}
			try {
				resolve(JSON.parse(stdout));
			} catch (e) {
				reject(e);
			}
		});
	});
}

async function pickWorld(context) {
	let worlds;
	try {
		worlds = await listWorlds(context);
	} catch (e) {
		vscode.window.showErrorMessage(`Could not list running worlds: ${e.message}`);
		return undefined;
	}
	if (worlds.length === 0) {
		vscode.window.showErrorMessage("No running worlds found with the auxtools debug library loaded. Start a world with the auxtools launcher.");
		return undefined;
	}
	const items = worlds.map((world) => ({
		label: world.dmb ? path.basename(world.dmb) : world.program,
		description: `PID ${world.pid}`,
		detail: world.dmb || world.args.join(" "),
		pid: String(world.pid),
	}));
	if (items.length === 1) {
		return items[0].pid;
	}
	const picked = await vscode.window.showQuickPick(items, { placeHolder: "Select a world" });
	return picked && picked.pid;
}

function launchConfiguration(dmb, name) {
	return {
		type: DEBUG_TYPE,
		request: "launch",
		name: name || `Debug ${path.basename(dmb)}`,
		dmb,
		server: "dreamdaemon",
	};
}

class ConfigurationProvider {
	constructor(context) {
		this.context = context;
	}

	async provideDebugConfigurations(folder) {
		if (langclient.installed(vscode)) {
			return [
				{
					...launchConfiguration("${workspaceFolder}/${command:dreammaker.getFilenameDmb}", "Debug in DreamDaemon"),
					dme: "${workspaceFolder}/${command:dreammaker.getFilenameDme}",
					preLaunchTask: "dm: build - ${command:dreammaker.getFilenameDme}",
				},
			];
		}
		const found = await findFiles(".dmb", folder);
		const dmb = found.length > 0 ? found[0].fsPath : "${workspaceFolder}/${workspaceFolderBasename}.dmb";
		return [launchConfiguration(dmb, "Debug in DreamDaemon")];
	}

	async resolveDebugConfiguration(folder, config) {
		if (!config.type && !config.request && !config.name) {
			const dmb = await pickWorldFile(folder);
			if (!dmb) {
				return undefined;
			}
			config = launchConfiguration(dmb.fsPath);
		}
		if (config.request === "launch" && !config.dmb && !config.dme) {
			const current = await langclient.environment(vscode, folder);
			if (current) {
				config.dmb = current.dmb;
				config.dme = current.dme;
			}
		}
		if (config.request === "attach" && !config.processId) {
			config.processId = await pickWorld(this.context);
			if (!config.processId) {
				return undefined;
			}
		}
		if (!config.byondPath && settings().get("byondPath")) {
			config.byondPath = settings().get("byondPath");
		}
		if (!config.debugLibrary && settings().get("debugLibrary")) {
			config.debugLibrary = settings().get("debugLibrary");
		}
		const flags = config.request === "launch" && (await buildFlags.api(vscode));
		if (flags) {
			config.buildFlags = buildFlags.launchFlags(flags, config);
		} else if (config.defines === undefined) {
			const selected = await buildFlags.selected(vscode);
			if (selected) {
				config.defines = selected;
			}
		}
		return config;
	}

	resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
		if (Array.isArray(config.defines)) {
			config.defines = config.defines.flatMap((define) => (/^\s*-D/.test(define) ? buildFlags.cliDefines(define) : define.trim() ? [define] : []));
		}
		return config;
	}
}

class AdapterFactory {
	constructor(context) {
		this.context = context;
	}

	createDebugAdapterDescriptor() {
		const launcher = launcherPath(this.context);
		if (!fs.existsSync(launcher)) {
			vscode.window.showErrorMessage(`auxtools launcher not found at ${launcher}.`);
			return undefined;
		}
		ensureExecutable(launcher);
		return new vscode.DebugAdapterExecutable(launcher, ["dap"]);
	}
}

async function attach() {
	await vscode.debug.startDebugging(undefined, {
		type: DEBUG_TYPE,
		request: "attach",
		name: "Attach to Running World",
	});
}

async function debugInDreamDaemon() {
	const editor = vscode.window.activeTextEditor;
	const folder = editor ? vscode.workspace.getWorkspaceFolder(editor.document.uri) : undefined;
	const dmb = await pickWorldFile(folder);
	if (!dmb) {
		return;
	}
	await vscode.debug.startDebugging(vscode.workspace.getWorkspaceFolder(dmb), launchConfiguration(dmb.fsPath));
}

async function followBuildFlags(context, log) {
	const flags = await buildFlags.api(vscode);
	if (!flags) {
		return;
	}
	const sessions = new Set();
	context.subscriptions.push(
		vscode.debug.onDidStartDebugSession((session) => {
			if (session.type === DEBUG_TYPE) {
				sessions.add(session);
			}
		}),
		vscode.debug.onDidTerminateDebugSession((session) => sessions.delete(session)),
		flags.onDidChangeFlags(() => {
			for (const session of sessions) {
				if (flags.buildsWithFlags(session.configuration.preLaunchTask)) {
					session
						.customRequest("auxtoolsBuildFlags", { flags: flags.current() })
						.then(undefined, logFailure(log, sessions, session, `Could not send build flags to "${session.name}"`));
				}
			}
		})
	);
}

function trackUnsavedFiles(context, log) {
	const unsaved = new UnsavedFiles();
	const sessions = new Set();
	const tell = (session, message) => {
		const failed = `Could not notify "${session.name}" that ${message.path} is ${message.unsaved ? "unsaved" : "saved"}`;
		session.customRequest("auxtoolsUnsaved", message).then(undefined, logFailure(log, sessions, session, failed));
	};
	const update = (document) => {
		const message = unsaved.changed(document);
		if (message) {
			sessions.forEach((session) => tell(session, message));
		}
	};
	context.subscriptions.push(
		vscode.workspace.onDidChangeTextDocument((event) => update(event.document)),
		vscode.workspace.onDidSaveTextDocument(update),
		vscode.workspace.onDidCloseTextDocument(update),
		vscode.debug.onDidStartDebugSession((session) => {
			if (session.type !== DEBUG_TYPE) {
				return;
			}
			vscode.workspace.textDocuments.forEach(update);
			sessions.add(session);
			unsaved.all().forEach((message) => tell(session, message));
		}),
		vscode.debug.onDidTerminateDebugSession((session) => sessions.delete(session))
	);
	vscode.workspace.textDocuments.forEach(update);
}

async function reconnectClients(session) {
	session = session || vscode.debug.activeDebugSession;
	if (!session || session.type !== DEBUG_TYPE) {
		vscode.window.showErrorMessage("No active auxtools debug session.");
		return;
	}
	try {
		const done = await session.customRequest("auxtoolsReconnect");
		if (done && done.rebooted) {
			vscode.window.showInformationMessage("Rebooting the DreamSeeker-hosted world.");
		} else if (done) {
			vscode.window.showInformationMessage(`Asked ${done.reconnected} ${done.reconnected === 1 ? "client" : "clients"} to reconnect.`);
		}
	} catch (e) {
		vscode.window.showErrorMessage(`Could not reconnect clients: ${e.message}`);
	}
}

async function reboot(given) {
	const session = given && given.customRequest ? given : vscode.debug.activeDebugSession;
	if (!session || session.type !== DEBUG_TYPE) {
		vscode.window.showErrorMessage("No active auxtools debug session.");
		return;
	}
	try {
		await session.customRequest("auxtoolsReboot");
	} catch (e) {
		vscode.window.showErrorMessage(`Could not reboot the world: ${e.message}`);
	}
}

class Profiles {
	constructor(context) {
		this.running = new Set();
		this.item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 49);
		this.item.text = "$(pulse) Profiling";
		this.item.tooltip = "Stop profiling and open the report.";
		this.item.command = "auxtools.profile";
		context.subscriptions.push(
			this.item,
			vscode.debug.onDidTerminateDebugSession((session) => {
				this.running.delete(session.id);
				this.show();
			}),
			vscode.debug.onDidChangeActiveDebugSession(() => this.show())
		);
	}

	show() {
		const session = vscode.debug.activeDebugSession;
		if (session && this.running.has(session.id)) {
			this.item.show();
		} else {
			this.item.hide();
		}
	}

	async toggle(given) {
		const session = given && given.customRequest ? given : vscode.debug.activeDebugSession;
		if (!session || session.type !== DEBUG_TYPE) {
			vscode.window.showErrorMessage("No active auxtools debug session.");
			return;
		}
		if (!this.running.has(session.id)) {
			try {
				await session.customRequest("auxtoolsProfile", { action: "start" });
			} catch (e) {
				vscode.window.showErrorMessage(`Could not start profiling: ${e.message}`);
				return;
			}
			this.running.add(session.id);
			this.show();
			return;
		}
		this.running.delete(session.id);
		this.show();
		try {
			const report = await session.customRequest("auxtoolsProfile", { action: "stop" });
			showProfile(session, report);
		} catch (e) {
			vscode.window.showErrorMessage(`Could not load profile: ${e.message}`);
		}
	}

	ended(event) {
		if (!this.running.delete(event.session.id)) {
			return;
		}
		this.show();
		vscode.window.showWarningMessage(`Profiling stopped because ${event.body.reason}. The profile was discarded.`);
	}
}

function showProfile(session, report) {
	const panel = vscode.window.createWebviewPanel("auxtoolsProfile", "Instruction timing", vscode.ViewColumn.Beside, {
		enableScripts: true,
		enableFindWidget: true,
		retainContextWhenHidden: true,
	});
	panel.webview.onDidReceiveMessage(async (message) => {
		if (message.command !== "open" || typeof message.file !== "string") {
			return;
		}
		const folders = [session.workspaceFolder, ...(vscode.workspace.workspaceFolders || [])].filter(Boolean);
		for (const folder of folders) {
			const file = vscode.Uri.joinPath(folder.uri, message.file);
			try {
				await vscode.workspace.fs.stat(file);
			} catch (e) {
				continue;
			}
			const line = Math.max(0, (message.line || 1) - 1);
			await vscode.window.showTextDocument(file, { viewColumn: vscode.ViewColumn.One, selection: new vscode.Range(line, 0, line, 0) });
			return;
		}
		vscode.window.showWarningMessage(`Source file not found: ${message.file}`);
	});
	panel.webview.html = confined(report.html);
}

async function offerAddress(address, started) {
	const message = started ? `The world started at ${address}.` : `The world is listening at ${address}.`;
	if ((await vscode.window.showInformationMessage(message, "Copy Address")) === "Copy Address") {
		await vscode.env.clipboard.writeText(address);
	}
}

const GUEST_NUMBERS = 2 ** 32;

async function joinAs(session) {
	await join(session, `Guest-${crypto.randomInt(GUEST_NUMBERS)}`);
}

async function join(session, ckey) {
	session = session || vscode.debug.activeDebugSession;
	if (!session || session.type !== DEBUG_TYPE) {
		vscode.window.showErrorMessage("No active auxtools debug session.");
		return;
	}
	try {
		const asked = { open: true, closeWithWorld: settings().get("closeDreamSeeker") !== false };
		const joined = await session.customRequest("auxtoolsJoin", ckey === undefined ? asked : { ...asked, ckey });
		if (!joined.opened) {
			await offerAddress(joined.address, false);
		}
	} catch (e) {
		vscode.window.showErrorMessage(`Could not join the world: ${e.message}`);
	}
}

async function worldStarted(event) {
	const { address, started, canJoin, hosted } = event.body;
	if (!started || !address || hosted || event.session.configuration.request !== "launch") {
		return;
	}
	if (canJoin && settings().get("autoJoin")) {
		await join(event.session);
		return;
	}
	if (!notifies("join")) {
		return;
	}
	if (!canJoin) {
		await offerAddress(address, true);
	} else if ((await vscode.window.showInformationMessage(`The world started at ${address}.`, "Join with DreamSeeker")) === "Join with DreamSeeker") {
		await join(event.session);
	}
}

function rebootOnly(problem) {
	return problem.until === "reboot";
}

const STATES = {
	reading: { text: "$(sync~spin) Reading source", tooltip: "Reading source for hot reload." },
	active: { text: "$(check) Hot reload", tooltip: "Save files to reload changes." },
	reloading: { text: "$(sync~spin) Reloading", tooltip: "Applying saved changes." },
	reloaded: { text: "$(check) Hot reload", tooltip: "Last reload: " },
	refused: {
		text: "$(warning) Rebuild needed",
		tooltip: "Rebuild and restart to apply the edits listed in the Problems panel.",
		background: "statusBarItem.warningBackground",
	},
	held: {
		text: "$(debug-restart) Reboot needed",
		tooltip: "Open the Problems panel to see which edits require a reboot.",
		background: "statusBarItem.warningBackground",
	},
	failed: { text: "$(error) Hot reload failed", tooltip: "Last hot reload failed: ", background: "statusBarItem.errorBackground" },
	off: { text: "$(circle-slash) Hot reload off", tooltip: "Hot reload is off: " },
};

class ReloadStatus {
	constructor(context) {
		this.sessions = new Map();
		this.item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
		this.item.command = "auxtools.menu";
		this.problems = vscode.languages.createDiagnosticCollection("auxtools");
		context.subscriptions.push(
			this.item,
			this.problems,
			vscode.debug.onDidStartDebugSession((session) => {
				if (session.type === DEBUG_TYPE) {
					this.sessions.set(session.id, {});
					this.show();
				}
			}),
			vscode.debug.onDidTerminateDebugSession((session) => {
				if (this.sessions.delete(session.id)) {
					this.problems.clear();
					this.show();
				}
			}),
			vscode.debug.onDidChangeActiveDebugSession(() => this.show())
		);
	}

	changed(event) {
		const { summary, problems } = event.body;
		let { state } = event.body;
		if (state === "refused" && problems && problems.length && problems.every(rebootOnly)) {
			state = "held";
		}
		const known = this.sessions.get(event.session.id) || {};
		this.sessions.set(event.session.id, { state, summary, said: known.said, shown: known.shown });
		this.refused(event.session, problems || []);
		this.show();
	}

	refused(session, problems) {
		const known = this.sessions.get(session.id);
		if (!problems.length) {
			if (known.shown) {
				this.problems.clear();
			}
			known.shown = false;
			known.said = undefined;
			return;
		}
		this.problems.clear();
		known.shown = true;
		const byFile = new Map();
		for (const problem of problems) {
			if (!problem.file) {
				continue;
			}
			const line = Math.max((problem.line || 1) - 1, 0);
			const diagnostic = new vscode.Diagnostic(
				new vscode.Range(line, 0, line, 1000),
				`${problem.message}. ${rebootOnly(problem) ? "Reboot" : "Rebuild"} required.`,
				vscode.DiagnosticSeverity.Warning
			);
			diagnostic.source = "hot reload";
			const uri = vscode.Uri.file(problem.file);
			const entry = byFile.get(uri.toString()) || [uri, []];
			entry[1].push(diagnostic);
			byFile.set(uri.toString(), entry);
		}
		for (const [uri, diagnostics] of byFile.values()) {
			this.problems.set(uri, diagnostics);
		}

		const said = problems.map((problem) => `${problem.message} (${problem.until})`).join("\n");
		if (!notifies("rebuild") || known.said === said) {
			return;
		}
		known.said = said;
		const more = problems.length > 1 ? `, and ${problems.length - 1} more` : "";
		const shown = (message, button) =>
			vscode.window.showWarningMessage(message, button, "Show Problems").then((action) => {
				if (action === "Reboot") {
					reboot(session);
				} else if (action === "Restart") {
					vscode.commands.executeCommand("workbench.action.debug.restart");
				} else if (action === "Show Problems") {
					vscode.commands.executeCommand("workbench.actions.view.problems");
				}
			});
		if (problems.every(rebootOnly)) {
			shown(`Reboot required: ${problems[0].message}${more}.`, "Reboot");
		} else {
			const first = problems.find((problem) => !rebootOnly(problem));
			shown(`Rebuild required: ${first.message}${more}.`, "Restart");
		}
	}

	show() {
		const session = vscode.debug.activeDebugSession;
		const known = session && this.sessions.get(session.id);
		if (!known) {
			this.item.hide();
			return;
		}
		const shown = STATES[known.state] || { text: "$(debug-alt) auxtools", tooltip: "" };
		this.item.text = shown.text;
		this.item.tooltip = `${shown.tooltip}${shown.tooltip.endsWith(": ") ? known.summary || "" : ""}\nClick for world actions.`.trim();
		this.item.backgroundColor = shown.background ? new vscode.ThemeColor(shown.background) : undefined;
		this.item.show();
	}

	state(session) {
		return (session && this.sessions.get(session.id)) || {};
	}
}

async function outdated(event) {
	const { files } = event.body;
	if (!files || !files.length || !notifies("outdated")) {
		return;
	}
	const named = files.slice(0, 3).join(", ") + (files.length > 3 ? `, and ${files.length - 3} more` : "");
	const message = `Files changed since the last build: ${named}. Rebuild and restart.`;
	if ((await vscode.window.showWarningMessage(message, "Restart")) === "Restart") {
		await vscode.commands.executeCommand("workbench.action.debug.restart");
	}
}

async function unavailable(event) {
	const { reason, detached } = event.body;
	if (detached) {
		vscode.window.showErrorMessage(`Debugger initialization failed: ${reason}. The world is running without debugging, and the debug session has detached.`);
		return;
	}
	const message = `Debugger initialization failed: ${reason}. The world is running without debugging or hot reload.`;
	if ((await vscode.window.showErrorMessage(message, "Stop")) === "Stop") {
		await vscode.debug.stopDebugging(event.session);
	}
}

async function worldMenu(status, profiles) {
	const session = vscode.debug.activeDebugSession;
	if (!session || session.type !== DEBUG_TYPE) {
		return;
	}
	const items = [
		{ label: "$(person-add) Join with DreamSeeker", run: () => join(session) },
		{ label: "$(person-add) Join with DreamSeeker as a New Guest", run: () => joinAs(session) },
		{ label: "$(plug) Reconnect Clients", run: () => reconnectClients(session) },
		{ label: "$(debug-restart) Restart", detail: "Run preLaunchTask, then restart the world", run: () => vscode.commands.executeCommand("workbench.action.debug.restart") },
		{ label: "$(refresh) Reboot World", run: () => reboot() },
		profiles.running.has(session.id)
			? { label: "$(pulse) Stop Profiling", detail: "Open report", run: () => profiles.toggle(session) }
			: { label: "$(pulse) Profile Instructions", run: () => profiles.toggle(session) },
		{ label: "$(debug-stop) Stop", run: () => vscode.commands.executeCommand("workbench.action.debug.stop") },
	];
	if (["refused", "held"].includes(status.state(session).state)) {
		items.unshift({ label: "$(warning) Show Problems", run: () => vscode.commands.executeCommand("workbench.actions.view.problems") });
	}
	const picked = await vscode.window.showQuickPick(items, { placeHolder: session.name });
	if (picked) {
		await picked.run();
	}
}

async function skinReloaded(event) {
	const { file, clients, hosted } = event.body;
	if (!clients || !notifies("reconnect")) {
		return;
	}
	const message = hosted
		? `Skin ${file} reloaded. Reboot the world to update DreamSeeker's interface.`
		: `Skin ${file} reloaded. ${clients} connected ${clients === 1 ? "client needs" : "clients need"} to reconnect to load the new interface.`;
	const action = hosted ? "Reboot" : "Reconnect";
	if ((await vscode.window.showInformationMessage(message, action)) === action) {
		await reconnectClients(event.session);
	}
}

async function scriptReloaded(event) {
	const { clients, hosted } = event.body;
	if (!clients || !notifies("reconnect")) {
		return;
	}
	const message = hosted
		? "Client script reloaded. Reboot the world to update DreamSeeker's script."
		: `Client script reloaded. ${clients} connected ${clients === 1 ? "client needs" : "clients need"} to reconnect to load the new script.`;
	const action = hosted ? "Reboot" : "Reconnect";
	if ((await vscode.window.showInformationMessage(message, action)) === action) {
		await reconnectClients(event.session);
	}
}

function activate(context) {
	const provider = new ConfigurationProvider(context);
	const status = new ReloadStatus(context);
	const profiles = new Profiles(context);
	const output = vscode.window.createOutputChannel("auxtools", { log: true });
	context.subscriptions.push(output);
	const log = (line) => output.error(line);
	trackUnsavedFiles(context, log);
	followBuildFlags(context, log);
	exposeLauncher(context);
	context.subscriptions.push(
		vscode.debug.registerDebugAdapterDescriptorFactory(DEBUG_TYPE, new AdapterFactory(context)),
		vscode.debug.registerDebugConfigurationProvider(DEBUG_TYPE, provider),
		vscode.debug.registerDebugConfigurationProvider(DEBUG_TYPE, provider, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
		vscode.commands.registerCommand("auxtools.debugDreamDaemon", debugInDreamDaemon),
		vscode.commands.registerCommand("auxtools.attach", attach),
		vscode.commands.registerCommand("auxtools.reconnectClients", () => reconnectClients()),
		vscode.commands.registerCommand("auxtools.join", () => join()),
		vscode.commands.registerCommand("auxtools.joinAs", () => joinAs()),
		vscode.commands.registerCommand("auxtools.reboot", reboot),
		vscode.commands.registerCommand("auxtools.menu", () => worldMenu(status, profiles)),
		vscode.commands.registerCommand("auxtools.profile", (session) => profiles.toggle(session)),
		vscode.workspace.onDidChangeConfiguration((event) => {
			if (event.affectsConfiguration("auxtools.launcherPath") || event.affectsConfiguration("auxtools.addToTerminalPath")) {
				exposeLauncher(context);
			}
		}),
		vscode.debug.onDidReceiveDebugSessionCustomEvent((event) => {
			if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsSkin") {
				skinReloaded(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsScript") {
				scriptReloaded(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsWorld") {
				worldStarted(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsReload") {
				status.changed(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsOutdated") {
				outdated(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsProfileEnded") {
				profiles.ended(event);
			} else if (event.session.type === DEBUG_TYPE && event.event === "auxtoolsUnavailable") {
				unavailable(event);
			}
		}),
		vscode.commands.registerCommand("auxtools.pickWorld", () => pickWorld(context)),
		vscode.languages.registerEvaluatableExpressionProvider(
			{ language: "dm" },
			{
				provideEvaluatableExpression(document, position) {
					return evaluatableExpression(vscode, document, position);
				},
			}
		)
	);
}

function deactivate() {}

module.exports = { activate, deactivate };
