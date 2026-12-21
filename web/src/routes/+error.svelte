<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A page that isn't there, or that failed: what happened in a sentence, and the way back to Home. -->
<script lang="ts">
	import { page } from '$app/state';
</script>

<svelte:head><title>{page.status === 404 ? 'Not here' : 'Something went wrong'} · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<h1 class="text-xl">{page.status === 404 ? 'There is no page here' : 'Something went wrong'}</h1>
	<p class="mt-2 text-sm text-fg-2">
		{page.status === 404 ? 'The address may be mistyped, or what it showed has moved.' : (page.error?.message ?? 'The page could not be shown.')}
	</p>
	<a href="/" class="mt-4 inline-flex min-h-control items-center rounded-control border border-line bg-raised px-3 text-sm text-fg hover:bg-panel">Back to Tonalité</a>
</main>
