<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
For development only (no page links here): the timeline's viewer on its own (`cut/Viewer.svelte`), with a fixed
timeline of synthetic clips, to try its playing and its Transform tool without the timeline's page and to measure how
smoothly it plays. It wants five films in a video folder of the dev server, made with ffmpeg and named
`viewer-land-a.mp4`, `viewer-land-b.mp4`, `viewer-port.mp4`, `viewer-tone.mp4` and `viewer-turned.mp4` (each a few
seconds, with sound); `?pictures=<key>,<key>` adds pictures the server has by their keys. Nothing here is saved. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import type { EditParams } from '$lib/types';
	import { clip as loadClip, clips as listClips, clock, proxy as askProxy, type Clip, type ClipEdit, type Proxy } from '$lib/modules/video/video';
	import type { Timeline, Transform } from '$lib/modules/video/storyline';
	import Viewer from '$lib/modules/video/cut/Viewer.svelte';
	import TransformRow from '$lib/modules/video/cut/TransformRow.svelte';
	import { layers, totalSeconds, type Sel } from '$lib/modules/video/cut/compose';
	import type { Player } from '$lib/modules/video/cut/player.svelte';

	const NAMES = ['viewer-land-a.mp4', 'viewer-land-b.mp4', 'viewer-port.mp4', 'viewer-tone.mp4', 'viewer-turned.mp4'];

	let timeline = $state<Timeline | null>(null);
	let clips = $state<Record<string, Clip>>({});
	let edits = $state<Record<string, { edit: ClipEdit; grade: EditParams | null }>>({});
	let previews = $state<Record<string, Proxy>>({});
	let problem = $state('');
	let at = $state(0);
	let playing = $state(false);
	let transforming = $state<Sel | null>(null);
	let cropping = $state(false);
	let edge = $state<number | null>(null);
	let player: Player | undefined;
	const timers: ReturnType<typeof setTimeout>[] = [];
	onDestroy(() => timers.forEach(clearTimeout));

	async function watch(key: string) {
		let p: Proxy;
		try {
			p = await askProxy(key);
		} catch (e) {
			p = { state: 'failed', error: e instanceof Error ? e.message : String(e) };
		}
		previews = { ...previews, [key]: p };
		if (p.state === 'queued' || p.state === 'making') timers.push(setTimeout(() => watch(key), 1000));
	}

	onMount(async () => {
		try {
			const found = (await listClips({}, 'viewer-', 0, 60)).clips;
			const by = Object.fromEntries(NAMES.map((n) => [n, found.find((c) => c.name === n)]));
			const lacking = NAMES.filter((n) => !by[n]);
			if (lacking.length) {
				problem = `This server has no ${lacking.join(', ')}: make them in one of its video folders, and open or scan it on the Videos page.`;
				return;
			}
			for (const c of Object.values(by) as Clip[]) {
				const r = await loadClip(c.key);
				clips[c.key] = r.clip;
				edits[c.key] = { edit: r.edit, grade: r.grade };
				watch(c.key);
			}
			const k = (n: string) => by[n]!.key;
			const pictures = (new URLSearchParams(location.search).get('pictures') ?? '').split(',').filter(Boolean);
			const frames: Record<string, [number, number]> = { upright: [1080, 1920], square: [1080, 1080] };
			const [width, height] = frames[new URLSearchParams(location.search).get('frame') ?? ''] ?? [1920, 1080];
			// A cut within one film (a to a), a cut to another, one at 2× with fades and its sound apart, an upright
			// clip fitted, one stored on its side; over them a small clip at half speed, a title, and the pictures.
			timeline = {
				id: 'dev',
				name: 'Viewer',
				width,
				height,
				fps_num: 30,
				fps_den: 1,
				updated: 0,
				fill: new URLSearchParams(location.search).has('fill'),
				items: [
					{ id: 'a1', key: k('viewer-land-a.mp4'), in_s: 0, out_s: 2 },
					{ id: 'a2', key: k('viewer-land-a.mp4'), in_s: 2, out_s: 4 },
					{ id: 'b', key: k('viewer-land-b.mp4'), in_s: 1, out_s: 4 },
					{ id: 'tone', key: k('viewer-tone.mp4'), in_s: 0, out_s: 6, speed: 2, fade_in: 0.5, fade_out: 1, sound_apart: true },
					{ id: 'port', key: k('viewer-port.mp4'), in_s: 0.5, out_s: 3.5, transform: { rotation: 8, scale: 0.9 } },
					{ id: 'turned', key: k('viewer-turned.mp4'), in_s: 0, out_s: 3 },
					...(pictures[0] ? [{ id: 'still', kind: 'picture' as const, key: pictures[0], in_s: 0, out_s: 2, fade_in: 0.5 }] : [])
				],
				audio: [{ id: 'apart', key: k('viewer-tone.mp4'), in_s: 0, out_s: 6, at_s: 7, speed: 2, fade_out: 1 }],
				overlays: [
					{ id: 'small', kind: 'video', key: k('viewer-port.mp4'), in_s: 1, out_s: 3, at_s: 1, lane: 0, speed: 0.5, opacity: 0.9, fade_in: 0.5, fade_out: 0.5, sound_apart: true, transform: { x: 0.3, y: -0.2, scale: 0.4 } },
					{ id: 'title', kind: 'title', key: 'title', in_s: 0, out_s: 4, at_s: 0.5, lane: 1, fade_in: 0.5, fade_out: 0.5, title: { text: 'A walk\nby the river', size: 0.08, box: true, bold: true }, transform: { y: 0.3 } },
					{ id: 'under', kind: 'video', key: k('viewer-land-b.mp4'), in_s: 0, out_s: 3, at_s: 10, lane: -1, sound_apart: true },
					...(pictures[1] ? [{ id: 'over', kind: 'picture' as const, key: pictures[1], in_s: 0, out_s: 3, at_s: 5, lane: 0, opacity: 0.85, transform: { x: -0.25, y: 0.2, scale: 0.45, rotation: -6 } }] : [])
				]
			};
		} catch (e) {
			problem = e instanceof Error ? e.message : String(e);
		}
	});

	const total = $derived(timeline ? totalSeconds(timeline) : 0);
	const targets = $derived(timeline ? layers(timeline) : []);

	function toggle() {
		if (!playing && at >= total - 0.05) at = 0;
		playing = !playing;
	}
	function transformed(s: Sel, t: Transform, done: boolean) {
		void done;
		if (!timeline) return;
		const kept = Object.keys(t).length ? t : undefined;
		if (s.kind === 'item') timeline.items[s.index].transform = kept;
		else if (s.kind === 'overlay' && timeline.overlays) timeline.overlays[s.index].transform = kept;
	}
	function opacity(s: Sel, value: number) {
		if (timeline?.overlays && s.kind === 'overlay') timeline.overlays[s.index].opacity = value;
	}
	function choose(id: string) {
		const l = targets.find((x) => x.id === id);
		transforming = l ? l.sel : null;
		cropping = false;
		if (!l) return;
		// The playhead into it, paused, as the phone's tool brings it.
		playing = false;
		if (at < l.start || at >= l.end - 0.01) at = l.start + Math.min(0.04, (l.end - l.start) / 2);
	}
	function keys(e: KeyboardEvent) {
		if ((e.target as HTMLElement | null)?.closest('input, select, textarea')) return;
		if (e.key === ' ') {
			e.preventDefault();
			toggle();
		}
	}

	// What a test reads: the page's state, and the player's measurements.
	$effect(() => {
		(window as unknown as Record<string, unknown>).__viewer = {
			get at() {
				return at;
			},
			get playing() {
				return playing;
			},
			get total() {
				return total;
			},
			get timeline() {
				return $state.snapshot(timeline);
			},
			get ready() {
				return !!timeline && Object.keys(clips).every((k) => previews[k]?.state === 'ready');
			},
			seek: (t: number) => (at = t),
			play: () => !playing && toggle(),
			pause: () => (playing = false),
			edge: (t: number | null) => (edge = t),
			measure: () => player?.measure(),
			measured: () => player?.measured
		};
	});
</script>

<svelte:head><title>Viewer (development) · Tonalité</title></svelte:head>
<svelte:window onkeydown={keys} />

<main class="flex h-dvh min-h-0 flex-col gap-2 bg-ground p-3">
	{#if problem}
		<p class="text-sm text-danger" role="alert">{problem}</p>
	{:else if !timeline}
		<p class="text-sm text-fg-2">Reading the clips…</p>
	{:else}
		<div class="min-h-0 flex-1">
			<Viewer {timeline} {at} {playing} {clips} {edits} {previews} {transforming} {cropping} {edge} ontime={(t) => (at = t)} onended={() => (playing = false)} ontoggle={toggle} ontransform={transformed} onplayer={(p) => (player = p)} />
		</div>
		<div class="flex items-center gap-2">
			<Button onclick={toggle}>{playing ? 'Pause' : 'Play'}</Button>
			<span class="text-sm text-fg-2 tabular-nums" data-dev="time">{clock(at)} / {clock(total)}</span>
			<input type="range" class="h-8 min-w-0 flex-1 accent-pick" min="0" max={total} step="0.001" value={at} aria-label="Playhead" oninput={(e) => { playing = false; at = +e.currentTarget.value; }} />
		</div>
		<div class="flex min-w-0 flex-wrap items-center gap-2">
			<label class="flex shrink-0 items-center gap-2 text-sm text-fg-2">
				Transform
				<select class="min-h-control rounded-control border border-line bg-raised px-2 text-sm text-fg" aria-label="Transform" onchange={(e) => choose(e.currentTarget.value)}>
					<option value="">Off</option>
					{#each targets as l (l.id)}<option value={l.id}>{l.id}</option>{/each}
				</select>
			</label>
			<IconButton icon="clean" label="Fill" show pressed={!!timeline.fill} onclick={() => timeline && (timeline.fill = !timeline.fill)} />
			{#if transforming}
				<div class="min-w-0 flex-1 basis-64">
					<TransformRow {timeline} selection={transforming} {cropping} oncrop={(on) => (cropping = on)} ontransform={transformed} onopacity={opacity} />
				</div>
			{/if}
		</div>
	{/if}
</main>
