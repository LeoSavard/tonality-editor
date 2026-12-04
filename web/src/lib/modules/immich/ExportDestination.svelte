<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Export → Save to (module `immich`): into the signed-in person's Immich library, stacked with the original; to this
device; or both. Nothing where there is no sign-in: the device is then the only place, and the core's export. -->
<script lang="ts">
	import { onMount } from 'svelte';

	type Destination = 'immich' | 'device' | 'both';
	let { value = $bindable() }: { value: Destination | undefined } = $props();
	const DESTINATIONS: [Destination, string][] = [['immich', 'Immich'], ['device', 'This device'], ['both', 'Both']];

	onMount(async () => {
		const s = await fetch('/api/session')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
		if (s?.authRequired) value ??= 'immich';
	});
</script>

{#if value}
	<fieldset class="grid gap-2">
		<legend class="mb-1 text-xs text-fg-2">Save to</legend>
		<div class="grid grid-cols-3 gap-2">
			{#each DESTINATIONS as [d, label] (d)}
				<button type="button" aria-pressed={value === d} class="h-10 rounded text-xs {value === d ? 'bg-fg text-ground' : 'bg-raised'}" onclick={() => (value = d)}>{label}</button>
			{/each}
		</div>
	</fieldset>
{/if}
