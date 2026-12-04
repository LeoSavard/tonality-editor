// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// After ts-rs has written web/src/lib/generated/ (`npm run types`, and dev/release-check's `generated-ts` gate): the
// line naming who published the work, under ts-rs's own first line, in each file that lacks it. ts-rs has no header
// option, so the line is added here; a second run changes nothing.
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const LINE = '// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).';
const root = join(dirname(fileURLToPath(import.meta.url)), '..', 'src', 'lib', 'generated');

function walk(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		return statSync(p).isDirectory() ? walk(p) : n.endsWith('.ts') ? [p] : [];
	});
}

for (const file of walk(root)) {
	const text = readFileSync(file, 'utf8');
	if (text.includes(LINE)) continue;
	const lines = text.split('\n');
	lines.splice(1, 0, LINE);
	writeFileSync(file, lines.join('\n'));
}
