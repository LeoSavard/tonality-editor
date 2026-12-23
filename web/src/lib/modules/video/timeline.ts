// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): Tonalité NLE's project, as the phone keeps it
 * (`Cut/Project.swift`) and the server reads it (`tonality_video::timeline`). Mirrors `tonality_api::video::timelines`.
 * The storyline's edits are in `storyline.ts`.
 */
import { api } from '$lib/api';
import type { Clip, Codec } from './video';
import type { Timeline } from './storyline';

export * from './storyline';

/** A timeline as the list shows it. */
export type Summary = { id: string; name: string; width: number; height: number; fps: number; items: number; duration: number; updated: number; first: string | null };

/** The frames offered (`timeline::FRAMES`), and the rates. */
export const FRAMES: { size: [number, number]; label: string }[] = [
	{ size: [3840, 2160], label: '4K · 3840 × 2160' },
	{ size: [1920, 1080], label: 'HD · 1920 × 1080' },
	{ size: [2160, 3840], label: '4K upright · 2160 × 3840' },
	{ size: [1080, 1920], label: 'HD upright · 1080 × 1920' }
];
export const RATES = [24, 25, 30, 50, 60];

export async function list(): Promise<Summary[]> {
	return (await (await api('/api/video/timelines')).json()).timelines;
}

export async function create(name: string): Promise<Timeline> {
	return (await api('/api/video/timelines', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name }) })).json();
}

/** `head`: the version the timeline is, which the next save names as the one it was made from. */
export async function get(id: string): Promise<{ timeline: Timeline; head: string; clips: Record<string, Clip> }> {
	return (await api(`/api/video/timelines/${id}`)).json();
}

/** What a save did (`tonality_api::video::versions::Saved`): the version it made, and where it was made from a version
 *  since moved past, the two put together (`merged`), or kept apart with what clashed (`forked`, `conflict`). */
export type Saved = {
	timeline: Timeline;
	head: string;
	forked?: boolean;
	merged?: { node: string; from: [string, string] };
	conflict?: { base: string; theirs: string; yours: string; settings: { path: string; base: unknown; theirs: unknown; yours: unknown }[] };
};

/** One version, in brief. `summary`: what changed from the version it was made from, in the iPhone app's words
 *  ("Clip 2 trimmed"), null for the first; `session`: the editing session that saved it. */
export type Version = { id: string; parent?: string | null; merged?: string | null; created: number; label?: string | null; summary?: string | null; session?: string | null; name?: string; width?: number; height?: number; fps?: number; items?: number; duration?: number };

function saved(body: Record<string, unknown>): Saved {
	const { head, forked, merged, conflict, ...timeline } = body;
	return { timeline: timeline as Timeline, head: head as string, forked: forked as boolean | undefined, merged: merged as Saved['merged'], conflict: conflict as Saved['conflict'] };
}

/** Keep `t`, made from version `base` by editing session `session`: what the server kept and did, or, where `base`
 *  is a version no longer there, the timeline as it stands (`stale`). */
export async function saveVersion(t: Timeline, base: string, session: string): Promise<{ stale: false; saved: Saved } | { stale: true; timeline: Timeline; head: string }> {
	const r = await api(`/api/video/timelines/${t.id}`, {
		method: 'PUT',
		headers: { 'content-type': 'application/json', 'if-match': `"${base}"`, 'x-tonality-session': session },
		body: JSON.stringify(t)
	});
	const body = await r.json();
	return r.status === 412 ? { stale: true, timeline: body.timeline, head: body.head } : { stale: false, saved: saved(body) };
}

export async function history(id: string): Promise<{ head: string; nodes: Version[] }> {
	return (await api(`/api/video/timelines/${id}/history`)).json();
}

/** What version `node` holds, read without making it current. */
export async function version(id: string, node: string): Promise<Timeline> {
	return (await (await api(`/api/video/timelines/${id}/history/${node}`)).json()).timeline;
}

/** Make version `node` current again; nothing is removed. */
export async function checkout(id: string, node: string): Promise<Saved> {
	return saved(await (await api(`/api/video/timelines/${id}/history/checkout`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ node }) })).json());
}

/** Every version after `node` deleted, on every branch, and `node` made current. */
export async function deleteAfter(id: string, node: string): Promise<Saved> {
	return saved(await (await api(`/api/video/timelines/${id}/history/${node}/after`, { method: 'DELETE' })).json());
}

export async function nameVersion(id: string, node: string, label: string): Promise<void> {
	await api(`/api/video/timelines/${id}/history/${node}/label`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ label: label.trim() || null }) });
}

export async function remove(id: string): Promise<void> {
	await api(`/api/video/timelines/${id}`, { method: 'DELETE' });
}

/** The timeline exported; its progress is a render's (`follow`), its film `/api/video/renders/{id}/file`. */
export async function exportTimeline(id: string, codec: Codec = 'av1'): Promise<{ jobId: string; file: string }> {
	return (await api(`/api/video/timelines/${id}/export`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ codec }) })).json();
}

/** One check of Sync audio's series, and its report (`tonality_video::sync::Report`): `offsetS` where in the
 *  recording the clip begins, null where the two couldn't be matched (`checks` says why). */
export type SyncCheck = { id: 'sound' | 'waveform' | 'drift' | 'timecode' | 'clock'; pass: boolean | null; words: string };
export type SyncReport = { method: 'waveform' | 'timecode' | null; offsetS: number | null; rate: number; verdict: 'sure' | 'likely' | 'unsure' | null; confidence: number; driftMs: number | null; checks: SyncCheck[] };

/** Two clips run through the checks that find `audio`'s sound under `video`'s picture (`POST /api/video/sync`). */
export async function syncAudio(video: string, audio: string): Promise<SyncReport> {
	return (await api('/api/video/sync', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ video, audio }) })).json();
}

/** A timeline of this person's at a new version (`tonality_api::events`): made, saved, a version made current again,
 *  or deleted. A tab's saves within minutes amend one version, so `updated` changes where `head` may not. */
export type Changed = { id: string; head: string; updated: number; deleted: boolean };

/** Hear this person's timelines change (`/api/events`): `on` with each change, and with `null` where the server
 *  can't say what was missed (restarted, or too long away), so everything should be fetched again. The browser
 *  reconnects by itself, from the last event it heard. Answers the function that stops it. */
export function changes(on: (e: Changed | null) => void): () => void {
	const source = new EventSource('/api/events');
	source.addEventListener('timeline', (m) => on(JSON.parse((m as MessageEvent).data)));
	source.addEventListener('reset', () => on(null));
	return () => source.close();
}

/** An export of a timeline, kept with its versions (`tonality_api::video::versions::Export`): the version it was made
 *  from (`node`), when, the codec, the frame and length, the film's name; and where it stands: being made
 *  (`progress`), ready (`download`, the film by ranges), failed (`message`) or gone from the server. */
export type Exported = {
	id: string;
	node: string;
	created: number;
	codec: string;
	width: number;
	height: number;
	fps: number;
	duration: number;
	file: string;
	state: 'exporting' | 'ready' | 'failed' | 'cancelled' | 'gone';
	download?: string;
	bytes?: number;
	progress?: number;
	message?: string;
};

/** The timeline's exports, the newest first, as every device sees them. */
export async function exportsOf(id: string): Promise<Exported[]> {
	return (await (await api(`/api/video/timelines/${id}/exports`)).json()).exports;
}

/** An export cancelled while it is being made: the server stops it and throws its half-made film away. Answers
 *  false where it had already finished. */
export async function cancelExport(id: string, job: string): Promise<boolean> {
	const r = await fetch(`/api/video/timelines/${id}/exports/${job}`, { method: 'DELETE' });
	if (r.status === 409) return false;
	if (!r.ok) throw new Error((await r.text()) || `Couldn't cancel the export (${r.status}).`);
	return true;
}

/** What a browser's import became (`tonality_api::footage::import`): a clip or a picture of this server, by its key. */
export type Imported = { key: string; kind: 'video' | 'picture'; name: string; day: string; path?: string; immich?: string };

/** A film or a picture from this computer imported into the server's videos folder, filed as the phone's imports are
 *  (the day it was taken read from the file's date), `onprogress` told the share sent. Refused with the server's
 *  sentence. */
export function importFile(file: File, onprogress: (share: number) => void): Promise<Imported> {
	const d = new Date(file.lastModified || Date.now());
	const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
	const q = new URLSearchParams({ name: file.name, day });
	return new Promise((resolve, reject) => {
		const x = new XMLHttpRequest();
		x.open('POST', `/api/video/imports?${q}`);
		x.upload.onprogress = (e) => e.lengthComputable && onprogress(e.loaded / e.total);
		x.onload = () => {
			if (x.status >= 200 && x.status < 300) resolve(JSON.parse(x.responseText));
			else reject(new Error(x.responseText || `The server refused ${file.name} (${x.status}).`));
		};
		x.onerror = () => reject(new Error(`${file.name} couldn't be sent: the connection to the server was lost.`));
		x.send(file);
	});
}

/** Whether this server takes films and pictures from the browser (`/api/capabilities`' `videoImports`). */
export async function importsOffered(): Promise<boolean> {
	try {
		const r = await fetch('/api/capabilities');
		return r.ok && !!(await r.json()).videoImports;
	} catch {
		return false;
	}
}
