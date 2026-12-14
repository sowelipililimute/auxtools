const assert = require("assert");
const { logFailure } = require("./requests");

(async () => {
	const logged = [];
	const log = (line) => logged.push(line);
	const open = { name: "open" };
	const ended = { name: "ended" };
	const sessions = new Set([open]);

	await Promise.reject(new Error("refused")).then(undefined, logFailure(log, sessions, open, "sending to open"));
	await Promise.reject(new Error("cancelled")).then(undefined, logFailure(log, sessions, ended, "sending to ended"));
	await Promise.reject("not an error").then(undefined, logFailure(log, sessions, open, "sending again"));
	await Promise.resolve({}).then(undefined, logFailure(log, sessions, open, "answered"));
	assert.deepStrictEqual(logged, ["sending to open: refused", "sending again: not an error"]);

	console.log("ok: custom request failures");
})().catch((error) => {
	console.error(error);
	process.exit(1);
});
