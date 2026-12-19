<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Videos (module `video`): the phone's takes, developed here (with module `devices`), the timelines (with module
`video-editor`) and New timeline, and the clips (`ClipBrowser`): by folder, or all those known by their tags. The
library's choice: scan it (every film read in the background) or not (a folder's films read as it opens). -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import CodecChoice from '$lib/modules/video/CodecChoice.svelte';
	import { goto } from '$app/navigation';
	import { HttpError } from '$lib/api';
	import FootageSpace from '$lib/modules/devices/FootageSpace.svelte';
	import * as timelines from '$lib/modules/video/timeline';
	import ClipBrowser from '$lib/modules/video/ClipBrowser.svelte';
	import { clock, develop, developedFile, follow, library as loadLibrary, setScan, takes as loadTakes, type Codec, type DevelopSize, type Library, type RenderEvent, type Take } from '$lib/modules/video/video';

	/** The library: its folders, whether it is scanned, and the scan under way. */
	let library = $state<Library | null>(null);
	let again: ReturnType<typeof setTimeout> | undefined;
	let error = $state('');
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
			[library, takes, lines] = await Promise.all([loadLibrary(), loadTakes(), loadLines()]);
			if (library.scanning) look();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	/** Where the scan stands, again in a few seconds while it runs: a count, never the clips themselves. */
	function look() {
		clearTimeout(again);
		again = setTimeout(async () => {
			try {
				library = await loadLibrary();
				if (library.scanning) look();
			} catch (e) {
				error = e instanceof Error ? e.message : String(e);
			}
		}, 3000);
	}
	async function chooseScan(scan: boolean) {
		error = '';
		try {
			library = await setScan(scan);
			if (scan) look();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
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

	/** Timelines whose first clip has no poster here (not on this server yet). */
	let noPoster = $state<Record<string, boolean>>({});

	/** A take's name: its last two folders (the day's, then the take's). */
	const takeName = (t: Take) => t.path.split('/').slice(-2).join(' · ');
	const busy = (t: Take) => t.developing || (!!developing[t.path] && (!developing[t.path].event || developing[t.path].event?.kind === 'progress'));
	const mb = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${(b / 1e6).toFixed(0)} MB`);
</script>

<svelte:head><title>Videos · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 xl:max-w-6xl 2xl:max-w-7xl pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-3 text-xl">Videos</h1>
	<FootageSpace class="mt-1" />
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if takes?.length}
		<h2 class="mt-6 mb-1 text-sm font-medium text-fg-2">Takes from the phone <Info term="take" label="a take" /></h2>
		<p class="mb-3 max-w-prose text-xs text-muted">Each take's mosaic develops into an HDR film, graded like any clip. <Info term="develop-take" label="Develop" /></p>
		<div class="-mt-1 mb-4"><CodecChoice bind:value={codec} /></div>
		<ul class="grid grid-cols-[minmax(0,1fr)] gap-3 xl:grid-cols-2">
			{#each takes as t (t.path)}
				{@const d = developing[t.path]}
				<li class="min-w-0 rounded-card bg-panel p-4">
					<div class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
						<!-- A long take name is cut short, never wider than the card (it scrolled the page sideways on a phone). -->
						<span class="flex max-w-full min-w-0 text-sm" title={takeName(t)}><span class="min-w-0 truncate">{t.path.split('/').slice(-2, -1)[0]}</span><span class="shrink-0 whitespace-pre"> · {t.path.split('/').slice(-1)[0]}</span></span>
						<span class="text-xs text-muted tabular-nums">{t.sensor[0]} × {t.sensor[1]} · {t.fps} fps · {mb(t.movieBytes)}</span>
					</div>
					{#if t.films.length}
						<div class="mt-2 flex flex-wrap gap-2">
							{#each t.films as f (f.file)}
								{#if f.key}
									<a href="/videos/{f.key}" class="inline-flex min-h-control max-w-full min-w-0 items-center truncate rounded-control border border-line bg-raised px-3 text-sm text-fg hover:bg-panel">{f.file}{#if f.inImmich}<span class="ml-1 text-xs text-muted">· in Immich</span>{/if}</a>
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
						<p class="mt-3 truncate text-xs text-muted tabular-nums">{d.event.file} · {d.event.width} × {d.event.height} · {mb(d.event.bytes)}{d.event.inImmich ? ' · sent to your Immich' : ''}</p>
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
			<ul class="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5 [&>li]:min-w-0">
				{#each lines as t (t.id)}
					<li>
						<a href="/videos/timelines/{t.id}" class="block overflow-hidden rounded-card bg-panel hover:bg-raised">
							{#if t.first && !noPoster[t.id]}
								<!-- Its first clip may be one this server hasn't yet (still on the phone): no poster, the plain block. -->
								<img src="/api/video/clips/{t.first}/poster?longEdge=480" alt="" class="aspect-video w-full rounded-photo bg-raised object-cover" loading="lazy" onerror={() => (noPoster = { ...noPoster, [t.id]: true })} />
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
			<p class="max-w-prose text-sm text-fg-2">No timelines yet: cut clips together into one movie.</p>
		{/if}
	{/if}

	{#if library}
		<div class="mt-6 mb-3 flex flex-wrap items-center gap-x-3 gap-y-1">
			<h2 class="text-sm font-medium text-fg-2">Clips</h2>
			{#if library.folders.length}
				<label class="ml-auto inline-flex min-h-control items-center gap-2 text-sm">
					<input type="checkbox" checked={library.scan} onchange={(e) => chooseScan(e.currentTarget.checked)} />
					Scan the library
				</label>
			{/if}
		</div>
		<p class="-mt-1 mb-3 max-w-prose text-xs text-muted tabular-nums">
			{#if library.scanning}
				Scanning: {library.scanning.done.toLocaleString()} of {library.scanning.total.toLocaleString()} films read; filter them under All clips.
			{:else if library.scan}
				Scanned: every film is read in the background, {library.known.toLocaleString()} clips known.
			{:else}
				Folders' films are read as you open them. Scan to filter every film.
			{/if}
		</p>
		<ClipBrowser {library} />
	{:else if !error}
		<p class="mt-4 text-sm text-fg-2">Opening the library…</p>
	{/if}
</main>
