<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
How much room the videos folder has for the phone's footage (module `devices`, `GET /api/devices/footage`): the
allowance and what is used of it where there is one, else the disk's room. Nothing without a videos folder. -->
<script lang="ts">
	import { onMount } from 'svelte';

	type Space = { videos: true; free: number; quota: number; used: number; left: number } | { videos: false };

	let { class: klass = '' }: { class?: string } = $props();
	let space = $state<Space | null>(null);

	onMount(async () => {
		try {
			const r = await fetch('/api/devices/footage');
			space = r.ok ? await r.json() : null;
		} catch {
			space = null;
		}
	});

	function size(n: number): string {
		const gb = n / 2 ** 30;
		if (gb >= 1000) return `${(gb / 1024).toFixed(1)} TB`;
		return gb < 10 ? `${gb.toFixed(1)} GB` : `${Math.round(gb)} GB`;
	}
	const full = $derived(space?.videos === true && space.left < 2 ** 30);
</script>

{#if space?.videos}
	<p class="text-sm {full ? 'text-warning' : 'text-fg-2'} {klass}" role="status">
		{#if space.quota > 0}
			Phone footage: {size(space.used)} used of the {size(space.quota)} it may take here · {size(space.left)} left{full ? ': new takes are refused until some are removed or the allowance is raised' : ''}.
		{:else}
			Room for phone footage: {size(space.left)} left on the videos folder's disk{full ? ': new takes are refused until there is more' : ''} · {size(space.used)} used by takes.
		{/if}
	</p>
{/if}
