// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The browser's ingest, where it can be checked without a GPU: the cases of `the_crop_lands_on_the_demosaic_output`
// in crates/engine/src/ingest.rs, which the port has to agree with.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { cropRegion } from '../src/lib/gpu/crop.ts';

test("a DNG's DefaultCrop lands on the demosaic output as the server's does", () => {
	const out = [7294, 5470];
	// A P30's (8, 8, 7280 × 5456) on a BGGR mosaic, whose output starts one pixel in.
	assert.deepEqual(cropRegion([8, 8, 7280, 5456], [1, 1], 1, out), [7, 7, 7280, 5456]);
	// No crop, and a crop that is the whole output, keep everything.
	assert.equal(cropRegion(null, [1, 1], 1, out), null);
	assert.equal(cropRegion([1, 1, 7294, 5470], [1, 1], 1, out), null);
	// From the mosaic's corner: the column and row the phase dropped, and no more.
	assert.deepEqual(cropRegion([0, 0, 7000, 5000], [1, 1], 1, out), [0, 0, 6999, 4999]);
	// X-Trans proxies bin 3 × 3: the blocks wholly inside.
	assert.deepEqual(cropRegion([16, 21, 6000, 4000], [2, 0], 3, [2015, 1346]), [5, 7, 1999, 1333]);
});
