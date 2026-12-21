// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * A clip's level on the timeline's page (module `video-editor`): the Level slider under the tools, while a clip with
 * sound is chosen, sets the clip's own level and mute (`ClipEdit.volumeDb`, `muted`; the clip's page sets the same,
 * the phone too, and the export plays it through ffmpeg's `volume`). The slider runs in dB from the field's own
 * least (`LEVEL_DB.min`) to its most, with one step past the least that is Off: the clip muted.
 *
 * Several clips chosen at once are moved together: the slider shows the first one's level, and each of the others
 * moves by the same number of dB from where it was (each kept in range), so their balance stays. Off mutes them all;
 * leaving Off brings them all back.
 */

/** The level's range, dB: `tonality_video::edit::VOLUME_DB`, as the phone's slider and `video.ts`'s `VOLUME_DB`. */
export const LEVEL_DB = { min: -40, max: 12 };
/** The slider's step, dB, and its least position: Off. */
export const LEVEL_STEP = 0.5;
export const OFF = LEVEL_DB.min - 1;

/** What a level edit touches of a clip's edit. */
export type Level = { volumeDb: number; muted: boolean };

const clamp = (v: number) => Math.min(LEVEL_DB.max, Math.max(LEVEL_DB.min, v));
/** To the slider's step, without float noise. */
const stepped = (v: number) => Number((Math.round(v / LEVEL_STEP) * LEVEL_STEP).toFixed(2));

/** Where the slider stands for a clip's edit: Off where it is muted. */
export function sliderOf(e: Level | undefined): number {
	if (!e) return 0;
	return e.muted ? OFF : clamp(Number.isFinite(e.volumeDb) ? e.volumeDb : 0);
}

/** A clip's level and mute for where the slider stands; muted, its level is kept as it was (`was`), so unmuting it
 *  on the clip's page or the phone brings back what it had. */
export function levelOf(v: number, was?: Level): Level {
	if (v < LEVEL_DB.min) return { volumeDb: was ? was.volumeDb : LEVEL_DB.min, muted: true };
	return { volumeDb: stepped(clamp(v)), muted: false };
}

/** The slider's words: Off, 0 dB, or the level signed, to a half dB. */
export function levelWords(v: number): string {
	if (v < LEVEL_DB.min) return 'Off';
	const r = stepped(v);
	if (r === 0) return '0 dB';
	const n = Math.abs(r).toFixed(r % 1 ? 1 : 0);
	return `${r < 0 ? '−' : '+'}${n} dB`;
}

/** The level a playing clip is heard at: its gain, 0 where it is muted. */
export function gainOf(e: Level | undefined): number {
	if (!e) return 1;
	return e.muted ? 0 : 10 ** (e.volumeDb / 20);
}

/** Several clips' levels with the slider moved to `v`: the first (`lead`) to `v`, each other by as many dB as the
 *  first moved from where it was (`base`), kept in range. Off mutes all; leaving Off (the first was muted) brings
 *  all back; otherwise each keeps its own mute. Keys absent from `base` are left out. */
export function moved(base: Record<string, Level>, lead: string, v: number): Record<string, Level> {
	const first = base[lead];
	const out: Record<string, Level> = {};
	if (!first) return out;
	const off = v < LEVEL_DB.min;
	const by = off ? 0 : levelOf(v).volumeDb - first.volumeDb;
	for (const [key, e] of Object.entries(base)) {
		if (key === lead) out[key] = levelOf(v, e);
		else if (off) out[key] = { volumeDb: e.volumeDb, muted: true };
		else out[key] = { volumeDb: stepped(clamp(e.volumeDb + by)), muted: first.muted ? false : e.muted };
	}
	return out;
}
