<!-- Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor). -->
<script lang="ts">
	import './layout.css';
	import favicon from '$lib/assets/favicon.svg';
	import { preventPageZoom } from '$lib/page-zoom';
	import { browser } from '$app/environment';
	import { moveStoredPreferences } from '$lib/storage-rename';
	import { beforeNavigate } from '$app/navigation';
	import { updated } from '$app/state';

	// Before anything reads them: preferences remembered under the name before Tonalité.
	if (browser) moveStoredPreferences();

	let { children } = $props();
	$effect(preventPageZoom);

	// A page open since before the server's last update runs the old build, which asks for files the new one
	// doesn't have (a phone keeps a tab for days). Once SvelteKit sees a new build (`version.pollInterval` in
	// vite.config.ts), the next move inside the app loads the new one in full instead.
	beforeNavigate(({ willUnload, to }) => {
		if (updated.current && !willUnload && to?.url) location.href = to.url.href;
	});
</script>

<svelte:head><link rel="icon" href={favicon} /></svelte:head>
{@render children()}
