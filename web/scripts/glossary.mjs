// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The glossary's formulas as MathML (docs/UX-PLAN.md, B5): each entry's TeX (src/lib/glossary/entries.ts) through
// Temml, written to src/lib/glossary/mathml.json, which the pages show as they are — every browser draws MathML
// itself, so no maths script reaches the phone. Committed, like the generated TypeScript; `npm test` fails when
// it is stale.
//
//   npm run glossary          (re)write it
//   node scripts/glossary.mjs --check    exit 1 if it is stale
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import temml from 'temml';
import { ENTRIES } from '../src/lib/glossary/entries.ts';

const out = join(dirname(fileURLToPath(import.meta.url)), '..', 'src', 'lib', 'glossary', 'mathml.json');

/** Every entry's formulas, in order, as display MathML; an entry without formulas has none. */
export function render() {
	const all = {};
	for (const e of ENTRIES) {
		if (!e.formulas?.length) continue;
		// Two statements side by side (`\qquad`) go one under the other: a phone is narrow.
		const lines = (tex) => (tex.includes('\\qquad') ? `\\begin{gathered}${tex.split('\\qquad').join('\\\\')}\\end{gathered}` : tex);
		all[e.id] = e.formulas.map((f) => temml.renderToString(lines(f.tex), { displayMode: true, throwOnError: true, xml: true }));
	}
	return JSON.stringify(all, null, '\t') + '\n';
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const fresh = render();
	if (process.argv.includes('--check')) {
		const stale = readFileSync(out, 'utf8') !== fresh;
		if (stale) console.error('src/lib/glossary/mathml.json is stale: run `npm run glossary`');
		process.exit(stale ? 1 : 0);
	}
	writeFileSync(out, fresh);
	console.log(`wrote ${out}`);
}
