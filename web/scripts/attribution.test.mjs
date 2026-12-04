// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Every file in the repository names the GitHub user who originally published it (README.md, "Who made what"), under
// Node's own test runner: `npm test`. Files that can't carry a comment, and others' files kept as they are, are listed.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

// Binary files, JSON (no comments), lock files written by their tools, and third-party texts kept verbatim. README.md
// "Who made what" lists them too; keep the two in step.
const EXEMPT = [
	/^third_party\//,
	/^testdata\//,
	/\.(icc|wasm|lock|webmanifest)$/,
	/^LICENSE$/,
	/^assets\/icc\/LICENSE$/,
	/^web\/package-lock\.json$/,
	/\.json$/
];
const JSONC = new Set(['web/tsconfig.json', 'web/.vscode/extensions.json', 'web/.vscode/settings.json']);

test('every file names the GitHub user who originally published it', () => {
	// safe.directory: in the dev container the checkout belongs to another user.
	const ls = execFileSync('git', ['-c', 'safe.directory=*', 'ls-files'], { cwd: repo, encoding: 'utf8' });
	const missing = ls
		.split('\n')
		.filter(Boolean)
		.filter((f) => {
			if (!JSONC.has(f) && EXEMPT.some((re) => re.test(f))) return false;
			const path = join(repo, f);
			try {
				if (!statSync(path).isFile()) return false;
			} catch {
				return false; // deleted in the working tree
			}
			return !readFileSync(path, 'utf8').includes('GitHub user');
		});
	assert.deepEqual(missing, [], 'add the line "Originally published by GitHub user …" (CLAUDE.md, "Licensing")');
});
