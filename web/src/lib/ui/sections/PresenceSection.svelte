<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Texture, Clarity (DESIGN.md §7, "Local contrast") and Dehaze (§7, "Dehaze"): a tool of the Light group, beside Light
and Curve (the owner's call, 2026-11-19). -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import Slider from '$lib/ui/Slider.svelte';
	import { signed } from '$lib/ui/format';
	import type { SectionProps } from './section';

	let { edit, onchange, oncommit }: SectionProps = $props();

	/** Set one control; all three back at 0 leaves no `presence` in the edit at all. */
	function presence(control: 'texture' | 'clarity' | 'dehaze', v: number) {
		onchange((e) => {
			const p = { texture: 0, clarity: 0, dehaze: 0, ...e.presence, [control]: v };
			if (p.texture === 0 && p.clarity === 0 && p.dehaze === 0) delete e.presence;
			else e.presence = p;
		});
	}
</script>

<div class="grid gap-2">
	<Slider id="texture" term="texture" label="Texture" value={edit.presence?.texture ?? 0} {...span('presence.texture')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => presence('texture', v)} {oncommit} />
	<Slider id="clarity" term="clarity" label="Clarity" value={edit.presence?.clarity ?? 0} {...span('presence.clarity')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => presence('clarity', v)} {oncommit} />
	<Slider id="dehaze" term="dehaze" label="Dehaze" value={edit.presence?.dehaze ?? 0} {...span('presence.dehaze')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => presence('dehaze', v)} {oncommit} />
</div>
