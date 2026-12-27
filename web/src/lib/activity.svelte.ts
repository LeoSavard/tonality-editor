// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Work on the photo that the person may be waiting for — the server developing a preview, a proxy or a loupe tile,
// the models' masks, a long GPU pass — counted while it runs, so the photo can say what it is doing once something
// has taken longer than `DELAY_MS` (the owner, 2026-12-01). Anything quicker never shows: a slider's frames don't
// flicker it. While the models work, the note names the model, its step and the step's time (`/api/activity`); a
// note stays at least `HOLD_MS` before another replaces it, so steps that follow each other quickly don't flash.

/** How long work runs before the photo says so. */
export const DELAY_MS = 500;
/** How long a note stays before a different one may replace it. */
export const HOLD_MS = 1000;
/** How often the note is brought up to date, and the models asked what they are running. */
const TICK_MS = 250;
const POLL_MS = 500;

type Work = { label: string; started: number; models: boolean };
/** What `/api/activity` answers: the request the models are running, `ms` since its step began. */
type Stage = { model: string; task: string; first: boolean; ms: number };

const works = new Map<number, Work>();
let next = 0;
let running = $state(0);
let shown = $state(false);
let text = $state('');
let elapsed = $state(0);
/** The note's text without its time, when it was put up, and when the step it names began. */
let current: { text: string; since: number; step: number } | null = null;
let stage: { stage: Stage; at: number } | null = null;
let polled = 0;
let polling = false;
let ticker: ReturnType<typeof setInterval> | undefined;

async function poll(now: number) {
	if (polling || now - polled < POLL_MS) return;
	polling = true;
	polled = now;
	try {
		const r = await fetch('/api/activity');
		const s: Stage | null = r.ok ? await r.json() : null;
		stage = s ? { stage: s, at: performance.now() } : null;
	} catch {
		stage = null;
	} finally {
		polling = false;
	}
}

/** The note as it stands now: the models' step while a request waits on them, else the oldest work's label. */
function candidate(oldest: Work, models: boolean): { text: string; step: number } {
	if (models && stage) {
		const { model, task, first } = stage.stage;
		return { text: `${model} · ${task}${first ? ' (first run: loading it)' : ''}`, step: stage.at - stage.stage.ms };
	}
	return { text: oldest.label, step: oldest.started };
}

function tick() {
	const now = performance.now();
	if (works.size === 0) return;
	const all = [...works.values()];
	const oldest = all.reduce((a, b) => (b.started < a.started ? b : a));
	if (now - oldest.started < DELAY_MS) return;
	const models = all.some((w) => w.models);
	if (models) void poll(now);
	else stage = null;
	const next = candidate(oldest, models);
	if (!current || (next.text !== current.text && now - current.since >= HOLD_MS)) current = { ...next, since: now };
	text = current.text;
	elapsed = Math.max(0, Math.floor((now - current.step) / 1000));
	shown = true;
}

function begin(label: string, models: boolean): number {
	const id = next++;
	works.set(id, { label, started: performance.now(), models });
	running = works.size;
	ticker ??= setInterval(tick, TICK_MS);
	return id;
}

function end(id: number) {
	works.delete(id);
	running = works.size;
	if (works.size === 0) {
		clearInterval(ticker);
		ticker = undefined;
		shown = false;
		current = null;
		stage = null;
	}
}

/** Counts `work` as running until it settles, and returns it unchanged. `label` is what the photo says while it
 *  waits; `models` asks the server which model is at work instead. */
export function track<T>(work: Promise<T>, label = 'Processing', models = false): Promise<T> {
	const id = begin(label, models);
	return work.finally(() => end(id));
}

/** The requests that are work on a photo, as opposed to saving, listing or settings, and what each is doing. */
const PHOTO_WORK = /^\/api\/assets\/[^/]+\/(preview|proxy|masks|loupe|tile|depth|camera|focus|upright)\b/;
const LABELS: Record<string, string> = {
	preview: 'Developing the preview',
	proxy: 'Decoding the photo',
	masks: 'Making the masks',
	loupe: 'Developing the loupe',
	tile: 'Developing the loupe',
	depth: 'Estimating the distance',
	camera: 'Reading the camera',
	focus: 'Finding the focus',
	upright: 'Finding the lines'
};

export function isPhotoWork(path: string): boolean {
	return PHOTO_WORK.test(path);
}

/** What a photo request is doing, and whether it waits on the models (masks, depth). */
export function describe(path: string): { label: string; models: boolean } {
	const kind = PHOTO_WORK.exec(path)?.[1] ?? '';
	return { label: LABELS[kind] ?? 'Processing', models: kind === 'masks' || kind === 'depth' };
}

export const activity = {
	/** True once some work has run for longer than `DELAY_MS`, until all of it has finished. */
	get shown() {
		return shown;
	},
	get running() {
		return running;
	},
	/** What the photo is doing, held at least `HOLD_MS`. */
	get text() {
		return text;
	},
	/** Whole seconds the step named by `text` has run. */
	get elapsed() {
		return elapsed;
	}
};
