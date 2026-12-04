<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Help: the iPhone shortcut that opens a photo shared from Immich in Tonalité (module `immich`). -->
<script lang="ts">
	import ShortcutSetup from '$lib/modules/immich/ShortcutSetup.svelte';
</script>

<svelte:head><title>Set up the shortcut · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-xl bg-ground px-5 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-3 text-xl">Edit in Tonalité — iPhone shortcut</h1>
	<ShortcutSetup />
</main>
