<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Videos (module `video`): the phone's takes, developed here (with module `devices`), the timelines (with module
`video-editor`) and New timeline, and the films of the server's footage folders and the phone's videos folder, the
latest first, each opening its page. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import CodecChoice from '$lib/modules/video/CodecChoice.svelte';
	import { goto } from '$app/navigation';
	import { HttpError } from '$lib/api';
	import * as timelines from '$lib/modules/video/timeline';
	import { clips as load, clock, colourLabel, develop, developedFile, follow, takes as loadTakes, type Clip, type Codec, type DevelopSize, type RenderEvent, type Scanning, type Take } from '$lib/modules/video/video';

	let clips = $state<Clip[] | null>(null);
	let folders = $state(0);
	/** The server's look through its folders, while it runs; the clips are those found so far. */
	let scanning = $state<Scanning | null>(null);
	let again: ReturnType<typeof setTimeout> | undefined;
	let error = $state('');
	/** Posters that have arrived: until then a shimmer stands in. */
	let shown = $state<Record<string, boolean>>({});
	/** The phone's takes; `null` without a videos folder. */
	let takes = $state<Take[] | null>(null);
	/** Each take's develop under way here, by its path, and where it stands. */
	let developing = $state<Record<string, { size: DevelopSize; event: RenderEvent | null }>>({});
	/** What a take's film is encoded as. */
	let codec = $state<Codec>('av1');
	const stops: (() => void)[] = [];
	/** The person's timelines; `null` without module `video-editor`. */
	let lines = $state<timelines.Summary[] | null>(null);

	async function loadLines(): Promise<timelines.Summary[] | null> {
		try {
			return await timelines.list();
		} catch (e) {
			if (e instanceof HttpError && e.status === 404) return null;
			throw e;
		}
	}
	async function newTimeline() {
		error = '';
		try {
			const t = await timelines.create('');
			await goto(`/videos/timelines/${t.id}`);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	async function refresh() {
		try {
			[{ clips, folders, scanning }, takes, lines] = await Promise.all([load(), loadTakes(), loadLines()]);
			if (scanning) look();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	/** The clips again in a moment, while the server is still looking through its folders. */
	function look() {
		clearTimeout(again);
		again = setTimeout(async () => {
			try {
				({ clips, folders, scanning } = await load());
				if (scanning) look();
			} catch (e) {
				error = e instanceof Error ? e.message : String(e);
			}
		}, 2000);
	}
	onMount(refresh);
	onDestroy(() => {
		clearTimeout(again);
		stops.forEach((s) => s());
	});

	async function developTake(t: Take, size: DevelopSize) {
		error = '';
		const force = t.films.some((f) => f.file === developedFile(size, codec));
		try {
			const started = await develop(t.path, size, force, codec);
			developing = { ...developing, [t.path]: { size, event: null } };
			stops.push(
				follow(started.jobId, (event) => {
					developing = { ...developing, [t.path]: { size, event } };
					if (event.kind === 'done') refresh();
				})
			);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	const day = (c: Clip) => (c.created ? new Date(c.created).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : '');
	/** A take's name: its last two folders (the day's, then the take's). */
	const takeName = (t: Take) => t.path.split('/').slice(-2).join(' · ');
	const busy = (t: Take) => t.developing || (!!developing[t.path] && (!developing[t.path].event || developing[t.path].event?.kind === 'progress'));
	const mb = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${(b / 1e6).toFixed(0)} MB`);
</script>

<svelte:head><title>Videos · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-3 text-xl">Videos</h1>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if takes?.length}
		<h2 class="mt-6 mb-1 text-sm font-medium text-fg-2">Takes from the phone</h2>
		<p class="mb-3 text-xs text-muted">Each take's mosaic, developed here into an HDR film (HLG, {codec === 'hevc' ? 'HEVC' : 'AV1'} 10-bit) beside it, to grade and render as any clip.</p>
		<div class="-mt-1 mb-4"><CodecChoice bind:value={codec} /></div>
		<ul class="space-y-3">
			{#each takes as t (t.path)}
				{@const d = developing[t.path]}
				<li class="rounded-card bg-panel p-4">
					<div class="flex flex-wrap items-baseline justify-between gap-x-3">
						<span class="truncate text-sm">{takeName(t)}</span>
						<span class="text-xs text-muted tabular-nums">{t.sensor[0]} × {t.sensor[1]} · {t.fps} fps · {mb(t.movieBytes)}</span>
					</div>
					{#if t.films.length}
						<div class="mt-2 flex flex-wrap gap-2">
							{#each t.films as f (f.file)}
								{#if f.key}
									<a href="/videos/{f.key}" class="inline-flex min-h-control items-center rounded-control border border-line bg-raised px-3 text-sm text-fg hover:bg-panel">{f.file}</a>
								{:else}
									<span class="inline-flex min-h-control items-center px-1 text-sm text-fg-2">{f.file}</span>
								{/if}
							{/each}
						</div>
					{/if}
					<div class="mt-3 flex flex-wrap gap-2">
						{#each ['full', 'half'] as const as size (size)}
							{@const again = t.films.some((f) => f.file === developedFile(size, codec))}
							<Button variant={size === 'full' && !again ? 'primary' : 'secondary'} disabled={busy(t)} onclick={() => developTake(t, size)}>
								{again ? 'Develop again' : 'Develop'}{size === 'half' ? ' at half size' : ''}
							</Button>
						{/each}
					</div>
					{#if busy(t)}
						{@const overall = d?.event?.kind === 'progress' ? d.event.overall : 0}
						<div class="mt-3 h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(overall * 100)}>
							<div class="h-full bg-pick" style="width: {overall * 100}%"></div>
						</div>
						<p class="mt-1 text-xs text-muted tabular-nums">{d ? `Developing${d.size === 'half' ? ' at half size' : ''} · ${Math.round(overall * 100)} %` : 'Developing…'}</p>
					{:else if d?.event?.kind === 'failed'}
						<p class="mt-3 text-sm text-danger" role="alert">{d.event.message}</p>
					{:else if d?.event?.kind === 'done'}
						<p class="mt-3 text-xs text-muted tabular-nums">{d.event.file} · {d.event.width} × {d.event.height} · {mb(d.event.bytes)}</p>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if lines}
		<div class="mt-6 mb-3 flex items-center gap-2">
			<h2 class="text-sm font-medium text-fg-2">Timelines</h2>
			<Button class="ml-auto" variant="primary" onclick={newTimeline}>New timeline</Button>
		</div>
		{#if lines.length}
			<ul class="grid grid-cols-2 gap-3 sm:grid-cols-3">
				{#each lines as t (t.id)}
					<li>
						<a href="/videos/timelines/{t.id}" class="block overflow-hidden rounded-card bg-panel hover:bg-raised">
							{#if t.first}
								<img src="/api/video/clips/{t.first}/poster?longEdge=480" alt="" class="aspect-video w-full rounded-photo bg-raised object-cover" loading="lazy" />
							{:else}
								<span class="block aspect-video w-full rounded-photo bg-raised"></span>
							{/if}
							<span class="block truncate px-2 pt-2 text-sm">{t.name}</span>
							<span class="block truncate px-2 pb-2 text-xs text-muted tabular-nums">{clock(t.duration)} · {t.items} {t.items === 1 ? 'clip' : 'clips'} · {t.height > t.width ? 'upright' : t.width >= 3840 ? '4K' : 'HD'}</span>
						</a>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="text-sm text-fg-2">No timelines yet: one cuts clips together, each with its own grade, sound and angle, into one movie.</p>
		{/if}
	{/if}

	{#if !clips && !error}
		<p class="mt-4 text-sm text-fg-2">Looking through the folders…</p>
	{:else if scanning && clips && !clips.length}
		<p class="mt-4 text-sm text-fg-2 tabular-nums">Looking through the folders… {scanning.done.toLocaleString()} of {scanning.total.toLocaleString()} films</p>
	{:else if clips && !folders}
		<p class="mt-4 text-sm text-fg-2">This server has no folder of films yet: <code>[video] folders</code> in its configuration, or the phone's videos folder (<code>[devices] videos</code>).</p>
	{:else if clips && !clips.length}
		<p class="mt-4 text-sm text-fg-2">No films in the folders yet.</p>
	{:else if clips}
		<h2 class="mt-6 mb-3 text-sm font-medium text-fg-2">Clips</h2>
		{#if scanning}
			<p class="-mt-1 mb-3 text-xs text-muted tabular-nums">Still looking through the folders: {scanning.done.toLocaleString()} of {scanning.total.toLocaleString()} films so far. The clips found are here as they come.</p>
		{/if}
		<ul class="grid grid-cols-2 gap-3 sm:grid-cols-3">
			{#each clips as c (c.key)}
				<li>
					<a href="/videos/{c.key}" class="block overflow-hidden rounded-card bg-panel hover:bg-raised">
						<img src="/api/video/clips/{c.key}/poster?longEdge=480" alt="" class="aspect-video w-full rounded-photo object-cover {shown[c.key] ? 'bg-raised' : 'animate-pulse bg-raised'}" loading="lazy" onload={() => (shown = { ...shown, [c.key]: true })} />
						<span class="block truncate px-2 pt-2 text-sm">{c.name}</span>
						<span class="block truncate px-2 pb-2 text-xs text-muted tabular-nums">{clock(c.duration)} · {colourLabel(c.colour)}{day(c) ? ` · ${day(c)}` : ''}</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
</main>
