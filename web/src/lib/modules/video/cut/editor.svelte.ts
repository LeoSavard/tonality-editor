// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline page's state (module `video-editor`, docs/VIDEO.md, "The pages"): the phone's `VideoModel`
 * (`VideoEditor.swift`) on the web. It holds the timeline and what the page knows of its clips, where the playhead is
 * and whether it plays, what is chosen, what waits above the timeline, and the export; and it applies what the tracks
 * and the picture report with the model's operations (`model.ts`): live while a drag goes on (shown, not kept), kept
 * when it ends, each a step of undo and a version.
 *
 * Every change is kept as it is made, as a version of the timeline on the server, named by this tab's session: a
 * change made here while another tab or device changed it too is put together with theirs, or kept apart from it
 * where both changed the same thing (the status line says so, and History holds both). Another device's change is
 * heard by the event stream and shown. Undo goes back through this tab's own changes, then on back along the
 * versions the timeline was made from (after a reload, each step kept as a change of its own).
 */
import { goto } from '$app/navigation';
import { HttpError } from '$lib/api';
import type { EditParams } from '$lib/types';
import * as tl from '../timeline';
import type { Timeline, Title, Transform } from '../timeline';
import { clip as loadClip, follow, posterUrl, proxy as askProxy, rememberedCodec, type Clip, type ClipEdit, type Codec, type Proxy, type RenderEvent } from '../video';
import { keepOwnPreviews, otherCopy, wantsOwnPreviews } from '../copies';
import * as cut from './model';
import { fileNote, moved, pieceLevel, sliderOf, type Level } from './gain';
import { pictureUrl } from '../media';
import type { Piece, Place, Sel } from './model';

/** A waiting piece being carried onto the timeline: where the pointer is, in the page's coordinates. */
/** What Sync audio found for one clip: its report, and whether the sound was laid under it (`laid`), waits for a
 *  yes (`unsure`), or couldn't be (`failed`, `why`). `ready` only while the others are still being checked. */
export type SyncLine = { kind: Sel['kind']; id: string | undefined; name: string; sound: string | undefined; report: tl.SyncReport | null; state: 'ready' | 'laid' | 'unsure' | 'failed'; why: string };
export type Carrying = { piece: Piece; x: number; y: number };

/** What a clash's setting is called. */
const CHANGED: Record<string, string> = { name: 'the name', size: 'the frame', rate: 'the rate', items: 'the storyline', audio: 'the separated sound', 'items/order': 'the storyline’s order', overlays: 'the overlays' };
/** What an item's, a sound's or an overlay's clashing field is called. */
const FIELDS: Record<string, string> = { in_s: 'in point', out_s: 'out point', at_s: 'place', key: 'clip', grade: 'grade', sound_apart: 'sound', lane: 'lane', opacity: 'opacity', transform: 'place in the frame', speed: 'speed', fade_in: 'fade in', fade_out: 'fade out', gain_db: 'level', muted: 'mute', title: 'words' };
/** The export's stages, in words. */
const STAGES: Record<string, string> = { frames: 'Developing the frames', encode: 'Finishing the picture', sound: 'Making the sound', join: 'Putting them together' };
/** What a cancelled export's job says (the server's `CANCELLED`). */
const CANCELLED = 'Cancelled.';

/** A clip's own edit changed from as it came: the sliders sign on its block. */
function edited(e: ClipEdit | undefined): boolean {
	return !!e && (!!e.turns || !!e.volumeDb || e.muted || !!e.grade || !!e.still || !!e.steady);
}

export class Editor {
	readonly id: string;
	/** This tab, so its saves within minutes are one version and another tab's never are. */
	readonly session = globalThis.crypto?.randomUUID?.() ?? Math.random().toString(36).slice(2);

	timeline = $state<Timeline | null>(null);
	clips = $state<Record<string, Clip>>({});
	/** Each clip's own edit and grade (the still's, where the grade is made on one), by key. */
	edits = $state<Record<string, { edit: ClipEdit; grade: EditParams | null }>>({});
	previews = $state<Record<string, Proxy>>({});
	/** The clips and pictures the timeline names that this server hasn't. */
	missing = $state<string[]>([]);
	error = $state('');
	/** What the last save or event met: another device's change put together with this one's (`merged`), kept apart
	 *  from it (`conflict`, naming what clashed), shown here (`heard`), or this one's lost (`stale`). */
	notice = $state<{ kind: 'merged' | 'conflict' | 'heard' | 'stale'; text: string } | null>(null);
	saving = $state(false);
	/** The version on screen: what the next save names as the one it was made from. */
	head = '';
	versions = $state<{ head: string; nodes: tl.Version[] } | null>(null);

	/** This tab's undo and redo: the timeline as it was before each change, and before each undo. Under this tab's own
	 *  steps, the versions it was made from, by id, read as Undo reaches them. */
	undoStack = $state<(Timeline | string)[]>([]);
	redoStack = $state<Timeline[]>([]);
	/** A version Undo reached being read. */
	stepping = $state(false);

	/** The playhead, seconds of the timeline; playing; while a bracket is dragged, the time the picture shows. */
	at = $state(0);
	playing = $state(false);
	edge = $state<number | null>(null);

	/** The block chosen (its brackets trim it, the tools act on it), and those a box or ⇧-click chose. */
	selection = $state<Sel | null>(null);
	chosen = $state<Sel[]>([]);
	/** The Transform tool, on for the chosen clip or overlay; its crop handles. */
	transforming = $state(false);
	cropping = $state(false);

	/** What waits above the timeline, to be put on it; the piece being carried there. */
	waiting = $state<Piece[]>([]);
	carrying = $state<Carrying | null>(null);

	/** The export under way and how far it has gone; the codec; the timeline's exports, as the server keeps them. */
	job = $state<{ id: string; file: string } | null>(null);
	progress = $state<RenderEvent | null>(null);
	codec = $state<Codec>(rememberedCodec());
	exports = $state<tl.Exported[]>([]);

	/** The timeline as it was when a drag began: each step of the drag is made from it, the last kept. */
	private base: Timeline | null = null;
	private saveTimer: ReturnType<typeof setTimeout> | undefined;
	private saveQueue: Promise<void> = Promise.resolve();
	private timers: ReturnType<typeof setTimeout>[] = [];
	private stopFollowing: (() => void) | undefined;
	private stopHearing: (() => void) | undefined;
	private seeding = 0;
	/** Where the Level slider was last moved to, until it is let go (`keepLevel`). */
	private levelAt: number | null = null;

	constructor(id: string) {
		this.id = id;
	}

	// ---------- what the page reads

	/** The timeline's length, from its first frame to its last. */
	get total(): number {
		return this.timeline ? tl.duration(this.timeline) : 0;
	}
	/** What the tracks need of each clip: its length, name, and whether its own edit was changed. */
	get trackClips(): Record<string, { duration: number; name: string; edited: boolean }> {
		const out: Record<string, { duration: number; name: string; edited: boolean }> = {};
		for (const [key, c] of Object.entries(this.clips)) out[key] = { duration: c.duration, name: c.name, edited: edited(this.edits[key]?.edit) };
		return out;
	}
	/** A clip's frame at `t` seconds of it through its own edit, or a picture's still, `width` wide at most. */
	thumb = (key: string, t: number, width: number): string => {
		if (this.isPicture(key)) return pictureUrl(key, width);
		const e = this.edits[key];
		if (!e) return '';
		return posterUrl(key, e.edit, (e.edit.still ? e.grade : e.edit.grade) as EditParams | null, t, Math.max(64, Math.round(width)));
	};
	/** Whether a key is a picture's on this timeline (in its storyline or over it), or a piece waiting. */
	isPicture(key: string): boolean {
		const t = this.timeline;
		return (
			!!t &&
			(t.items.some((i) => i.key === key && i.kind === 'picture') ||
				(t.overlays ?? []).some((o) => o.key === key && o.kind === 'picture') ||
				this.waiting.some((w) => w.key === key && w.kind === 'picture'))
		);
	}
	/** What the Transform tool is on: the chosen storyline clip or overlay, while the tool is. */
	get transformed(): Sel | null {
		const s = this.selection;
		return this.transforming && s && s.kind !== 'sound' && this.timeline && cut.exists(this.timeline, s) ? s : null;
	}
	/** The chosen one's speed and fades, for the timing row. */
	get timing() {
		return this.selection && this.timeline ? cut.timing(this.timeline, this.selection) : null;
	}
	/** The chosen overlay, where it is a title: its index. */
	get selectedTitle(): number | null {
		const s = this.selection;
		return s?.kind === 'overlay' && this.timeline?.overlays?.[s.index]?.kind === 'title' ? s.index : null;
	}
	/** The clip of what is chosen, whose own edit Edit clip opens. */
	get selectedKey(): string | null {
		const s = this.selection;
		const t = this.timeline;
		if (!s || !t) return null;
		if (s.kind === 'item') return t.items[s.index] && t.items[s.index].kind !== 'picture' ? t.items[s.index].key : null;
		if (s.kind === 'sound') return t.audio?.[s.index]?.key ?? null;
		const o = t.overlays?.[s.index];
		return o && (o.kind ?? 'video') === 'video' ? o.key : null;
	}
	/** The chosen storyline clip's sound is apart. */
	get soundApart(): boolean {
		const s = this.selection;
		return s?.kind === 'item' && !!this.timeline?.items[s.index]?.sound_apart;
	}
	/** The export under way, and its line. */
	get exporting(): boolean {
		return !!this.job && (!this.progress || this.progress.kind === 'progress');
	}
	get exportShare(): number {
		return this.progress?.kind === 'progress' ? this.progress.overall : 0;
	}
	get exportLine(): string | null {
		const p = this.progress;
		if (this.exporting) return p?.kind === 'progress' ? `Exporting: ${(STAGES[p.stage] ?? p.stage).toLowerCase()}, ${Math.round(p.overall * 100)} %` : 'Exporting: waiting to start';
		if (p?.kind === 'failed') return p.message === CANCELLED ? 'Export cancelled.' : `Failed: ${p.message}`;
		return null;
	}
	/** Where the timeline stands, when nothing else is to be said: its length, frame and rate. */
	get summary(): string {
		const t = this.timeline;
		if (!t) return '';
		const parts = [cut.time(this.total), `${t.width} × ${t.height}`, `${Math.round(tl.fps(t) * 100) / 100} fps`];
		if (this.missing.length) parts.push(`${this.missing.length} ${this.missing.length === 1 ? 'clip' : 'clips'} not on this server`);
		return parts.join(' · ');
	}

	// ---------- opening

	async load() {
		try {
			const r = await tl.get(this.id);
			this.timeline = tl.withIds(r.timeline);
			this.head = r.head;
			this.clips = r.clips;
			this.missing = (r as { missing?: string[] }).missing ?? [];
			this.seedUndo(r.head);
			this.knowAll(r.timeline);
		} catch (e) {
			this.error = e instanceof HttpError && e.status === 404 ? 'This timeline isn’t here: it may have been deleted.' : e instanceof Error ? e.message : String(e);
		}
		this.loadExports();
		this.stopHearing = tl.changes((e) => this.heard(e));
	}

	destroy() {
		this.timers.forEach(clearTimeout);
		clearTimeout(this.saveTimer);
		this.stopFollowing?.();
		this.stopHearing?.();
	}

	/** A clip's own edit read, and its preview asked for. */
	async know(key: string) {
		if (this.edits[key]) return;
		try {
			const r = await loadClip(key);
			this.clips = { ...this.clips, [key]: r.clip };
			this.edits = { ...this.edits, [key]: { edit: r.edit, grade: r.grade } };
		} catch {
			/* A clip gone from the folders: the tracks say so. */
			return;
		}
		this.watchPreview(key);
	}
	/** Every clip `t` names (its storyline's, its sounds' and its video overlays'). */
	knowAll(t: Timeline) {
		const keys = new Set([...t.items.filter((i) => i.kind !== 'picture').map((i) => i.key), ...(t.audio ?? []).map((s) => s.key), ...(t.overlays ?? []).filter((o) => (o.kind ?? 'video') === 'video').map((o) => o.key)]);
		for (const k of keys) this.know(k);
	}
	/** The clips whose preview is the server's own, asked for by name: this browser showed no picture of Immich's
	 *  encode of them. */
	private own = new Set<string>();
	/** This browser can't show Immich's encode of a clip (the viewer's finding): the server's own preview is asked
	 *  for in its place, and made if there is none yet. `always`: it showed no picture of it and said nothing (a codec
	 *  it doesn't decode), so every clip's own preview is asked for, here, from now on: the other clips' now, each
	 *  before its time comes rather than as it does. Returns the clips whose preview is asked for anew. */
	ownPreview(key: string, always: boolean): string[] {
		if (always) keepOwnPreviews();
		const encodes = always ? Object.keys(this.previews).filter((k) => otherCopy(this.previews[k], false) === 'own') : [];
		const anew = [key, ...encodes].filter((k, i, all) => !this.own.has(k) && all.indexOf(k) === i);
		for (const k of anew) {
			this.own.add(k);
			this.previews = { ...this.previews, [k]: { state: 'queued' } };
			this.watchPreview(k);
		}
		return anew;
	}
	private async watchPreview(key: string) {
		let p: Proxy;
		try {
			p = await askProxy(key, this.own.has(key) || wantsOwnPreviews());
		} catch (e) {
			p = { state: 'failed', error: e instanceof Error ? e.message : String(e) };
		}
		this.previews = { ...this.previews, [key]: p };
		if (p.state === 'queued' || p.state === 'making') this.timers.push(setTimeout(() => this.watchPreview(key), 1500));
	}

	// ---------- another tab or device's change, heard: fetched again. Not while a change waits or goes out here, or a
	// drag goes on: this page's save meets the other's and is put together with it.

	private busy() {
		return this.saveTimer !== undefined || this.saving || this.base !== null;
	}
	async heard(e: tl.Changed | null) {
		if (!this.timeline || (e && e.id !== this.id) || this.busy()) return;
		if (e?.deleted) {
			this.error = 'This timeline was deleted on another device.';
			return;
		}
		if (e && e.head === this.head && e.updated === this.timeline.updated) return;
		try {
			const r = await tl.get(this.id);
			if (this.busy()) return;
			this.adopt(tl.withIds(r.timeline));
			this.head = r.head;
			this.missing = (r as { missing?: string[] }).missing ?? [];
			// Another device's change: this tab's own steps no longer apply. Undo goes back along the versions.
			this.undoStack = [];
			this.redoStack = [];
			this.seedUndo(r.head);
			this.clips = { ...this.clips, ...r.clips };
			this.knowAll(r.timeline);
			if (e) this.notice = { kind: 'heard', text: 'Changed on another device: this is the latest.' };
			if (this.versions) this.loadVersions();
		} catch {
			/* Gone meanwhile: the next event says so. */
		}
	}
	/** A timeline from elsewhere shown, the selection kept where it still names something (the phone's
	 *  `adoptFromServer`). */
	private adopt(t: Timeline) {
		// What is chosen is found again by its id: a save answered, or a change merged from another device, may have
		// moved it in its list, and several chosen stay chosen.
		const was = this.timeline;
		const again = (x: Sel): Sel | null => (was ? cut.find(t, x.kind, cut.idOf(was, x)) : null) ?? (cut.exists(t, x) && !(was && cut.idOf(was, x)) ? x : null);
		const selection = this.selection ? again(this.selection) : null;
		const chosen = this.chosen.map(again).filter((x): x is Sel => x !== null);
		this.timeline = t;
		this.selection = selection;
		this.chosen = chosen;
		this.at = Math.min(this.at, tl.duration(t));
	}

	// ---------- keeping the timeline: each change a moment after the last, as a version

	/** `next` shown and kept; `undoable`: the timeline before it goes on the undo stack. */
	change(next: Timeline | null, undoable = true, whole = false) {
		if (!next || !this.timeline || next === this.timeline) return;
		// What is wired to a storyline clip goes where the change took that clip (`cut.follow`); not for a timeline
		// taken `whole` (another version, an undo, a drag that has followed already).
		if (undoable && !whole) next = cut.follow($state.snapshot(this.timeline) as Timeline, next);
		// A drag that never said it ended: what it showed is where this change starts from.
		this.base = null;
		if (undoable) {
			this.undoStack = [...this.undoStack.slice(-99), $state.snapshot(this.timeline) as Timeline];
			this.redoStack = [];
		}
		this.timeline = next;
		// What the status line said of the last export, or of another device's change merged or shown, is past.
		if (this.progress?.kind === 'done') [this.job, this.progress] = [null, null];
		if (this.notice?.kind === 'heard' || this.notice?.kind === 'merged') this.notice = null;
		this.error = '';
		clearTimeout(this.saveTimer);
		this.saveTimer = setTimeout(() => this.save(), 400);
	}
	/** A step of a drag: `apply` made on the timeline as the drag began; shown while `done` is false, kept (one step of
	 *  undo, one version) when it is true. `apply`'s null leaves the timeline as it was. */
	live(apply: (t: Timeline) => Timeline | null, done: boolean) {
		if (!this.timeline) return;
		this.base ??= $state.snapshot(this.timeline) as Timeline;
		const made = apply(this.base);
		const next = made ? cut.follow(this.base, made) : this.base;
		if (!done) {
			this.timeline = next;
			return;
		}
		const before = this.base;
		this.base = null;
		this.timeline = before;
		this.change(next, true, true);
	}
	/** What waits to be kept, kept now. */
	async flush() {
		this.keepLevel();
		if (this.saveTimer === undefined) return this.saveQueue;
		clearTimeout(this.saveTimer);
		return this.save();
	}
	/** Saves go one after another: each names the version the one before it made, so a tab never meets its own save
	 *  as another device's. */
	private save(): Promise<void> {
		this.saveTimer = undefined;
		this.saveQueue = this.saveQueue.then(() => this.saveNow());
		return this.saveQueue;
	}
	private async saveNow() {
		if (!this.timeline) return;
		const sent = $state.snapshot(this.timeline) as Timeline;
		this.saving = true;
		try {
			const r = await tl.saveVersion(sent, this.head, this.session);
			if (r.stale) {
				// Made from a version no longer there: the timeline as it stands, said so.
				this.adopt(tl.withIds(r.timeline));
				this.head = r.head;
				this.knowAll(r.timeline);
				this.notice = { kind: 'stale', text: 'Changed on another device from a version no longer kept: this is the latest, and the change just made here was not kept.' };
			} else {
				const s = r.saved;
				const unchanged = this.base === null && JSON.stringify($state.snapshot(this.timeline)) === JSON.stringify(sent);
				this.head = s.head;
				if (unchanged) {
					this.adopt(tl.withIds(s.timeline));
					this.knowAll(s.timeline);
				}
				// Changed again while this was out: go on from this tab's own side, so the next save meets only what
				// the other side did and is put together with it again.
				else if (s.merged) this.head = s.merged.from[1];
				if (s.forked && s.conflict) {
					const what = [...new Set(s.conflict.settings.map((c) => this.clashed(c.path)))].join(', ');
					this.notice = { kind: 'conflict', text: `Also changed on another device, in the same place (${what}): this version is current, the other is in History.` };
				} else if (s.merged) this.notice = { kind: 'merged', text: 'Also changed on another device: those changes were added to this one.' };
			}
			this.error = '';
			if (this.versions) this.loadVersions();
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
		this.saving = false;
	}

	/** A clash said: a setting (`name`, `items`), the storyline's order (`items/order`), an entry removed on one side
	 *  and changed on the other (`items/<id>`), or one of its fields changed on both (`items/<id>/in_s`). */
	clashed(path: string): string {
		if (CHANGED[path]) return CHANGED[path];
		const [list, entry, field] = path.split('/');
		const t = this.timeline;
		if (list === 'overlays') return field ? `the ${FIELDS[field] ?? field} of an overlay` : 'an overlay, removed on one side';
		if (list !== 'items' && list !== 'audio') return path;
		const found = list === 'items' ? t?.items.find((i) => i.id === entry) : t?.audio?.find((s) => s.id === entry);
		// The phone's words for where a clip sits in the frame.
		if (list === 'items' && field === 'transform') {
			const n = t ? t.items.findIndex((i) => i.id === entry) : -1;
			return n >= 0 ? `where clip ${n + 1} sits in the frame` : 'where a clip sits in the frame';
		}
		const name = found ? this.clips[found.key]?.name : undefined;
		const what = list === 'items' ? (name ? `the clip “${name}”` : 'a clip') : name ? `the sound of “${name}”` : 'a separated sound';
		return field ? `the ${FIELDS[field] ?? field} of ${what}` : `${what}, removed on one side`;
	}

	// ---------- the versions

	async loadVersions() {
		try {
			this.versions = await tl.history(this.id);
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}
	/** Version `node` made current again: shown, undoable. What waits to be kept is kept first. */
	async openVersion(node: string) {
		await this.flush();
		try {
			const before = this.timeline ? ($state.snapshot(this.timeline) as Timeline) : null;
			await this.shown(await tl.checkout(this.id, node));
			if (before) {
				this.undoStack = [...this.undoStack.slice(-99), before];
				this.redoStack = [];
			}
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}
	/** A version the server made current (opened, or its later versions deleted): shown. */
	private async shown(s: tl.Saved) {
		this.timeline = tl.withIds(s.timeline);
		this.head = s.head;
		this.selection = null;
		this.chosen = [];
		this.at = Math.min(this.at, tl.duration(s.timeline));
		this.knowAll(s.timeline);
		this.notice = null;
		await this.loadVersions();
	}
	async deleteLater(node: string) {
		await this.flush();
		try {
			await this.shown(await tl.deleteAfter(this.id, node));
			// What undo held may be among what went: it starts again from here, back along this version's parents.
			this.undoStack = [];
			this.redoStack = [];
			this.seedUndo(node);
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}
	async nameVersion(node: string, label: string) {
		try {
			await tl.nameVersion(this.id, node, label);
			await this.loadVersions();
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}

	// ---------- undo and redo: this tab's own changes, then the versions the timeline was made from

	/** Undo seeded from the server's versions: under this tab's own steps, the parents of version `from`. */
	async seedUndo(from: string) {
		const n = ++this.seeding;
		try {
			const h = await tl.history(this.id);
			if (n !== this.seeding) return;
			this.undoStack = [...tl.ancestry(h.nodes, from).reverse(), ...this.undoStack.filter((s) => typeof s !== 'string')];
		} catch {
			/* No versions to go back to: Undo has this tab's own steps only. */
		}
	}
	get canUndo() {
		return this.undoStack.length > 0 && !this.stepping;
	}
	get canRedo() {
		return this.redoStack.length > 0;
	}
	async undo() {
		const top = this.undoStack.at(-1);
		if (top === undefined || !this.timeline || this.stepping) return;
		let before: Timeline;
		if (typeof top === 'string') {
			this.stepping = true;
			try {
				const held = await tl.version(this.id, top);
				before = tl.withIds({ ...held, id: this.timeline.id, updated: this.timeline.updated });
			} catch (e) {
				this.error = e instanceof Error ? e.message : String(e);
				return;
			} finally {
				this.stepping = false;
			}
			if (this.undoStack.at(-1) !== top || !this.timeline) return;
		} else before = top;
		this.redoStack = [...this.redoStack, $state.snapshot(this.timeline) as Timeline];
		this.undoStack = this.undoStack.slice(0, -1);
		this.restore(before);
	}
	redo() {
		const after = this.redoStack.at(-1);
		if (!after || !this.timeline) return;
		this.undoStack = [...this.undoStack, $state.snapshot(this.timeline) as Timeline];
		this.redoStack = this.redoStack.slice(0, -1);
		this.restore(after);
	}
	/** An undo's or a redo's timeline shown and kept; nothing chosen, as on the phone. */
	private restore(t: Timeline) {
		this.change(t, false);
		this.knowAll(t);
		this.selection = null;
		this.chosen = [];
		this.transforming = false;
	}

	// ---------- the playhead

	toggle() {
		if (this.total <= 0) return;
		if (!this.playing && this.at >= this.total - 0.05) this.at = 0;
		this.playing = !this.playing;
	}
	/** The playhead moved by the timeline or the keys: paused there. */
	scrub(t: number) {
		this.playing = false;
		this.at = Math.min(Math.max(0, t), this.total);
	}
	/** The playhead `frames` frames on (back where negative). */
	step(frames: number) {
		if (this.timeline) this.scrub(this.at + frames * tl.frame(this.timeline));
	}
	/** While playing, the playhead as the picture plays it. */
	played(t: number) {
		if (this.playing) this.at = Math.min(Math.max(0, t), this.total);
	}
	ended() {
		this.playing = false;
		this.at = this.total;
	}

	// ---------- choosing

	/** A block chosen (null: none); `add` (⇧-click), it joins those chosen, or leaves them. While Sync audio waits
	 *  for its other half (`syncFrom`), the block chosen is that half where it can be. */
	select(s: Sel | null, add = false) {
		this.keepLevel();
		const from = this.syncFrom;
		this.syncFrom = null;
		if (from && s && this.timeline) {
			const first = cut.find(this.timeline, from.kind, from.id);
			if (first && cut.syncPair(this.timeline, [first, s])) {
				this.selection = null;
				this.transforming = false;
				this.chosen = [first, s];
				void this.sync();
				return;
			}
		}
		if (!add || !s) {
			this.selection = s;
			this.chosen = [];
			if (!s || s.kind === 'sound') this.transforming = false;
			return;
		}
		const same = (a: Sel) => a.kind === s.kind && a.index === s.index;
		let all = [...this.chosen];
		if (this.selection && !all.some((a) => a.kind === this.selection!.kind && a.index === this.selection!.index)) all.push(this.selection);
		all = all.some(same) ? all.filter((a) => !same(a)) : [...all, s];
		this.selection = null;
		this.transforming = false;
		this.chosen = all;
	}
	/** Those a box covers. */
	choose(all: Sel[]) {
		this.keepLevel();
		this.selection = null;
		this.transforming = false;
		this.chosen = all;
	}
	/** Nothing chosen. */
	letGo() {
		this.syncFrom = null;
		this.selection = null;
		this.chosen = [];
		this.transforming = false;
		this.cropping = false;
	}

	// ---------- the tracks' events

	/** A bracket dragged: an item's in or out (clip seconds), a sound's or an overlay's start or end (timeline
	 *  seconds). */
	trim(s: Sel, edge: 'start' | 'end', value: number, done: boolean) {
		this.live((t) => {
			if (s.kind === 'item') {
				const it = t.items[s.index];
				if (!it) return null;
				// A picture has no clip to run out of.
				const d = it.kind === 'picture' ? 24 * 3600 : this.clips[it.key]?.duration;
				return d ? tl.trim(t, s.index, edge === 'start' ? { in_s: value } : { out_s: value }, d) : null;
			}
			if (s.kind === 'sound') {
				const d = t.audio?.[s.index] ? this.clips[t.audio[s.index].key]?.duration : undefined;
				return d ? cut.trimSound(t, s.index, edge === 'start' ? { start: value } : { end: value }, d) : null;
			}
			const o = t.overlays?.[s.index];
			if (!o) return null;
			const d = (o.kind ?? 'video') === 'video' ? this.clips[o.key]?.duration : undefined;
			return cut.trimOverlay(t, s.index, edge === 'start' ? { start: value } : { end: value }, d);
		}, done);
	}

	/** A block held and moved to `to`: an item among the others (`storyline`: where it ends, as the phone's
	 *  `move(from:to:)`) or onto a lane; an overlay in time and lane, or into the storyline (before item `storyline`); a
	 *  sound in time. Held among those chosen, they all move by as much. */
	move(s: Sel, to: Place, done: boolean) {
		const many = this.chosen.length > 1 && this.chosen.some((c) => c.kind === s.kind && c.index === s.index);
		if (many) {
			const chosen = this.chosen;
			let after: Sel[] = chosen;
			this.live((t) => {
				const from = cut.span(t, s);
				if (!from) return null;
				const dt = 'at_s' in to ? to.at_s - from.start : 0;
				const o = s.kind === 'overlay' ? t.overlays?.[s.index] : undefined;
				const lanes = o && 'lane' in to ? to.lane - cut.laneOf(o) : 0;
				const r = cut.moveChosen(t, chosen, dt, lanes);
				after = r.chosen;
				return r.timeline;
			}, done);
			if (done) this.chosen = after;
			return;
		}
		let sel: Sel | null = s;
		this.live((t) => {
			if (s.kind === 'item') {
				if ('storyline' in to) {
					const target = Math.min(Math.max(0, to.storyline), t.items.length - 1);
					sel = { kind: 'item', index: target };
					return target === s.index ? null : tl.move(t, s.index, target);
				}
				const r = cut.itemToLane(t, s.index, to.at_s, to.lane);
				sel = r ? { kind: 'overlay', index: r.index } : s;
				return r?.timeline ?? null;
			}
			if (s.kind === 'sound') return 'at_s' in to ? cut.moveSound(t, s.index, to.at_s) : null;
			if ('storyline' in to) {
				const r = cut.laneToStoryline(t, s.index, to.storyline);
				sel = r ? { kind: 'item', index: r.index } : s;
				return r?.timeline ?? null;
			}
			const id = t.overlays?.[s.index]?.id;
			const next = cut.moveOverlay(t, s.index, to.at_s, to.lane);
			sel = cut.find(next, 'overlay', id) ?? s;
			return next;
		}, done);
		this.selection = sel;
		this.chosen = [];
	}

	/** A waiting piece let go over the timeline: into the storyline (before item `storyline`) or onto a lane. */
	drop(piece: Piece, to: Place) {
		if (!this.timeline || !this.waiting.some((w) => w.id === piece.id)) return;
		const r = 'storyline' in to ? cut.placeInStoryline(this.timeline, piece, to.storyline) : cut.placeOver(this.timeline, piece, to.at_s, to.lane);
		this.placed(piece, r);
	}
	/** A waiting piece put in the storyline at the playhead (before the clip under it, or after it past its middle). */
	putInStoryline(id: string) {
		const piece = this.waiting.find((w) => w.id === id);
		if (!piece || !this.timeline) return;
		this.placed(piece, cut.placeInStoryline(this.timeline, piece, cut.storylinePlace(this.timeline, this.at)));
	}
	/** A waiting piece laid over the storyline at the playhead. */
	putOver(id: string) {
		const piece = this.waiting.find((w) => w.id === id);
		if (!piece || !this.timeline) return;
		this.placed(piece, cut.placeOver(this.timeline, piece, this.at, 0));
	}
	/** A piece placed: it leaves the waiting area, chosen; a title with the Transform tool on, to place it on the
	 *  picture (the phone's). */
	private placed(piece: Piece, r: { timeline: Timeline; sel: Sel }) {
		this.carrying = null;
		this.change(r.timeline);
		this.unwait(piece.id);
		this.select(r.sel);
		if (piece.kind === 'video') this.know(piece.key);
		if (piece.kind === 'title') {
			this.transforming = false;
			this.toggleTransform();
		}
	}

	// ---------- the picture's events

	/** The Transform tool's place in the frame for a clip or an overlay. */
	transform(s: Sel, t: Transform, done: boolean) {
		this.live((tm) => cut.setTransform(tm, s, t), done);
	}
	/** An overlay's opacity as its slider moves. */
	opacity(s: Sel, v: number, done: boolean) {
		if (s.kind === 'overlay') this.live((t) => cut.setOpacity(t, s.index, v), done);
	}

	// ---------- the tools

	/** The clip under the playhead cut in two there. */
	split() {
		if (!this.timeline) return;
		const next = cut.cutAt(this.timeline, this.at);
		if (!next) {
			this.error = 'Put the playhead inside a clip, a frame or more from its ends, to cut it there.';
			return;
		}
		this.change(next);
		const at = tl.locate(next, this.at);
		if (at) this.select({ kind: 'item', index: at.index });
	}
	/** The chosen clip's sound separated (under the storyline, the picture silent), or, where it is apart, brought
	 *  back. */
	separate() {
		const s = this.selection;
		if (!this.timeline || s?.kind !== 'item') return;
		if (this.timeline.items[s.index]?.sound_apart) return this.change(cut.rejoinSound(this.timeline, s.index));
		const r = cut.separateSound(this.timeline, s.index);
		if (!r) return;
		this.change(r.timeline);
		this.select({ kind: 'sound', index: r.index });
	}
	// ---------- sync audio (docs/VIDEO.md, "Sync audio"): a clip and a sound chosen, and the server's checks run on
	// their two files; what they find lays the sound under the clip.

	/** The checks are running. */
	syncing = $state(false);
	/** Sync was pressed with one piece chosen: the next block chosen is its other half. */
	syncFrom = $state<{ kind: Sel['kind']; id: string } | null>(null);
	/** What the last Sync found, a line a clip: shown until closed. */
	synced = $state<SyncLine[] | null>(null);

	/** What is chosen, as Sync audio takes it: one sound and the clips to lay it under. */
	get syncPair(): { videos: Sel[]; sound: Sel } | null {
		const t = this.timeline;
		return t ? cut.syncPair(t, this.selection ? [this.selection] : this.chosen) : null;
	}
	/** The one piece chosen that could be half of a pair, the other half being somewhere on the timeline. */
	private get syncHalf(): Sel | null {
		const [t, s] = [this.timeline, this.selection];
		if (!t || !s) return null;
		const isClip = (x: Sel) => !!cut.syncPair(t, [x, { kind: 'sound', index: 0 }]);
		if (s.kind !== 'sound') return (t.audio ?? []).length > 0 && isClip(s) ? s : null;
		const clips = t.items.some((i) => i.kind !== 'picture') || (t.overlays ?? []).some((o) => (o.kind ?? 'video') === 'video');
		return clips && (t.audio ?? [])[s.index] ? s : null;
	}
	/** What is chosen is on a wire (a clip synced with a sound, or a sound with clips wired to it). */
	get wired(): boolean {
		const [t, s] = [this.timeline, this.selection];
		if (!t || !s) return false;
		if (s.kind !== 'sound') return cut.wireOf(t, s) !== null;
		const id = t.audio?.[s.index]?.id;
		return !!id && (cut.wiredTo(t, id).items.length > 0 || cut.wiredTo(t, id).overlays.length > 0);
	}
	/** The wire of what is chosen taken off: the clip and the sound stay where they are, and move apart from then on. */
	unwire() {
		if (this.timeline && this.selection && this.wired) this.change(cut.unwire(this.timeline, this.selection));
	}
	get canSync(): boolean {
		return !this.syncing && (!!this.syncPair || !!this.syncHalf);
	}
	/** What the Sync button says it will do. */
	get syncLabel(): string {
		if (this.syncing) return 'Matching the sounds…';
		const p = this.syncPair;
		if (p) return p.videos.length > 1 ? `Sync the sound to the ${p.videos.length} clips` : 'Sync the sound to the clip';
		if (this.syncFrom) return 'Now choose its other half';
		const h = this.syncHalf;
		if (h) return h.kind === 'sound' ? 'Sync this sound: then choose its clip' : 'Sync audio: then choose the sound recorded with this clip';
		return 'Sync audio: choose a clip and a sound recorded at the same time';
	}
	/** Sync pressed. A clip and a sound chosen: each clip's file and the sound's go through the server's checks,
	 *  one after the other, and every match that is sure or likely is laid (one step of undo); the rest are listed
	 *  to be looked at. One piece chosen: it waits for its other half, the next block chosen. */
	async sync() {
		const t = this.timeline;
		if (!t || this.syncing) return;
		const pair = this.syncPair;
		if (!pair) {
			const half = this.syncHalf;
			const id = half && cut.idOf(t, half);
			this.syncFrom = half && id ? { kind: half.kind, id } : null;
			return;
		}
		const sound = (t.audio ?? [])[pair.sound.index];
		const soundId = sound.id;
		const pieces = pair.videos.map((v) => ({ kind: v.kind, piece: v.kind === 'item' ? t.items[v.index] : t.overlays![v.index] }));
		this.syncing = true;
		this.error = '';
		const lines: SyncLine[] = [];
		try {
			for (const { kind, piece } of pieces) {
				const name = this.clips[piece.key]?.name ?? 'A clip';
				const line: SyncLine = { kind, id: piece.id, name, sound: soundId, report: null, state: 'failed', why: '' };
				lines.push(line);
				if (piece.key === sound.key) {
					line.why = 'This sound is the clip’s own: choose one from another recording.';
					continue;
				}
				try {
					line.report = await tl.syncAudio(piece.key, sound.key);
				} catch (e) {
					line.why = e instanceof HttpError ? e.message : 'The server couldn’t be reached.';
					continue;
				}
				const r = line.report;
				if (r.offsetS === null || !r.verdict) line.why = r.checks.find((c) => c.pass === false)?.words ?? 'The two couldn’t be matched.';
				else line.state = r.verdict === 'unsure' ? 'unsure' : 'ready';
			}
			// Laid on the timeline as it is now: it may have changed while the checks ran.
			let next = this.timeline;
			for (const line of lines) {
				if (line.state !== 'ready' || !next) continue;
				const laid = this.laySynced(next, line);
				if (laid) [next, line.state] = [laid, 'laid'];
			}
			if (next && next !== this.timeline) {
				this.change(next);
				this.chosen = [];
				const again = cut.find(next, 'sound', soundId);
				this.selection = again;
			}
			this.synced = lines;
		} finally {
			this.syncing = false;
		}
	}
	/** A line's match laid on `t`; the line says why where it can't be. */
	private laySynced(t: Timeline, line: SyncLine): Timeline | null {
		const r = line.report;
		const video = cut.find(t, line.kind, line.id);
		const sound = cut.find(t, 'sound', line.sound);
		if (!r || r.offsetS === null || !r.method || !r.verdict || !video || !sound) {
			[line.state, line.why] = ['failed', 'The clip or the sound is no longer on the timeline.'];
			return null;
		}
		const key = (t.audio ?? [])[sound.index].key;
		const laid = cut.syncSound(t, video, sound, { offset_s: r.offsetS, rate: r.rate, method: r.method, verdict: r.verdict }, this.clips[key]?.duration ?? Infinity);
		if (!laid) [line.state, line.why] = ['failed', 'The recording was running, but not while this part of the clip was shot.'];
		return laid?.timeline ?? null;
	}
	/** A match the checks weren't sure of, laid all the same (the review's "Use it"): to be judged by ear. */
	useSynced(line: SyncLine) {
		if (!this.timeline || line.state !== 'unsure') return;
		const next = this.laySynced(this.timeline, line);
		if (!next) return;
		line.state = 'laid';
		this.change(next);
		this.synced = this.synced ? [...this.synced] : null;
	}

	/** The chosen clip, overlay or sound removed; or all those chosen. */
	removeSelected() {
		if (!this.timeline) return;
		if (this.chosen.length) {
			this.change(cut.removeChosen(this.timeline, this.chosen));
			this.chosen = [];
			return;
		}
		if (!this.selection) return;
		this.change(cut.remove(this.timeline, this.selection));
		this.letGo();
	}
	setSpeed(speed: number) {
		if (this.timeline && this.selection) this.change(cut.setChosenSpeed(this.timeline, this.selection, speed));
	}
	setFades(fades: { in?: number; out?: number }) {
		if (this.timeline && this.selection) this.change(cut.setChosenFades(this.timeline, this.selection, fades));
	}
	/** The Transform tool on for the chosen clip or overlay, the playhead brought into it and paused there; a second
	 *  press turns it off. */
	toggleTransform() {
		if (this.transforming) {
			this.transforming = false;
			this.cropping = false;
			return;
		}
		const s = this.selection;
		if (!s || s.kind === 'sound' || !this.timeline) return;
		const span = cut.span(this.timeline, s);
		if (!span) return;
		this.playing = false;
		this.transforming = true;
		if (this.at < span.start || this.at >= span.end - 0.01) this.scrub(span.start + Math.min(0.04, (span.end - span.start) / 2));
	}
	/** Edit clip: the chosen clip's own page (its grade, sound and angle), or, for a title, its words and look
	 *  (`editTitle`, the page's sheet). */
	editClip(editTitle: (k: number) => void) {
		this.playing = false;
		if (this.selectedTitle !== null) return editTitle(this.selectedTitle);
		const key = this.selectedKey;
		if (key) goto(`/videos/${key}`);
	}
	// ---------- the chosen pieces' own level (the Level slider, `gain.ts`): kept in the timeline, on top of each
	// clip's own (its page's), a change of the timeline as a speed or a fade is: one step of undo when let go.

	/** The pieces with a sound of their own among what is chosen, in the order chosen: the Level slider's, the first
	 *  being the one it shows. A clip whose film has no sound is left out. */
	get levelSels(): Sel[] {
		const t = this.timeline;
		if (!t) return [];
		const all = this.selection ? [this.selection] : this.chosen;
		return all.filter((s) => {
			const p = cut.soundPiece(t, s);
			return !!p && this.clips[p.key]?.hasAudio !== false;
		});
	}
	/** Where the Level slider stands: the first chosen piece's own level, Off where it is muted. */
	get level(): number | null {
		const s = this.levelSels[0];
		const p = s && this.timeline ? cut.soundPiece(this.timeline, s) : null;
		return p ? sliderOf(pieceLevel(p)) : null;
	}
	/** The note beside the slider where the first chosen piece's clip has a level of its own ("File −6 dB"). */
	get fileLevel(): string | null {
		const s = this.levelSels[0];
		const p = s && this.timeline ? cut.soundPiece(this.timeline, s) : null;
		return p ? fileNote(this.edits[p.key]?.edit) : null;
	}
	/** The Level slider moved to `v` (`gain.ts`'s `moved`, from where the pieces were as it began to move): heard at
	 *  once, as the player plays each piece's level; kept, one step of undo and one version, when `done`. */
	setLevel(v: number, done: boolean) {
		const sels = this.levelSels;
		if (!sels.length) return;
		this.levelAt = done ? null : v;
		this.live((t) => {
			const base: Record<string, Level> = {};
			for (const s of sels) base[cut.selKey(s)] = pieceLevel(cut.soundPiece(t, s) ?? undefined);
			const next = moved(base, cut.selKey(sels[0]), v);
			return cut.setLevels(t, sels.map((sel) => ({ sel, level: next[cut.selKey(sel)] })));
		}, done);
	}
	/** The Level slider let go: where it was moved to kept. */
	keepLevel() {
		if (this.levelAt !== null) this.setLevel(this.levelAt, true);
	}

	/** A title's words and look changed: kept. */
	setTitle(k: number, title: Title) {
		if (!this.timeline) return;
		const o = this.timeline.overlays?.[k];
		if (!o || JSON.stringify(o.title) === JSON.stringify(title)) return;
		this.change(cut.setTitle(this.timeline, k, title));
	}
	/** A title restyled, and placed where its new style goes where it wasn't moved since its last style placed it. */
	restyle(k: number, title: Title, style: cut.TitleStyle): Title {
		const t = this.timeline;
		const o = t?.overlays?.[k];
		if (!t || !o) return title;
		const r = cut.restyle(title, style, o.transform);
		let next = cut.setTitle(t, k, r.title);
		if (r.place !== undefined) next = cut.setTransform(next, { kind: 'overlay', index: k }, r.place ?? undefined);
		this.change(next);
		return r.title;
	}
	rename(name: string) {
		const trimmed = name.trim().slice(0, 80);
		if (trimmed && this.timeline && trimmed !== this.timeline.name) this.change({ ...this.timeline, name: trimmed });
	}
	/** A setting of the timeline changed (the frame, the rate, how clips of another shape meet it). */
	update(patch: Partial<Timeline>) {
		if (!this.timeline) return;
		const next = { ...this.timeline, ...patch };
		if (JSON.stringify(next) !== JSON.stringify($state.snapshot(this.timeline))) this.change(next);
	}

	// ---------- what waits above the timeline

	wait(pieces: Piece[]) {
		this.waiting = [...this.waiting, ...pieces];
		for (const p of pieces) if (p.kind === 'video') this.know(p.key);
	}
	unwait(id: string) {
		this.waiting = this.waiting.filter((w) => w.id !== id);
	}
	clearWaiting() {
		this.waiting = [];
	}
	/** A clip of the server's waiting, by its clip. */
	waitClip(c: Clip) {
		this.clips = { ...this.clips, [c.key]: c };
		// A sound alone has no place to choose: it is laid at the playhead, under the storyline, and chosen (to sync
		// it, or to move it).
		if (c.soundOnly) {
			if (!this.timeline) return;
			const r = cut.addSound(this.timeline, c.key, c.duration, this.at);
			this.change(r.timeline);
			this.chosen = [];
			this.selection = { kind: 'sound', index: r.index };
			return;
		}
		this.wait([{ id: tl.newId(), kind: 'video', key: c.key, seconds: c.duration, name: c.name }]);
	}
	/** Plain text waiting, its style chosen afterwards with Edit clip (the phone's "Text"). */
	waitTitle() {
		this.wait([{ id: tl.newId(), kind: 'title', key: 'title', seconds: cut.PICTURE_SECONDS, name: 'Plain text' }]);
	}

	// ---------- the export

	async exportFilm() {
		await this.flush();
		this.error = '';
		this.progress = null;
		try {
			const started = await tl.exportTimeline(this.id, this.codec);
			this.job = { id: started.jobId, file: started.file };
			this.loadExports();
			this.stopFollowing?.();
			this.stopFollowing = follow(started.jobId, (e) => {
				this.progress = e;
				if (e.kind !== 'progress') this.loadExports();
			});
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}
	/** An export cancelled while it is made: this page's own, or one listed in History or Exports. */
	async cancelExport(job = this.job?.id) {
		if (!job) return;
		try {
			await tl.cancelExport(this.id, job);
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
		this.loadExports();
	}
	/** The timeline's exports, as the server keeps them with its versions. */
	async loadExports() {
		try {
			this.exports = await tl.exportsOf(this.id);
		} catch {
			/* Listed again when asked. */
		}
	}

	// ---------- films and pictures imported from this computer (Import from Files, or dropped on the page)

	/** Each file being sent, and how much of it has gone. */
	importing = $state<{ name: string; share: number }[]>([]);

	/** Files imported into the server, each waiting above the timeline once it is in: a film as its clip, a picture
	 *  as a picture. One the server refuses says why. */
	async importFiles(files: File[]) {
		for (const file of files) {
			const entry = { name: file.name, share: 0 };
			this.importing = [...this.importing, entry];
			try {
				const got = await tl.importFile(file, (share) => {
					this.importing = this.importing.map((x) => (x === entry || x.name === entry.name ? { ...x, share } : x));
				});
				if (got.kind === 'picture') this.wait([{ id: tl.newId(), kind: 'picture', key: got.key, seconds: cut.PICTURE_SECONDS, name: got.name }]);
				else this.waitClip(await this.clipWhenRead(got.key));
			} catch (e) {
				this.error = e instanceof Error ? e.message : String(e);
			} finally {
				this.importing = this.importing.filter((x) => x.name !== entry.name);
			}
		}
	}
	/** A film imported, as a clip: at once where it was filed here; a little later where Immich reads it first. */
	private async clipWhenRead(key: string): Promise<Clip> {
		for (let i = 0; ; i++) {
			try {
				return (await loadClip(key)).clip;
			} catch (e) {
				if (i >= 60) throw e;
				await new Promise((r) => setTimeout(r, 2000));
			}
		}
	}

	async deleteTimeline() {
		try {
			this.playing = false;
			clearTimeout(this.saveTimer);
			this.saveTimer = undefined;
			await tl.remove(this.id);
			await goto('/videos');
		} catch (e) {
			this.error = e instanceof Error ? e.message : String(e);
		}
	}
}
