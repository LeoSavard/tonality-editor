<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Home with module `video`: two zones, Photos and Videos, each with a word on what developing means there and each
opening its page (docs/VIDEO.md, "The pages"). Glossary and Settings at the top, as on the Photos page. A server of
footage alone has no photo folder: its Photos zone says so and opens nothing. -->
<script lang="ts">
	let { photos = true }: { photos?: boolean } = $props();
	const zones = [
		{ href: '/photos', title: 'Photos', about: 'Develop your photos: open one from a folder and edit it. The edit is kept in an XMP sidecar beside the photo; the photo itself is never changed.' },
		{ href: '/videos', title: 'Videos', about: 'Trim, turn, set the sound and grade your films, then render each as an HDR movie. The films themselves are never changed.' }
	];
</script>

<svelte:head><title>Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<header class="flex items-center justify-between gap-2">
		<h1 class="text-xl">Tonalité</h1>
		<nav class="flex gap-1" aria-label="Tonalité">
			<a href="/help/glossary" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Glossary</a>
			<a href="/settings" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Settings</a>
		</nav>
	</header>
	<ul class="mt-6 grid gap-3 sm:grid-cols-2">
		{#each zones as z (z.href)}
			<li>
				{#if z.href === '/photos' && !photos}
					<div class="block rounded-card border border-line p-4">
						<span class="block text-base font-medium text-fg-2">{z.title}</span>
						<span class="mt-1 block text-sm text-fg-2">This server has no photo folder: it was set up for films alone. Running ./install again on the server adds one.</span>
					</div>
				{:else}
					<a href={z.href} class="block rounded-card border border-line bg-panel p-4 hover:bg-raised active:scale-[0.97]">
						<span class="block text-base font-medium">{z.title} →</span>
						<span class="mt-1 block text-sm text-fg-2">{z.about}</span>
					</a>
				{/if}
			</li>
		{/each}
	</ul>
</main>
