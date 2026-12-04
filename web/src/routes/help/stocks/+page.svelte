<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Help: getting a film stock into Tonalité (module `film`). -->
<script lang="ts">
	import StocksHelp from '$lib/modules/film/StocksHelp.svelte';
</script>

<svelte:head><title>Film stocks — Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-xl bg-ground px-5 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<button type="button" class="inline-flex min-h-control items-center text-sm text-fg-2" onclick={() => history.back()}>← Back</button>
	<h1 class="mt-3 mb-4 text-xl">Film stocks</h1>
	<StocksHelp />
</main>
