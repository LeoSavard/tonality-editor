// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * A piece's level on the timeline's page (module `video-editor`; the owner, 2026-12-21: "make the level per piece"):
 * the Level slider beside the level meter, while a piece with sound is chosen (a clip on the storyline or on a lane,
 * or a sound apart), sets that piece's own level and mute, kept in the timeline (`gain_db`, `muted`; the server's
 * `timeline::Gain`). It is heard on top of the clip's own level (`ClipEdit.volumeDb`, `muted`, which the clip's page
 * sets wherever the clip is used): the two added, silent where either is muted (`heard`). Left out, a piece's level
 * is 0 dB and not muted. A piece cut in two keeps it on both halves; a sound separated starts with its clip's. The
 * slider runs in dB from the clip level's own least (`LEVEL_DB.min`) to its most, with one step past the least that
 * is Off: the piece muted.
 *
 * Several pieces chosen at once are moved together: the slider shows the first one's level, and each of the others
 * moves by the same number of dB from where it was (each kept in range), so their balance stays. Off mutes them all;
 * leaving Off brings them all back.
 */
/** The level's range, dB: `tonality_video::edit::VOLUME_DB`, as the phone's slider and `video.ts`'s `VOLUME_DB`. */
export const LEVEL_DB = { min: -40, max: 12 };
/** The slider's step, dB, and its least position: Off. */
export const LEVEL_STEP = 0.5;
export const OFF = LEVEL_DB.min - 1;

/** A level and its mute: a piece's own, or its clip's (`ClipEdit`'s fields of the same names). */
export type Level = { volumeDb: number; muted: boolean };
/** What a piece of the timeline keeps of its level: dB on top of its clip's, and its own mute; each left out at its
 *  default (0, `false`). */
export type Gained = { gain_db?: number; muted?: boolean };

const clamp = (v: number) => Math.min(LEVEL_DB.max, Math.max(LEVEL_DB.min, v));
/** To the slider's step, without float noise. */
const stepped = (v: number) => Number((Math.round(v / LEVEL_STEP) * LEVEL_STEP).toFixed(2));

/** Where the slider stands for a level: Off where it is muted. */
export function sliderOf(e: Level | undefined): number {
	if (!e) return 0;
	return e.muted ? OFF : clamp(Number.isFinite(e.volumeDb) ? e.volumeDb : 0);
}

/** A level and mute for where the slider stands; muted, its level is kept as it was (`was`), so leaving Off brings
 *  back what it had. */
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

/** The same as the upright slider's figure, in its narrow column: Off, or the number alone (its name says dB). */
export function levelFigure(v: number): string {
	return levelWords(v).replace(/ dB$/, '');
}

/** The gain a level is heard at: 0 where it is muted. */
export function gainOf(e: Level | undefined): number {
	if (!e) return 1;
	return e.muted ? 0 : 10 ** (e.volumeDb / 20);
}

/** Several pieces' levels with the slider moved to `v`: the first (`lead`) to `v`, each other by as many dB as the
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

/** A piece's own level as it keeps it: `gain_db` kept to `LEVEL_DB` (0 where left out or not a number), muted only
 *  where `muted` is `true` (the server's `Gain::of`). */
export function pieceLevel(p: Gained | undefined): Level {
	const db = p?.gain_db;
	return { volumeDb: typeof db === 'number' && Number.isFinite(db) ? clamp(db) : 0, muted: p?.muted === true };
}

/** `p` with its own level set to `l`: each field left out at its default, as the phone leaves fields out. */
export function withLevel<T extends Gained>(p: T, l: Level): T {
	const out: T = { ...p };
	delete out.gain_db;
	delete out.muted;
	if (l.volumeDb !== 0) out.gain_db = l.volumeDb;
	if (l.muted) out.muted = true;
	return out;
}

/** What a piece is heard at: its clip's level (`file`) with its own added, muted where either is. None where the
 *  clip's own isn't known yet (nothing heard). */
export function heard(file: Level | undefined, piece: Level): Level | undefined {
	if (!file) return undefined;
	return { volumeDb: (Number.isFinite(file.volumeDb) ? file.volumeDb : 0) + piece.volumeDb, muted: file.muted || piece.muted };
}

/** The note beside the slider where the clip itself has a level of its own (its page's): "File −6 dB", "File off";
 *  none at 0 dB. */
export function fileNote(file: Level | undefined): string | null {
	if (!file) return null;
	if (file.muted) return 'File off';
	const v = Number.isFinite(file.volumeDb) ? file.volumeDb : 0;
	return v === 0 ? null : `File ${levelWords(v)}`;
}
