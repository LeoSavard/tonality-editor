<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A title's words and look (the phone's `TitleEditor`; `model.ts`'s titles): its text, its style (a ready-made one or
plain text; another keeps the words, and moves it to the style's place where it wasn't moved since), its size, colour,
box, weight and alignment. Where it sits is the Transform tool's, on the picture. Opened by Edit clip with a title
chosen. Each change is kept a moment after the last, and on closing. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import type { Editor } from './editor.svelte';
	import { TITLE_STYLES, titleOf, type FullTitle, type TitleStyle } from './model';

	let { editor, index, onclose }: { editor: Editor; index: number; onclose: () => void } = $props();

	// The sheet edits its own copy, kept a moment after each change.
	// svelte-ignore state_referenced_locally
	let title = $state<FullTitle>(titleOf(editor.timeline?.overlays?.[index]?.title));
	let timer: ReturnType<typeof setTimeout> | undefined;

	function changed() {
		clearTimeout(timer);
		timer = setTimeout(keep, 250);
	}
	function keep() {
		clearTimeout(timer);
		timer = undefined;
		editor.setTitle(index, $state.snapshot(title));
	}
	function restyle(style: TitleStyle) {
		keep();
		title = { ...titleOf(editor.restyle(index, $state.snapshot(title), style)) };
	}
	function close() {
		keep();
		onclose();
	}
	onDestroy(() => timer !== undefined && keep());
	const ALIGN: { id: 'leading' | 'centre' | 'trailing'; label: string }[] = [
		{ id: 'leading', label: 'Left' },
		{ id: 'centre', label: 'Centre' },
		{ id: 'trailing', label: 'Right' }
	];
	const field = 'min-h-control w-full rounded-control border border-line bg-raised px-2 text-base text-fg pointer-fine:text-sm';
</script>

<Sheet title="Title" onclose={close}>
	<div class="grid gap-4">
		<label class="grid gap-1">
			<span class="text-xs text-fg-2">Words</span>
			<textarea class="{field} py-1.5" rows="3" aria-label="Words" bind:value={title.text} oninput={changed}></textarea>
		</label>
		<div class="grid gap-3">
			<label class="flex items-center gap-3">
				<span class="w-24 shrink-0">Style</span>
				<select class={field} aria-label="Style" value={title.style} onchange={(e) => restyle(e.currentTarget.value as TitleStyle)}>
					{#each TITLE_STYLES as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
				</select>
			</label>
			<Slider id="title-size" label="Size" value={title.size} min={0.02} max={0.25} step={0.005} defaultValue={0.06} format={(v) => `${Math.round(v * 100)} % of the height`} onchange={(v) => ((title.size = v), changed())} />
			<label class="flex items-center gap-3">
				<span class="w-24 shrink-0">Colour</span>
				<input type="color" class="min-h-control w-16 rounded-control border border-line bg-raised" aria-label="Colour" bind:value={title.colour} oninput={changed} />
			</label>
			<label class="flex items-center gap-3">
				<span class="w-24 shrink-0">Box behind</span>
				<input type="checkbox" class="size-5 accent-pick" bind:checked={title.box} onchange={changed} />
			</label>
			<label class="flex items-center gap-3">
				<span class="w-24 shrink-0">Bold</span>
				<input type="checkbox" class="size-5 accent-pick" bind:checked={title.bold} onchange={changed} />
			</label>
			<div class="flex items-center gap-3">
				<span class="w-24 shrink-0" id="title-align">Alignment</span>
				<div class="flex gap-1.5" role="radiogroup" aria-labelledby="title-align">
					{#each ALIGN as a (a.id)}
						<Chip checked={title.align === a.id} onclick={() => ((title.align = a.id), changed())}>{a.label}</Chip>
					{/each}
				</div>
			</div>
		</div>
		<p class="text-xs text-muted">Move, scale and turn it on the picture with the Transform tool.</p>
	</div>
</Sheet>
