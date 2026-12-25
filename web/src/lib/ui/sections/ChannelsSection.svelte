<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Channels (DESIGN.md §7, "Channels"; the owner, 2026-12-24): a column for each channel of the photo, holding the block
that feeds it. A tap turns a block off or on; dragged to another column, it trades places with the block there. With a
keyboard, Enter or Space and the arrow keys. A RAW can have it done on its photosites instead of the finished picture.
Under them, what shows where alpha makes the photo transparent: a colour, or nothing. -->
<script lang="ts">
	import ColorWheel from '$lib/ui/ColorWheel.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Help from '$lib/ui/kit/Help.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { CHANNEL_NAMES, COLUMNS, channelSentence, channelsAtRest, freshChannels, pickBackdrop, toggleChannel, tradeChannels } from '$lib/state/channels';
	import type { Channel } from '$lib/generated/edit/Channel';
	import type { Channels } from '$lib/generated/edit/Channels';
	import type { SectionProps } from './section';

	/** `photosites`: the photo is a RAW, whose photosites' values are still there to change places. */
	type Props = SectionProps & { photosites: boolean };
	let { edit, onchange, oncommit, photosites }: Props = $props();

	const c = $derived(edit.channels ?? freshChannels());
	const said = $derived(channelSentence(c));

	/** The mark on each block: the channel's own colour, the only thing here that isn't grey (docs/STYLE.md). */
	const MARKS: Record<Channel, string> = { alpha: 'rgb(200 200 200)', green: 'rgb(76 175 80)', red: 'rgb(229 72 72)', blue: 'rgb(74 134 232)' };

	/** Sideways or down, how far a finger goes before a tap is a drag. */
	const DRAG_PX = 6;
	let row = $state<HTMLDivElement>();
	let drag = $state<{ from: Channel; over: Channel; x: number; y: number; moved: boolean } | null>(null);
	let start = { x: 0, y: 0 };
	/** A drag just ended: the click the browser makes of it is not a tap. */
	let dragged = false;

	function set(next: Channels) {
		onchange((e) => {
			if (channelsAtRest(next)) delete e.channels;
			else e.channels = next;
		});
	}
	function choose(next: Channels) {
		set(next);
		oncommit();
	}

	function down(e: PointerEvent, column: Channel) {
		if (e.button !== 0) return;
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		start = { x: e.clientX, y: e.clientY };
		drag = { from: column, over: column, x: 0, y: 0, moved: false };
	}
	function move(e: PointerEvent) {
		if (!drag || !row) return;
		const [x, y] = [e.clientX - start.x, e.clientY - start.y];
		const r = row.getBoundingClientRect();
		const at = Math.floor(((e.clientX - r.left) / r.width) * COLUMNS.length);
		drag = { ...drag, x, y, over: COLUMNS[Math.min(Math.max(at, 0), COLUMNS.length - 1)], moved: drag.moved || Math.hypot(x, y) > DRAG_PX };
	}
	function up() {
		if (!drag) return;
		const { from, over, moved } = drag;
		drag = null;
		if (!moved) return;
		dragged = true;
		setTimeout(() => (dragged = false));
		if (over !== from) choose(tradeChannels(c, from, over));
	}
	/** A tap, Enter, Space or a screen reader's press. */
	function press(column: Channel) {
		if (!dragged) choose(toggleChannel(c, c[column]));
	}
	function key(e: KeyboardEvent, column: Channel) {
		const i = COLUMNS.indexOf(column);
		const to = e.key === 'ArrowRight' ? COLUMNS[i + 1] : e.key === 'ArrowLeft' ? COLUMNS[i - 1] : undefined;
		if (!to) return;
		e.preventDefault();
		choose(tradeChannels(c, column, to));
		// The focus goes with the block.
		(row?.querySelector(`[data-column="${to}"]`) as HTMLElement | null)?.focus();
	}
</script>

<div class="grid gap-3">
	<div bind:this={row} class="grid grid-cols-4 gap-1" role="group" aria-label="Channels">
		{#each COLUMNS as column (column)}
			{@const block = c[column]}
			{@const off = c.off.includes(block)}
			{@const held = drag?.moved && drag.from === column}
			<div class="grid gap-1 rounded-card border p-1 {drag?.moved && drag.over === column ? 'border-pick bg-pick-ground' : 'border-line'}">
				<span class="text-center text-xs text-fg-2">{CHANNEL_NAMES[column]}</span>
				<button
					type="button"
					data-column={column}
					aria-pressed={!off}
					aria-label="{CHANNEL_NAMES[block]} block, in {CHANNEL_NAMES[column]}'s column"
					title="Tap to turn {CHANNEL_NAMES[block].toLowerCase()} {off ? 'on' : 'off'}; drag to another column to trade places"
					class="flex min-h-control touch-none items-center justify-center gap-1 rounded-control border text-sm select-none pointer-fine:text-xs {off ? 'border-dashed border-line text-muted line-through' : 'border-line bg-raised text-fg'} {held ? 'relative z-10 cursor-grabbing' : 'cursor-grab'}"
					style={held ? `transform: translate(${drag!.x}px, ${drag!.y}px)` : undefined}
					onpointerdown={(e) => down(e, column)}
					onpointermove={move}
					onpointerup={up}
					onpointercancel={() => (drag = null)}
					onclick={() => press(column)}
					onkeydown={(e) => key(e, column)}
				>
					<span class="size-2 shrink-0 rounded-full {off ? 'opacity-40' : ''}" style="background: {MARKS[block]}"></span>{CHANNEL_NAMES[block]}
				</button>
			</div>
		{/each}
	</div>
	<div class="flex items-center gap-2">
		<p class="min-w-0 flex-1 text-xs text-fg-2" aria-live="polite">{said.length ? said.join(', ') : 'Every channel in its own place'} <Info term="channel-swap" /></p>
		<!-- The whole tool as it was before it was touched: the blocks, where they change places and the background. -->
		<button type="button" disabled={channelsAtRest(c)} aria-label="Reset channels" class="inline-flex min-h-control min-w-control shrink-0 items-center justify-center rounded-control bg-raised px-2.5 py-1 text-xs text-fg-2 disabled:opacity-40" onclick={() => choose(freshChannels())}>Reset</button>
	</div>

	{#if photosites}
		<div class="flex flex-wrap items-center gap-1" role="radiogroup" aria-label="Where the channels change places">
			<Chip checked={c.stage === 'picture'} onclick={() => choose({ ...c, stage: 'picture' })}>Finished picture</Chip>
			<Chip checked={c.stage === 'photosites'} onclick={() => choose({ ...c, stage: 'photosites' })}>Photosites</Chip>
		</div>
		<Help>Finished picture: after every other tool. Photosites: what the sensor recorded, before the light and colour tools.</Help>
	{/if}

	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Background</p>
	<div class="flex flex-wrap items-center gap-1" role="radiogroup" aria-label="Background">
		<Chip checked={c.fill} onclick={() => choose({ ...c, fill: true })}>Colour</Chip>
		<Chip checked={!c.fill} onclick={() => choose({ ...c, fill: false })}>No fill</Chip>
	</div>
	{#if c.fill}
		<div class="max-w-56">
			<ColorWheel id="background" label="Background" absolute wheel={c.background} onchange={(next) => set({ ...c, background: pickBackdrop(c.background, next) })} {oncommit} />
		</div>
		<Help>Shows where Alpha makes the photo transparent.</Help>
	{:else}
		<Help>Transparent where Alpha is: kept in a PNG or TIFF, black in a JPEG.</Help>
	{/if}
</div>
