<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Settings → Models (module `masks`): the machine-learning models Tonalité can run, what each makes possible, the
licence its weights come under, and whether this server has them. Add-ons last: models no image ships, which a server
builds for itself from their publisher's weights (docs/MODULES.md, "Add-ons"), with the command that does it. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import { refineWithMasks, setRefineWithMasks } from './refine-setting';
	/** A text whose hyphens never break a line (U+2011), its spaces still wrapping: "Apache-2.0" kept whole. */
	const unbroken = (s: string) => s.replace(/-/g, '\u2011');

	/** Mirrors `tonality_worker::models::Status`. */
	type ModelStatus = {
		id: string;
		name: string;
		enables: string;
		licence: string;
		restrictions: string | null;
		delivery: 'shipped' | 'on-demand' | 'add-on';
		state: 'installed' | 'not-in-this-image' | 'not-downloaded' | 'needs-update' | 'not-built';
		cost?: string;
		command?: string;
	};
	let models = $state<ModelStatus[] | null>(null);
	const STATE_LABELS: Record<ModelStatus['state'], string> = {
		installed: 'On this server',
		'not-in-this-image': 'Not in this image (the -ml image has it)',
		'not-downloaded': 'Not downloaded',
		'needs-update': 'Needs updating for this version',
		'not-built': 'Not built on this server'
	};
	const shipped = $derived(models?.filter((m) => m.delivery !== 'add-on') ?? []);
	const addOns = $derived(models?.filter((m) => m.delivery === 'add-on') ?? []);
	/** ViTMatte is on this server: its edges can be refined as a second step or with the first. */
	const canRefine = $derived(addOns.some((m) => m.id === 'matte-vitmatte' && m.state === 'installed'));
	let refineToo = $state(refineWithMasks());

	onMount(async () => {
		models = await fetch('/api/models')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
	});
</script>

{#snippet card(m: ModelStatus)}
	<li class="rounded-card border border-line bg-raised p-3 text-sm">
		<div class="flex items-baseline justify-between gap-2">
			<span class="min-w-0 flex-1 font-medium">{m.name}</span>
			<!-- The state keeps to its corner: a short one ("On this server") on one line however long the name, a long
			     one wrapping within half the card rather than squeezing the name or widening the card. -->
			<span class="max-w-[50%] shrink-0 text-right text-xs {m.state === 'installed' ? 'text-fg' : 'text-warning'}">{m.delivery === 'add-on' && m.state === 'installed' ? 'Built on this server' : STATE_LABELS[m.state]}</span>
		</div>
		<!-- A licence's name is never broken at its hyphen (Apache-2.0): its hyphens don't break, its spaces still wrap,
		     as an add-on's licence is a whole sentence. -->
		<p class="mt-0.5 max-w-prose text-xs break-words text-fg-2">{m.enables} · {unbroken(m.licence)}{m.delivery === 'on-demand' ? ' · downloaded, never shipped' : ''}</p>
		{#if m.cost}<p class="mt-0.5 max-w-prose text-xs text-fg-2">{m.cost}</p>{/if}
		{#if m.restrictions}<p class="mt-0.5 max-w-prose text-xs text-warning">{m.restrictions}</p>{/if}
		{#if m.command}
			<p class="mt-1.5 text-xs text-fg-2">On the server, from Tonalité's folder:</p>
			<code class="mt-0.5 block rounded-control bg-ground px-2 py-1 font-mono text-xs text-fg select-all">{m.command}</code>
		{/if}
	</li>
{/snippet}

<section class="mt-8" aria-labelledby="models-heading">
	<h2 id="models-heading" class="text-sm font-medium">Models</h2>
	<p class="mt-1 text-sm text-fg-2">The machine-learning models Tonalité can run, what each makes possible, and the licence its weights come under. They run on this server's GPU; nothing is sent elsewhere.</p>
	{#if models}
		<ul class="mt-3 grid gap-2">
			{#each shipped as m (m.id)}{@render card(m)}{/each}
		</ul>
		{#if canRefine}
			<h3 class="mt-5 text-sm font-medium">Refine edges</h3>
			<p class="mt-1 text-sm text-fg-2">ViTMatte redraws the subject's edge from the photo: hair, fur and soft outlines. As a second step, it runs only when you press Refine edges in Masks; with the first, every "ML-assisted masks" takes a few seconds more.</p>
			<div class="mt-2 flex gap-2" role="group" aria-label="When to refine edges">
				<Chip pressed={!refineToo} onclick={() => { refineToo = false; setRefineWithMasks(false); }}>As a second step</Chip>
				<Chip pressed={refineToo} onclick={() => { refineToo = true; setRefineWithMasks(true); }}>With the first</Chip>
			</div>
		{/if}
		{#if addOns.length}
			<h3 class="mt-5 text-sm font-medium">Add-ons</h3>
			<p class="mt-1 text-sm text-fg-2">Stronger models no image ships. Your server downloads one from its publisher and builds it for itself when you ask, once; it then takes over from the built-in model, and Tonalité carries none of it otherwise.</p>
			<ul class="mt-3 grid gap-2">
				{#each addOns as m (m.id)}{@render card(m)}{/each}
			</ul>
		{/if}
	{:else}
		<p class="mt-3 text-sm text-fg-2">Loading…</p>
	{/if}
</section>
