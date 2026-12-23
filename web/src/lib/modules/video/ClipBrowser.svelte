<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The clips, two ways (docs/VIDEO.md, "The library"): **Folders**, one level at a time as they are filed, as photos are
browsed; the films of the folder opened are read then, and only they. **All clips**: those the server knows, filtered
by their tags (camera, orientation, resolution…), a page at a time; every film of the library where it is scanned. A
clip opens its page, or with `onpick`, is chosen. It opens where it was last left on this device (the tab, and the
folder open), or, given `place` (a timeline's Add a clip), where it was last left there. Its tiles take as many
columns as its width holds. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Tabs from '$lib/ui/kit/Tabs.svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import { clips as loadClips, clock, folder as loadFolder, tagLine, TAG_NAMES, type Clip, type ClipPage, type Library, type Listing, type Tags } from './video';

	let { library, onpick, place }: { library: Library; onpick?: (c: Clip) => void; place?: string } = $props();

	type View = 'folders' | 'all';
	/** Where the browser was left: the tab, and the folder open, by its root's index and name (a root renamed or
	 *  moved since opens none). Kept on this device for every place it is used, and for `place` on its own. */
	type Spot = { view: View; root: number | null; name?: string; dir: string };
	const SPOT_KEY = 'tonality.clipBrowser';
	function readSpot(): Spot | null {
		try {
			for (const k of place ? [`${SPOT_KEY}.${place}`, SPOT_KEY] : [SPOT_KEY]) {
				const s = JSON.parse(localStorage.getItem(k) ?? 'null');
				if (s && (s.view === 'folders' || s.view === 'all')) return s;
			}
		} catch {
			// Storage refused (a private window): it opens at the top.
		}
		return null;
	}
	function keepSpot() {
		const s = JSON.stringify({ view, root, name: rootName, dir } satisfies Spot);
		try {
			localStorage.setItem(SPOT_KEY, s);
			if (place) localStorage.setItem(`${SPOT_KEY}.${place}`, s);
		} catch {
			// Storage refused: it opens at the top next time.
		}
	}
	const spot = readSpot();
	let view = $state<View>(spot?.view ?? 'folders');
	let error = $state('');
	/** Posters that have arrived: until then a shimmer stands in. */
	let shown = $state<Record<string, boolean>>({});
	/** Posters the server couldn't make (a film it can't decode yet, as ProRes RAW): a plain tile instead. */
	let failed = $state<Record<string, boolean>>({});

	// ---------- folders
	let root = $state<number | null>(null);
	let dir = $state('');
	let listing = $state<Listing | null>(null);
	let again: ReturnType<typeof setTimeout> | undefined;
	/** `back`: the folder last left, opened again; gone since, its root opens instead. */
	async function show(r: number, d = '', back = false) {
		clearTimeout(again);
		(error = ''), (root = r), (dir = d);
		try {
			const l = await loadFolder(r, d);
			if (root !== r || dir !== d) return;
			listing = l;
			keepSpot();
			// Its films are being read: this folder again in a moment, and only it.
			if (l.pending) again = setTimeout(() => show(r, d), 2000);
		} catch (e) {
			if (back && d) return show(r);
			error = e instanceof Error ? e.message : String(e);
		}
	}
	// Opened where it was left: the folder (its root still the one it was), and the tab; else a lone root folder.
	onMount(() => {
		const known = spot?.root != null ? library.folders.find((f) => f.index === spot.root && f.name === spot.name) : undefined;
		if (known) show(known.index, spot?.dir ?? '', true);
		if (view === 'all') query();
	});
	$effect(() => {
		if (root === null && library.folders.length === 1) show(library.folders[0].index);
	});
	const crumbs = $derived(dir ? dir.split('/') : []);
	const rootName = $derived(library.folders.find((f) => f.index === root)?.name ?? '');
	const inside = (name: string) => (dir ? `${dir}/${name}` : name);

	// ---------- all clips, by their tags
	let asked = $state<Partial<Record<keyof Tags, string>>>({});
	let text = $state('');
	let page = $state<ClipPage | null>(null);
	let more = $state<Clip[]>([]);
	let asking = 0;
	async function query(keep = false) {
		const n = ++asking;
		error = '';
		try {
			const p = await loadClips(asked, text, keep && page ? page.clips.length + more.length : 0);
			if (n !== asking) return;
			if (keep && page) more = [...more, ...p.clips];
			else (page = p), (more = []);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	function choose(tag: keyof Tags, value: string) {
		asked = { ...asked, [tag]: asked[tag] === value ? '' : value };
		query();
	}
	let typing: ReturnType<typeof setTimeout> | undefined;
	function typed() {
		clearTimeout(typing);
		typing = setTimeout(() => query(), 300);
	}
	function select(v: View) {
		view = v;
		keepSpot();
		if (v === 'all' && !page) query();
	}
	const listed = $derived(page ? [...page.clips, ...more] : []);
	const anyAsked = $derived(Object.values(asked).some(Boolean) || !!text.trim());

	onDestroy(() => {
		clearTimeout(again);
		clearTimeout(typing);
	});

	const mb = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${(b / 1e6).toFixed(0)} MB`);
</script>

{#snippet tile(c: Clip)}
	{#snippet inner()}
		{#if c.soundOnly}
			<!-- A sound alone has no picture: its mark, and what it is. -->
			<span class="flex aspect-video w-full flex-col items-center justify-center gap-1 rounded-photo bg-raised text-xs text-muted" data-testid="video.clip.sound">
				<svg viewBox="0 0 16 16" class="size-8" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M1.5 7v2M4 4.5v7M6.5 6v4M9 2.5v11M11.5 5.5v5M14 7v2" /></svg>
				Sound
			</span>
		{:else if failed[c.key]}
			<span class="flex aspect-video w-full items-center justify-center rounded-photo bg-raised px-2 text-center text-xs text-muted">{c.colour === 'pro-res-raw' ? 'ProRes RAW: open it to develop it, and its picture shows' : `No picture yet: ${c.tags?.colour ?? 'this film'} can't be shown here`}</span>
		{:else}
			<img
				src="/api/video/clips/{c.key}/poster?longEdge=480"
				alt=""
				class="aspect-video w-full rounded-photo object-cover {shown[c.key] ? 'bg-raised' : 'animate-pulse bg-raised'}"
				loading="lazy"
				onload={() => (shown = { ...shown, [c.key]: true })}
				onerror={() => (failed = { ...failed, [c.key]: true })}
			/>
		{/if}
		<span class="block truncate px-2 pt-2 text-sm">{c.name}</span>
		<span class="block truncate px-2 text-xs text-muted tabular-nums">{clock(c.duration)}{c.tags?.year ? ` · ${c.created ? new Date(c.created).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : c.tags.year}` : ''}</span>
		<span class="line-clamp-2 px-2 pb-2 text-xs text-muted">{tagLine(c)}</span>
	{/snippet}
	<li>
		{#if onpick}
			<button type="button" class="block w-full overflow-hidden rounded-card bg-panel text-left hover:bg-raised" onclick={() => onpick(c)}>{@render inner()}</button>
		{:else if c.soundOnly}
			<!-- A sound has no clip page (no picture to grade or cut): it is used from a timeline. -->
			<div class="block overflow-hidden rounded-card bg-panel" title="A sound: add it to a timeline (+, Import from your server) to lay it under a clip or sync it">{@render inner()}</div>
		{:else}
			<a href="/videos/{c.key}" class="block overflow-hidden rounded-card bg-panel hover:bg-raised">{@render inner()}</a>
		{/if}
	</li>
{/snippet}

<div class="@container">
	<Tabs label="Clips" items={[{ id: 'folders', label: 'Folders' }, { id: 'all', label: 'All clips' }]} selected={view} onselect={select} />
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if view === 'folders'}
		{#if !library.folders.length}
			<p class="max-w-prose mt-4 text-sm text-fg-2">This server has no folder of films yet: <code>[video] folders</code> in its configuration, or the phone's videos folder (<code>[devices] videos</code>).</p>
		{:else}
			<div class="mt-3 grid gap-2 @lg:grid-cols-2 @4xl:grid-cols-3">
				{#each library.folders as f (f.index)}
					<button type="button" aria-pressed={root === f.index} class="flex min-h-14 items-center gap-3 rounded-lg px-4 text-left text-base {root === f.index ? 'bg-fg text-ground' : 'bg-panel text-fg hover:bg-raised'}" onclick={() => show(f.index)}>
						<span aria-hidden="true" class="text-xl">📁</span>
						<span class="min-w-0 flex-1 truncate">{f.name}</span>
					</button>
				{/each}
			</div>
			{#if listing && root !== null}
				<nav class="mt-4 mb-2 flex flex-wrap items-center gap-x-1 text-sm text-fg-2" aria-label="Folder">
					<button type="button" class="min-h-control underline underline-offset-4" onclick={() => show(root!)}>{rootName}</button>
					{#each crumbs as c, i (i)}
						<span aria-hidden="true">/</span>
						<button type="button" class="min-h-control underline underline-offset-4" onclick={() => show(root!, crumbs.slice(0, i + 1).join('/'))}>{c}</button>
					{/each}
				</nav>
				{#if listing.folders.length}
					<ul class="mb-3 grid gap-1 text-sm @lg:grid-cols-2 @4xl:grid-cols-3 @7xl:grid-cols-4">
						{#each listing.folders as f (f.name)}
							<li><button type="button" class="flex min-h-control w-full items-center gap-2 truncate rounded-control bg-panel px-3 text-left hover:bg-raised" onclick={() => show(root!, inside(f.name))}>{f.take ? '🎞' : '📁'} <span class="truncate">{f.name}</span></button></li>
						{/each}
					</ul>
				{/if}
				{#if listing.pending}
					<p class="mb-2 text-xs text-muted tabular-nums">Reading this folder's films: {(listing.films.length - listing.pending).toLocaleString()} of {listing.films.length.toLocaleString()}.</p>
				{/if}
				{#if listing.films.length}
					<ul class="grid grid-cols-2 gap-3 @lg:grid-cols-3 @4xl:grid-cols-4 @6xl:grid-cols-5 @[96rem]:grid-cols-6">
						{#each listing.films as f (f.name)}
							{#if f.clip}
								{@render tile(f.clip)}
							{:else}
								<li class="overflow-hidden rounded-card bg-panel">
									<span class="block aspect-video w-full rounded-photo bg-raised {f.unreadable ? '' : 'animate-pulse'}"></span>
									<span class="block truncate px-2 pt-2 text-sm text-fg-2">{f.name}</span>
									<span class="block px-2 pb-2 text-xs text-muted">{f.unreadable ? "Can't be read as a film" : `Reading… · ${mb(f.size)}`}</span>
								</li>
							{/if}
						{/each}
					</ul>
				{:else if !listing.folders.length}
					<p class="text-sm text-fg-2">No films here.</p>
				{/if}
				{#if listing.truncated}<p class="max-w-prose mt-2 text-xs text-fg-2">This folder holds more than can be listed; the first 5,000 are shown.</p>{/if}
			{:else if root === null}
				<p class="max-w-prose mt-3 text-sm text-fg-2">Choose a folder: its films are read as it opens.</p>
			{/if}
		{/if}
	{:else}
		<div class="mt-3">
			<input type="search" bind:value={text} oninput={typed} placeholder="Name, folder or camera" aria-label="Find clips" class="min-h-control w-full rounded-control border border-line bg-panel px-3 text-sm" />
		</div>
		{#if page}
			<div class="mt-3 space-y-2">
				{#each TAG_NAMES as t (t.id)}
					{@const values = page.facets[t.id] ?? []}
					{#if values.length > 1 || asked[t.id]}
						<div class="flex items-center gap-2">
							<span class="w-20 shrink-0 text-xs text-muted @lg:w-24">{t.label}</span>
							<div class="-my-1 flex min-w-0 gap-1 overflow-x-auto overflow-y-hidden overscroll-x-contain py-1 [scrollbar-width:none]">
								{#each values.slice(0, 12) as [v, n] (v)}
									<Chip pressed={asked[t.id] === v} onclick={() => choose(t.id, v)}>{v} <span class="ml-1 text-xs text-muted tabular-nums">{n.toLocaleString()}</span></Chip>
								{/each}
							</div>
						</div>
					{/if}
				{/each}
			</div>
			<p class="max-w-prose mt-3 mb-2 text-xs text-muted tabular-nums">
				{page.total.toLocaleString()} {page.total === 1 ? 'clip' : 'clips'}{anyAsked ? ' with these' : ''}, of the {page.known.toLocaleString()} known{library.scan ? '' : ': those of the folders opened (scan the library for every one)'}.
			</p>
			<ul class="grid grid-cols-2 gap-3 @lg:grid-cols-3 @4xl:grid-cols-4 @6xl:grid-cols-5 @[96rem]:grid-cols-6">
				{#each listed as c (c.key)}
					{@render tile(c)}
				{/each}
			</ul>
			{#if listed.length < page.total}
				<div class="mt-3 flex justify-center"><Button onclick={() => query(true)}>Show more</Button></div>
			{/if}
		{:else}
			<p class="mt-3 text-sm text-fg-2">Gathering the clips…</p>
		{/if}
	{/if}
</div>
