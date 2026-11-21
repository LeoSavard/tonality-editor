<!-- SPDX-License-Identifier: Apache-2.0
Help: getting a film stock into Tonalité (module `film`). -->
<script lang="ts">
	import StocksHelp from '$lib/modules/film/StocksHelp.svelte';
</script>

<svelte:head><title>Film stocks — Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-xl bg-ground px-5 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<button type="button" class="inline-flex min-h-11 items-center text-sm text-fg-2 pointer-fine:min-h-8" onclick={() => history.back()}>← Back</button>
	<h1 class="mt-3 mb-4 text-xl">Film stocks</h1>
	<StocksHelp />
</main>
