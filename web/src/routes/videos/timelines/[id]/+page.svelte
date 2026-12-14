<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A timeline (module `video-editor`, docs/VIDEO.md, "The pages"): the phone's timeline (`VideoEditor.swift`) in the web's
kit. The viewer plays the storyline from each clip's preview, the selected item from its in to its out and on to the
next; the storyline lists the items, each its clip with the clip's own edit (its grade, sound and angle, made on the
clip's page), cut by the item. Set in, Set out and Split at the playhead; Earlier, Later, Remove; Add a clip; the frame
and the rate; Export with its progress, then the film to play or download. Every change is kept as it is made. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import Button from '$lib/ui/kit/Button.svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import CodecChoice from '$lib/modules/video/CodecChoice.svelte';
	import type { EditParams } from '$lib/types';
	import { clip as loadClip, clips as loadClips, clock, follow, posterUrl, proxy as askProxy, turnsOf, type Clip, type ClipEdit, type Codec, type Proxy, type RenderEvent } from '$lib/modules/video/video';
	import * as tl from '$lib/modules/video/timeline';
	import type { Timeline } from '$lib/modules/video/timeline';

	const id = $derived(page.params.id ?? '');

	let timeline = $state<Timeline | null>(null);
	let clips = $state<Record<string, Clip>>({});
	/** Each clip's own edit and grade (the still's, where the grade is made on one), by key. */
	let edits = $state<Record<string, { edit: ClipEdit; grade: EditParams | null }>>({});
	let previews = $state<Record<string, Proxy>>({});
	let error = $state('');
	let sel = $state(0);
	/** The playhead, in seconds of the selected item's clip. */
	let time = $state(0);

	const item = $derived(timeline?.items[sel] ?? null);
	const clip = $derived(item ? clips[item.key] : null);
	const own = $derived(item ? edits[item.key] : null);
	const starts = $derived(timeline ? tl.starts(timeline) : []);
	/** The playhead on the storyline. */
	const at = $derived(item ? (starts[sel] ?? 0) + Math.max(0, time - item.in_s) : 0);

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
			timeline = r.timeline;
			clips = r.clips;
			time = r.timeline.items[0]?.in_s ?? 0;
			await Promise.all([...new Set(r.timeline.items.map((i) => i.key))].map(know));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	});
	onDestroy(() => {
		timers.forEach(clearTimeout);
		clearTimeout(saveTimer);
		stopFollowing?.();
	});

	// ---------- keeping the timeline: each change, a moment after the last
	let saveTimer: ReturnType<typeof setTimeout> | undefined;
	let saving = $state(false);
	function change(next: Timeline | null) {
		if (!next) return;
		timeline = next;
		clearTimeout(saveTimer);
		saveTimer = setTimeout(save, 400);
	}
	async function save() {
		if (!timeline) return;
		const sent = $state.snapshot(timeline) as Timeline;
		saving = true;
		try {
			const back = await tl.save(sent);
			if (JSON.stringify($state.snapshot(timeline)) === JSON.stringify(sent)) timeline = back;
			error = '';
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		saving = false;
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
	const ready = $derived(!!item && previews[item.key]?.state === 'ready');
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
	$effect(() => {
		if (!video || !own) return;
		video.volume = Math.min(1, 10 ** (own.edit.volumeDb / 20));
		video.muted = own.edit.muted;
	});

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
	function removeItem() {
		if (!timeline) return;
		change(tl.removeAt(timeline, sel));
		select(Math.max(0, Math.min(sel, timeline.items.length - 1)));
	}

	// ---------- adding a clip
	let adding = $state(false);
	let library = $state<Clip[] | null>(null);
	/** The server was still looking through its folders: the library is what it had found, asked again next time. */
	let partial = $state(false);
	async function openAdd() {
		adding = true;
		try {
			if (!library || partial) {
				const r = await loadClips();
				library = r.clips;
				partial = !!r.scanning;
			}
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

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<header class="flex items-center gap-2">
		<a href="/videos" class="inline-flex min-h-control items-center text-sm text-fg-2">← Videos</a>
		<span class="ml-auto truncate text-sm text-fg-2">{saving ? 'Saving' : ''}</span>
	</header>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if timeline}
		<input class="mt-2 min-h-control w-full rounded-control border border-line bg-raised px-3 text-base text-fg" aria-label="Name" value={timeline.name} onchange={(e) => timeline && change({ ...timeline, name: e.currentTarget.value })} />

		<!-- The viewer: the timeline's frame, the selected item's clip fitted in it, turned as the clip is. -->
		<div class="relative mx-auto mt-3 overflow-hidden rounded-card bg-black" style="aspect-ratio: {frameAspect}; width: min(100%, calc(55dvh * {frameAspect}))">
			{#if item && clip}
				<div class="absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2" style="aspect-ratio: {clipAspect}; {clipAspect > frameAspect ? 'width: 100%' : 'height: 100%'}">
					{#if ready}
						<!-- A film of one's own has no captions to give. -->
						<!-- svelte-ignore a11y_media_has_caption -->
						<video
							bind:this={video}
							src="/api/video/clips/{item.key}/proxy.mp4"
							class="absolute top-1/2 left-1/2"
							style="width: {odd ? 100 / clipAspect : 100}%; height: {odd ? 100 * clipAspect : 100}%; transform: translate(-50%, -50%) rotate({turns * 90}deg)"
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
		</div>

		<div class="mt-3 flex items-center gap-2">
			<Button disabled={!ready} onclick={play}>{playing ? 'Pause' : 'Play'}</Button>
			<span class="text-sm text-fg-2 tabular-nums">{clock(at)} / {clock(tl.duration(timeline))}</span>
			<span class="ml-auto text-xs text-muted tabular-nums">{timeline.width} × {timeline.height} · {tl.fps(timeline)} fps</span>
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

		<section class="mt-6">
			<div class="flex items-center gap-2">
				<h2 class="text-sm font-medium">Storyline</h2>
				<span class="text-xs text-muted tabular-nums">{timeline.items.length} {timeline.items.length === 1 ? 'clip' : 'clips'}</span>
				<Button class="ml-auto" variant="primary" onclick={openAdd}>Add a clip</Button>
			</div>
			<ol class="mt-3 space-y-2">
				{#each timeline.items as it, i (i)}
					{@const c = clips[it.key]}
					{@const e = edits[it.key]}
					<li>
						<button type="button" class="flex w-full items-center gap-3 rounded-card p-2 text-left {i === sel ? 'bg-raised ring-1 ring-pick' : 'bg-panel hover:bg-raised'}" aria-current={i === sel} onclick={() => select(i)}>
							{#if e}
								<img src={posterUrl(it.key, e.edit, (it.grade ?? (e.edit.still ? e.grade : e.edit.grade) ?? null) as EditParams | null, it.in_s, 240)} alt="" class="aspect-video w-24 shrink-0 rounded-photo bg-raised object-cover" loading="lazy" />
							{:else}
								<span class="aspect-video w-24 shrink-0 rounded-photo bg-raised"></span>
							{/if}
							<span class="min-w-0 flex-1">
								<span class="block truncate text-sm">{c?.name ?? 'A clip no longer in the folders'}</span>
								<span class="block text-xs text-muted tabular-nums">{clock(starts[i] ?? 0)} · {clock(it.in_s)}–{clock(it.out_s)} · {tl.length(it).toFixed(1)} s</span>
							</span>
						</button>
					</li>
				{/each}
			</ol>
		</section>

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
			<p class="mt-2 text-xs text-muted">Each clip is fitted into the frame with black around it, and its frames conformed to the rate by their times.</p>
		</section>

		<section class="mt-6 rounded-card bg-panel p-4">
			<h2 class="text-base">Export</h2>
			<p class="mt-1 text-sm text-fg-2">An HDR movie (HLG, {codec === 'hevc' ? 'HEVC' : 'AV1'} 10-bit, with its sound), {timeline.width} × {timeline.height} at {tl.fps(timeline)} fps, {clock(tl.duration(timeline))} long.</p>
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
	{:else if !error}
		<p class="mt-4 text-sm text-fg-2">Opening the timeline…</p>
	{/if}

	{#if adding}
		<Sheet title="Add a clip" wide onclose={() => (adding = false)}>
			{#if !library}
				<p class="text-sm text-fg-2">Looking through the folders…</p>
			{:else if !library.length}
				<p class="text-sm text-fg-2">No films in the folders yet.</p>
			{:else}
				{#if partial}
					<p class="mb-3 text-xs text-muted">Still looking through the folders: these are the clips found so far.</p>
				{/if}
				<ul class="grid grid-cols-2 gap-3 sm:grid-cols-3">
					{#each library as c (c.key)}
						<li>
							<button type="button" class="block w-full overflow-hidden rounded-card bg-panel text-left hover:bg-raised" onclick={() => addClip(c)}>
								<img src="/api/video/clips/{c.key}/poster?longEdge=480" alt="" class="aspect-video w-full rounded-photo bg-raised object-cover" loading="lazy" />
								<span class="block truncate px-2 pt-2 text-sm">{c.name}</span>
								<span class="block px-2 pb-2 text-xs text-muted tabular-nums">{clock(c.duration)}</span>
							</button>
						</li>
					{/each}
				</ul>
			{/if}
		</Sheet>
	{/if}
</main>
