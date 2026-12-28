<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Light: exposure and the tone map's controls (DESIGN.md §7, modules 2 and 4). Texture, Clarity and Dehaze are their
own tool beside it (`PresenceSection.svelte`). -->
<script lang="ts">
	import { DEVELOPED_EV, light, span, spanThrough } from '$lib/state/ranges';
	import Slider from '$lib/ui/Slider.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { signed } from '$lib/ui/format';
	import { view as sliders } from '$lib/state/edit-view';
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
		     (the owner's choice, 2026-12-08). A switch, one chip lit while it is on, as the phone's (the owner,
		     2026-12-25: a second tap turns off a switch; docs/UI.md, "Interaction rules"). -->
		<div class="flex flex-wrap items-center gap-2 pointer-fine:gap-1.5">
			<Chip pressed={cameraToneMap} disabled={readOnly} onclick={() => setToneMap(!cameraToneMap)}>ProRAW tone map</Chip>
			<Info term="camera-tone-map" label="ProRAW tone map" />
		</div>
	{/if}
	<!-- A developed file has no headroom past white to recover: ±2 EV is already most of what it holds. -->
	<Slider id="exposure" term="exposure" label="Exposure" value={edit.exposure.ev} {...developed ? { min: -DEVELOPED_EV, max: DEVELOPED_EV } : span('exposure.ev')} step={0.01} defaultValue={0} bipolar format={(v) => `${signed(v, 2)} EV`} onchange={(v) => onchange((e) => { e.exposure.ev = v; })} {oncommit} />
	<Slider id="contrast" term="contrast" label="Contrast" value={sliders.contrast(edit)} {...spanThrough('tone.contrast', light.contrast.position)} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.contrast = light.contrast.field(v); })} {oncommit} />
	<Slider id="highlights" term="highlights-shadows" label="Highlights" value={edit.tone.highlights ?? 0} {...span('tone.highlights')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.highlights = v; })} {oncommit} />
	<Slider id="shadows" label="Shadows" value={edit.tone.shadows ?? 0} {...span('tone.shadows')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.shadows = v; })} {oncommit} />
	<Slider id="whites" term="whites-blacks" label="Whites" value={sliders.whites(edit)} {...spanThrough('tone.whiteEv', light.whites.position)} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.whiteEv = light.whites.field(v); })} {oncommit} />
	<Slider id="blacks" label="Blacks" value={sliders.blacks(edit)} {...spanThrough('tone.blackEv', light.blacks.position)} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.blackEv = light.blacks.field(v); })} {oncommit} />
</div>
