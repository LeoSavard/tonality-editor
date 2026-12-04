// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// `hasModule` (src/lib/modules.ts) under Node's own test runner: `npm test`. Node strips the types on import.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hasModule } from '../src/lib/modules.ts';

test('the core build answers an empty list, and offers no module', () => {
	assert.equal(hasModule({ modules: [] }, 'luts'), false);
});

test('a module compiled in is offered, another is not', () => {
	assert.equal(hasModule({ modules: ['luts'] }, 'luts'), true);
	assert.equal(hasModule({ modules: ['luts'] }, 'proof'), false);
});

test('until the server says, everything is shown', () => {
	assert.equal(hasModule(null, 'luts'), true);
	assert.equal(hasModule(undefined, 'luts'), true);
	assert.equal(hasModule({}, 'luts'), true);
});
