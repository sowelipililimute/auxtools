"use strict";

function reason(error) {
	return error instanceof Error ? error.message : String(error);
}

function logFailure(log, sessions, session, failed) {
	return (error) => {
		if (sessions.has(session)) {
			log(`${failed}: ${reason(error)}`);
		}
	};
}

module.exports = { logFailure };
