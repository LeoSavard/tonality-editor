<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A timeline's settings (the phone's `TimelineSettingsView`, behind the bar's gear): what this server reads of them.
Frame: its shape (Open gate, the camera's own frame; held upright; 16:9; 9:16; 1:1; Custom, a width and a height made
even) and long edge, the frames a second, and how a clip of another shape meets the frame (fitted with black around,
or filling it, cropped about its middle). Picture: what the export is encoded as (this device's choice, as the web's
other exports). The phone's own colour and sound settings aren't read here: the export is HLG, its sound AAC. -->
<script lang="ts">
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import CodecChoice from '../CodecChoice.svelte';
	import * as tl from '../timeline';
	import type { Editor } from './editor.svelte';
	import { CAMERA_FRAME, FRAME_RATES, LONG_EDGES, SHAPES, frameFor, ratioLabel, shapeOf, type Shape } from './model';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();

	const t = $derived(editor.timeline!);
	// The shape chosen here: Custom stays chosen while its size is typed, whatever ratio it has.
	// svelte-ignore state_referenced_locally
	let shape = $state<Shape>(shapeOf(editor.timeline!.width, editor.timeline!.height));
	// svelte-ignore state_referenced_locally
	let width = $state(String(editor.timeline!.width));
	// svelte-ignore state_referenced_locally
	let height = $state(String(editor.timeline!.height));
	const longEdge = $derived(Math.max(t.width, t.height));
	const fps = $derived(tl.fps(t));

	function setShape(s: Shape) {
		shape = s;
		if (s === 'custom') {
			width = String(t.width);
			height = String(t.height);
			return;
		}
		// The open gate's own long edge, unless one of the others was chosen.
		const gate = (s === 'open-gate' || s === 'open-gate-portrait') && !LONG_EDGES.slice(1).some((l) => l.edge === longEdge);
		setLongEdge(gate ? CAMERA_FRAME.width : longEdge);
	}
	function setLongEdge(edge: number) {
		editor.update(frameFor(shape, edge, t));
	}
	function applyCustom() {
		const [w, h] = [parseInt(width, 10), parseInt(height, 10)];
		if (!(w > 0 && h > 0)) return;
		const f = frameFor('custom', 0, { width: Math.min(Math.max(w, 16), 8192), height: Math.min(Math.max(h, 16), 8192) });
		width = String(f.width);
		height = String(f.height);
		editor.update(f);
	}
	const field = 'min-h-control min-w-0 flex-1 rounded-control border border-line bg-raised px-2 text-base text-fg pointer-fine:text-sm';
</script>

<Sheet title="Timeline settings" {onclose}>
	<div class="grid gap-5">
		<section class="grid gap-3" aria-labelledby="settings-frame">
			<h3 id="settings-frame" class="text-xs font-medium tracking-wide text-fg-2 uppercase">Frame</h3>
			<label class="flex items-center gap-3">
				<span class="w-36 shrink-0">Shape</span>
				<select class={field} value={shape} onchange={(e) => setShape(e.currentTarget.value as Shape)}>
					{#each SHAPES as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
				</select>
			</label>
			{#if shape === 'custom'}
				<label class="flex items-center gap-3">
					<span class="w-36 shrink-0">Width</span>
					<input class={field} inputmode="numeric" bind:value={width} onkeydown={(e) => e.key === 'Enter' && applyCustom()} />
				</label>
				<label class="flex items-center gap-3">
					<span class="w-36 shrink-0">Height</span>
					<input class={field} inputmode="numeric" bind:value={height} onkeydown={(e) => e.key === 'Enter' && applyCustom()} />
				</label>
				<Button class="justify-self-start" onclick={applyCustom}>Apply the size</Button>
			{:else}
				<label class="flex items-center gap-3">
					<span class="w-36 shrink-0">Long edge</span>
					<select class={field} value={String(longEdge)} onchange={(e) => setLongEdge(+e.currentTarget.value)}>
						{#each LONG_EDGES as l (l.edge)}<option value={String(l.edge)}>{l.label}</option>{/each}
						{#if !LONG_EDGES.some((l) => l.edge === longEdge)}<option value={String(longEdge)}>{longEdge}</option>{/if}
					</select>
				</label>
			{/if}
			<label class="flex items-center gap-3">
				<span class="w-36 shrink-0">Frames a second</span>
				<select class={field} value={String(fps)} onchange={(e) => editor.update({ fps_num: +e.currentTarget.value, fps_den: 1 })}>
					{#each FRAME_RATES as r (r)}<option value={String(r)}>{r}</option>{/each}
					{#if !FRAME_RATES.includes(fps)}<option value={String(fps)}>{Math.round(fps * 1000) / 1000}</option>{/if}
				</select>
			</label>
			<label class="flex items-center gap-3">
				<span class="w-36 shrink-0">Clips of another shape</span>
				<select class={field} value={t.fill ? 'fill' : 'fit'} onchange={(e) => editor.update({ fill: e.currentTarget.value === 'fill' })}>
					<option value="fit">Fit, black around</option>
					<option value="fill">Fill, cropped</option>
				</select>
			</label>
			<p class="text-xs text-muted">
				{t.width} × {t.height}, {ratioLabel(t.width, t.height)}, {Math.round(fps * 1000) / 1000} frames a second. Open gate is the camera's own frame, {CAMERA_FRAME.width} × {CAMERA_FRAME.height}.
			</p>
		</section>
		<section class="grid gap-1" aria-labelledby="settings-picture">
			<h3 id="settings-picture" class="text-xs font-medium tracking-wide text-fg-2 uppercase">Picture</h3>
			<p class="text-sm text-fg-2">The export is an HDR movie: HLG, {editor.codec === 'hevc' ? 'HEVC' : 'AV1'} 10-bit, with its sound.</p>
			<CodecChoice bind:value={editor.codec} />
		</section>
	</div>
</Sheet>
