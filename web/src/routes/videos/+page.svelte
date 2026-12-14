<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Videos (module `video`): the films of the server's footage folders and the phone's videos folder, the latest first,
each opening its page. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { clips as load, clock, colourLabel, type Clip } from '$lib/modules/video/video';

	let clips = $state<Clip[] | null>(null);
	let folders = $state(0);
	let error = $state('');
	/** Posters that have arrived: until then a shimmer stands in. */
	let shown = $state<Record<string, boolean>>({});

	onMount(async () => {
		try {
			({ clips, folders } = await load());
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	});

	const day = (c: Clip) => (c.created ? new Date(c.created).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : '');
</script>

<svelte:head><title>Videos · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-3 text-xl">Videos</h1>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}
	{#if !clips && !error}
		<p class="mt-4 text-sm text-fg-2">Looking through the folders…</p>
	{:else if clips && !folders}
		<p class="mt-4 text-sm text-fg-2">This server has no folder of films yet: <code>[video] folders</code> in its configuration, or the phone's videos folder (<code>[devices] videos</code>).</p>
	{:else if clips && !clips.length}
		<p class="mt-4 text-sm text-fg-2">No films in the folders yet.</p>
	{:else if clips}
		<h2 class="mt-6 mb-3 text-sm font-medium text-fg-2">Clips</h2>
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
