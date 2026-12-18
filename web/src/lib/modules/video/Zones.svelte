<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Home with module `video`: two zones, Photos and Videos, each with a word on what developing means there and each
opening its page (docs/VIDEO.md, "The pages"). Glossary and Settings at the top, as on the Photos page. A server of
footage alone has no photo folder: its Photos zone says so and opens nothing. Under them, where the server takes them,
Send footage: a folder from this computer (docs/VIDEO.md, "Send footage"). -->
<script lang="ts">
	let { photos = true, send = false }: { photos?: boolean; send?: boolean } = $props();
	const zones = [
		{ href: '/photos', title: 'Photos', about: 'Open a photo from a folder to edit it. The photo itself never changes.' },
		{ href: '/videos', title: 'Videos', about: 'Trim, grade and render your films as HDR movies. The originals stay untouched.' }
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
						<span class="mt-1 block text-sm text-fg-2">No photo folder on this server. Run ./install again to add one.</span>
					</div>
				{:else}
					<a href={z.href} class="block rounded-card border border-line bg-panel p-4 hover:bg-raised active:scale-[0.97]">
						<span class="block text-base font-medium">{z.title} →</span>
						<span class="mt-1 block text-sm text-fg-2">{z.about}</span>
					</a>
				{/if}
			</li>
		{/each}
		{#if send}
			<li class="sm:col-span-2">
				<a href="/send" class="block rounded-card border border-line p-4 hover:bg-panel active:scale-[0.97]">
					<span class="block text-base font-medium">Send footage →</span>
					<span class="mt-1 block text-sm text-fg-2">From a camera's card, your phone's drive or any folder on this computer, into the server's folders.</span>
				</a>
			</li>
		{/if}
	</ul>
</main>
