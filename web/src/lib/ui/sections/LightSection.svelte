<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Light: exposure and the tone map's controls (DESIGN.md §7, modules 2 and 4). Texture, Clarity and Dehaze are their
own tool beside it (`PresenceSection.svelte`). -->
<script lang="ts">
	import Slider from '$lib/ui/Slider.svelte';
	import { signed } from '$lib/ui/format';
	import { view as sliders, WHITE_ZERO_EV } from '$lib/state/edit-view';
	import type { SectionProps } from './section';

	let { edit, onchange, oncommit, developed }: SectionProps & { developed: boolean } = $props();

</script>

<div class="grid gap-2">
	<!-- A developed file has no headroom past white to recover: ±2 EV is already most of what it holds. -->
	<Slider id="exposure" term="exposure" label="Exposure" value={edit.exposure.ev} min={developed ? -2 : -5} max={developed ? 2 : 5} step={0.01} defaultValue={0} bipolar format={(v) => `${signed(v, 2)} EV`} onchange={(v) => onchange((e) => { e.exposure.ev = v; })} {oncommit} />
	<Slider id="contrast" term="contrast" label="Contrast" value={sliders.contrast(edit)} min={-70} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.contrast = 1 + v / 100; })} {oncommit} />
	<Slider id="highlights" term="highlights-shadows" label="Highlights" value={edit.tone.highlights ?? 0} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.highlights = v; })} {oncommit} />
	<Slider id="shadows" label="Shadows" value={edit.tone.shadows ?? 0} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.shadows = v; })} {oncommit} />
	<Slider id="whites" term="whites-blacks" label="Whites" value={sliders.whites(edit)} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.whiteEv = WHITE_ZERO_EV - (v / 100) * 2; })} {oncommit} />
	<Slider id="blacks" label="Blacks" value={sliders.blacks(edit)} min={-100} max={100} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.tone.blackEv = -8 - (v / 100) * 3; })} {oncommit} />
</div>
