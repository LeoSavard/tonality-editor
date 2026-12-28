<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Retouch (DESIGN.md §15, "Retouch"): heal, clone and red-eye spots. Arm a tool, tap the photo; heal and clone find
their own source, which can be dragged elsewhere. The spots are applied before everything else, in order. -->
<script lang="ts">
	import { span, spanThrough, spotSize } from '$lib/state/ranges';
	import { chipLook, QUIET } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import type { RetouchTool, SectionProps, SpotSettings } from './section';
	import type { SpotKind } from '$lib/types';

	let {
		edit,
		onchange,
		oncommit,
		tool,
		selected,
		settings,
		readOnly,
		ontool,
		onselect,
		onsettings
	}: SectionProps & {
		tool: RetouchTool;
		selected: number | null;
		settings: SpotSettings;
		readOnly: boolean;
		ontool: (t: RetouchTool) => void;
		onselect: (i: number | null) => void;
		onsettings: (s: Partial<SpotSettings>) => void;
	} = $props();

	const spots = $derived(edit.spots ?? []);
	const current = $derived(selected !== null ? spots[selected] : undefined);
	const TOOLS: { id: SpotKind; label: string }[] = [
		{ id: 'heal', label: 'Heal' },
		{ id: 'clone', label: 'Clone' },
		{ id: 'redEye', label: 'Red eye' }
	];
	const NAMES: Record<SpotKind, string> = { heal: 'Heal', clone: 'Clone', redEye: 'Red eye' };

	/** A slider sets the selected spot, and what the next one gets. */
	function set(patch: Partial<SpotSettings>) {
		onsettings(patch);
		if (selected === null || !current) return;
		onchange((e) => {
			const s = e.spots?.[selected!];
			if (s) Object.assign(s, patch);
		});
	}

	function remove(i: number) {
		onchange((e) => {
			e.spots?.splice(i, 1);
			if (!e.spots?.length) delete e.spots;
		});
		onselect(null);
		oncommit();
	}

	// Size as the slider shows it: 0…100 from 0.2 % to 10 % of the long edge, evenly in ratio.
	const [toSize, fromSize] = [spotSize.position, spotSize.field];
	const shown = $derived(current ?? { ...settings });
</script>

<div class="grid gap-2">
	<div class="flex flex-wrap items-center gap-1.5 text-xs" role="group" aria-label="Retouch tool">
		{#each TOOLS as t (t.id)}
			<button type="button" disabled={readOnly} aria-pressed={tool === t.id} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 {chipLook(tool === t.id)}" onclick={() => ontool(tool === t.id ? 'off' : t.id)}>{t.label}</button>
		{/each}
	</div>
	<!-- A short line for each state, and the steps said in full one tap away, unchanged. The owner found a one-line
	     version too vague (2026-11-19), and asked for explanations of 15 words or fewer (2026-12-17): both hold this
	     way, as the phone has it, a short line with the fuller words behind a glyph. Not the glossary's entry: these
	     are this tool's own steps. -->
	<Help>
		{tool === 'off' ? 'Choose a tool, then tap the photo where the fix should go.' : tool === 'redEye' ? 'Tap the middle of each red pupil.' : 'Tap the thing to remove; drag the dashed circle to take from elsewhere.'}
		{#snippet more()}
			<div class="grid gap-1.5 text-xs leading-snug text-fg-2">
				{#if tool === 'off'}
					<p>Removes small things from the photo — dust, a blemish, a stray hair — or red eye. Choose a tool above, then tap the photo where the fix should go; each tap adds a spot.</p>
					<p><span class="text-fg">Heal</span> covers the spot with texture from nearby and matches its light and colour to the edge, so it blends in. <span class="text-fg">Clone</span> copies nearby pixels exactly, for a hard edge or a pattern that blending would smear. <span class="text-fg">Red eye</span> turns a red pupil dark.</p>
				{:else if tool === 'redEye'}
					<p>Tap the middle of each red pupil. Inside the circle, red is brought down to the level of green and blue, so the pupil turns dark and the rest of the eye is left as it is.</p>
					<p>Set Size to about the pupil before tapping; for the selected spot, Size changes it.</p>
				{:else}
					<p>Tap the thing to remove. A solid circle marks it; a dashed circle marks where the replacement comes from — chosen for you, two to four times the circle's radius away, where the surroundings look most alike.{' '}{#if tool === 'heal'}The texture is taken from there and its light and colour matched to the solid circle's edge.{:else}The pixels are copied from there as they are, light and colour included.{/if}</p>
					<p>Drag the dashed circle to take from somewhere else, or the solid one to move the spot. Tap the tool again when you are done.</p>
				{/if}
				<p><span class="text-fg">Size</span>: the circle, as a share of the photo's long side. <span class="text-fg">Feather</span>: how gradually the fix fades out at its edge. <span class="text-fg">Opacity</span>: how much of it shows. They set the next spot, or the one selected in the list below{#if spots.length}, where × removes one{/if}.</p>
			</div>
		{/snippet}
	</Help>
	<Slider id="spot-size" term="retouch" label="Size" value={toSize(shown.radius)} {...spanThrough('spots[].radius', spotSize.position)} defaultValue={toSize(0.02)} disabled={readOnly} format={(v) => `${decimals(fromSize(v) * 100, 1)} %`} onchange={(v) => set({ radius: fromSize(v) })} {oncommit} />
	<Slider id="spot-feather" label="Feather" value={shown.feather} {...span('spots[].feather')} defaultValue={0} disabled={readOnly} format={(v) => decimals(v)} onchange={(v) => set({ feather: v })} {oncommit} />
	<Slider id="spot-opacity" label="Opacity" value={shown.opacity} {...span('spots[].opacity')} defaultValue={100} disabled={readOnly} format={(v) => `${decimals(v)} %`} onchange={(v) => set({ opacity: v })} {oncommit} />
	{#if spots.length}
		<ul class="grid gap-1 text-xs" aria-label="Spots">
			{#each spots as s, i (i)}
				<li class="flex items-center gap-2">
					<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center flex-1 rounded-control px-2 py-1 text-left {chipLook(selected === i, QUIET)}" aria-pressed={selected === i} onclick={() => onselect(selected === i ? null : i)}>{NAMES[s.kind]} {i + 1}</button>
					<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2 py-1 text-fg-2 hover:bg-raised" aria-label="Remove {NAMES[s.kind]} {i + 1}" onclick={() => remove(i)}>×</button>
				</li>
			{/each}
		</ul>
	{/if}
</div>
