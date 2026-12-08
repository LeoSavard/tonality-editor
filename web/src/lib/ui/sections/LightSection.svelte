<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Light: exposure and the tone map's controls (DESIGN.md §7, modules 2 and 4). Texture, Clarity and Dehaze are their
own tool beside it (`PresenceSection.svelte`). -->
<script lang="ts">
	import Slider from '$lib/ui/Slider.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { signed } from '$lib/ui/format';
	import { view as sliders, WHITE_ZERO_EV } from '$lib/state/edit-view';
	import type { SectionProps } from './section';

	/** `cameraToneMap`: the file's own tone map on or off in this edit, null for a file that carries none. */
	let { edit, onchange, oncommit, developed, cameraToneMap = null, readOnly = false }: SectionProps & { developed: boolean; cameraToneMap?: boolean | null; readOnly?: boolean } = $props();

	function setToneMap(on: boolean) {
		onchange((e) => {
			e.cameraToneMap = on;
		});
		oncommit();
	}
</script>

<div class="grid gap-2">
	{#if cameraToneMap !== null}
		<!-- Apple's ProRAW carries the tone map the iPhone made for it: on for a new photo, saved with each one
		     (the owner's choice, 2026-12-08). -->
		<div class="flex flex-wrap items-center gap-2 pointer-fine:gap-1.5" role="radiogroup" aria-label="ProRAW tone map">
			<span class="text-sm text-fg-2 pointer-fine:text-xs">ProRAW tone map</span>
			<Chip checked={!cameraToneMap} disabled={readOnly} onclick={() => setToneMap(false)}>Off</Chip>
			<Chip checked={cameraToneMap} disabled={readOnly} onclick={() => setToneMap(true)}>On</Chip>
			<Info term="camera-tone-map" label="ProRAW tone map" />
		</div>
	{/if}
	<!-- A developed file has no headroom past white to recover: ±2 EV is already most of what it holds. -->
	<Slider id="exposure" term="exposure" label="Exposure" value={edit.exposure.ev} min={developed ? -2 : -5} max={developed ? 2 : 5} step={0.01} defaultValue={0} bipolar format={(v) => `${signed(v, 2)} EV`} onchange={(v) => onchange((e) => { e.exposure.ev = v; })} {oncommit} />
	<Slider id="contrast" term="contrast" label="Contrast" value={sliders.contrast(edit)} min={-70} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.contrast = 1 + v / 100; })} {oncommit} />
	<Slider id="highlights" term="highlights-shadows" label="Highlights" value={edit.tone.highlights ?? 0} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.highlights = v; })} {oncommit} />
	<Slider id="shadows" label="Shadows" value={edit.tone.shadows ?? 0} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.shadows = v; })} {oncommit} />
	<Slider id="whites" term="whites-blacks" label="Whites" value={sliders.whites(edit)} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.whiteEv = WHITE_ZERO_EV - (v / 100) * 2; })} {oncommit} />
	<Slider id="blacks" label="Blacks" value={sliders.blacks(edit)} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.blackEv = -8 - (v / 100) * 3; })} {oncommit} />
</div>
