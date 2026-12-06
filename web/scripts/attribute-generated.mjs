// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Adds the line saying who wrote Tonalité under ts-rs's own first line, in each file of web/src/lib/generated/ that
// lacks it. Run after ts-rs (`npm run types`, and the release check's `generated-ts` gate): ts-rs has no header
// option. A second run changes nothing.
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const LINE = '// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor';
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
