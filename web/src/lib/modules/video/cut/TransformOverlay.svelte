<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The Transform tool on the viewer (module `video-editor`; docs/VIDEO.md, "Transform"), the phone's
`TransformOverlay.swift` in the web's kit: the chosen clip's outline in the selection's yellow. A drag moves the
picture; a corner's handle scales it about its centre; the handle above it turns it; two fingers pinch and twist it,
as a trackpad's pinch (or ⌘/Ctrl and the wheel) scales it. With Crop on, an edge's handle crops that side along the
picture's own axes, the whole picture a dashed line. The frame's middle and the square angles catch it, with a guide.
Drawn with `transform.ts`'s matrix, the one the picture is placed with, so the outline and the picture agree. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import type { Transform } from '../storyline';
	import { caught, corners, cornerScaled, cropDragged, moved, reading, scaled, SIDE_CORNERS, turned, whole, type Catch, type Point, type Side, type Size, type Whole } from './transform';

	type Props = {
		/** The clip's transform as the timeline keeps it. */
		transform: Transform | undefined;
		/** The picture's size the right way up (any unit: its shape is what counts), the timeline's frame, and the
		 *  viewer's size on the page. */
		source: Size;
		frame: Size;
		viewer: Size;
		fill: boolean;
		/** A title: at its own size (`source` in the frame's pixels), not fitted to the frame. */
		natural?: boolean;
		cropping?: boolean;
		/** The transform as it is dragged (`done` false), and kept when let go (`done` true). */
		onchange: (t: Whole, done: boolean) => void;
	};
	let { transform, source, frame, viewer, fill, natural = false, cropping = false, onchange }: Props = $props();

	/** The transform being dragged, before the centre and the angles catch it; none between gestures. */
	let free = $state<Whole | null>(null);
	let by = $state<Catch[]>([]);
	const t = $derived(free ? caught(free).transform : whole(transform));
	/** Viewer pixels to one of the frame's. */
	const k = $derived(viewer.width / Math.max(frame.width, 1));
	const toViewer = (p: Point): Point => ({ x: p.x * k, y: p.y * k });
	const outline = $derived(corners(t, source, frame, fill, natural).map(toViewer));
	const all = $derived(corners({ ...t, crop: { left: 0, top: 0, right: 0, bottom: 0 } }, source, frame, fill, natural).map(toViewer));
	const path = (points: Point[]) => points.map((p) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(' ');
	const mid = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
	const SIDES: Side[] = ['left', 'top', 'right', 'bottom'];
	/** The turn handle: off the top edge's middle, away from the picture; kept within the viewer, so it can be
	 *  reached where the picture's top lies outside the frame. */
	const turner = $derived.by(() => {
		const top = mid(outline[0], outline[1]);
		const r = (t.rotation * Math.PI) / 180;
		const within = (p: Point): Point => ({ x: Math.min(Math.max(p.x, 16), Math.max(viewer.width - 16, 16)), y: Math.min(Math.max(p.y, 16), Math.max(viewer.height - 16, 16)) });
		return { from: within(top), at: within({ x: top.x + Math.sin(r) * 28, y: top.y - Math.cos(r) * 28 }) };
	});

	function change(next: Whole) {
		free = next;
		const c = caught(next);
		by = c.by;
		onchange(c.transform, false);
		keepSoon();
	}
	/** The change kept (once, however it ends), and the gesture's memory cleared. */
	function finish() {
		clearTimeout(keeping);
		if (!free) return;
		const kept = caught(free).transform;
		free = null;
		by = [];
		onchange(kept, true);
	}
	/** Kept a moment after the last movement, should a gesture end without saying so (a wheel's, or a pointer lost). */
	let keeping: ReturnType<typeof setTimeout> | undefined;
	function keepSoon() {
		clearTimeout(keeping);
		if (pointers.size === 0 && !handle) keeping = setTimeout(finish, 500);
	}
	onDestroy(() => clearTimeout(keeping));

	let plane = $state<SVGSVGElement | null>(null);
	const local = (e: PointerEvent | WheelEvent): Point => {
		const r = plane!.getBoundingClientRect();
		return { x: e.clientX - r.left, y: e.clientY - r.top };
	};

	// ---------- the plane: one pointer moves; two move by their middle, pinch and twist
	const pointers = new Map<number, Point>();
	let began: Point | null = null;
	let moving = $state(false);
	const spread = () => {
		const [a, b] = [...pointers.values()];
		return { middle: mid(a, b), distance: Math.hypot(b.x - a.x, b.y - a.y), angle: (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI };
	};
	function down(e: PointerEvent) {
		if (e.button !== 0 && e.pointerType === 'mouse') return;
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		pointers.set(e.pointerId, local(e));
		clearTimeout(keeping);
		if (pointers.size === 1) {
			began = local(e);
			moving = false;
		} else moving = true;
	}
	function move(e: PointerEvent) {
		const was = pointers.get(e.pointerId);
		if (!was) return;
		const now = local(e);
		if (pointers.size === 1) {
			// A drag begins two pixels on, so a tap moves nothing.
			if (!moving && began && Math.hypot(now.x - began.x, now.y - began.y) < 2) return;
			moving = true;
			pointers.set(e.pointerId, now);
			change(moved(free ?? t, now.x - was.x, now.y - was.y, viewer));
			return;
		}
		if (pointers.size !== 2) return;
		const before = spread();
		pointers.set(e.pointerId, now);
		const after = spread();
		let next = moved(free ?? t, after.middle.x - before.middle.x, after.middle.y - before.middle.y, viewer);
		if (before.distance > 1) next = scaled(next, after.distance / before.distance);
		const by = ((((after.angle - before.angle + 180) % 360) + 360) % 360) - 180;
		change({ ...next, rotation: next.rotation + by });
	}
	function up(e: PointerEvent) {
		if (!pointers.delete(e.pointerId)) return;
		if (pointers.size > 0) return;
		moving = false;
		finish();
	}
	function wheel(e: WheelEvent) {
		// A trackpad's pinch comes as the wheel with Ctrl held; ⌘ or Ctrl and the wheel do the same.
		if (!e.ctrlKey && !e.metaKey) return;
		e.preventDefault();
		change(scaled(free ?? t, Math.exp(-e.deltaY * 0.01)));
	}
	// Chrome asks that a wheel listener that stops the page's own zoom says so.
	$effect(() => {
		const el = plane;
		if (!el) return;
		el.addEventListener('wheel', wheel, { passive: false });
		return () => el.removeEventListener('wheel', wheel);
	});

	// ---------- the handles: a corner scales, the one above turns, an edge crops
	let handle: { kind: 'corner' | 'turn' | Side; base: Whole; start: Point } | null = null;
	function grab(e: PointerEvent, kind: 'corner' | 'turn' | Side) {
		e.stopPropagation();
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		clearTimeout(keeping);
		handle = { kind, base: t, start: local(e) };
	}
	function drag(e: PointerEvent) {
		if (!handle) return;
		e.stopPropagation();
		const now = local(e);
		if (handle.kind === 'corner') change(cornerScaled(handle.base, handle.start, now, viewer));
		else if (handle.kind === 'turn') change(turned(handle.base, handle.start, now, viewer));
		else change(cropDragged(handle.base, handle.kind, (now.x - handle.start.x) / k, (now.y - handle.start.y) / k, source, frame, fill, natural));
	}
	function drop(e: PointerEvent) {
		if (!handle) return;
		e.stopPropagation();
		handle = null;
		finish();
	}

	// ---------- the keys, with the outline in focus: the arrows move, + and − scale, [ and ] turn; ⇧ for more
	function keys(e: KeyboardEvent) {
		const step = e.shiftKey ? 0.05 : 0.005;
		let next: Whole | null = null;
		if (e.key === 'ArrowLeft') next = { ...t, x: t.x - step };
		else if (e.key === 'ArrowRight') next = { ...t, x: t.x + step };
		else if (e.key === 'ArrowUp') next = { ...t, y: t.y - step };
		else if (e.key === 'ArrowDown') next = { ...t, y: t.y + step };
		else if (e.key === '+' || e.key === '=') next = scaled(t, e.shiftKey ? 1.1 : 1.01);
		else if (e.key === '-' || e.key === '_') next = scaled(t, 1 / (e.shiftKey ? 1.1 : 1.01));
		else if (e.key === ']') next = { ...t, rotation: t.rotation + (e.shiftKey ? 15 : 1) };
		else if (e.key === '[') next = { ...t, rotation: t.rotation - (e.shiftKey ? 15 : 1) };
		if (!next) return;
		e.preventDefault();
		e.stopPropagation();
		// A key's step is kept as it is: the middle and the square angles don't hold it back.
		onchange(next, true);
	}
</script>

<!-- The whole viewer takes the drag, as on the phone; what lies outside the frame still shows its outline. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<svg
	bind:this={plane}
	class="absolute inset-0 size-full touch-none overflow-visible text-warning outline-none select-none focus-visible:[&_.outline-line]:stroke-[3]"
	role="group"
	aria-label="The clip's place in the frame: {reading(t)}. Drag to move, a corner to scale, the handle above to turn; the arrow keys move, plus and minus scale, the square brackets turn."
	tabindex="0"
	data-transform="outline"
	onpointerdown={down}
	onpointermove={move}
	onpointerup={up}
	onpointercancel={up}
	onlostpointercapture={up}
	onkeydown={keys}
	onclick={(e) => e.stopPropagation()}
>
	<!-- The plane: the drag is taken anywhere on the viewer. -->
	<rect width="100%" height="100%" fill="transparent" class={moving ? 'cursor-grabbing' : 'cursor-grab'} />
	<!-- The guides: the frame's middle, when the picture's centre is caught on it. -->
	{#if by.includes('across')}<line x1={viewer.width / 2} y1="0" x2={viewer.width / 2} y2={viewer.height} stroke="currentColor" stroke-opacity="0.6" stroke-dasharray="4 4" data-guide="across" />{/if}
	{#if by.includes('down')}<line x1="0" y1={viewer.height / 2} x2={viewer.width} y2={viewer.height / 2} stroke="currentColor" stroke-opacity="0.6" stroke-dasharray="4 4" data-guide="down" />{/if}
	{#if cropping}<polygon points={path(all)} fill="none" class="pointer-events-none stroke-fg/50" stroke-dasharray="4 4" />{/if}
	<polygon points={path(outline)} fill="none" stroke="currentColor" stroke-width="2" class="outline-line pointer-events-none" data-transform="shape" />
	{#if cropping}
		{#each SIDES as side (side)}
			{@const [a, b] = SIDE_CORNERS[side]}
			{@const at = mid(outline[a], outline[b])}
			<!-- An edge's handle, lying along its edge; it answers 22 px about its middle. -->
			<g transform="translate({at.x} {at.y}) rotate({t.rotation + (side === 'left' || side === 'right' ? 90 : 0)})" class="cursor-crosshair" data-handle={side} onpointerdown={(e) => grab(e, side)} onpointermove={drag} onpointerup={drop} onpointercancel={drop} onlostpointercapture={drop} role="presentation">
				<rect x="-22" y="-22" width="44" height="44" fill="transparent" />
				<rect x="-11" y="-4" width="22" height="8" rx="3" fill="currentColor" />
			</g>
		{/each}
	{:else}
		<!-- The turn handle, on a stalk above the picture; a mark, so round. -->
		<line x1={turner.from.x} y1={turner.from.y} x2={turner.at.x} y2={turner.at.y} stroke="currentColor" stroke-width="2" class="pointer-events-none" />
		<g transform="translate({turner.at.x} {turner.at.y})" class="cursor-alias" data-handle="turn" onpointerdown={(e) => grab(e, 'turn')} onpointermove={drag} onpointerup={drop} onpointercancel={drop} onlostpointercapture={drop} role="presentation">
			<circle r="22" fill="transparent" />
			<circle r="7" fill="currentColor" />
		</g>
		{#each outline as c, i (i)}
			<g transform="translate({c.x} {c.y}) rotate({t.rotation})" class={i % 2 ? 'cursor-nesw-resize' : 'cursor-nwse-resize'} data-handle="corner-{i}" onpointerdown={(e) => grab(e, 'corner')} onpointermove={drag} onpointerup={drop} onpointercancel={drop} onlostpointercapture={drop} role="presentation">
				<rect x="-22" y="-22" width="44" height="44" fill="transparent" />
				<rect x="-7" y="-7" width="14" height="14" rx="3" fill="currentColor" />
			</g>
		{/each}
	{/if}
</svg>
