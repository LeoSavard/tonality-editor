// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Send footage (modules `devices` and `video`, `tonality_api::push`; docs/VIDEO.md, "Send footage"): a folder from this
// computer listed, planned by the server (what each file is, where it goes, what is already there), then sent file by
// file in pieces that resume where they stopped.
import { api, HttpError } from '$lib/api';

/** One file chosen: the file, and its path inside what was chosen (the chosen folder's own name first). */
export type Chosen = { file: File; path: string };

export type Kind = 'photo' | 'video' | 'picture' | 'export' | 'take' | 'panorama' | 'sidecar' | 'unknown' | 'skipped';
export type Standing = 'send' | 'here' | 'refused' | 'unreadable' | 'skipped';
export type To = 'photos' | 'videos' | 'immich' | 'panoramas';
/** When a panorama's package is merged into one DNG here (`tonality_api::panoramas::Merge`). */
export type Merge = 'arrival' | 'later';

/** One file of the plan (`tonality_api::push::Planned`). */
export type Planned = {
	path: string;
	size: number;
	modified: number;
	kind: Kind;
	state: Standing;
	ticked: boolean;
	day: string;
	name: string;
	to?: To;
	dest?: string;
	/** That folder by the name the server gives it (`Library`, `Videos`): Settings → Storage's for the kind. */
	folder?: string;
	take?: string;
	/** A panorama's file: its package (`pano-…`), and when it is merged. */
	package?: string;
	merge?: Merge;
	within?: string;
	of?: string;
	imported: boolean;
	why?: string;
};

/** The room the videos folder has (`footage::Space`), in bytes. */
export type Space = { free: number; quota: number; used: number; left: number };

export type Plan = {
	plan: string;
	files: Planned[];
	counts: {
		photos: number;
		videos: number;
		pictures: number;
		exports: number;
		takes: number;
		panoramas: number;
		sidecars: number;
		here: number;
		refused: number;
		unreadable: number;
		skipped: number;
	};
	bytes: number;
	space: Space | null;
	piece: number;
};

/** A day as `yyyy-mm-dd`, on this computer's clock. */
function localDay(ms: number): string {
	const d = new Date(ms || Date.now());
	return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/** Ask the server what it would do with these files. */
export async function plan(chosen: Chosen[]): Promise<Plan> {
	const files = chosen.map(({ file, path }) => ({ path, size: file.size, modified: file.lastModified, day: localDay(file.lastModified) }));
	const r = await api('/api/push/plan', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ files }) });
	return r.json();
}

/** The files of a folder picked with `<input webkitdirectory>`. */
export function fromInput(list: FileList): Chosen[] {
	return [...list].map((file) => ({ file, path: file.webkitRelativePath || file.name }));
}

/** The files of what was dropped: folders read through, each file with its path. */
export async function fromDrop(items: DataTransferItemList): Promise<Chosen[]> {
	const entries = [...items].map((i) => i.webkitGetAsEntry?.()).filter((e): e is FileSystemEntry => !!e);
	const out: Chosen[] = [];
	async function walk(entry: FileSystemEntry, prefix: string) {
		const path = prefix ? `${prefix}/${entry.name}` : entry.name;
		if (entry.isFile) {
			const file = await new Promise<File>((ok, fail) => (entry as FileSystemFileEntry).file(ok, fail));
			out.push({ file, path });
		} else if (entry.isDirectory) {
			const reader = (entry as FileSystemDirectoryEntry).createReader();
			// A directory reader answers in batches until it answers none.
			for (;;) {
				const batch = await new Promise<FileSystemEntry[]>((ok, fail) => reader.readEntries(ok, fail));
				if (!batch.length) break;
				for (const e of batch) await walk(e, path);
			}
		}
	}
	for (const e of entries) await walk(e, '');
	return out;
}

/** What became of a file sent: its last answer (`to`, `path`, `here`, `key`, `immich`). */
export type Sent = { to?: To; path?: string; here?: boolean; key?: string; immich?: string };

/** The plan went (the server restarted, or a day passed): make it again and go on. */
export class PlanGone extends Error {}

/**
 * Send one file of `planId` in pieces of `piece` bytes, from where the server has it; `onprogress` told the bytes
 * there. `signal` pauses it: what arrived stays, and the next call resumes from there. `panoramaMerge`: for a
 * panorama's file, when its package is merged.
 */
export async function send(planId: string, c: Chosen, piece: number, onprogress: (bytes: number) => void, signal: AbortSignal, panoramaMerge?: Merge): Promise<Sent> {
	let r: Response;
	try {
		r = await api('/api/push/uploads', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ plan: planId, path: c.path, panoramaMerge }), signal });
	} catch (e) {
		if (e instanceof HttpError && e.status === 404 && /plan/.test(e.message)) throw new PlanGone(e.message);
		throw e;
	}
	let at: { id?: string; offset: number; size: number; done: boolean } & Sent = await r.json();
	onprogress(at.offset);
	if (at.done) return at;
	const id = at.id!;
	let offset = at.offset;
	while (offset < c.file.size) {
		const end = Math.min(offset + piece, c.file.size);
		const answer = await patch(id, offset, c.file.slice(offset, end), (n) => onprogress(offset + n), signal);
		if (answer.status === 409 && typeof answer.body?.offset === 'number') {
			offset = answer.body.offset;
			continue;
		}
		if (answer.status < 200 || answer.status >= 300) throw new Error(answer.text || `The server refused ${c.file.name} (${answer.status}).`);
		at = answer.body;
		offset = at.offset;
		onprogress(offset);
	}
	return at;
}

type Answer = { status: number; body: any; text: string };

/** One piece, with its progress as it goes (an XMLHttpRequest: `fetch` doesn't tell an upload's progress). */
function patch(id: string, offset: number, blob: Blob, onprogress: (n: number) => void, signal: AbortSignal): Promise<Answer> {
	return new Promise((resolve, reject) => {
		const x = new XMLHttpRequest();
		x.open('PATCH', `/api/push/uploads/${id}`);
		x.setRequestHeader('upload-offset', String(offset));
		x.upload.onprogress = (e) => onprogress(e.loaded);
		x.onload = () => {
			let body: any = null;
			try {
				body = JSON.parse(x.responseText);
			} catch {
				body = null;
			}
			resolve({ status: x.status, body, text: x.responseText });
		};
		x.onerror = () => reject(new Error('The connection to the server was lost.'));
		x.onabort = () => reject(new DOMException('Paused', 'AbortError'));
		signal.addEventListener('abort', () => x.abort(), { once: true });
		if (signal.aborted) return x.abort();
		x.send(blob);
	});
}

/** A way a panorama's package is merged here (`tonality_merge::ways::Way`): the phone's picture, which is the first;
 * the same picture at the frames' own size; this server's own merge, which keeps straight lines straight wherever
 * the phone's does; and that merge on a cylinder, where the flat picture is wide and costly. */
export type WayName = 'phone' | 'larger' | 'server' | 'cylinder';

/** The order the ways are shown in: the first merge, then this server's own and the same on a cylinder, then the
 * first drawn larger (the owner, 2026-12-23: of those that can be asked for, the server's own is
 * the better picture). The server lists them as `tonality_merge::ways::Way::ALL` does, which the wire keeps; a way
 * this page doesn't know comes last. */
const SHOWN_ORDER: string[] = ['phone', 'server', 'cylinder', 'larger'];
const shown = (way: string) => {
	const at = SHOWN_ORDER.indexOf(way);
	return at < 0 ? SHOWN_ORDER.length : at;
};

/** A package's ways in the order they are shown. */
export function shownWays<T extends { way: WayName }>(ways: T[]): T[] {
	return [...ways].sort((a, b) => shown(a.way) - shown(b.way));
}

/** Where a package stands (`tonality_api::panoramas::Standing`). */
export type PanoramaState = 'receiving' | 'ready' | 'queued' | 'merging' | 'merged' | 'failed' | 'cancelled';

/** A merge filed in the photo folder: where, and the photo's key. */
export type Filed = { path: string; key: string | null };

/** One way of a package (`tonality_api::panoramas::ways_view`): where its merge stands, or `offered` with what it would
 * be (`width`, `height`, `times` the phone's) and the memory it `needs`, in bytes, and whether that `fits` what is free. */
export type PanoramaWay = {
	way: WayName;
	state: 'offered' | 'queued' | 'merging' | 'merged' | 'failed' | 'cancelled';
	progress?: number;
	stage?: string;
	error?: string;
	result?: Filed;
	width?: number;
	height?: number;
	times?: number;
	needs?: number;
	fits?: boolean;
};

/** A panorama's package kept here (`tonality_api::panoramas::view`). */
export type Panorama = {
	id: string;
	merge: Merge;
	state: PanoramaState;
	day: string;
	missing: string[];
	files: { name: string; size: number }[];
	progress: number;
	stage?: string;
	error?: string;
	result?: Filed;
	/** The phone sent its own merge, which is the first here. */
	finished?: boolean;
	/** The files a merge here would need, still on the phone: the further ways wait for them. */
	unsent?: string[];
	ways: PanoramaWay[];
	/** The memory free on the server now, in bytes, where it says. */
	memoryFree?: number;
};

/** The panoramas sent here by whoever asks, newest first: what was made of each, not what could be. */
export async function panoramas(): Promise<Panorama[]> {
	const r = await api('/api/panoramas');
	return (await r.json()).panoramas ?? [];
}

const one = (id: string) => `/api/panoramas/${encodeURIComponent(id)}`;

/** One panorama, with the ways on offer and what each needs. */
export async function panorama(id: string): Promise<Panorama> {
	return (await api(one(id))).json();
}

/** Merge a panorama one way: the first merge (`phone`), or a further picture beside it. The panorama as it then stands. */
export async function mergePanorama(id: string, way: WayName): Promise<Panorama> {
	const r = await api(`${one(id)}/merge`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ way }) });
	return r.json();
}

/** Give up a panorama's merge under way, one way's. */
export async function stopPanorama(id: string, way: WayName): Promise<Panorama> {
	return (await api(`${one(id)}/merge?way=${way}`, { method: 'DELETE' })).json();
}

/** Whether this server takes folders sent from a computer (`/api/capabilities`' `push`). */
export async function offered(): Promise<boolean> {
	try {
		const r = await fetch('/api/capabilities');
		return r.ok && !!(await r.json()).push;
	} catch {
		return false;
	}
}

/** Bytes as a person reads them. */
export function size(n: number): string {
	if (n < 1e6) return `${Math.max(1, Math.round(n / 1e3))} KB`;
	if (n < 1e9) return `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB`;
	return `${(n / 1e9).toFixed(n < 1e10 ? 1 : 0)} GB`;
}

/** "1 photo", "3 photos". */
export function count(n: number, one: string, many = `${one}s`): string {
	return `${n} ${n === 1 ? one : many}`;
}
