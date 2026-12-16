// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// For the video smoke scripts: the server reads its films only when asked (docs/VIDEO.md, "The library"), so a script
// that lists every clip first turns the library's scan on, as the Videos page's checkbox does, and waits for it.

/** The library's scan on, and finished with at least `atLeast` clips known. */
export async function scanned(base, atLeast = 1, seconds = 120) {
	const json = { 'content-type': 'application/json' };
	await fetch(`${base}/api/video/library`, { method: 'PUT', headers: json, body: JSON.stringify({ scan: true }) });
	for (let i = 0; i < seconds * 2; i++) {
		const l = await (await fetch(`${base}/api/video/library`)).json();
		if (!l.scanning && l.known >= atLeast) return l;
		await new Promise((r) => setTimeout(r, 500));
	}
	throw new Error(`the library's scan didn't find ${atLeast} clips in ${seconds} s`);
}
