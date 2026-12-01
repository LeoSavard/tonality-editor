<script lang="ts">
	import './layout.css';
	import favicon from '$lib/assets/favicon.svg';
	import { preventPageZoom } from '$lib/page-zoom';
	import { browser } from '$app/environment';
	import { moveStoredPreferences } from '$lib/storage-rename';

	// Before anything reads them: preferences remembered under the name before Tonalité.
	if (browser) moveStoredPreferences();

	let { children } = $props();
	$effect(preventPageZoom);
</script>

<svelte:head><link rel="icon" href={favicon} /></svelte:head>
{@render children()}
