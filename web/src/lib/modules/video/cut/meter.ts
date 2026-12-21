// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline's level meter, in numbers (module `video-editor`): what `LevelMeter.svelte` draws of the sound the
 * player mixes (`mixer.ts`). A channel's level is its peak, in dB below full scale (dBFS): the largest sample of the
 * stretch last heard. Each bar holds its highest peak a moment, then lets it fall, so a short loud sound can be read;
 * and a sample at full scale lights the clip mark, which stays lit until it is tapped.
 */

/** The meter's floor, dBFS: anything quieter reads as silence, at the bottom of the bar. */
export const FLOOR = -60;
/** A peak this close to full scale, or over it, has clipped (the export would distort there), dBFS. */
export const CLIP = -0.1;
/** Above this, a bar is drawn in the warning colour: little room is left, dBFS. */
export const HOT = -6;
/** How long a peak is held before it falls, ms, and how fast it falls then, dB a second. */
export const HOLD_MS = 1500;
export const FALL_DB_S = 20;
/** The marks along the scale, dBFS. */
export const TICKS = [0, -6, -12, -24, -48];

/** A level as a share of full scale (1) in dBFS; silence is −Infinity. */
export function toDb(amplitude: number): number {
	const a = Math.abs(amplitude);
	return a > 0 ? 20 * Math.log10(a) : -Infinity;
}

/** dB as a share of full scale (or a gain: 0 dB is 1). */
export function fromDb(db: number): number {
	return db === -Infinity ? 0 : 10 ** (db / 20);
}

/** The largest sample of a stretch, as a share of full scale. */
export function peakOf(samples: ArrayLike<number>): number {
	let most = 0;
	for (let i = 0; i < samples.length; i++) {
		const v = Math.abs(samples[i]);
		if (v > most) most = v;
	}
	return most;
}

/** How far up its bar a level reaches, 0 (the floor or under) to 1 (full scale or over). */
export function share(db: number, floor = FLOOR): number {
	if (!(db > floor)) return 0;
	return Math.min(1, (db - floor) / -floor);
}

/** A level in words, as the meter shows it: whole dB, a true minus sign, silence as −∞. */
export function dbWords(db: number): string {
	if (!(db > FLOOR)) return '−∞';
	const r = Math.round(db);
	return r < 0 ? `−${-r}` : r === 0 ? '0' : `+${r}`;
}

/** One channel's bar: its level now, the peak it holds, and whether it has clipped since the clip mark was last
 *  cleared. Fed a peak each time the meter reads (`take`), at the page's time in ms. */
export class Channel {
	/** The level now, dBFS: the last peak, or falling from the one before at the bar's own speed (so it doesn't
	 *  flicker between two reads). */
	level = -Infinity;
	/** The highest peak lately, dBFS, held `HOLD_MS` and then falling at `FALL_DB_S`. */
	held = -Infinity;
	clipped = false;
	/** The peak held, and when it was reached. */
	private top = -Infinity;
	private heldAt = 0;
	private last = 0;

	/** The stretch last heard peaked at `peak` (a share of full scale), at `now` ms. */
	take(peak: number, now: number) {
		const db = toDb(peak);
		const since = this.last ? Math.max(0, now - this.last) / 1000 : 0;
		this.last = now;
		// The bar goes up at once, and comes down at twice the speed the held peak falls.
		const fallen = this.level - FALL_DB_S * 2 * since;
		this.level = db >= fallen ? db : fallen > FLOOR ? fallen : -Infinity;
		const fell = this.top - FALL_DB_S * (Math.max(0, now - this.heldAt - HOLD_MS) / 1000);
		if (db >= fell) {
			this.top = db;
			this.heldAt = now;
		}
		this.held = db >= fell ? db : fell > FLOOR ? fell : -Infinity;
		if (db >= CLIP) this.clipped = true;
	}

	/** Nothing heard: the bar and its peak at the floor; the clip mark stays until cleared. */
	quiet() {
		this.level = this.held = this.top = -Infinity;
		this.last = 0;
	}
}
