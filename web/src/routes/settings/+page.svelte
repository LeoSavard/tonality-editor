<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Settings: one choice of output space drives the viewport, the loupe and the export default, so what you
judge on screen is what the exported file holds. -->
<script lang="ts">
	import { logging, session, setLogging } from '$lib/debuglog';
	import Info from '$lib/ui/kit/Info.svelte';
	import { onMount } from 'svelte';
	import { DEFAULTS, saveSettings, settings, SPACE_LABELS } from '$lib/settings';
	import type { DisplaySpace, Settings } from '$lib/types';
	import { hasModule, type ModuleCapabilities } from '$lib/modules';
	import ModelsSettings from '$lib/modules/masks/ModelsSettings.svelte';
	import Account from '$lib/modules/immich/Account.svelte';
	import Devices from '$lib/modules/devices/Devices.svelte';
	import Storage from '$lib/storage/Storage.svelte';

	/** Which modules this server has: a module's settings show only with it. */
	/** Whether this browser records the diagnostic log. */
	let recording = $state(logging());
	let capabilities = $state<ModuleCapabilities | null>(null);
	/** Which build the server is: its version and commit. */
	const build = $derived((capabilities as { build?: { version: string; revision: string } } | null)?.build);

	let current = $state<Settings>({ ...DEFAULTS });
	let status = $state<'loading' | 'idle' | 'saving' | 'saved' | 'failed'>('loading');
	let error = $state('');
	let wideDisplay = $state(false);

	const SPACES: { value: DisplaySpace; blurb: string }[] = [
		{ value: 'srgb', blurb: 'The safe choice. Every screen and app shows it the same way.' },
		{ value: 'display-p3', blurb: 'Wider reds and greens. Apple screens show it correctly; older apps may not.' }
	];

	onMount(async () => {
		fetch('/api/capabilities')
			.then((r) => (r.ok ? r.json() : null))
			.then((c) => (capabilities = c ?? { modules: [] }))
			.catch(() => (capabilities = { modules: [] }));
		current = await settings();
		status = 'idle';
		wideDisplay = matchMedia('(color-gamut: p3)').matches;
	});

	async function update(change: Partial<Settings>) {
		const next = { ...current, ...change };
		current = next;
		status = 'saving';
		try {
			current = await saveSettings(next);
			status = 'saved';
			setTimeout(() => status === 'saved' && (status = 'idle'), 1500);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
			status = 'failed';
		}
	}
</script>

<svelte:head><title>Settings · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-xl bg-ground px-5 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-3 text-xl">Settings</h1>

	<section class="mt-6">
		<h2 class="flex items-center gap-1 text-sm font-medium">Output space <Info term="colour-space" label="sRGB and Display P3" /></h2>
		<p class="mt-1 text-sm text-fg-2">
			Used by the viewport, the loupe and new exports.
		</p>
		<div class="mt-3 grid gap-2">
			{#each SPACES as space (space.value)}
				<button
					type="button"
					aria-pressed={current.outputSpace === space.value}
					class="rounded p-3 text-left {current.outputSpace === space.value ? 'bg-fg text-ground' : 'bg-raised text-fg'}"
					onclick={() => update({ outputSpace: space.value })}
				>
					<span class="block text-sm font-medium">{SPACE_LABELS[space.value]}</span>
					<span class="mt-0.5 block text-xs {current.outputSpace === space.value ? 'text-ground/70' : 'text-fg-2'}">{space.blurb}</span>
				</button>
			{/each}
		</div>
		{#if !wideDisplay && current.outputSpace === 'display-p3'}
			<p class="mt-2 text-xs text-fg-2">This screen reports sRGB only, so it will show an approximation of Display P3.</p>
		{/if}
	</section>

	<section class="mt-8">
		<h2 class="text-sm font-medium">Clipping warnings</h2>
		<p class="mt-1 text-sm text-fg-2">
			Red marks lost highlights, blue lost shadows. Toggle them per photo on the histogram.
		</p>
		<div class="mt-3 grid gap-2">
			{#each [['clipHighlights', 'Start with highlight warnings on'], ['clipShadows', 'Start with shadow warnings on']] as [key, label] (key)}
				<label class="flex min-h-14 cursor-pointer items-center justify-between gap-3 rounded bg-raised px-3 text-sm">
					<span>{label}</span>
					<input
						type="checkbox"
						class="size-6 shrink-0 accent-fg"
						checked={current[key as 'clipHighlights' | 'clipShadows']}
						onchange={(e) => update({ [key]: e.currentTarget.checked } as Partial<Settings>)}
					/>
				</label>
			{/each}
		</div>
	</section>

	<section class="mt-8">
		<h2 class="text-sm font-medium">Hand</h2>
		<p class="mt-1 text-sm text-fg-2">
			Puts the tools, and the strip that scrolls them, on your thumb's side.
		</p>
		<div class="mt-3 grid grid-cols-2 gap-2" role="radiogroup" aria-label="Hand">
			{#each [['left', 'Left-handed', 'Tools on the left'], ['right', 'Right-handed', 'Tools on the right']] as [value, label, blurb] (value)}
				{@const on = current.handedness === value}
				<button type="button" role="radio" aria-checked={on} class="rounded p-3 text-left {on ? 'bg-fg text-ground' : 'bg-raised text-fg'}" onclick={() => update({ handedness: value as Settings['handedness'] })}>
					<span class="block text-sm font-medium">{label}</span>
					<span class="mt-0.5 block text-xs {on ? 'text-ground/70' : 'text-fg-2'}">{blurb}</span>
				</button>
			{/each}
		</div>
	</section>

	<p class="mt-6 h-5 text-sm text-fg-2" role="status">
		{#if status === 'saving'}Saving…{:else if status === 'saved'}Saved{:else if status === 'failed'}Couldn't save: {error}{/if}
	</p>
	{#if capabilities && hasModule(capabilities, 'masks')}<ModelsSettings />{/if}
	{#if capabilities && hasModule(capabilities, 'immich')}<Account />{/if}
	<!-- Where what is sent here is filed (modules `intake` and `devices`): the server's, read by all, set by its
	administrator. -->
	{#if capabilities?.modules?.some((m) => m === 'devices' || m === 'intake')}<Storage />{/if}
	{#if capabilities?.modules?.includes('devices')}<Devices />{/if}
	<!-- For a fault that shows only on this device: what the page does is recorded and sent to this server, where
	whoever runs it reads it (docs/ARCHITECTURE.md, "The diagnostic log"). -->
	<section class="mt-8">
		<label class="flex min-h-control items-center justify-between gap-3 text-sm">
			<span>
				<span class="block font-medium">Record a diagnostic log</span>
				<span class="mt-0.5 block text-fg-2">Sends what you touch and what the pages do to this server, to find a fault. No photos. Stays on, in this browser, until you turn it off.</span>
			</span>
			<input
				type="checkbox"
				class="size-6 shrink-0 accent-fg"
				checked={recording}
				data-testid="settings.log"
				onchange={(e) => {
					setLogging(e.currentTarget.checked);
					recording = logging();
				}}
			/>
		</label>
		{#if recording}<p class="mt-1 text-xs text-muted tabular-nums" data-testid="settings.log.session">Session {session()}</p>{/if}
	</section>
	<!-- The projects Tonalité is built on, as the first start showed them ($lib/credits). -->
	<a href="/credits" class="mt-8 flex min-h-control items-center justify-between gap-3 rounded-control border border-line bg-raised px-3 py-2 text-sm" data-testid="settings.credits">
		<span class="font-medium">Credits</span>
		<span class="text-right text-xs text-muted">The projects Tonalité is built on, and their licences ›</span>
	</a>
	<!-- Which build runs, to tell whether something seen is already fixed or new to it (the owner, 2026-12-19). -->
	{#if build}
		<p class="mt-3 text-xs text-muted tabular-nums" data-testid="build">
			Tonalité {build.version}{build.revision !== 'unknown' ? ` · build ${build.revision}` : ''}
		</p>
	{/if}
</main>
