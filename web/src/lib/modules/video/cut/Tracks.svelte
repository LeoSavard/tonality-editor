<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline of a timeline's page (module `video-editor`), as the phone's (`TimelineTracks.swift`, docs/UI.md): its
measurements, rows and gestures are the phone's, its layout and time maths in `tracks/layout.ts`.

- Time runs left to right under a playhead fixed in the middle: moving the timeline scrubs the picture, playing moves
  it, a pinch zooms. It opens whole and stays whole as clips are added, until a pinch. A drag goes across (time) or up
  and down (the rows), never both; the ruler stays above the rows.
- The rows: the lanes over the storyline (the highest on top), the storyline (each clip's sound under its picture
  while at most one row of sounds is apart), the lanes under it, then the sounds apart, overlapping ones stacked.
- A tap chooses a block: a yellow outline (`warning`) and a bracket at each end. Dragging a bracket trims; held still
  a moment, the timeline zooms in about the edge (fine) and goes back half a second after it is let go. A scrub held
  still zooms in the same way.
- Fixed (`fixed`, a clip's page: the phone's player strip, docs/PEER.md P-34): nothing is chosen, trimmed or moved; a
  drag anywhere scrubs, a pinch scales the time, a scrub held still zooms in fine.
- A block held is lifted and moved: among the storyline's clips, onto a lane over or under it, along a lane, or into
  the storyline. A waiting piece (`carrying`) lands by the same rules; where it would go is drawn.
- A blank space held and dragged draws a box that chooses what it covers, the timeline moving on at its ends.
- It fills the box its page gives it: two rows and a part of a third on a phone (`heightFor(2.3)` in
  `tracks/layout.ts`), more where the screen has the room.

With a mouse: the wheel or a trackpad scrubs across and scrolls the rows up and down, ⌘/Ctrl + wheel and a trackpad's
pinch zoom about the playhead, a drag on the ruler scrubs and a click on it goes there, a click chooses (⇧ adds), a
block moves after 4 px, a bracket trims at once, a drag on an empty part scrubs (or scrolls the rows) as on the phone,
and Ctrl or ⌘ with a drag from an empty part draws the box (⇧ too adds to those chosen). With the keys, while the
timeline has the focus: Space, ← → (a frame; ⇧ a second), Delete, Escape; on a bracket, ← → trim it. -->
<script lang="ts">
	import { untrack } from 'svelte';
	import { duration, fps, frame, starts as startsOf, speedOf, type Timeline } from '../storyline';
	import * as L from './tracks/layout';
	import type { Piece, Place, Sel } from './tracks/layout';
	import { arrived, peaksOf } from './tracks/waves';
	import Glyph, { type GlyphName } from './tracks/Glyph.svelte';
	import Wave from './tracks/Wave.svelte';

	type Edge = 'start' | 'end';
	type Props = {
		timeline: Timeline;
		/** The playhead, seconds of the timeline. */
		at: number;
		playing: boolean;
		selection: Sel | null;
		/** Those the box chose. */
		chosen: Sel[];
		clips: Record<string, { duration: number; name: string; edited: boolean }>;
		/** How much of each clip's preview is on the device, 0 to 1, by key (the page's clip store): drawn as a thin
		 *  line along the foot of its blocks. */
		stored?: Record<string, number>;
		/** An image for a clip at `t` seconds of it, or a picture. */
		thumb: (key: string, t: number, width: number) => string;
		/** A waiting piece under the pointer (the window's coordinates). Set back to `null`, it is let go where it was:
		 *  on the timeline, `ondrop` says where (in the pointerup that lets it go, or when this is set back to `null`,
		 *  whichever is first); off it, nothing. Escape while it is carried lets it go nowhere. */
		carrying: { piece: Piece; x: number; y: number } | null;
		onscrub: (t: number) => void;
		onselect: (s: Sel | null, add: boolean) => void;
		onchoose: (all: Sel[]) => void;
		/** `value`: an item's in or out (the clip's seconds); a sound's or an overlay's start or end on the timeline. */
		ontrim: (s: Sel, edge: Edge, value: number, done: boolean) => void;
		/** While trimming, the timeline's time the picture should show; `null` after. */
		onedge: (t: number | null) => void;
		/** A block let go somewhere else (always `done`). `by` is given when the block is one of several chosen: how
		 *  far it was dragged, for all of them to move by (the phone's `moveChosen`). */
		onmove: (s: Sel, to: Place, done: boolean, by?: { seconds: number; lanes: number }) => void;
		ondrop: (piece: Piece, to: Place) => void;
		/** Delete or Backspace, Escape and Space while the timeline has the focus. Space is also asked for when a drag
		 *  begins while the timeline plays, to pause it. */
		onremove?: () => void;
		onescape?: () => void;
		ontoggle?: () => void;
		/** A strip that shows and seeks and does nothing else (a clip's page): its blocks are neither chosen, trimmed
		 *  nor moved, a drag on one scrubs as on an empty part, and no box is drawn. */
		fixed?: boolean;
		/** What it is called to a screen reader. */
		label?: string;
		class?: string;
	};
	let { timeline, at, playing, selection, chosen, clips, stored = {}, thumb, carrying, onscrub, onselect, onchoose, ontrim, onedge, onmove, ondrop, onremove, onescape, ontoggle, fixed = false, label = 'Timeline', class: extra = '' }: Props = $props();

	let root = $state<HTMLDivElement>();
	let width = $state(0);
	let height = $state(0);
	/** Pixels a second once pinched; until then the timeline fits. */
	let zoomed = $state<number | null>(null);
	/** The zoom while a bracket or a scrub is held still. */
	let fine = $state<number | null>(null);
	/** The fitted zoom kept as it was while a bracket is dragged, so the edge stays under the pointer. */
	let held = $state<number | null>(null);
	/** The time under the playhead's line: the playhead's own, except while a trim's fine zoom holds an edge in place. */
	let view = $state(0);
	/** How far the rows are scrolled up. */
	let scroll = $state(0);
	/** The person is moving the timeline (or it is still gliding): its place sets the playhead. */
	let scrolling = $state(false);
	/** A bracket being dragged. */
	let trim = $state<{ sel: Sel; edge: Edge; base: number; fine: { dx: number; value: number } | null; last: number; value: number } | null>(null);
	/** A block held and being moved: how far, and where the pointer is over the timeline. */
	let moving = $state<{ sel: Sel; dx: number; dy: number; x: number; y: number } | null>(null);
	/** The box being drawn, in the rows' own pixels (time 0 at 0). */
	let box = $state<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
	/** Where the waiting piece carried over the timeline would go. */
	let over = $state<Place | null>(null);
	/** Bumped when a clip's peaks arrive, so its sound is drawn. */
	let heard = $state(0);

	const length = $derived(duration(timeline));
	const pps = $derived(fine ?? zoomed ?? held ?? L.fitScale(width, length));
	/** The zoom the thumbnails are spaced for: not the fine one, which only stretches them for a moment. */
	const steady = $derived(zoomed ?? held ?? L.fitScale(width, length));
	const seenRows = $derived(Math.max(0, height - L.RULER));
	const rows = $derived(L.layout(timeline, seenRows));
	const all = $derived(L.blocks(timeline, rows));
	const starts = $derived(startsOf(timeline));
	/** How far before the timeline's start a block begins. */
	const early = $derived(L.before(all));
	const half = $derived(width / 2);
	const seen = $derived({ width, height, view, pps, scroll });
	/** The rows' pixels in view, across. */
	const leftEdge = $derived(view * pps - half);
	/** The same in steps of 256, a step beyond each side: what is drawn changes only as a step is crossed. */
	const drawnFrom = $derived(Math.floor(leftEdge / 256) * 256 - 256);
	const drawnTo = $derived(Math.ceil((leftEdge + width) / 256) * 256 + 256);

	$effect(() => arrived(() => heard++));
	const sound = (key: string) => (heard >= 0 ? peaksOf(key) : null);

	// The playhead's own move (playing, a seek from elsewhere) moves the timeline, unless the person is.
	$effect(() => {
		const t = at;
		untrack(() => {
			if (!scrolling && !trim && fine === null) view = t;
		});
	});
	// The rows stay within what there is to scroll; the storyline comes into view at first, and when a lane opens
	// over it.
	let shown = -1;
	$effect(() => {
		const r = rows;
		const h = seenRows;
		untrack(() => {
			if (h <= 0) return;
			if (shown !== r.over) {
				shown = r.over;
				scroll = L.showStoryline(r, h);
			} else if (scroll > r.maxScroll) scroll = r.maxScroll;
		});
	});
	// While a bracket is dragged, the picture shows the frame at its edge.
	$effect(() => {
		if (!trim) return;
		const t = L.edgeShown(timeline, trim.sel, trim.edge);
		untrack(() => onedge(t));
	});

	// ---------- what a block shows

	type Shown = { icon: GlyphName; name: string; spoken: string; edited: boolean; silent: boolean; key: string | null; picture: boolean; dark: boolean; in_s: number; out_s: number; speed: number; /** Its sound: under its picture (a storyline clip's, where the rows leave room), along its foot (a lane clip's, or a storyline clip's with two rows of sounds apart, where it has sound: `L.laneWave`), or the whole block (a sound apart). */ wave: 'under' | 'foot' | 'whole' | null };
	function shownOf(s: Sel): Shown {
		const none: Shown = { icon: 'film', name: '', spoken: '', edited: false, silent: false, key: null, picture: false, dark: false, in_s: 0, out_s: 0, speed: 1, wave: null };
		if (s.kind === 'item') {
			const it = timeline.items[s.index];
			if (!it) return none;
			const picture = it.kind === 'picture';
			const clip = clips[it.key];
			const speed = speedOf(it);
			const name = clip?.name ?? (picture ? 'A picture' : 'A clip');
			const edited = !picture && !!clip?.edited;
			const said = [picture ? `Picture ${s.index + 1}` : `Clip ${s.index + 1}`, name, L.clock((it.out_s - it.in_s) / speed)];
			if (speed !== 1) said.push(`at ${L.speedLabel(speed)}`);
			if ((it.fade_in ?? 0) > 0 || (it.fade_out ?? 0) > 0) said.push('faded');
			if (edited) said.push('its own settings changed');
			if (it.sound_apart) said.push('its sound separated');
			return { ...none, icon: picture ? 'picture' : 'film', name: name + (speed !== 1 ? ` · ${L.speedLabel(speed)}` : ''), spoken: said.join(', '), edited, silent: !!it.sound_apart, key: it.key, picture, in_s: it.in_s, out_s: it.out_s, speed, wave: L.storylineWave(it, rows.stripped, picture ? null : (sound(it.key)?.peaks.length ?? null)) };
		}
		if (s.kind === 'sound') {
			const a = timeline.audio?.[s.index];
			if (!a) return none;
			const clip = clips[a.key];
			return { ...none, icon: 'sound', name: clip?.name ?? 'A clip', spoken: `Sound of ${clip?.name ?? 'a clip'}, from ${L.clock(a.at_s)}, ${L.clock(L.soundLength(a))}`, edited: !!clip?.edited, key: a.key, in_s: a.in_s, out_s: a.out_s, speed: speedOf(a), wave: 'whole' };
		}
		const o = timeline.overlays?.[s.index];
		if (!o) return none;
		const kind = o.kind ?? 'video';
		const clip = clips[o.key];
		const speed = kind === 'video' ? speedOf(o) : 1;
		const name = kind === 'title' ? (o.title?.text ?? '').split('\n')[0] || 'Title' : (clip?.name ?? (kind === 'picture' ? 'A picture' : 'A clip'));
		const lane = o.lane ?? 0;
		const what = kind === 'video' ? 'Overlay video' : kind === 'title' ? 'Title' : 'Overlay picture';
		const spoken =
			`${what} ${name}, ${lane >= 0 ? `lane ${lane + 1}` : `lane ${-lane} under the storyline`}, from ${L.clock(o.at_s ?? 0)}, ${L.clock(((o.out_s ?? 0) - (o.in_s ?? 0)) / speed)}` +
			((o.opacity ?? 1) < 1 ? `, ${Math.round((o.opacity ?? 1) * 100)} % opaque` : '') +
			(speed !== 1 ? `, at ${L.speedLabel(speed)}` : '') +
			(o.sound_apart ? ', its sound separated' : '');
		return { ...none, icon: kind === 'video' ? 'over' : kind === 'title' ? 'title' : 'picture', name: name + (speed !== 1 ? ` · ${L.speedLabel(speed)}` : ''), spoken, edited: kind === 'video' && !!clip?.edited, silent: !!o.sound_apart, key: kind === 'title' ? null : o.key, picture: kind === 'picture', dark: kind === 'title', in_s: o.in_s ?? 0, out_s: o.out_s, speed, wave: kind === 'video' && !o.sound_apart && L.laneWave(o, sound(o.key)?.peaks.length ?? null) ? 'foot' : null };
	}

	/** A block as it is drawn: where it is in the rows' pixels, what it shows, and the part of it in view. */
	const drawn = $derived(
		all.map((b) => {
			const x = b.start * pps;
			const w = L.widthOf(b.length, pps);
			const show = shownOf(b.sel);
			const from = Math.max(0, Math.min(w, drawnFrom - x));
			const to = Math.max(0, Math.min(w, drawnTo - x));
			const by = L.tileStep(steady, show.speed);
			const pictures =
				!show.key || show.wave === 'whole' || to <= from
					? []
					: show.picture
						? L.tiles(0, w / pps, 1, pps, L.TILE / pps, from, to).map((t) => ({ ...t, src: thumb(show.key!, 0, 2 * L.TILE) }))
						: L.tiles(show.in_s, show.out_s, show.speed, pps, by, from, to).map((t) => ({ ...t, src: thumb(show.key!, t.t, 2 * L.TILE) }));
			return { ...b, id: `${b.sel.kind}:${b.sel.index}`, x, w, show, from, to, pictures: pictures.filter((t) => t.src) };
		})
	);

	// ---------- moving the timeline

	/** A drag, the wheel or a key while the timeline plays pauses it; asked once, should the answer take a moment. */
	let paused = 0;
	const pause = () => {
		if (!playing || performance.now() - paused < 300) return;
		paused = performance.now();
		ontoggle?.();
	};
	function scrubTo(t: number) {
		view = L.within(t, length);
		onscrub(view);
	}
	let unzoom: ReturnType<typeof setTimeout> | undefined;
	let still: ReturnType<typeof setTimeout> | undefined;
	let glide = 0;

	/** Zoomed in about the timeline's time `t`, which stays where it is on the screen. */
	function zoomIn(t: number) {
		clearTimeout(unzoom);
		const to = L.fineScale(pps, fps(timeline));
		view = L.zoomAbout(t, view, pps, to);
		fine = to;
	}
	/** Back to the zoom before, half a second after letting go, the playhead in the middle again. */
	function zoomBack() {
		clearTimeout(unzoom);
		unzoom = setTimeout(() => {
			if (trim || scrolling) return;
			fine = null;
			view = at;
		}, 500);
	}
	function endScrub() {
		scrolling = false;
		clearTimeout(still);
		if (fine !== null && !trim) zoomBack();
		else if (fine === null) view = at;
	}
	/** The timeline gliding on at `speed` pixels a second after a flick, slowing to a stop, the playhead following. */
	function glideOn(speed: number) {
		cancelAnimationFrame(glide);
		let v = speed;
		let last = performance.now();
		const tick = (now: number) => {
			const dt = Math.min(0.05, (now - last) / 1000);
			last = now;
			const t = L.within(view + (v / pps) * dt, length);
			if (Math.abs(v) <= 30 || t === view) return endScrub();
			scrubTo(t);
			v *= Math.pow(0.93, dt * 60);
			glide = requestAnimationFrame(tick);
		};
		glide = requestAnimationFrame(tick);
	}

	// ---------- trimming

	function beginTrim(sel: Sel, edge: Edge) {
		const base = L.edgeValue(timeline, sel, edge);
		if (base === null) return false;
		pause();
		clearTimeout(unzoom);
		held = pps;
		trim = { sel, edge, base, fine: null, last: 0, value: base };
		waitForStill();
		return true;
	}
	/** Fine once the bracket has been held still for a moment: zoomed in about its edge. */
	function waitForStill() {
		clearTimeout(still);
		still = setTimeout(() => {
			if (!trim || trim.fine) return;
			if (fine === null) zoomIn(L.edgeTime(timeline, trim.sel, trim.edge));
			trim = { ...trim, fine: { dx: trim.last, value: L.edgeValue(timeline, trim.sel, trim.edge) ?? trim.value } };
		}, 450);
	}
	function dragTrim(dx: number) {
		if (!trim) return;
		let t = trim;
		if (Math.abs(dx - t.last) > 1.5) {
			t = { ...t, last: dx };
			if (!t.fine) waitForStill();
		}
		const value = L.dragged(t.base, dx, pps, L.edgeRate(timeline, t.sel), t.fine);
		trim = { ...t, value };
		ontrim(t.sel, t.edge, value, false);
	}
	/** The bracket let go: the trim is done, or (`back`) the edge is put where it was; either way the drag is over,
	 *  and said so (`done`). */
	function endTrim(back = false) {
		clearTimeout(still);
		const t = trim;
		trim = null;
		held = null;
		if (t) {
			if (back) ontrim(t.sel, t.edge, t.base, true);
			else ontrim(t.sel, t.edge, L.edgeValue(timeline, t.sel, t.edge) ?? t.value, true);
			onedge(null);
		}
		if (fine !== null) zoomBack();
		else view = at;
	}
	/** A bracket moved by the keys: a frame, or a second. */
	function nudge(sel: Sel, edge: Edge, seconds: number) {
		const v = L.edgeValue(timeline, sel, edge);
		if (v !== null) ontrim(sel, edge, v + seconds * L.edgeRate(timeline, sel), true);
	}

	// ---------- moving a block

	const boxedToo = (s: Sel) => L.among(chosen, s);
	function lift(sel: Sel, p: { x: number; y: number }) {
		// One of those the box chose moves them all; another lets them go.
		if (!boxedToo(sel) && !L.same(selection, sel)) onselect(sel, false);
		pause();
		moving = { sel, dx: 0, dy: 0, ...p };
	}
	/** Where the block being moved would go. */
	const target = $derived.by(() => {
		const m = moving;
		if (!m || (boxedToo(m.sel) && chosen.length > 1)) return null;
		if (Math.abs(m.dx) < 1 && Math.abs(m.dy) < 1) return null;
		return L.landing(timeline, rows, seen, m.sel, m.dx, m.dy, { x: m.x, y: m.y }, at);
	});
	function drop() {
		const m = moving;
		const to = target;
		moving = null;
		if (!m) return;
		if (boxedToo(m.sel) && chosen.length > 1) {
			const by = { seconds: m.dx / pps, lanes: L.lanesFor(m.dy) };
			if (Math.abs(m.dx) < 1 && by.lanes === 0) return;
			const from = L.edgeTime(timeline, m.sel, 'start');
			const lane = m.sel.kind === 'overlay' ? (timeline.overlays?.[m.sel.index]?.lane ?? 0) + by.lanes : by.lanes;
			onmove(m.sel, { lane, at_s: Math.max(0, from + by.seconds) }, true, by);
		} else if (to) onmove(m.sel, to, true);
	}

	/** How a place is drawn: for the block being moved, or the waiting piece carried over the timeline. */
	const mark = $derived.by(() => {
		if (moving && target && moving.sel.kind !== 'sound') {
			const b = all.find((o) => L.same(o.sel, moving!.sel));
			let place = target;
			// A storyline clip's place is among the others: the line goes before the one it would come before.
			if (moving.sel.kind === 'item' && 'storyline' in place) place = { storyline: place.storyline >= moving.sel.index ? place.storyline + 1 : place.storyline };
			return L.markOf(timeline, rows, place, b?.length ?? 0);
		}
		if (carrying && over) return L.markOf(timeline, rows, over, carrying.piece.seconds);
		return null;
	});

	// ---------- a piece from the waiting area

	let carried: NonNullable<Props['carrying']> | null = null;
	let dropped = false;
	const local = (x: number, y: number) => {
		const r = root!.getBoundingClientRect();
		return { x: x - r.left, y: y - r.top };
	};
	$effect(() => {
		const c = carrying;
		untrack(() => {
			if (c && root) {
				if (!carried) dropped = false;
				carried = c;
				over = dropped ? null : L.spot(timeline, rows, seen, local(c.x, c.y), c.piece.kind);
			} else if (carried) {
				// Let go: placed where it was, if that was on the timeline.
				const was = carried;
				carried = null;
				const to = dropped || !root ? null : L.spot(timeline, rows, seen, local(was.x, was.y), was.piece.kind);
				over = null;
				if (to) ondrop(was.piece, to);
			}
		});
	});
	$effect(() => {
		const cancel = (e: KeyboardEvent) => {
			if (e.key === 'Escape' && carried) {
				dropped = true;
				over = null;
			}
		};
		// Let go: placed in the same pointerup, before the waiting area forgets what it carried.
		const release = (e: PointerEvent) => {
			if (!carried || dropped || !root) return;
			const was = carried;
			dropped = true;
			over = null;
			const to = L.spot(timeline, rows, seen, local(e.clientX, e.clientY), was.piece.kind);
			if (to) ondrop(was.piece, to);
		};
		const gone = () => {
			if (carried) dropped = true;
			over = null;
		};
		window.addEventListener('keydown', cancel, true);
		window.addEventListener('pointerup', release, true);
		window.addEventListener('pointercancel', gone, true);
		return () => {
			window.removeEventListener('keydown', cancel, true);
			window.removeEventListener('pointerup', release, true);
			window.removeEventListener('pointercancel', gone, true);
		};
	});

	// ---------- the box

	let boxBase: Sel[] = [];
	let boxPoint = { x: 0, y: 0 };
	let boxScroll: ReturnType<typeof setInterval> | undefined;
	const inRows = (p: { x: number; y: number }) => ({ x: p.x - half + view * pps, y: p.y - L.RULER + scroll });
	function beginBox(p: { x: number; y: number }, add: boolean) {
		pause();
		boxBase = add ? [...chosen, ...(selection ? [selection] : [])] : [];
		if (selection) onselect(null, false);
		const c = inRows(p);
		box = { x0: c.x, y0: c.y, x1: c.x, y1: c.y };
		boxPoint = p;
	}
	function chooseInBox() {
		if (!box) return;
		const c = inRows(boxPoint);
		box = { ...box, x1: c.x, y1: c.y };
		const found = L.boxed(all, pps, box);
		const next = [...boxBase.filter((s) => !L.among(found, s)), ...found];
		if (next.length !== chosen.length || next.some((s) => !L.among(chosen, s))) onchoose(next);
	}
	function dragBox(p: { x: number; y: number }) {
		boxPoint = p;
		chooseInBox();
		// At an end of what is in view: the timeline moves on, the box with it.
		const edge = p.x < 40 ? -1 : p.x > width - 40 ? 1 : 0;
		if (edge === 0) {
			clearInterval(boxScroll);
			boxScroll = undefined;
		} else if (!boxScroll) {
			boxScroll = setInterval(() => {
				const now = boxPoint.x < 40 ? -1 : boxPoint.x > width - 40 ? 1 : 0;
				const t = L.within(view + (now * 8) / pps, length);
				if (now === 0 || !box || Math.abs(t - view) * pps < 0.1) return;
				scrubTo(t);
				chooseInBox();
			}, 30);
		}
	}
	function endBox() {
		box = null;
		clearInterval(boxScroll);
		boxScroll = undefined;
	}

	// ---------- the pointer

	type Hit = { on: 'bracket'; sel: Sel; edge: Edge } | { on: 'block'; sel: Sel } | { on: 'ruler' } | { on: 'blank' };
	type Gesture =
		| { is: 'wait'; hit: Hit; touch: boolean; shift: boolean; box: boolean; timer?: ReturnType<typeof setTimeout> }
		| { is: 'pan'; across: boolean; view: number; scroll: number; from: number; last: number; touch: boolean; track: { t: number; x: number }[] }
		| { is: 'trim'; from: number; touch: boolean }
		| { is: 'move' }
		| { is: 'box' }
		| { is: 'pinch'; apart: number; from: number };
	let gesture: Gesture | null = null;
	let down = { id: -1, x: 0, y: 0 };
	const pointers = new Map<number, { x: number; y: number }>();
	let lastTouch = 0;
	/** The focus came by the pointer: its ring is for the keys. */
	let byPointer = $state(false);

	function hitOf(e: PointerEvent): Hit {
		const el = e.target as Element;
		if (fixed) return el.closest('[data-ruler]') ? { on: 'ruler' } : { on: 'blank' };
		const block = el.closest<HTMLElement>('[data-block]');
		if (block) {
			const [kind, index] = block.dataset.block!.split(':');
			const sel = { kind: kind as Sel['kind'], index: Number(index) };
			const edge = el.closest<HTMLElement>('[data-bracket]')?.dataset.bracket as Edge | undefined;
			return edge ? { on: 'bracket', sel, edge } : { on: 'block', sel };
		}
		return el.closest('[data-ruler]') ? { on: 'ruler' } : { on: 'blank' };
	}
	const apart = () => {
		const [a, b] = [...pointers.values()];
		return Math.hypot(a.x - b.x, a.y - b.y);
	};
	/** Whatever was going on is let go as it stands, for another gesture to begin. */
	function settle(commit: boolean) {
		const g = gesture;
		gesture = null;
		if (!g) return;
		if (g.is === 'wait') clearTimeout(g.timer);
		if (g.is === 'pan' && g.across) endScrub();
		if (g.is === 'trim') endTrim(!commit);
		if (g.is === 'move') {
			if (commit) drop();
			else moving = null;
		}
		if (g.is === 'box') endBox();
	}

	function pointerdown(e: PointerEvent) {
		if (e.pointerType === 'mouse' && e.button !== 0) return;
		const touch = e.pointerType !== 'mouse';
		if (touch) lastTouch = performance.now();
		byPointer = true;
		const p = local(e.clientX, e.clientY);
		pointers.set(e.pointerId, p);
		root!.setPointerCapture(e.pointerId);
		const focused = (e.target as Element).closest<HTMLElement>('[data-bracket], [data-block]') ?? root!;
		focused.focus({ preventScroll: true });
		// Its own focus and selection; the browser's are of no use here (a drag would select the ruler's words).
		e.preventDefault();
		cancelAnimationFrame(glide);
		if (pointers.size === 2 && touch) {
			// A second finger: a pinch, whatever the first was doing.
			settle(false);
			scrolling = false;
			fine = null;
			gesture = { is: 'pinch', apart: Math.max(apart(), 1), from: pps };
			return;
		}
		if (pointers.size !== 1) return;
		settle(false);
		if (scrolling) endScrub();
		down = { id: e.pointerId, ...p };
		const hit = hitOf(e);
		// With a mouse, Ctrl (⌘ on a Mac, where Ctrl + click is the other button) and a drag draws the box.
		const g: Gesture = { is: 'wait', hit, touch, shift: e.shiftKey, box: !fixed && !touch && (e.ctrlKey || e.metaKey) };
		if (touch && !fixed) {
			// Held still: a bracket trims (fine soon after), a block is lifted, a blank space begins the box.
			if (hit.on === 'bracket')
				g.timer = setTimeout(() => {
					if (gesture === g && beginTrim(hit.sel, hit.edge)) {
						gesture = { is: 'trim', from: 0, touch };
						dragTrim(0);
					}
				}, 300);
			else if (hit.on === 'block')
				g.timer = setTimeout(() => {
					if (gesture !== g) return;
					lift(hit.sel, p);
					gesture = { is: 'move' };
				}, 350);
			else if (hit.on === 'blank')
				g.timer = setTimeout(() => {
					if (gesture !== g) return;
					beginBox(p, false);
					gesture = { is: 'box' };
				}, 350);
		}
		gesture = g;
	}

	function pointermove(e: PointerEvent) {
		if (!pointers.has(e.pointerId)) return;
		const p = local(e.clientX, e.clientY);
		pointers.set(e.pointerId, p);
		let g = gesture;
		if (!g) return;
		if (g.is === 'pinch') {
			if (pointers.size >= 2) zoomed = L.pinched((g.from * apart()) / g.apart);
			return;
		}
		if (e.pointerId !== down.id) return;
		const dx = p.x - down.x;
		const dy = p.y - down.y;
		if (g.is === 'wait') {
			const far = Math.hypot(dx, dy);
			const hit = g.hit;
			const touch = g.touch;
			const pan = (across: boolean): Gesture => {
				if (across) {
					clearTimeout(unzoom);
					scrolling = true;
					pause();
				}
				return { is: 'pan', across, view, scroll, from: 0, last: 0, touch, track: [] };
			};
			let next: Gesture | null = null;
			if (g.touch) {
				// A drag begun on a bracket trims only when it goes sideways; up or down, it moves the clip, as holding
				// it does (a short clip's brackets reach over most of it). Anywhere else, it moves the timeline.
				if (hit.on === 'bracket' && far > 4) {
					if (Math.abs(dy) > Math.abs(dx)) {
						lift(hit.sel, p);
						next = { is: 'move' };
					} else if (beginTrim(hit.sel, hit.edge)) next = { is: 'trim', from: dx, touch: true };
				} else if (hit.on !== 'bracket' && far > 8) next = pan(Math.abs(dx) >= Math.abs(dy));
			} else if (hit.on === 'bracket' && far > 2) {
				if (beginTrim(hit.sel, hit.edge)) next = { is: 'trim', from: 0, touch: false };
			} else if (hit.on === 'block' && far > 4) {
				lift(hit.sel, p);
				next = { is: 'move' };
			} else if (hit.on === 'blank' && far > 4) {
				// A drag on an empty part moves the timeline, as on the phone; with Ctrl or ⌘, it draws the box.
				if (g.box) {
					beginBox({ x: down.x, y: down.y }, g.shift);
					next = { is: 'box' };
				} else next = pan(Math.abs(dx) >= Math.abs(dy));
			} else if (hit.on === 'ruler' && far > 2) next = pan(true);
			if (!next) return;
			clearTimeout(g.timer);
			gesture = g = next;
		}
		if (g.is === 'pan') {
			g.last = dx;
			if (g.across) {
				const now = performance.now();
				g.track.push({ t: now, x: p.x });
				while (g.track.length > 2 && now - g.track[0].t > 100) g.track.shift();
				const t = L.within(g.view - (dx - g.from) / pps, length);
				if (Math.abs(t - view) * pps > 0.5) {
					scrubTo(t);
					waitForScrubStill(g);
				}
			} else scroll = Math.min(Math.max(g.scroll - dy, 0), rows.maxScroll);
		} else if (g.is === 'trim') {
			// A trim that turns clearly up or down: the clip moved instead, its edge put back.
			if (g.touch && trim && Math.abs(dy) > 24 && Math.abs(dy) > 2 * Math.abs(dx - g.from)) {
				const sel = trim.sel;
				endTrim(true);
				lift(sel, p);
				moving = { sel, dx, dy, ...p };
				gesture = { is: 'move' };
			} else dragTrim(dx - g.from);
		} else if (g.is === 'move' && moving) {
			moving = { ...moving, dx, dy, ...p };
		} else if (g.is === 'box') dragBox(p);
	}

	/** A scrub held still for a moment: fine, about the playhead; the drag goes on from there at the new zoom. */
	function waitForScrubStill(g: Extract<Gesture, { is: 'pan' }>) {
		clearTimeout(still);
		if (fine !== null) return;
		still = setTimeout(() => {
			if (gesture !== g || !scrolling || trim || fine !== null) return;
			zoomIn(view);
			g.view = view;
			g.from = g.last;
		}, 450);
	}

	function pointerup(e: PointerEvent) {
		if (!pointers.delete(e.pointerId)) return;
		const g = gesture;
		if (!g) return;
		if (g.is === 'pinch') {
			if (pointers.size < 2) gesture = null;
			return;
		}
		if (e.pointerId !== down.id) return;
		gesture = null;
		if (g.is === 'wait') {
			// Let go where it was pressed: a tap or a click.
			clearTimeout(g.timer);
			const hit = g.hit;
			if (hit.on === 'block') onselect(hit.sel, !g.touch && g.shift);
			else if (hit.on === 'bracket') return;
			else if (hit.on === 'ruler' && !g.touch) {
				pause();
				scrubTo(L.timeAt(down.x, view, pps, width));
			} else if (!g.shift) {
				if (selection) onselect(null, false);
				if (chosen.length) onchoose([]);
			}
		} else if (g.is === 'pan') {
			if (!g.across) return;
			// A flick glides on, slowing; a scrub held still at the end doesn't.
			const [a, b] = [g.track[0], g.track[g.track.length - 1]];
			const speed = a && b && b.t > a.t && performance.now() - b.t < 80 ? (-(b.x - a.x) / (b.t - a.t)) * 1000 : 0;
			if (g.touch && Math.abs(speed) > 150 && fine === null) glideOn(speed);
			else endScrub();
		} else if (g.is === 'trim') endTrim();
		else if (g.is === 'move') drop();
		else if (g.is === 'box') endBox();
	}

	function pointercancel(e: PointerEvent) {
		if (!pointers.delete(e.pointerId)) return;
		if (gesture?.is === 'pinch') {
			if (pointers.size < 2) gesture = null;
		} else if (e.pointerId === down.id) settle(false);
	}

	// The wheel, and a trackpad: across scrubs, up and down scrolls the rows, never both; with ⌘ or Ctrl (a
	// trackpad's pinch), it zooms about the playhead.
	function wheel(e: WheelEvent) {
		e.preventDefault();
		const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? width : 1;
		let [dx, dy] = [e.deltaX * unit, e.deltaY * unit];
		if (e.ctrlKey || e.metaKey) {
			fine = null;
			zoomed = L.pinched(pps * Math.exp(-dy * 0.01));
			return;
		}
		if (e.shiftKey && dx === 0) [dx, dy] = [dy, 0];
		if (Math.abs(dx) >= Math.abs(dy)) {
			if (dx === 0 || gesture) return;
			cancelAnimationFrame(glide);
			pause();
			scrubTo(view + dx / pps);
		} else scroll = Math.min(Math.max(scroll + dy, 0), rows.maxScroll);
	}
	// Safari's own pinch on a trackpad.
	let pinchFrom = 0;
	function gesturestart(e: Event) {
		e.preventDefault();
		pinchFrom = pps;
	}
	function gesturechange(e: Event) {
		e.preventDefault();
		if (pointers.size > 0 || !pinchFrom) return;
		fine = null;
		zoomed = L.pinched(pinchFrom * ((e as Event & { scale?: number }).scale ?? 1));
	}
	$effect(() => {
		const el = root;
		if (!el) return;
		el.addEventListener('wheel', wheel, { passive: false });
		el.addEventListener('gesturestart', gesturestart);
		el.addEventListener('gesturechange', gesturechange);
		return () => {
			el.removeEventListener('wheel', wheel);
			el.removeEventListener('gesturestart', gesturestart);
			el.removeEventListener('gesturechange', gesturechange);
			clearTimeout(unzoom);
			clearTimeout(still);
			clearInterval(boxScroll);
			cancelAnimationFrame(glide);
		};
	});

	// ---------- the keys

	function keydown(e: KeyboardEvent) {
		byPointer = false;
		if (e.metaKey || e.ctrlKey || e.altKey) return;
		const on = fixed ? null : (e.target as Element).closest<HTMLElement>('[data-bracket], [data-block]');
		const [kind, index] = (on?.closest<HTMLElement>('[data-block]')?.dataset.block ?? ':').split(':');
		const sel = on ? { kind: kind as Sel['kind'], index: Number(index) } : null;
		const edge = on?.dataset.bracket as Edge | undefined;
		const by = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
		if (by !== 0) {
			if (sel && edge) nudge(sel, edge, by * (e.shiftKey ? 1 : frame(timeline)));
			else {
				pause();
				scrubTo(L.step(timeline, at, by * (e.shiftKey ? Math.max(1, Math.round(fps(timeline))) : 1)));
			}
		} else if (e.key === ' ') ontoggle?.();
		else if (!fixed && (e.key === 'Delete' || e.key === 'Backspace')) onremove?.();
		else if (!fixed && e.key === 'Escape') onescape?.();
		else if (e.key === 'Enter' && sel) onselect(sel, e.shiftKey);
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	bind:this={root}
	bind:clientWidth={width}
	bind:clientHeight={height}
	class="tracks relative size-full touch-none overflow-hidden rounded-card bg-strip select-none {byPointer ? 'by-pointer' : ''} {extra}"
	role="group"
	aria-label={label}
	data-testid={fixed ? 'video.strip' : 'video.timeline'}
	tabindex="0"
	onpointerdown={pointerdown}
	onpointermove={pointermove}
	onpointerup={pointerup}
	onpointercancel={pointercancel}
	onlostpointercapture={pointercancel}
	onkeydown={keydown}
	oncontextmenu={(e) => {
		if (performance.now() - lastTouch < 1500 || gesture) e.preventDefault();
	}}
>
	<!-- The ruler: the seconds, moving across with time and staying above the rows. -->
	<div class="absolute inset-x-0 top-0 cursor-ew-resize overflow-hidden" style="height: {L.RULER}px" data-ruler aria-hidden="true">
		{#each L.marks(seen, length) as t (t)}
			<div class="absolute top-0 flex items-start gap-[3px]" style="left: {L.xOf(t, view, pps, width)}px">
				<span class="w-px bg-line" style="height: {L.RULER - 4}px"></span>
				<span class="text-xs leading-[14px] whitespace-nowrap text-muted tabular-nums">{L.mark(t)}</span>
			</div>
		{/each}
	</div>

	<!-- The rows, moved across by the time and up by their scroll: time 0 is at this layer's left edge. -->
	<div class="absolute inset-x-0 bottom-0 overflow-hidden" style="top: {L.RULER}px">
		<div class="absolute top-0 left-0" style="transform: translate({half - view * pps}px, {-scroll}px)">
			{#each drawn as b (b.id)}
				{@const picked = L.same(selection, b.sel)}
				{@const boxedIn = L.among(chosen, b.sel)}
				{@const lifted = !!moving && (L.same(moving.sel, b.sel) || (boxedIn && L.among(chosen, moving.sel)))}
				{@const picture = b.show.wave === 'under' ? L.LANE : b.show.wave === 'foot' ? L.LANE_PICTURE : b.height}
				<div
					class="absolute outline-offset-2 {lifted ? 'cursor-grabbing' : fixed ? 'cursor-ew-resize' : 'cursor-pointer'}"
					style="left: {b.x}px; top: {b.top}px; width: {b.w}px; height: {b.height}px; z-index: {lifted ? 2 : picked ? 1 : 0}; {lifted
						? `transform: translate(${moving!.dx}px, ${b.sel.kind === 'sound' ? 0 : moving!.dy}px) scale(1.04); filter: drop-shadow(0 4px 8px rgb(0 0 0 / 0.6))`
						: ''}"
					role={fixed ? 'img' : 'button'}
					tabindex={fixed ? undefined : 0}
					aria-label={b.show.spoken}
					aria-pressed={fixed ? undefined : picked || boxedIn}
					data-block="{b.sel.kind}:{b.sel.index}"
					data-testid="video.{b.sel.kind}.{b.sel.index}"
				>
					<div class="absolute inset-0 overflow-hidden rounded-photo {b.show.wave === 'whole' ? 'bg-raised/70' : 'bg-raised'}">
						{#if b.show.dark}<div class="absolute inset-0 bg-black/60"></div>{/if}
						{#each b.pictures as p (p.n)}
							<img src={p.src} alt="" draggable="false" loading="lazy" class="pointer-events-none absolute top-0 max-w-none object-cover opacity-85" style="left: {p.x}px; width: {p.width}px; height: {picture}px" />
						{/each}
						{#if b.show.wave === 'under'}
							<!-- Its sound, under its picture; flat where it was separated. -->
							<div class="absolute inset-x-0 bottom-0 bg-strip/85" style="height: {L.STRIP}px" data-wave="storyline">
								<Wave peaks={b.show.silent || b.show.picture || !b.show.key ? null : sound(b.show.key)} start={b.show.in_s} end={b.show.out_s} width={b.w} height={L.STRIP} from={b.from} to={b.to} />
							</div>
						{:else if b.show.wave === 'foot' && b.show.key}
							<!-- A lane clip's sound, along its foot, as a storyline clip's; a storyline clip's too where two rows of sounds
							     apart leave no room under it: which clips are heard is seen at a glance. -->
							<div class="absolute inset-x-0 bottom-0 bg-strip/85" style="height: {L.STRIP}px" data-wave={b.sel.kind === 'item' ? 'storyline-foot' : 'lane'}>
								<Wave peaks={sound(b.show.key)} start={b.show.in_s} end={b.show.out_s} width={b.w} height={L.STRIP} from={b.from} to={b.to} />
							</div>
						{:else if b.show.wave === 'whole' && b.show.key}
							<div class="absolute inset-x-0 bottom-0" style="top: 18px">
								<Wave peaks={sound(b.show.key)} start={b.show.in_s} end={b.show.out_s} width={b.w} height={L.LANE - 18} from={b.from} to={b.to} />
							</div>
						{/if}
						<!-- Its title: what it is, the clip's own edit changed, its sound separated, then its name; kept in view
						     where the block begins before what is seen. -->
						<div class="pointer-events-none absolute top-0 flex max-w-full p-[3px]" style="left: {Math.max(0, Math.min(leftEdge - b.x, b.w - 40))}px">
							<span class="flex min-w-0 items-center gap-[3px] rounded-[4px] bg-black/50 px-1 py-0.5 text-xs leading-4 font-medium text-fg">
								<Glyph name={b.show.icon} />
								{#if b.show.edited}<Glyph name="edited" />{/if}
								{#if b.show.silent}<Glyph name="silent" />{/if}
								<span class="truncate">{b.show.name}</span>
							</span>
						</div>
						{#if b.show.key && !b.show.picture && stored[b.show.key] !== undefined}
							<!-- How much of its preview is on the device: whole, it plays from there wherever the playhead is put. -->
							{@const part = stored[b.show.key]}
							<div class="pointer-events-none absolute inset-x-0 bottom-0 h-0.5 bg-black/50" data-stored={Math.round(part * 1000) / 1000} title={part >= 1 ? 'On this device' : 'Coming to this device'}>
								<div class="h-full {part >= 1 ? 'bg-pick/60' : 'bg-pick'}" style="width: {part * 100}%"></div>
							</div>
						{/if}
					</div>
					<div class="pointer-events-none absolute inset-0 rounded-photo {picked ? 'border-[3px] border-warning' : boxedIn ? 'border-2 border-warning' : 'border border-line/60'}"></div>
					{#if picked}
						<!-- The brackets, outside its ends, so a short clip stays in view between them. -->
						{#each ['start', 'end'] as const as edge (edge)}
							{@const value = L.edgeValue(timeline, b.sel, edge) ?? 0}
							<div
								class="absolute top-0 flex cursor-ew-resize items-center justify-center bg-warning text-black {edge === 'start' ? 'rounded-l-photo' : 'rounded-r-photo'}"
								style="width: {L.BRACKET}px; height: {b.height}px; {edge === 'start' ? 'left' : 'right'}: {3 - L.BRACKET}px"
								role="slider"
								tabindex="0"
								aria-label={edge === 'start' ? 'Start' : 'End'}
								aria-valuenow={value}
								aria-valuetext={L.clock(value)}
								data-bracket={edge}
								data-testid="video.handle.{edge}"
							>
								<!-- A little beyond the handle, not far: a drag begun on the clip itself scrubs. -->
								<span class="absolute -inset-1"></span>
								<Glyph name={edge} class="size-4" />
							</div>
						{/each}
					{/if}
				</div>
			{/each}

			<!-- What lies before the timeline's start: shown, veiled, never exported. -->
			{#if early > 0}
				<div
					class="before pointer-events-none absolute z-[5] border-r border-warning"
					style="left: {-early * pps}px; top: 0; width: {early * pps}px; height: {Math.max(rows.content, seenRows) + scroll}px"
					data-testid="video.before"
				>
					<span class="absolute top-0.5 right-1 rounded-full bg-warning px-1.5 text-xs font-semibold whitespace-nowrap text-black">Before 0:00 · not exported</span>
				</div>
			{/if}
			<!-- The wires: each synced clip to its sound, which move together. -->
			{#each L.wires(timeline, all) as w (`${w.from.kind}:${w.from.index}`)}
				<div class="pointer-events-none absolute z-[6] flex flex-col items-center" style="left: {w.at * pps + 5}px; top: {w.top - 3}px; height: {w.height + 6}px; width: 7px" data-testid="video.wire" aria-hidden="true">
					<span class="size-[7px] shrink-0 rounded-full bg-fg"></span>
					<span class="w-px grow bg-fg"></span>
					<span class="size-[7px] shrink-0 rounded-full bg-fg"></span>
				</div>
			{/each}

			{#if mark}
				{#if mark.line}
					<div class="pointer-events-none absolute z-10 w-1 rounded-full bg-warning" style="left: {mark.at * pps - 2}px; top: {mark.top}px; height: {mark.height}px" data-testid="video.drop.line"></div>
				{:else}
					<div class="pointer-events-none absolute z-10 rounded-photo border-2 border-warning bg-warning/25" style="left: {mark.at * pps}px; top: {mark.top}px; width: {L.widthOf(mark.length, pps)}px; height: {mark.height}px" data-testid="video.drop.lane"></div>
				{/if}
			{/if}
			{#if box}
				<div
					class="pointer-events-none absolute z-10 border-[1.5px] border-dashed border-warning bg-warning/15"
					style="left: {Math.min(box.x0, box.x1)}px; top: {Math.min(box.y0, box.y1)}px; width: {Math.abs(box.x1 - box.x0)}px; height: {Math.abs(box.y1 - box.y0)}px"
					data-testid="video.box"
				></div>
			{/if}
		</div>
	</div>

	<!-- The playhead. -->
	<div class="pointer-events-none absolute inset-y-0 left-1/2 z-20 w-0.5 -translate-x-1/2 bg-fg" aria-hidden="true"></div>
	{#if trim}
		<!-- What the bracket dragged sets. -->
		<div class="pointer-events-none absolute inset-x-0 top-0.5 z-30 flex justify-center">
			<span class="rounded-full bg-warning px-2 py-0.5 text-xs font-semibold text-black tabular-nums" data-testid="video.trim">
				{trim.sel.kind === 'item' ? (trim.edge === 'start' ? 'In' : 'Out') : trim.edge === 'start' ? 'Starts at' : 'Ends at'}
				{L.clock(L.edgeValue(timeline, trim.sel, trim.edge) ?? trim.value)}{fine !== null ? ' · fine' : ''}
			</span>
		</div>
	{/if}
	{#if length === 0}
		<p class="pointer-events-none absolute inset-0 flex items-center justify-center px-4 text-center text-sm text-fg-2">Add a video with +.</p>
	{/if}
</div>

<style>
	.before {
		background: repeating-linear-gradient(135deg, rgb(0 0 0 / 0.45) 0 6px, rgb(0 0 0 / 0.25) 6px 12px);
	}
	.tracks {
		-webkit-touch-callout: none;
	}
	.tracks.by-pointer,
	.tracks.by-pointer :global(:focus-visible) {
		outline: none;
	}
</style>
