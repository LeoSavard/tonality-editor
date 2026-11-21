<!-- SPDX-License-Identifier: Apache-2.0
Settings → Models (module `masks`): the machine-learning models Tonalité can run, what each makes possible, the
licence its weights come under, and whether this server has them. -->
<script lang="ts">
	import { onMount } from 'svelte';

	/** Mirrors `tonality_worker::models::Status`. */
	type ModelStatus = { id: string; name: string; enables: string; licence: string; restrictions: string | null; delivery: 'shipped' | 'on-demand'; state: 'installed' | 'not-in-this-image' | 'not-downloaded' | 'needs-update' };
	let models = $state<ModelStatus[] | null>(null);
	const STATE_LABELS: Record<ModelStatus['state'], string> = {
		installed: 'On this server',
		'not-in-this-image': 'Not in this image (the -ml image has it)',
		'not-downloaded': 'Not downloaded',
		'needs-update': 'Needs updating for this version'
	};

	onMount(async () => {
		models = await fetch('/api/models')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
	});
</script>

<section class="mt-8" aria-labelledby="models-heading">
	<h2 id="models-heading" class="text-sm font-medium">Models</h2>
	<p class="mt-1 text-sm text-fg-2">The machine-learning models Tonalité can run, what each makes possible, and the licence its weights come under. They run on this server's GPU; nothing is sent elsewhere.</p>
	{#if models}
		<ul class="mt-3 grid gap-2">
			{#each models as m (m.id)}
				<li class="rounded bg-raised p-3 text-sm">
					<div class="flex items-baseline justify-between gap-2">
						<span class="font-medium">{m.name}</span>
						<span class="text-xs {m.state === 'installed' ? 'text-fg' : 'text-warning'}">{STATE_LABELS[m.state]}</span>
					</div>
					<p class="mt-0.5 text-xs text-fg-2">{m.enables} · {m.licence}{m.delivery === 'on-demand' ? ' · downloaded, never shipped' : ''}</p>
					{#if m.restrictions}<p class="mt-0.5 text-xs text-warning">{m.restrictions}</p>{/if}
				</li>
			{/each}
		</ul>
	{:else}
		<p class="mt-3 text-sm text-fg-2">Loading…</p>
	{/if}
</section>
