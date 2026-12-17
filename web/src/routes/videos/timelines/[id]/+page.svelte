<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A timeline (module `video-editor`, docs/VIDEO.md, "The pages"): the phone's timeline (`VideoEditor.swift`) in the
web's kit. The viewer plays the storyline from each clip's preview, the selected item from its in to its out and on to
the next; the storyline lists the items, each its clip with the clip's own edit (its grade, sound and angle, made on
the clip's page), cut by the item. Set in, Set out and Split at the playhead; Earlier, Later, Remove, and a row
dragged by its grip (or moved by the grip's arrow keys); Add a clip, opening where it was last left; the frame and the
rate; Export with its progress, then the film to play or download. Every change is kept as it is made, as a version: a
change made here while another tab or device changed it too is put together with theirs, or kept apart from it where
both changed the same thing. Undo and redo at the start of the transport row (Undo going on back along the versions
after a reload) and History beside it, as the iPhone app's video editor has them (docs/UI.md, "A timeline's History"):
the photo's version tree, each version named by what changed, its menu Open, Name… and Delete later versions…. -->
<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import Button from '$lib/ui/kit/Button.svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import VersionTree from '$lib/ui/VersionTree.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import { loadTitleFont, TITLE_FONT } from '$lib/modules/video/title-font';
	import CodecChoice from '$lib/modules/video/CodecChoice.svelte';
	import type { EditParams } from '$lib/types';
	import ClipBrowser from '$lib/modules/video/ClipBrowser.svelte';
	import { clip as loadClip, clock, library as loadLibrary, type Library, follow, playTurns, posterUrl, proxy as askProxy, turnsOf, type Clip, type ClipEdit, type Codec, type Proxy, type RenderEvent } from '$lib/modules/video/video';
	import * as tl from '$lib/modules/video/timeline';
	import type { Timeline } from '$lib/modules/video/timeline';

	const id = $derived(page.params.id ?? '');

	let timeline = $state<Timeline | null>(null);
	let clips = $state<Record<string, Clip>>({});
	/** Each clip's own edit and grade (the still's, where the grade is made on one), by key. */
	let edits = $state<Record<string, { edit: ClipEdit; grade: EditParams | null }>>({});
	let previews = $state<Record<string, Proxy>>({});
	let error = $state('');
	/** The version on screen: what the next save names as the one it was made from. */
	let head = '';
	/** This tab, so its saves within minutes are one version and another tab's never are. */
	const session = globalThis.crypto?.randomUUID?.() ?? Math.random().toString(36).slice(2);
	/** What the last save met: another tab or device's change, put together with this one's or kept apart. */
	let notice = $state('');
	let versions = $state<{ head: string; nodes: tl.Version[] } | null>(null);
	/** History's sheet open, and the version chosen in it, its name being typed, or its later versions' deletion asked. */
	let showingHistory = $state(false);
	let chosen = $state<string | null>(null);
	let naming = $state<{ id: string; label: string } | null>(null);
	let deleting = $state(false);
	/** This tab's undo and redo: the timeline as it was before each change, and as it was before each undo. Under this
	 *  tab's own steps, the versions the timeline it opened was made from, by id, read as Undo reaches them: so Undo goes
	 *  on back along the current version's parents after a reload, each step saved as a change, so nothing is lost. */
	let undoStack = $state<(Timeline | string)[]>([]);
	let redoStack = $state<Timeline[]>([]);
	/** A version Undo reached being read. */
	let stepping = $state(false);
	let sel = $state(0);
	/** The playhead, in seconds of the selected item's clip. */
	let time = $state(0);

	const item = $derived(timeline?.items[sel] ?? null);
	const clip = $derived(item ? clips[item.key] : null);
	const own = $derived(item ? edits[item.key] : null);
	const starts = $derived(timeline ? tl.starts(timeline) : []);
	/** The playhead on the storyline. */
	const at = $derived(item ? (starts[sel] ?? 0) + Math.max(0, time - item.in_s) / tl.speedOf(item) : 0);
	/** How much of the selected clip shows at the playhead: its fades, from and to black (the phone's). */
	const faded = $derived(item ? tl.faded(at - (starts[sel] ?? 0), tl.length(item), item.fade_in, item.fade_out) : 1);

	async function know(key: string) {
		if (edits[key]) return;
		try {
			const r = await loadClip(key);
			clips = { ...clips, [key]: r.clip };
			edits = { ...edits, [key]: { edit: r.edit, grade: r.grade } };
		} catch {
			/* A clip gone from the folders: the storyline says so. */
		}
		watchPreview(key);
	}
	const timers: ReturnType<typeof setTimeout>[] = [];
	async function watchPreview(key: string) {
		let p: Proxy;
		try {
			p = await askProxy(key);
		} catch (e) {
			p = { state: 'failed', error: e instanceof Error ? e.message : String(e) };
		}
		previews = { ...previews, [key]: p };
		if (p.state === 'queued' || p.state === 'making') timers.push(setTimeout(() => watchPreview(key), 1500));
	}

	onMount(async () => {
		try {
			const r = await tl.get(id);
			timeline = tl.withIds(r.timeline);
			head = r.head;
			clips = r.clips;
			time = r.timeline.items[0]?.in_s ?? 0;
			seedUndo(r.head);
			await Promise.all([...new Set(r.timeline.items.filter((i) => i.kind !== 'picture').map((i) => i.key))].map(know));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		stopHearing = tl.changes(heard);
	});
	onDestroy(() => {
		timers.forEach(clearTimeout);
		clearTimeout(saveTimer);
		stopFollowing?.();
		stopHearing?.();
	});

	// ---------- another tab or device's change, heard: the timeline fetched again. Not while this page has a change
	// waiting or going out: its save meets the other's and is put together with it. Its own saves, heard back, are
	// the version and time it already shows.
	let stopHearing: (() => void) | undefined;
	function busy() {
		return saveTimer !== undefined || saving;
	}
	async function heard(e: tl.Changed | null) {
		if (!timeline || (e && e.id !== id) || busy()) return;
		if (e?.deleted) {
			error = 'This timeline was deleted elsewhere.';
			return;
		}
		if (e && e.head === head && e.updated === timeline.updated) return;
		try {
			const r = await tl.get(id);
			if (busy()) return;
			timeline = r.timeline;
			head = r.head;
			// Another device's change: this tab's own steps no longer apply. Undo goes back from the versions, as after a
			// reload, each step a change of its own.
			undoStack = [];
			redoStack = [];
			seedUndo(r.head);
			clips = { ...clips, ...r.clips };
			if (sel >= r.timeline.items.length) sel = 0;
			knowAll(r.timeline);
			if (e) notice = 'Changed elsewhere: this is the latest.';
			if (versions) loadVersions();
		} catch {
			/* Gone meanwhile: the next event says so. */
		}
	}

	// ---------- keeping the timeline: each change, a moment after the last
	let saveTimer: ReturnType<typeof setTimeout> | undefined;
	let saving = $state(false);
	function change(next: Timeline | null, undoable = true) {
		if (!next) return;
		if (undoable && timeline) {
			undoStack = [...undoStack.slice(-99), $state.snapshot(timeline) as Timeline];
			redoStack = [];
		}
		timeline = next;
		clearTimeout(saveTimer);
		saveTimer = setTimeout(save, 400);
	}
	/** Saves go one after another: each names the version the one before it made, so a tab never meets its own save
	 *  as another device's. */
	let saveQueue: Promise<void> = Promise.resolve();
	function save(): Promise<void> {
		saveTimer = undefined;
		saveQueue = saveQueue.then(saveNow);
		return saveQueue;
	}
	/** The clips of what the server answered that this page hasn't read yet: another device's, put together here. */
	function knowAll(t: Timeline) {
		Promise.all([...new Set(t.items.filter((i) => i.kind !== 'picture').map((i) => i.key))].map(know));
	}
	async function saveNow() {
		if (!timeline) return;
		const sent = $state.snapshot(timeline) as Timeline;
		saving = true;
		try {
			const r = await tl.saveVersion(sent, head, session);
			if (r.stale) {
				// Made from a version no longer there: the timeline as it stands, said so.
				timeline = tl.withIds(r.timeline);
				head = r.head;
				knowAll(r.timeline);
				notice = 'This timeline was changed elsewhere from a version no longer kept, so it now shows the latest; the change just made here was not kept.';
			} else {
				const s = r.saved;
				const unchanged = JSON.stringify($state.snapshot(timeline)) === JSON.stringify(sent);
				head = s.head;
				if (unchanged) {
					timeline = s.timeline;
					knowAll(s.timeline);
				}
				// Changed again while this was out: go on from this tab's own side, so the next save meets only
				// what the other side did and is put together with it again.
				else if (s.merged) head = s.merged.from[1];
				if (s.forked && s.conflict) {
					const what = [...new Set(s.conflict.settings.map((c) => clashed(c.path)))].join(', ');
					notice = `Also changed elsewhere, in the same place (${what}): this tab's version is current, the other is in History.`;
				} else if (s.merged) notice = 'Also changed elsewhere: those changes were added to this one.';
			}
			error = '';
			if (versions) loadVersions();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		saving = false;
	}

	/** What a clash's setting is called here. */
	const CHANGED: Record<string, string> = { name: 'the name', size: 'the frame', rate: 'the rate', items: 'the storyline', audio: 'the separated sound', 'items/order': 'the storyline’s order', overlays: 'the overlays' };
	/** What an item's or a sound's clashing field is called here. */
	const FIELDS: Record<string, string> = { in_s: 'in point', out_s: 'out point', at_s: 'place', key: 'clip', grade: 'grade', sound_apart: 'sound', lane: 'lane', opacity: 'opacity', transform: 'place in the frame' };
	/** A clash said: a setting (`name`, `items`), the storyline's order (`items/order`), an item or sound removed on one
	 *  side and changed on the other (`items/<id>`), or one of its fields changed on both (`items/<id>/in_s`). */
	function clashed(path: string): string {
		if (CHANGED[path]) return CHANGED[path];
		const [list, entry, field] = path.split('/');
		if (list === 'overlays') return field ? `the ${FIELDS[field] ?? field} of an overlay` : 'an overlay, removed on one side';
		if (list !== 'items' && list !== 'audio') return path;
		const found = list === 'items' ? timeline?.items.find((i) => i.id === entry) : timeline?.audio?.find((s) => s.id === entry);
		// The phone's words for where a clip sits in the frame.
		if (list === 'items' && field === 'transform') {
			const n = timeline ? timeline.items.findIndex((i) => i.id === entry) : -1;
			return n >= 0 ? `where clip ${n + 1} sits in the frame` : 'where a clip sits in the frame';
		}
		const name = found ? clips[found.key]?.name : undefined;
		const what = list === 'items' ? (name ? `the clip “${name}”` : 'a clip') : name ? `the sound of “${name}”` : 'a separated sound';
		return field ? `the ${FIELDS[field] ?? field} of ${what}` : `${what}, removed on one side`;
	}

	// ---------- the versions
	async function loadVersions() {
		try {
			versions = await tl.history(id);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	async function openVersion(node: string) {
		// What is waiting to be kept is kept first, so opening another version loses nothing.
		if (saveTimer) {
			clearTimeout(saveTimer);
			saveTimer = undefined;
			await save();
		}
		try {
			const before = timeline ? ($state.snapshot(timeline) as Timeline) : null;
			await shown(await tl.checkout(id, node));
			// Undoable, as a change made here.
			if (before) {
				undoStack = [...undoStack.slice(-99), before];
				redoStack = [];
			}
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	/** A version the server made current (opened, or its later versions deleted): shown. */
	async function shown(s: tl.Saved) {
		timeline = tl.withIds(s.timeline);
		head = s.head;
		sel = 0;
		time = s.timeline.items[0]?.in_s ?? 0;
		await Promise.all([...new Set(s.timeline.items.filter((i) => i.kind !== 'picture').map((i) => i.key))].map(know));
		notice = '';
		await loadVersions();
	}
	async function deleteLater(node: string) {
		if (saveTimer) {
			clearTimeout(saveTimer);
			saveTimer = undefined;
			await save();
		}
		try {
			await shown(await tl.deleteAfter(id, node));
			deleting = false;
			// What undo held may be among what went: it starts again from here, back along this version's parents.
			undoStack = [];
			redoStack = [];
			seedUndo(node);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	async function nameIt() {
		if (!naming) return;
		try {
			await tl.nameVersion(id, naming.id, naming.label);
			naming = null;
			await loadVersions();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	function openHistory() {
		showingHistory = true;
		chosen = null;
		naming = null;
		deleting = false;
		loadVersions();
	}
	/** A version's name: its own, else what changed from the one before (the iPhone app's words), else the empty timeline. */
	function versionTitle(v: tl.Version): string {
		return v.label ?? v.summary ?? (v.parent ? 'Changed' : 'Empty timeline');
	}
	function versionDetail(v: tl.Version): string {
		const parts = [ago(v.created)];
		if (v.merged) parts.push('Put together');
		else if (v.parent) parts.push(v.session && v.session !== session ? 'From another device' : 'Saved');
		if (v.label) parts.push('Named');
		return parts.join(' · ');
	}
	function ago(ms: number): string {
		const s = (Date.now() - ms) / 1000;
		if (s < 60) return 'just now';
		if (s < 3600) return `${Math.floor(s / 60)} min ago`;
		if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
		return new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
	}
	/** The versions after `node`, on every branch: what deleting after it takes. */
	function later(node: string): number {
		if (!versions) return 0;
		const inside = new Set([node]);
		let n = 0;
		for (const v of versions.nodes)
			if ((v.parent && inside.has(v.parent)) || (v.merged && inside.has(v.merged))) {
				inside.add(v.id);
				n++;
			}
		return n;
	}

	// ---------- undo and redo: this tab's own changes, then the versions the timeline was made from
	let seeding = 0;
	/** Undo seeded from the server's versions: under this tab's own steps, the parents of version `from`, the one it
	 *  opened (or was shown from elsewhere). */
	async function seedUndo(from: string) {
		const n = ++seeding;
		try {
			const h = await tl.history(id);
			if (n !== seeding) return;
			undoStack = [...tl.ancestry(h.nodes, from).reverse(), ...undoStack.filter((s) => typeof s !== 'string')];
		} catch {
			/* No versions to go back to: Undo has this tab's own steps only. */
		}
	}
	async function undo() {
		const top = undoStack.at(-1);
		if (top === undefined || !timeline || stepping) return;
		let before: Timeline;
		if (typeof top === 'string') {
			stepping = true;
			try {
				const held = await tl.version(id, top);
				before = tl.withIds({ ...held, id: timeline.id, updated: timeline.updated });
			} catch (e) {
				error = e instanceof Error ? e.message : String(e);
				return;
			} finally {
				stepping = false;
			}
			if (undoStack.at(-1) !== top || !timeline) return;
		} else before = top;
		redoStack = [...redoStack, $state.snapshot(timeline) as Timeline];
		undoStack = undoStack.slice(0, -1);
		change(before, false);
		knowAll(before);
		if (sel >= before.items.length) sel = 0;
	}
	function redo() {
		const after = redoStack.at(-1);
		if (!after || !timeline) return;
		undoStack = [...undoStack, $state.snapshot(timeline) as Timeline];
		redoStack = redoStack.slice(0, -1);
		change(after, false);
		knowAll(after);
		if (sel >= after.items.length) sel = 0;
	}
	function keys(e: KeyboardEvent) {
		const target = e.target as HTMLElement | null;
		if (target?.closest('input, textarea, select, [contenteditable]')) return;
		if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== 'z') return;
		e.preventDefault();
		if (e.shiftKey) redo();
		else undo();
	}
	function select(i: number, t?: number) {
		if (!timeline?.items[i]) return;
		sel = i;
		time = t ?? timeline.items[i].in_s;
		if (video) video.currentTime = time;
	}

	// ---------- the viewer
	let video = $state<HTMLVideoElement | null>(null);
	let playing = $state(false);
	/** Playing on into the next item once this one's preview has loaded. */
	let goingOn = false;
	const turns = $derived(clip && own ? turnsOf(clip, own.edit) : 0);
	const odd = $derived(turns % 2 === 1);
	const frameAspect = $derived(timeline ? timeline.width / timeline.height : 16 / 9);
	const clipAspect = $derived(clip ? (odd ? clip.height / clip.width : clip.width / clip.height) : frameAspect);
	/** Where the item's picture sits in the frame (its `transform`), and whether the timeline fills the frame. */
	const where = $derived(tl.placed(item?.transform));
	const fills = $derived(!!timeline?.fill);
	/** A fraction as a percentage, to a thousandth. */
	const pc = (v: number) => Math.round(v * 100000) / 1000;
	/** The viewer's width, in pixels: a move is a fraction of the frame's. */
	let viewerWidth = $state(0);
	const placement = $derived(
		`transform: translate(-50%, -50%) translate(${where.x * viewerWidth}px, ${(where.y * viewerWidth) / frameAspect}px) rotate(${where.rotation}deg) scale(${where.scale}); clip-path: inset(${pc(where.crop.top)}% ${pc(where.crop.right)}% ${pc(where.crop.bottom)}% ${pc(where.crop.left)}%)`
	);
	const ready = $derived(!!item && previews[item.key]?.state === 'ready');
	/** Turns of the playing preview, which may be upright already (Immich's encode). */
	const played = $derived(clip && own && item ? playTurns(clip, own.edit, previews[item.key]) : 0);
	const grade = $derived(item ? (item.grade ?? (own?.edit.still ? own.grade : own?.edit.grade) ?? null) : null);
	const poster = $derived(item && own ? posterUrl(item.key, own.edit, grade as EditParams | null, time, 1280) : '');

	function play() {
		if (!video || !item) return;
		if (video.paused) {
			if (video.currentTime < item.in_s || video.currentTime >= item.out_s - 0.05) video.currentTime = item.in_s;
			video.play();
		} else video.pause();
	}
	function ontime() {
		if (!video || !item || !timeline) return;
		time = video.currentTime;
		if (!video.paused && time >= item.out_s) {
			video.pause();
			if (sel + 1 < timeline.items.length) {
				goingOn = true;
				select(sel + 1);
			} else video.currentTime = item.out_s;
		}
	}
	function onloaded() {
		if (!video) return;
		video.currentTime = time;
		if (goingOn) {
			goingOn = false;
			video.play();
		}
	}
	// The clip at its speed, its sound keeping its pitch (the browser's default), and its sound faded with its picture.
	$effect(() => {
		if (!video || !item) return;
		video.playbackRate = tl.speedOf(item);
		video.preservesPitch = true;
	});
	$effect(() => {
		if (!video || !own) return;
		video.volume = Math.min(1, 10 ** (own.edit.volumeDb / 20)) * faded;
		// An item whose sound was separated plays silent; its sound is the Sound lanes' (heard in the export).
		video.muted = own.edit.muted || !!item?.sound_apart;
	});

	// ---------- separated sound (the phone's): shown on lanes, heard in the export
	const total = $derived(timeline ? tl.duration(timeline) : 0);
	/** The overlays, as the phone lays them: each with its place on the timeline, its lane and its length. */
	const overlays = $derived(
		(timeline?.overlays ?? []).map((o) => {
			const at_s = o.at_s ?? 0;
			const length = tl.overlayLength(o);
			return { ...o, at_s, length, lane: Math.round(o.lane ?? 0), opacity: Math.min(Math.max(o.opacity ?? 1, 0), 1), fade_in: o.fade_in, fade_out: o.fade_out };
		})
	);
	/** The lanes in use, highest first: those over the storyline (0 up), then those under it (−1 down, the owner's
	 *  lanes below, 2026-12-17), the storyline drawn between them. */
	const lanesOver = $derived.by(() => {
		const n = overlays.reduce((m, o) => Math.max(m, o.lane + 1), 0);
		return Array.from({ length: n }, (_, i) => n - 1 - i);
	});
	const lanesUnder = $derived(Array.from({ length: overlays.reduce((n, o) => Math.max(n, -o.lane), 0) }, (_, i) => -1 - i));
	/** A layer's place in the viewer's stack: lanes below under the storyline's picture, lanes over above it. */
	const zOf = (lane: number) => (lane < 0 ? 10 + lane : 20 + lane);
	/** The video overlays showing at the playhead, low lane to high, each with where in its clip it is. */
	const showing = $derived(
		overlays
			.filter((o) => o.kind !== 'picture' && o.kind !== 'title' && at >= o.at_s && at < o.at_s + o.length && at < total && edits[o.key])
			.sort((a, b) => a.lane - b.lane)
			.map((o) => ({ ...o, t: (o.in_s ?? 0) + (at - o.at_s) * tl.speedOf(o), opacity: o.opacity * tl.faded(at - o.at_s, o.length, o.fade_in, o.fade_out) }))
	);
	/** An overlay's picture placed in the viewer as the export places it: fitted (or filling) by its clip's shape, then
	 *  its transform, at its opacity. */
	function layer(o: { key: string; transform?: tl.Transform; opacity: number; lane: number }): string {
		const c = clips[o.key];
		const e = edits[o.key];
		const turned = c && e ? turnsOf(c, e.edit) % 2 === 1 : false;
		const aspect = c ? (turned ? c.height / c.width : c.width / c.height) : frameAspect;
		const w = tl.placed(o.transform);
		const size = aspect > frameAspect !== fills ? 'width: 100%' : 'height: 100%';
		return `z-index: ${zOf(o.lane)}; aspect-ratio: ${aspect}; ${size}; opacity: ${o.opacity}; transform: translate(-50%, -50%) translate(${w.x * viewerWidth}px, ${(w.y * viewerWidth) / frameAspect}px) rotate(${w.rotation}deg) scale(${w.scale}); clip-path: inset(${pc(w.crop.top)}% ${pc(w.crop.right)}% ${pc(w.crop.bottom)}% ${pc(w.crop.left)}%)`;
	}
	// The titles' own typeface, loaded once the timeline has a title.
	$effect(() => {
		if (overlays.some((o) => o.kind === 'title')) loadTitleFont();
	});
	/** The titles showing at the playhead, low lane to high. */
	const titling = $derived(
		overlays
			.filter((o) => o.kind === 'title' && at >= o.at_s && at < o.at_s + o.length && at < total)
			.sort((a, b) => a.lane - b.lane)
			.map((o) => ({ ...o, opacity: o.opacity * tl.faded(at - o.at_s, o.length, o.fade_in, o.fade_out) }))
	);
	/** A title drawn as the phone's TitleRenderer draws it: at its own size (the font a share of the frame's height),
	 *  wrapped at 0.9 of the frame's width less its padding, with its box, centred on the frame, then scaled, turned
	 *  and moved by its transform, at its opacity, in Inter Display as on the phone and in the export. */
	function titleStyle(o: { title?: tl.Title; transform?: tl.Transform; opacity: number; lane: number }): string {
		const t = o.title ?? {};
		const frameHeight = viewerWidth / frameAspect;
		const font = Math.min(Math.max(t.size ?? 0.06, 0.01), 0.5) * frameHeight;
		const pad = font * (t.box ? 0.45 : 0.15);
		const w = tl.placed(o.transform);
		const align = t.align === 'leading' ? 'left' : t.align === 'trailing' ? 'right' : 'center';
		const colour = /^#[0-9a-f]{6}$/i.test(t.colour ?? '') ? t.colour : '#ffffff';
		return [
			`z-index: ${zOf(o.lane)}`,
			`font-family: ${TITLE_FONT}`,
			`font-size: ${font}px`,
			`line-height: 1.2`,
			`padding: ${pad}px`,
			`max-width: ${0.9 * viewerWidth}px`,
			`color: ${colour}`,
			`font-weight: ${t.bold ? 700 : 400}`,
			`text-align: ${align}`,
			t.box ? `background: rgb(0 0 0 / 0.55); border-radius: ${0.6 * pad}px` : '',
			`opacity: ${o.opacity}`,
			`transform: translate(-50%, -50%) translate(${w.x * viewerWidth}px, ${w.y * frameHeight}px) rotate(${w.rotation}deg) scale(${w.scale})`,
			`clip-path: inset(${pc(w.crop.top)}% ${pc(w.crop.right)}% ${pc(w.crop.bottom)}% ${pc(w.crop.left)}%)`
		]
			.filter(Boolean)
			.join('; ');
	}
	/** A storyline item's name: its clip's, or a picture's file name. */
	function itemName(it: tl.Item): string {
		if (it.kind === 'picture') return typeof it.from?.path === 'string' ? `${(it.from.path as string).split('/').pop()} · picture` : 'A picture';
		return clips[it.key]?.name ?? 'A clip no longer in the folders';
	}
	function overlayName(o: tl.Overlay): string {
		if (o.kind === 'title') return `“${(o.title?.text ?? '').split('\n')[0] || 'Title'}”`;
		if (o.kind === 'picture') return typeof o.from?.path === 'string' ? (o.from.path as string).split('/').pop()! : 'A picture';
		return clips[o.key]?.name ?? 'A clip this server hasn’t';
	}

	/** Each separated sound's lane: the first whose last sound has ended where this one starts, as the phone stacks them. */
	const lanes = $derived.by(() => {
		const sounds = timeline?.audio ?? [];
		const order = sounds.map((_, i) => i).sort((a, b) => sounds[a].at_s - sounds[b].at_s);
		const ends: number[] = [];
		const lane: number[] = [];
		for (const i of order) {
			const s = sounds[i];
			let l = ends.findIndex((e) => e <= s.at_s + 1e-6);
			if (l < 0) l = ends.push(0) - 1;
			ends[l] = s.at_s + Math.max(0, s.out_s - s.in_s) / tl.speedOf(s);
			lane[i] = l;
		}
		return { lane, count: ends.length };
	});
	/** A separated sound's clip and its edit (for its level), read without asking for a preview. */
	async function knowSound(key: string) {
		if (edits[key]) return;
		try {
			const r = await loadClip(key);
			clips = { ...clips, [key]: r.clip };
			edits = { ...edits, [key]: { edit: r.edit, grade: r.grade } };
		} catch {
			/* A clip gone from the folders: its row says so. */
		}
	}
	$effect(() => {
		for (const s of timeline?.audio ?? []) knowSound(s.key);
		for (const o of timeline?.overlays ?? []) if (o.kind !== 'picture' && o.kind !== 'title') knowSound(o.key);
	});
	function level(key: string): string {
		const e = edits[key]?.edit;
		if (!e) return '';
		if (e.muted) return 'muted';
		return e.volumeDb === 0 ? 'its own level' : `${e.volumeDb > 0 ? '+' : ''}${e.volumeDb.toFixed(1)} dB`;
	}

	// ---------- the storyline
	function setIn() {
		if (timeline && clip) change(tl.trim(timeline, sel, { in_s: time }, clip.duration));
	}
	function setOut() {
		if (timeline && clip) change(tl.trim(timeline, sel, { out_s: time }, clip.duration));
	}
	function splitHere() {
		if (!timeline) return;
		const next = tl.split(timeline, at);
		if (!next) {
			error = 'A cut can’t be within a frame of another.';
			return;
		}
		change(next);
		select(sel + 1, time);
	}
	function shift(by: number) {
		if (!timeline) return;
		const to = sel + by;
		if (to < 0 || to >= timeline.items.length) return;
		change(tl.move(timeline, sel, to));
		sel = to;
	}
	/** Item `from` moved to `to` and selected, its playhead kept if it was the one selected. */
	function moveTo(from: number, to: number) {
		if (!timeline || to < 0 || to >= timeline.items.length || to === from) return;
		const playhead = from === sel ? time : undefined;
		change(tl.move(timeline, from, to));
		select(to, playhead);
	}

	// ---------- a row of the storyline dragged to its place by its grip (touch or mouse), or moved by the grip's arrow
	// keys; Earlier and Later do the same a place at a time.
	let rows: HTMLElement[] = [];
	/** The row being dragged: from where, where it would land, how far it has moved, the rows' middles as they lay when
	 *  it began (in the page's coordinates), and how far the others move to make room. */
	let drag = $state<{ from: number; to: number; dy: number; y0: number; mids: number[]; step: number; pointer: number } | null>(null);
	function grab(e: PointerEvent, i: number) {
		if (e.button !== 0 || !timeline) return;
		e.preventDefault();
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		const boxes = rows.slice(0, timeline.items.length).map((r) => r.getBoundingClientRect());
		const gap = boxes.length > 1 ? boxes[1].top - boxes[0].bottom : 0;
		drag = { from: i, to: i, dy: 0, y0: e.pageY, mids: boxes.map((b) => b.top + scrollY + b.height / 2), step: boxes[i].height + gap, pointer: e.pointerId };
	}
	function dragging(e: PointerEvent) {
		if (!drag || e.pointerId !== drag.pointer) return;
		drag.dy = e.pageY - drag.y0;
		drag.to = tl.dropIndex(drag.mids, drag.from, drag.mids[drag.from] + drag.dy);
	}
	function drop(e: PointerEvent) {
		if (!drag || e.pointerId !== drag.pointer) return;
		const { from, to } = drag;
		drag = null;
		moveTo(from, to);
	}
	function gripKey(e: KeyboardEvent, i: number) {
		if (e.key === 'Escape' && drag) return (drag = null);
		const by = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
		if (!by || !timeline || i + by < 0 || i + by >= timeline.items.length) return;
		e.preventDefault();
		moveTo(i, i + by);
		tick().then(() => rows[i + by]?.querySelector<HTMLElement>('[data-grip]')?.focus());
	}
	/** A row's place while one is dragged: the dragged one follows the pointer, those it passes make room. */
	function rowStyle(i: number): string {
		if (!drag) return '';
		const { from, to, step, dy } = drag;
		if (i === from) return `transform: translateY(${dy}px); position: relative; z-index: 10`;
		if (from < to && i > from && i <= to) return `transform: translateY(${-step}px)`;
		if (from > to && i >= to && i < from) return `transform: translateY(${step}px)`;
		return '';
	}

	function removeItem() {
		if (!timeline) return;
		change(tl.removeAt(timeline, sel));
		select(Math.max(0, Math.min(sel, timeline.items.length - 1)));
	}

	// ---------- adding a clip
	let adding = $state(false);
	let library = $state<Library | null>(null);
	async function openAdd() {
		adding = true;
		try {
			library ??= await loadLibrary();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	async function addClip(c: Clip) {
		if (!timeline) return;
		adding = false;
		const where = timeline.items.length ? sel + 1 : 0;
		clips = { ...clips, [c.key]: c };
		change(tl.add(timeline, c.key, c.duration, where));
		await know(c.key);
		select(where);
	}

	// ---------- the frame and the rate
	const frameValue = $derived(timeline ? `${timeline.width}x${timeline.height}` : '');
	function setFrame(v: string) {
		const [w, h] = v.split('x').map(Number);
		if (timeline && w && h) change({ ...timeline, width: w, height: h });
	}

	// ---------- the export
	let job = $state<{ id: string; file: string } | null>(null);
	let progress = $state<RenderEvent | null>(null);
	let stopFollowing: (() => void) | undefined;
	let codec = $state<Codec>('av1');
	async function exportFilm() {
		clearTimeout(saveTimer);
		await save();
		error = '';
		progress = null;
		try {
			const started = await tl.exportTimeline(id, codec);
			job = { id: started.jobId, file: started.file };
			stopFollowing?.();
			stopFollowing = follow(started.jobId, (e) => (progress = e));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	const exporting = $derived(!!job && (!progress || progress.kind === 'progress'));
	const STAGES: Record<string, string> = { frames: 'Developing the frames', encode: 'Finishing the picture', sound: 'Making the sound', join: 'Putting them together' };

	async function deleteTimeline() {
		if (!timeline || !confirm(`Delete “${timeline.name}”? Its clips stay where they are.`)) return;
		try {
			await tl.remove(timeline.id);
			await goto('/videos');
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
</script>

<svelte:head><title>{timeline?.name ?? 'Timeline'} · Tonalité</title></svelte:head>
<svelte:window onkeydown={keys} />

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 xl:max-w-none xl:px-6 pt-[max(1rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<header class="flex items-center gap-2">
		<a href="/videos" class="inline-flex min-h-control items-center text-sm text-fg-2">← Videos</a>
		<span class="ml-auto truncate text-sm text-fg-2">{saving ? 'Saving' : ''}</span>
	</header>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}
	{#if notice}
		<p class="max-w-prose mt-2 rounded-card bg-panel p-3 text-sm text-fg-2" role="status">
			{notice}
			<button type="button" class="underline" onclick={() => { notice = ''; openHistory(); }}>See History</button>
		</p>
	{/if}

	{#if timeline}
		<!-- On a wide screen the viewer takes the room, as tall as the screen allows, and the storyline and the tools sit beside it. -->
		<div class="xl:grid xl:grid-cols-[minmax(0,1fr)_26rem] xl:items-start xl:gap-8">
			<div class="xl:sticky xl:top-4">
				<input class="mt-2 min-h-control w-full rounded-control border border-line bg-raised px-3 text-base text-fg" aria-label="Name" value={timeline.name} onchange={(e) => timeline && change({ ...timeline, name: e.currentTarget.value })} />

				<!-- The viewer: the timeline's frame, the selected item's clip fitted in it, turned as the clip is. -->
				<div class="relative mx-auto mt-3 overflow-hidden rounded-card bg-black [--tall:55dvh] xl:[--tall:calc(100dvh-16rem)]" style="aspect-ratio: {frameAspect}; width: min(100%, calc(var(--tall) * {frameAspect}))" bind:clientWidth={viewerWidth}>
					{#if item && clip}
						<!-- The picture fitted in the frame (or filling it), then placed by the item's transform, as the export does. -->
						<div class="absolute top-1/2 left-1/2" style="aspect-ratio: {clipAspect}; {clipAspect > frameAspect !== fills ? 'width: 100%' : 'height: 100%'}; {placement}; opacity: {faded}; z-index: 10">
							{#if ready}
								<!-- A film of one's own has no captions to give. -->
								<!-- svelte-ignore a11y_media_has_caption -->
								<video
									bind:this={video}
									src="/api/video/clips/{item.key}/proxy.mp4"
									class="absolute top-1/2 left-1/2"
									style="width: {played % 2 ? 100 / clipAspect : 100}%; height: {played % 2 ? 100 * clipAspect : 100}%; transform: translate(-50%, -50%) rotate({played * 90}deg)"
									playsinline
									preload="metadata"
									onloadedmetadata={onloaded}
									ontimeupdate={ontime}
									onplay={() => (playing = true)}
									onpause={() => (playing = false)}
								></video>
							{/if}
							{#if poster && (!ready || !playing)}
								<img src={poster} alt="" class="absolute inset-0 size-full object-contain" />
							{/if}
						</div>
					{:else}
						<p class="absolute inset-0 flex items-center justify-center p-4 text-center text-sm text-fg-2">{timeline.items.length ? 'This clip is no longer in the folders.' : 'Add a clip to start the timeline.'}</p>
					{/if}
					<!-- The overlays showing at the playhead, over the storyline by lane, each its clip's frame there. -->
					{#each showing as o (o.id ?? `${o.key}-${o.at_s}`)}
						{@const e = edits[o.key]}
						<img
							src={posterUrl(o.key, e.edit, (e.edit.still ? e.grade : e.edit.grade) as EditParams | null, o.t, 1280)}
							alt=""
							class="absolute top-1/2 left-1/2 object-contain"
							style={layer(o)}
						/>
					{/each}
					<!-- The titles showing at the playhead, over the overlays below them. -->
					{#each titling as o (o.id ?? `title-${o.at_s}`)}
						<div class="pointer-events-none absolute top-1/2 left-1/2 w-max break-words whitespace-pre-wrap" style={titleStyle(o)}>{o.title?.text ?? ''}</div>
					{/each}
				</div>

				<!-- Undo and redo at the start, History at the end, as the iPhone app's video editor has them (docs/UI.md). -->
				<div class="mt-3 flex items-center gap-2">
					<IconButton icon="undo" label="Undo" tone="quiet" disabled={!undoStack.length || stepping} onclick={undo} />
					<IconButton icon="redo" label="Redo" tone="quiet" disabled={!redoStack.length} onclick={redo} />
					<Button disabled={!ready} onclick={play}>{playing ? 'Pause' : 'Play'}</Button>
					<span class="text-sm text-fg-2 tabular-nums">{clock(at)} / {clock(total)}</span>
					<span class="ml-auto hidden text-xs text-muted tabular-nums sm:inline">{timeline.width} × {timeline.height} · {tl.fps(timeline)} fps</span>
					<IconButton class="max-sm:ml-auto" icon="history" label="History" show onclick={openHistory} />
				</div>
				{#if item && clip}
					<input type="range" class="mt-2 w-full accent-pick" min="0" max={clip.duration} step="0.01" value={time} aria-label="Playhead in the clip" oninput={(e) => { time = +e.currentTarget.value; if (video) video.currentTime = time; }} />
					<div class="relative mt-1 h-1 rounded-control bg-raised" aria-hidden="true">
						<div class="absolute inset-y-0 rounded-control bg-pick" style="left: {(item.in_s / clip.duration) * 100}%; width: {((item.out_s - item.in_s) / clip.duration) * 100}%"></div>
					</div>
					<div class="mt-3 flex flex-wrap gap-2">
						<Button onclick={setIn}>Set in</Button>
						<Button onclick={setOut}>Set out</Button>
						<Button onclick={splitHere}>Split</Button>
						<Button disabled={sel === 0} onclick={() => shift(-1)}>Earlier</Button>
						<Button disabled={sel >= timeline.items.length - 1} onclick={() => shift(1)}>Later</Button>
						<Button variant="quiet" onclick={removeItem}>Remove</Button>
						<a href="/videos/{item.key}" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-raised">The clip’s grade, sound and angle →</a>
					</div>
				{/if}
			</div>
			<div class="xl:[&>:first-child]:mt-2">

				{#if overlays.length}
					<section class="mt-6" aria-labelledby="overlays-heading">
						<div class="flex items-center gap-2">
							<h2 id="overlays-heading" class="text-sm font-medium">Overlays</h2>
							<span class="text-xs text-muted tabular-nums">{overlays.length} {overlays.length === 1 ? 'overlay' : 'overlays'}</span>
						</div>
						<p class="max-w-prose mt-1 text-xs text-muted">Videos and pictures over the storyline, laid on the phone, each keeping its own time; a higher lane is drawn over a lower one. The viewer shows the videos at the playhead.</p>
						<!-- The lanes, highest at the top, along the timeline's length: those over the storyline, the storyline's
						     place, then those under it. -->
						<div class="mt-3 space-y-1" aria-hidden="true">
							{#each [...lanesOver, 'storyline' as const, ...lanesUnder] as l (l)}
								{#if l === 'storyline'}
									<div class="relative h-3 overflow-hidden rounded-control bg-raised"><span class="absolute inset-y-0 left-0 bg-pick/40" style="width: {total > 0 ? (tl.storyline(timeline) / total) * 100 : 0}%"></span></div>
								{:else}
								<div class="relative h-7 overflow-hidden rounded-control bg-panel">
									{#each overlays as o, i (i)}
										{#if o.lane === l && total > 0 && o.at_s < total}
											<span
												class="absolute inset-y-0.5 truncate rounded-control bg-raised px-1.5 text-xs leading-6 text-fg ring-1 ring-pick"
												style="left: {(o.at_s / total) * 100}%; width: {(Math.min(o.length, total - o.at_s) / total) * 100}%; opacity: {0.4 + 0.6 * o.opacity}"
												title={overlayName(o)}>{overlayName(o)}</span
											>
										{/if}
									{/each}
								</div>
								{/if}
							{/each}
						</div>
						<ol class="mt-3 space-y-2">
							{#each overlays as o, i (i)}
								<li class="rounded-card bg-panel p-2 text-sm">
									<span class="block truncate">{overlayName(o)}{o.kind === 'picture' ? ' · picture' : o.kind === 'title' ? ' · title' : ''}</span>
									<span class="block text-xs text-muted tabular-nums">
										{clock(o.at_s)}–{clock(o.at_s + o.length)} of the timeline · {o.lane < 0 ? `lane ${-o.lane} under the storyline` : `lane ${o.lane + 1}`}{(o.kind ?? 'video') === 'video' && tl.speedOf(o) !== 1 ? ` · ${tl.speedOf(o)}×` : ''}{o.sound_apart ? ' · sound separated' : ''}{o.opacity < 1 ? ` · ${Math.round(o.opacity * 100)} %` : ''}
									</span>
								</li>
							{/each}
						</ol>
					</section>
				{/if}

				<section class="mt-6">
					<div class="flex items-center gap-2">
						<h2 class="text-sm font-medium">Storyline</h2>
						<span class="text-xs text-muted tabular-nums">{timeline.items.length} {timeline.items.length === 1 ? 'clip' : 'clips'}</span>
						<Button class="ml-auto" variant="primary" onclick={openAdd}>Add a clip</Button>
					</div>
					<ol class="mt-3 space-y-2">
						{#each timeline.items as it, i (i)}
							{@const e = edits[it.key]}
							<li bind:this={rows[i]} class="flex items-stretch gap-1 rounded-card {drag && i !== drag.from ? 'transition-transform' : ''} {drag?.from === i ? 'bg-ground shadow-lg' : ''}" style={rowStyle(i)}>
								<button type="button" class="flex min-w-0 flex-1 items-center gap-3 rounded-card p-2 text-left {i === sel ? 'bg-raised ring-1 ring-pick' : 'bg-panel hover:bg-raised'}" aria-current={i === sel} onclick={() => select(i)}>
									{#if e}
										<img src={posterUrl(it.key, e.edit, (it.grade ?? (e.edit.still ? e.grade : e.edit.grade) ?? null) as EditParams | null, it.in_s, 240)} alt="" class="aspect-video w-24 shrink-0 rounded-photo bg-raised object-cover" loading="lazy" />
									{:else}
										<span class="aspect-video w-24 shrink-0 rounded-photo bg-raised"></span>
									{/if}
									<span class="min-w-0 flex-1">
										<span class="block truncate text-sm">{itemName(it)}</span>
										<span class="block text-xs text-muted tabular-nums">{clock(starts[i] ?? 0)} · {clock(it.in_s)}–{clock(it.out_s)} · {tl.length(it).toFixed(1)} s{tl.speedOf(it) !== 1 ? ` · ${tl.speedOf(it)}×` : ''}{it.fade_in || it.fade_out ? ' · fades' : ''}{it.sound_apart ? ' · sound separated' : ''}</span>
									</span>
								</button>
								{#if timeline.items.length > 1}
									<button
										type="button"
										data-grip
										class="grid min-w-control shrink-0 cursor-grab touch-none place-items-center rounded-card bg-panel text-fg-2 hover:bg-raised active:cursor-grabbing"
										aria-label="Move {itemName(it)}"
										aria-keyshortcuts="ArrowUp ArrowDown"
										title="Drag to move it, or use the arrow keys"
										onpointerdown={(ev) => grab(ev, i)}
										onpointermove={dragging}
										onpointerup={drop}
										onpointercancel={() => (drag = null)}
										onkeydown={(ev) => gripKey(ev, i)}><Icon name="grip" /></button
									>
								{/if}
							</li>
						{/each}
					</ol>
				</section>

				{#if timeline.audio?.length}
					<section class="mt-6" aria-labelledby="sound-heading">
						<div class="flex items-center gap-2">
							<h2 id="sound-heading" class="text-sm font-medium">Sound</h2>
							<span class="text-xs text-muted tabular-nums">{timeline.audio.length} separated {timeline.audio.length === 1 ? 'sound' : 'sounds'}</span>
						</div>
						<p class="max-w-prose mt-1 text-xs text-muted">Sound separated from its clip on the phone, laid on the timeline on its own. The export mixes it in; the preview here plays the pictures and their own sound.</p>
						<!-- The lanes, along the storyline's length: what the list below says, drawn. -->
						<div class="mt-3 space-y-1" aria-hidden="true">
							{#each Array.from({ length: lanes.count }, (_, l) => l) as l (l)}
								<div class="relative h-7 overflow-hidden rounded-control bg-panel">
									{#each timeline.audio as s, i (i)}
										{#if lanes.lane[i] === l && total > 0 && s.at_s < total}
											{@const width = Math.min((s.out_s - s.in_s) / tl.speedOf(s), total - s.at_s)}
											<span
												class="absolute inset-y-0.5 truncate rounded-control bg-raised px-1.5 text-xs leading-6 text-fg ring-1 ring-pick"
												style="left: {(s.at_s / total) * 100}%; width: {(width / total) * 100}%"
												title={clips[s.key]?.name ?? s.key}>{clips[s.key]?.name ?? ''}</span
											>
										{/if}
									{/each}
								</div>
							{/each}
						</div>
						<ol class="mt-3 space-y-2">
							{#each timeline.audio as s, i (i)}
								{@const end = Math.min(s.at_s + (s.out_s - s.in_s) / tl.speedOf(s), total)}
								<li class="rounded-card bg-panel p-2 text-sm">
									<span class="block truncate">{clips[s.key]?.name ?? 'A clip no longer in the folders'}</span>
									<span class="block text-xs text-muted tabular-nums">
										{clock(s.at_s)}–{clock(end)} of the timeline · {clock(s.in_s)}–{clock(s.out_s)} of the clip
										{level(s.key) ? ` · ${level(s.key)}` : ''}
									</span>
								</li>
							{/each}
						</ol>
					</section>
				{/if}

				<section class="mt-6 rounded-card bg-panel p-4">
					<h2 class="text-base">Frame and rate</h2>
					<div class="mt-3 flex flex-wrap gap-2">
						<select class="min-h-control rounded-control border border-line bg-raised px-2 text-sm text-fg" aria-label="Frame" value={frameValue} onchange={(e) => setFrame(e.currentTarget.value)}>
							{#each tl.FRAMES as f (f.label)}<option value="{f.size[0]}x{f.size[1]}">{f.label}</option>{/each}
							{#if !tl.FRAMES.some((f) => `${f.size[0]}x${f.size[1]}` === frameValue)}<option value={frameValue}>{timeline.width} × {timeline.height}</option>{/if}
						</select>
						<select class="min-h-control rounded-control border border-line bg-raised px-2 text-sm text-fg" aria-label="Frame rate" value={String(tl.fps(timeline))} onchange={(e) => timeline && change({ ...timeline, fps_num: +e.currentTarget.value, fps_den: 1 })}>
							{#each tl.RATES as r (r)}<option value={String(r)}>{r} fps</option>{/each}
						</select>
					</div>
					<p class="max-w-prose mt-2 text-xs text-muted">Each clip is fitted into the frame with black around it, and its frames conformed to the rate by their times.</p>
				</section>

				<section class="mt-6 rounded-card bg-panel p-4">
					<h2 class="text-base">Export</h2>
					<p class="max-w-prose mt-1 text-sm text-fg-2">An HDR movie (HLG, {codec === 'hevc' ? 'HEVC' : 'AV1'} 10-bit, with its sound), {timeline.width} × {timeline.height} at {tl.fps(timeline)} fps, {clock(tl.duration(timeline))} long.</p>
					<CodecChoice bind:value={codec} />
					<Button class="mt-3" variant="primary" disabled={exporting || !timeline.items.length} onclick={exportFilm}>{exporting ? 'Exporting…' : 'Export'}</Button>
					{#if progress?.kind === 'progress' || (job && !progress)}
						{@const overall = progress?.kind === 'progress' ? progress.overall : 0}
						<div class="mt-3 h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(overall * 100)}>
							<div class="h-full bg-pick" style="width: {overall * 100}%"></div>
						</div>
						<p class="mt-1 text-xs text-muted tabular-nums">{progress?.kind === 'progress' ? (STAGES[progress.stage] ?? progress.stage) : 'Queued'} · {Math.round(overall * 100)} %</p>
					{:else if progress?.kind === 'failed'}
						<p class="mt-3 text-sm text-danger" role="alert">{progress.message}</p>
					{:else if progress?.kind === 'done'}
						<!-- svelte-ignore a11y_media_has_caption -->
						<video class="mt-3 w-full rounded-photo bg-raised" src={progress.download} controls playsinline preload="metadata"></video>
						<div class="mt-2 flex items-center gap-2">
							<a href="{progress.download}?download=1" class="inline-flex min-h-control items-center rounded-control border border-line bg-raised px-3 text-sm text-fg">Download</a>
							<span class="text-xs text-muted tabular-nums">{progress.file} · {(progress.bytes / 1e6).toFixed(1)} MB</span>
						</div>
					{/if}
				</section>

				<Button class="mt-6" variant="quiet" onclick={deleteTimeline}>Delete this timeline</Button>
			</div>
		</div>
	{:else if !error}
		<p class="mt-4 text-sm text-fg-2">Opening the timeline…</p>
	{/if}

	{#if showingHistory}
		<Sheet title="History" onclose={() => (showingHistory = false)}>
			{#if !versions}
				<p class="text-sm text-fg-2">Opening the versions…</p>
			{:else}
				{@const v = chosen ? versions.nodes.find((n) => n.id === chosen) : undefined}
				<div class="grid gap-2">
					<span class="text-xs text-fg-2">{versions.nodes.length} {versions.nodes.length === 1 ? 'version' : 'versions'}</span>
					{#if v}
						{@const current = v.id === versions.head}
						{@const after = later(v.id)}
						<!-- The chosen version's menu: Open, Name or Rename, Delete later versions (the iPhone app's). -->
						<div class="grid gap-2 rounded bg-raised p-2 text-xs" role="group" aria-label="This version">
							{#if naming?.id === v.id}
								<form class="flex items-center gap-2" onsubmit={(e) => { e.preventDefault(); nameIt(); }}>
									<input class="min-h-control min-w-0 flex-1 rounded-control bg-panel px-2 text-base text-fg" aria-label="Version name" placeholder="Name this version" bind:value={naming.label} {@attach (el) => (el.focus(), el.select())} />
									<Button type="submit">Save</Button>
									<Button onclick={() => (naming = null)}>Cancel</Button>
								</form>
							{:else}
								<span class="truncate text-sm font-medium text-fg">{versionTitle(v)}</span>
								<div class="flex flex-wrap gap-1.5">
									<Button variant="primary" disabled={current} onclick={() => openVersion(v.id)}>{current ? 'Current' : 'Open'}</Button>
									<Button onclick={() => (naming = { id: v.id, label: v.label ?? '' })}>{v.label ? 'Rename…' : 'Name…'}</Button>
									{#if after > 0}<Button class="text-danger" onclick={() => (deleting = true)}>Delete later versions…</Button>{/if}
								</div>
							{/if}
							{#if deleting && after > 0}
								<div class="grid gap-2 rounded border border-danger/60 p-2" role="alertdialog" aria-label="Delete later versions">
									<p class="text-fg">Every version after this one goes, on every branch, and this one opens.</p>
									<p class="font-medium text-fg">This cannot be undone.</p>
									<div class="flex gap-1.5">
										<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-danger px-2.5 py-1 text-ground" onclick={() => deleteLater(v.id)}>Delete {after === 1 ? '1 version' : `${after} versions`}</button>
										<Button onclick={() => (deleting = false)}>Cancel</Button>
									</div>
								</div>
							{/if}
						</div>
					{/if}
					<VersionTree
						nodes={versions.nodes}
						head={versions.head}
						selected={chosen}
						onopen={(id) => id !== versions?.head && openVersion(id)}
						onselect={(id) => {
							chosen = id;
							naming = null;
							deleting = false;
						}}
					>
						{#snippet row(n: tl.Version)}
							<span class="flex min-w-0 items-center gap-1.5 overflow-hidden text-sm">
								<span class="truncate {n.id === versions?.head ? 'font-medium text-fg' : 'text-fg'}">{versionTitle(n)}</span>
								{#if n.id === versions?.head}<span class="shrink-0 rounded bg-fg px-1 text-xs text-ground">Current</span>{/if}
							</span>
							<span class="truncate text-xs text-muted">{versionDetail(n)}</span>
						{/snippet}
					</VersionTree>
				</div>
			{/if}
		</Sheet>
	{/if}

	{#if adding}
		<Sheet title="Add a clip" wide onclose={() => (adding = false)}>
			{#if !library}
				<p class="text-sm text-fg-2">Opening the library…</p>
			{:else}
				<ClipBrowser {library} onpick={addClip} place="timeline-{id}" />
			{/if}
		</Sheet>
	{/if}
</main>
