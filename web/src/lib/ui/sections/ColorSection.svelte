<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Colour: global saturation and vibrance, then the eight-band mixer (DESIGN.md §7, module 5), and the primaries. A photo's
mixer first moved from nothing acts on the scene in J, M, h before the tone curve (`Mixer::scene`, the look stage); an
edit that already had mixer values keeps the mixer it was made with. -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import Slider from '$lib/ui/Slider.svelte';
	import More from '$lib/ui/kit/More.svelte';
	import ColorMixer from '$lib/ui/ColorMixer.svelte';
	import { signed } from '$lib/ui/format';
	import type { Band, MixerBand, Primaries } from '$lib/types';
	import type { SectionProps } from './section';

	let { edit, onchange, oncommit }: SectionProps = $props();

	const BANDS: Band[] = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'];
	const NO_PRIMARIES: Primaries = { redHue: 0, redSaturation: 0, greenHue: 0, greenSaturation: 0, blueHue: 0, blueSaturation: 0 };

	function band(b: Band, field: keyof MixerBand, v: number) {
		onchange((e) => {
			const untouched = BANDS.every((n) => e.mixer[n].hue === 0 && e.mixer[n].saturation === 0 && e.mixer[n].luminance === 0);
			if (untouched) e.mixer.scene = true;
			e.mixer[b][field] = v;
		});
	}

	/** Set one primary control; all six back at 0 leaves no `primaries` in the edit. */
	function primary(key: keyof Primaries, v: number) {
		onchange((e) => {
			const p = { ...NO_PRIMARIES, ...e.primaries, [key]: v };
			if (Object.values(p).every((x) => x === 0)) delete e.primaries;
			else e.primaries = p;
		});
	}

	const p = $derived({ ...NO_PRIMARIES, ...edit.primaries });
</script>

<div class="grid gap-2">
	<p class="text-xs font-medium tracking-wide text-muted uppercase">All colours</p>
	<Slider id="saturation" term="hue-chroma-luminance" label="Saturation" value={edit.saturation ?? 0} {...span('saturation')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.saturation = v; })} {oncommit} />
	<Slider id="vibrance" term="vibrance" label="Vibrance" value={edit.vibrance ?? 0} {...span('vibrance')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { e.vibrance = v; })} {oncommit} />
	<p class="pt-2 text-xs font-medium tracking-wide text-muted uppercase">One colour</p>
	<ColorMixer mixer={edit.mixer} onchange={band} {oncommit} />
	<More name="primaries" label="Primaries">
		<Slider id="red-hue" term="primaries" label="Red hue" value={p.redHue} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('redHue', v)} {oncommit} />
		<Slider id="red-strength" term="primaries" label="Red strength" value={p.redSaturation} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('redSaturation', v)} {oncommit} />
		<Slider id="green-hue" term="primaries" label="Green hue" value={p.greenHue} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('greenHue', v)} {oncommit} />
		<Slider id="green-strength" term="primaries" label="Green strength" value={p.greenSaturation} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('greenSaturation', v)} {oncommit} />
		<Slider id="blue-hue" term="primaries" label="Blue hue" value={p.blueHue} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('blueHue', v)} {oncommit} />
		<Slider id="blue-strength" term="primaries" label="Blue strength" value={p.blueSaturation} {...span('primaries.*')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => primary('blueSaturation', v)} {oncommit} />
	</More>
</div>
