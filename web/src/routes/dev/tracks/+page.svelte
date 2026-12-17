<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A trial page for the timeline's tracks alone (`$lib/modules/video/cut/Tracks.svelte`), not part of the editor: a fixed
timeline with a lane over the storyline, one under it and sounds apart, three waiting pieces to drag onto it, and each
event the tracks send written out. It uses the server's clips where it knows some (their posters and sound), and drawn
stand-ins otherwise. Its edits are kept nowhere. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Tracks from '$lib/modules/video/cut/Tracks.svelte';
	import * as tl from '$lib/modules/video/storyline';
	import { soundLength, type Piece, type Place, type Sel } from '$lib/modules/video/cut/tracks/layout';
	import { give } from '$lib/modules/video/cut/tracks/waves';

	type Known = { duration: number; name: string; edited: boolean };
	const HUES: Record<string, number> = { a: 210, b: 30, c: 130, d: 280, p: 60, q: 330 };
	let clips = $state<Record<string, Known>>({
		a: { duration: 6, name: 'wide-sweep', edited: false },
		b: { duration: 5, name: 'tall-tone', edited: true },
		c: { duration: 8, name: 'bars-beeps', edited: false },
		d: { duration: 4, name: 'silent', edited: false },
		p: { duration: 4, name: 'IMG_3129', edited: false },
		q: { duration: 4, name: 'IMG_3058', edited: false }
	});
	/** The stand-ins' keys as the server's, once it has clips. */
	let real = $state<Record<string, string>>({});
	const fixed = (): tl.Timeline => ({
		id: 'trial',
		name: 'Trial',
		width: 1920,
		height: 1080,
		fps_num: 30,
		fps_den: 1,
		updated: 0,
		items: [
			{ id: 'i1', key: 'a', in_s: 0.5, out_s: 5.5 },
			{ id: 'i2', key: 'b', in_s: 0, out_s: 4, speed: 2 },
			{ id: 'i3', key: 'c', in_s: 1, out_s: 7, sound_apart: true },
			{ id: 'i4', kind: 'picture', key: 'p', in_s: 0, out_s: 3 },
			{ id: 'i5', key: 'd', in_s: 0, out_s: 4 }
		],
		overlays: [
			{ id: 'o1', kind: 'picture', key: 'q', in_s: 0, out_s: 4, at_s: 2, lane: 0 },
			{ id: 'o2', kind: 'title', key: 'title', title: { text: 'A title\nits second line' }, in_s: 0, out_s: 3, at_s: 8, lane: 0 },
			{ id: 'o3', kind: 'video', key: 'b', in_s: 1, out_s: 4, at_s: 5, lane: 1 },
			{ id: 'o4', kind: 'video', key: 'd', in_s: 0, out_s: 3, at_s: 10, lane: -1 }
		],
		audio: [
			{ id: 's1', key: 'c', in_s: 1, out_s: 7, at_s: 7 },
			{ id: 's2', key: 'a', in_s: 0, out_s: 4, at_s: 14 }
		]
	});
	let timeline = $state<tl.Timeline>(fixed());
	let at = $state(0);
	let playing = $state(false);
	let selection = $state<Sel | null>(null);
	let chosen = $state<Sel[]>([]);
	let edge = $state<number | null>(null);
	let log = $state<string[]>([]);
	const said = (line: string) => (log = [line, ...log].slice(0, 12));
	const round = (v: number) => Math.round(v * 1000) / 1000;

	/** A stand-in picture for a clip at `t`: its colour, and the second. */
	function standIn(key: string, t: number): string {
		const hue = HUES[key] ?? 0;
		const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90"><rect width="160" height="90" fill="hsl(${hue} 45% ${30 + ((t * 7) % 20)}%)"/><circle cx="${20 + ((t * 23) % 120)}" cy="52" r="16" fill="hsl(${hue} 60% 70%)"/><text x="6" y="84" font-size="16" fill="white" font-family="sans-serif">${round(t)} s</text></svg>`;
		return `data:image/svg+xml,${encodeURIComponent(svg)}`;
	}
	const thumb = (key: string, t: number, width: number) => (real[key] ? `/api/video/clips/${real[key]}/poster?v=trial&at=${t}&longEdge=${width}` : standIn(key, t));

	// Stand-in sounds, before the tracks ask the server for them: a swell, a steady tone, beeps.
	const made = (seconds: number, f: (t: number) => number) => ({ rate: 50, peaks: Float32Array.from({ length: seconds * 50 }, (_, i) => Math.abs(f(i / 50))) });
	give('a', made(6, (t) => 0.7 * Math.sin(Math.PI * 0.5 * t) * (0.6 + 0.4 * Math.sin(40 * t))));
	give('b', made(5, () => 0.5));
	give('c', made(8, (t) => (Math.floor(t * 2) % 2 ? 0.8 : 0.02)));
	give('d', { rate: 50, peaks: new Float32Array(0) });

	onMount(() => {
		// The server's own clips in their place, where it knows some by these names.
		fetch('/api/video/clips')
			.then((r) => (r.ok ? r.json() : { clips: [] }))
			.then(async (body: { clips: { clip?: { key: string; name: string; duration: number }; key?: string; name?: string; duration?: number }[] }) => {
				const found: Record<string, string> = {};
				for (const row of body.clips ?? []) {
					const c = row.clip ?? (row as { key: string; name: string; duration: number });
					const own = Object.keys(clips).find((k) => c.name?.startsWith(clips[k].name));
					if (!own) continue;
					found[own] = c.key;
					const r = await fetch(`/api/video/clips/${c.key}/peaks`);
					if (r.ok) {
						const bytes = new Uint8Array(await r.arrayBuffer());
						give(own, { rate: Number(r.headers.get('x-peaks-rate')) || 50, peaks: Float32Array.from(bytes, (b) => b / 255) });
					}
				}
				real = found;
			})
			.catch(() => {});
	});

	// A clock, to see the timeline move as it plays.
	$effect(() => {
		if (!playing) return;
		let last = performance.now();
		let frame = requestAnimationFrame(function tick(now) {
			at = Math.min(tl.duration(timeline), at + (now - last) / 1000);
			last = now;
			if (at >= tl.duration(timeline)) playing = false;
			else frame = requestAnimationFrame(tick);
		});
		return () => cancelAnimationFrame(frame);
	});

	// ---------- the trial's own model: enough to see each event's effect

	const f = () => tl.frame(timeline);
	function ontrim(s: Sel, side: 'start' | 'end', value: number, done: boolean) {
		if (done) said(`trim ${s.kind} ${s.index} ${side} ${round(value)} done`);
		if (s.kind === 'item') {
			const it = timeline.items[s.index];
			timeline = tl.trim(timeline, s.index, side === 'start' ? { in_s: value } : { out_s: value }, it.kind === 'picture' ? 3600 : (clips[it.key]?.duration ?? it.out_s));
		} else if (s.kind === 'sound') {
			const audio = [...(timeline.audio ?? [])];
			const a = { ...audio[s.index] };
			if (side === 'start') {
				const to = Math.min(Math.max(value, a.at_s - a.in_s), a.at_s + soundLength(a) - f());
				a.in_s += to - a.at_s;
				a.at_s = to;
			} else a.out_s = Math.min(Math.max(a.in_s + (value - a.at_s), a.in_s + f()), clips[a.key]?.duration ?? a.out_s);
			audio[s.index] = a;
			timeline = { ...timeline, audio };
		} else {
			const overlays = [...(timeline.overlays ?? [])];
			const o = { ...overlays[s.index] };
			const video = (o.kind ?? 'video') === 'video';
			const [start, len] = [o.at_s ?? 0, tl.overlayLength(o)];
			if (side === 'start') {
				const to = Math.min(Math.max(value, video ? start - (o.in_s ?? 0) : 0, 0), start + len - f());
				if (video) o.in_s = (o.in_s ?? 0) + (to - start);
				else o.out_s = len - (to - start);
				o.at_s = to;
			} else o.out_s = Math.min(Math.max((o.in_s ?? 0) + (value - start), (o.in_s ?? 0) + f()), video ? (clips[o.key]?.duration ?? o.out_s) : 3600);
			overlays[s.index] = o;
			timeline = { ...timeline, overlays };
		}
	}
	function onmove(s: Sel, to: Place, done: boolean, by?: { seconds: number; lanes: number }) {
		said(`move ${s.kind} ${s.index} to ${JSON.stringify(to, (_, v) => (typeof v === 'number' ? round(v) : v))}${by ? ` by ${round(by.seconds)} s, ${by.lanes} lanes` : ''}${done ? ' done' : ''}`);
		if (by) {
			const moved = (k: Sel['kind'], i: number) => chosen.some((c) => c.kind === k && c.index === i);
			timeline = {
				...timeline,
				overlays: timeline.overlays?.map((o, i) => (moved('overlay', i) ? { ...o, at_s: Math.max(0, (o.at_s ?? 0) + by.seconds), lane: (o.lane ?? 0) + by.lanes } : o)),
				audio: timeline.audio?.map((a, i) => (moved('sound', i) ? { ...a, at_s: Math.max(0, a.at_s + by.seconds) } : a))
			};
			return;
		}
		if (s.kind === 'item' && 'storyline' in to) timeline = tl.move(timeline, s.index, to.storyline);
		else if (s.kind === 'item' && 'lane' in to) {
			const it = timeline.items[s.index];
			timeline = { ...tl.removeAt(timeline, s.index), overlays: [...(timeline.overlays ?? []), { id: it.id, kind: it.kind ?? 'video', key: it.key, in_s: it.in_s, out_s: it.out_s, speed: it.speed, sound_apart: it.sound_apart, at_s: to.at_s, lane: to.lane }] };
			selection = { kind: 'overlay', index: timeline.overlays!.length - 1 };
		} else if (s.kind === 'sound' && 'lane' in to) timeline = { ...timeline, audio: timeline.audio?.map((a, i) => (i === s.index ? { ...a, at_s: to.at_s } : a)) };
		else if (s.kind === 'overlay' && 'lane' in to) timeline = { ...timeline, overlays: timeline.overlays?.map((o, i) => (i === s.index ? { ...o, at_s: to.at_s, lane: to.lane } : o)) };
		else if (s.kind === 'overlay' && 'storyline' in to) {
			const o = timeline.overlays![s.index];
			if (o.kind === 'title') return;
			const items = [...timeline.items];
			items.splice(to.storyline, 0, { id: o.id, ...(o.kind === 'picture' ? { kind: 'picture' as const } : {}), key: o.key, in_s: o.in_s ?? 0, out_s: o.out_s, speed: o.speed, sound_apart: o.sound_apart });
			timeline = { ...timeline, items, overlays: timeline.overlays!.filter((_, i) => i !== s.index) };
			selection = { kind: 'item', index: to.storyline };
		}
	}
	function ondrop(piece: Piece, to: Place) {
		said(`drop ${piece.name} at ${JSON.stringify(to, (_, v) => (typeof v === 'number' ? round(v) : v))}`);
		waiting = waiting.filter((w) => w.id !== piece.id);
		if ('storyline' in to) {
			const items = [...timeline.items];
			items.splice(to.storyline, 0, { id: piece.id, ...(piece.kind === 'picture' ? { kind: 'picture' as const } : {}), key: piece.key, in_s: 0, out_s: piece.seconds });
			timeline = { ...timeline, items };
			selection = { kind: 'item', index: to.storyline };
		} else {
			timeline = { ...timeline, overlays: [...(timeline.overlays ?? []), { id: piece.id, kind: piece.kind, key: piece.key, in_s: 0, out_s: piece.seconds, at_s: to.at_s, lane: to.lane, ...(piece.kind === 'title' ? { title: { text: piece.name } } : {}) }] };
			selection = { kind: 'overlay', index: timeline.overlays!.length - 1 };
		}
	}
	function onselect(s: Sel | null, add: boolean) {
		said(`select ${s ? `${s.kind} ${s.index}` : 'nothing'}${add ? ' with the others' : ''}`);
		if (add && s) {
			const all = [...chosen, ...(selection ? [selection] : [])];
			const has = all.some((c) => c.kind === s.kind && c.index === s.index);
			chosen = has ? all.filter((c) => !(c.kind === s.kind && c.index === s.index)) : [...all, s];
			selection = null;
		} else {
			selection = s;
			chosen = [];
		}
	}
	function onremove() {
		const gone = [...chosen, ...(selection ? [selection] : [])];
		said(`remove ${gone.length}`);
		const keep = (k: Sel['kind']) => (_: unknown, i: number) => !gone.some((g) => g.kind === k && g.index === i);
		timeline = { ...timeline, items: timeline.items.filter(keep('item')), overlays: timeline.overlays?.filter(keep('overlay')), audio: timeline.audio?.filter(keep('sound')) };
		selection = null;
		chosen = [];
	}

	// ---------- the waiting pieces

	let waiting = $state<Piece[]>([
		{ id: 'w1', kind: 'video', key: 'a', seconds: 6, name: 'wide-sweep' },
		{ id: 'w2', kind: 'picture', key: 'p', seconds: 4, name: 'IMG_3129' },
		{ id: 'w3', kind: 'title', key: 'title', seconds: 4, name: 'Title' }
	]);
	let carrying = $state<{ piece: Piece; x: number; y: number } | null>(null);
	function carry(e: PointerEvent, piece: Piece) {
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		carrying = { piece, x: e.clientX, y: e.clientY };
	}
</script>

<svelte:head><title>Tracks (trial)</title></svelte:head>

<div class="flex h-dvh flex-col gap-2 overflow-hidden bg-ground p-2 text-fg">
	<div class="flex min-h-0 flex-1 flex-col gap-2 overflow-hidden rounded-card bg-panel p-3">
		<p class="text-sm text-fg-2">The tracks alone, on a fixed timeline. Nothing here is saved.</p>
		<p class="text-sm tabular-nums" data-testid="trial.time">{at.toFixed(3)} s of {tl.duration(timeline).toFixed(3)} s{edge !== null ? ` · showing ${edge.toFixed(3)} s` : ''}{playing ? ' · playing' : ''}</p>
		<pre class="min-h-0 flex-1 overflow-hidden text-xs text-muted" data-testid="trial.log">{log.join('\n')}</pre>
	</div>
	<div class="flex flex-wrap items-center gap-2">
		<button class="min-h-control rounded-control border border-line bg-raised px-3 text-sm" onclick={() => (playing = !playing)}>{playing ? 'Pause' : 'Play'}</button>
		<button
			class="min-h-control rounded-control border border-line bg-raised px-3 text-sm"
			onclick={() => {
				timeline = fixed();
				selection = null;
				chosen = [];
			}}>Start again</button
		>
		{#each waiting as piece (piece.id)}
			<button
				class="min-h-control touch-none rounded-control border border-line bg-raised px-3 text-sm"
				data-testid="trial.piece.{piece.id}"
				onpointerdown={(e) => carry(e, piece)}
				onpointermove={(e) => {
					if (carrying?.piece.id === piece.id) carrying = { piece, x: e.clientX, y: e.clientY };
				}}
				onpointerup={() => (carrying = null)}
				onpointercancel={() => (carrying = null)}>{piece.name}</button
			>
		{/each}
	</div>
	<div class="rows shrink-0">
	<Tracks
		{timeline}
		{at}
		{playing}
		{selection}
		{chosen}
		{clips}
		{thumb}
		{carrying}
		onscrub={(t) => (at = t)}
		{onselect}
		onchoose={(all) => {
			said(`choose ${all.map((s) => `${s.kind} ${s.index}`).join(', ') || 'nothing'}`);
			chosen = all;
		}}
		{ontrim}
		onedge={(t) => (edge = t)}
		{onmove}
		{ondrop}
		{onremove}
		onescape={() => onselect(null, false)}
		ontoggle={() => (playing = !playing)}
	/>
	</div>
</div>
{#if carrying}
	<div class="pointer-events-none fixed z-50 rounded-control border border-pick bg-pick-ground px-3 py-1 text-sm" style="left: {carrying.x + 8}px; top: {carrying.y + 8}px">{carrying.piece.name}</div>
{/if}

<style>
	/* The rows in view: two and a part of a third on a phone, as the phone's; more where the screen has the room. */
	.rows {
		height: 166.6px;
	}
	@media (min-width: 768px) and (min-height: 700px) {
		.rows {
			height: 228.6px;
		}
	}
	@media (min-width: 1024px) and (min-height: 800px) {
		.rows {
			height: 290.6px;
		}
	}
	@media (min-width: 1024px) and (min-height: 1000px) {
		.rows {
			height: 352.6px;
		}
	}
</style>
