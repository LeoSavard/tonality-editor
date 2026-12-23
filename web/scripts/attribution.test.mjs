// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Every file in the repository says who wrote it (README.md, "Who made what"), under Node's own test runner:
// `npm test`. Files that can't hold a comment, and others' files kept as they are, are listed below.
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
	/\.(icc|wasm|lock|webmanifest|ttf)$/,
	/^docs\/icon\/.*\.(png|blend)$/,
	/^web\/static\/icons\/.*\.(png|ico)$/,
	/^LICENSE$/,
	/^assets\/icc\/LICENSE$/,
	/^assets\/fonts\/LICENSE$/,
	/^contract\/phone\/SOURCE$/,
	/^contract\/phone\/.*\.csv$/,
	/^web\/package-lock\.json$/,
	/\.json$/
];
const JSONC = new Set(['web/tsconfig.json', 'web/.vscode/extensions.json', 'web/.vscode/settings.json']);

test('every file says who wrote it', (t) => {
	// safe.directory: in the dev container the checkout belongs to another user. In a worktree, git's own files are
	// outside what the container mounts, so git can't list anything: the test says so and is skipped there.
	let ls;
	try {
		ls = execFileSync('git', ['-c', 'safe.directory=*', 'ls-files'], { cwd: repo, encoding: 'utf8', stdio: 'pipe' });
	} catch {
		t.skip('git ls-files is unavailable here (a worktree inside the dev container); run it from the main checkout');
		return;
	}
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
			return !readFileSync(path, 'utf8').includes('LeoSavard');
		});
	assert.deepEqual(missing, [], 'add the line "Part of Tonalité, by LeoSavard on GitHub: …" (CLAUDE.md, "Licensing")');
});
