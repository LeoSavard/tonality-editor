<!-- Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor -->
<script lang="ts">
	import './layout.css';
	import { preventPageZoom } from '$lib/page-zoom';
	import { browser } from '$app/environment';
	import { moveStoredPreferences } from '$lib/storage-rename';
	import { afterNavigate, beforeNavigate } from '$app/navigation';
	import { logNavigation, startLog } from '$lib/debuglog';
	import { updated } from '$app/state';

	// Before anything reads them: preferences remembered under the name before Tonalité.
	if (browser) moveStoredPreferences();
	// The diagnostic log, where its person turned it on (`?log=1`, or Settings): docs/ARCHITECTURE.md.
	if (browser) startLog();
	afterNavigate(({ to }) => to?.url && logNavigation(to.url.pathname));

	let { children } = $props();
	$effect(preventPageZoom);

	// A page open since before the server's last update runs the old build, which asks for files the new one
	// doesn't have (a phone keeps a tab for days). Once SvelteKit sees a new build (`version.pollInterval` in
	// vite.config.ts), the next move inside the app loads the new one in full instead.
	beforeNavigate(({ willUnload, to }) => {
		if (updated.current && !willUnload && to?.url) location.href = to.url.href;
	});
</script>

{@render children()}
