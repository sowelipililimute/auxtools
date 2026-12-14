const NAME = /[A-Za-z_][A-Za-z0-9_]*/y;
const KEYWORD = /^(var|proc|verb|if|else|for|while|do|switch|return|new|del|in|to|as|set|try|catch|throw|goto|break|continue|spawn|step|null|global|static|const|tmp)$/;
const CALL_OPEN = /^\s*\(/;
const NUMBER_DOT_PREFIX = /(^|[^A-Za-z0-9_])[0-9][A-Za-z0-9_]*\.$/;
const ROOT_SCOPE_PREFIX = /(^|[^A-Za-z0-9_\])"])::$/;
const MEMBER_JOIN = /\s*(\?\.|\?:|\.|:)\s*$/;

function nameAt(line, column) {
	let start = column;
	while (start > 0 && /[A-Za-z0-9_]/.test(line[start - 1])) {
		start--;
	}
	NAME.lastIndex = start;
	const match = NAME.exec(line);
	if (!match || start + match[0].length < column) {
		return undefined;
	}
	return [start, start + match[0].length];
}

function inTextOrComment(line, position) {
	let quoted = false;
	for (let i = 0; i < position; i++) {
		const c = line[i];
		if (quoted) {
			if (c === "\\") {
				i++;
			} else if (c === '"') {
				quoted = false;
			}
		} else if (c === '"') {
			quoted = true;
		} else if (c === "/" && line[i + 1] === "/") {
			return true;
		}
	}
	return quoted;
}

function openingBracketByClose(line) {
	const opened = [];
	const byClose = new Map();
	let quoted = false;
	for (let i = 0; i < line.length; i++) {
		const c = line[i];
		if (quoted) {
			if (c === "\\") {
				i++;
			} else if (c === '"') {
				quoted = false;
			}
		} else if (c === '"') {
			quoted = true;
		} else if (c === "[" || c === "(") {
			opened.push(i);
		} else if (c === "]" || c === ")") {
			const open = opened.pop();
			if (open !== undefined && line[open] === (c === "]" ? "[" : "(")) {
				byClose.set(i, open);
			}
		}
	}
	return byClose;
}

function separates(line, colon, ternaryOpen) {
	const before = line[colon - 1];
	if (before === undefined || /\s/.test(before)) {
		return true;
	}
	if (before === ":") {
		return false;
	}
	const word = /(::)?([A-Za-z0-9_]+)$/.exec(line.slice(0, colon));
	if (word && !word[1] && !/^[0-9]/.test(word[2])) {
		return false;
	}
	return ternaryOpen();
}

function ternaryOpenAt(line, colon) {
	const unclosed = [0];
	const open = () => unclosed[unclosed.length - 1] > 0;
	let quoted = false;
	for (let i = 0; i < colon; i++) {
		const c = line[i];
		if (quoted) {
			if (c === "\\") {
				i++;
			} else if (c === '"') {
				quoted = false;
			}
		} else if (c === '"') {
			quoted = true;
		} else if (c === "[" || c === "(") {
			unclosed.push(0);
		} else if ((c === "]" || c === ")") && unclosed.length > 1) {
			unclosed.pop();
		} else if (c === "?") {
			if (line[i + 1] === "." || line[i + 1] === ":") {
				i++;
			} else if (line[i + 1] !== "[") {
				unclosed[unclosed.length - 1]++;
			}
		} else if (c === ":") {
			if (line[i + 1] === ":") {
				i++;
			} else if (separates(line, i, open) && open()) {
				unclosed[unclosed.length - 1]--;
			}
		}
	}
	return open();
}

function operandStart(line, end, openingByClose) {
	let at = end;
	while (line[at - 1] === "]" && openingByClose.has(at - 1)) {
		at = openingByClose.get(at - 1);
		if (line[at - 1] === "?") {
			at--;
		}
	}
	const name = /[A-Za-z_][A-Za-z0-9_]*$/.exec(line.slice(0, at));
	return name ? name.index : undefined;
}

function expressionAt(line, column) {
	const openingByClose = openingBracketByClose(line);
	let start;
	let end;
	if (line[column] === "]" && openingByClose.has(column)) {
		if (inTextOrComment(line, column)) {
			return undefined;
		}
		end = column + 1;
		start = operandStart(line, end, openingByClose);
		if (start === undefined) {
			return undefined;
		}
	} else {
		const name = nameAt(line, column);
		if (!name || inTextOrComment(line, name[0])) {
			return undefined;
		}
		[start, end] = name;
		if (CALL_OPEN.test(line.slice(end))) {
			return undefined;
		}
		if (KEYWORD.test(line.slice(start, end))) {
			return undefined;
		}
		if (NUMBER_DOT_PREFIX.test(line.slice(0, start))) {
			return undefined;
		}
	}

	const separatesAt = (colon) => separates(line, colon, () => ternaryOpenAt(line, colon));
	for (;;) {
		if (ROOT_SCOPE_PREFIX.test(line.slice(0, start))) {
			start -= 2;
			break;
		}
		const joined = MEMBER_JOIN.exec(line.slice(0, start));
		if (!joined || (joined[1] === ":" && separatesAt(joined.index + joined[0].indexOf(":")))) {
			break;
		}
		const before = operandStart(line, joined.index, openingByClose);
		if (before === undefined) {
			return undefined;
		}
		start = before;
	}
	if (start > 0 && line[start - 1] === "/") {
		return undefined;
	}
	return { start, end };
}

function evaluatableExpression(vscode, document, position) {
	const found = expressionAt(document.lineAt(position.line).text, position.character);
	if (!found) {
		return undefined;
	}
	return new vscode.EvaluatableExpression(new vscode.Range(position.line, found.start, position.line, found.end));
}

module.exports = { evaluatableExpression, expressionAt };
