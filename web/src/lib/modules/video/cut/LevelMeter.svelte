<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline's level meter (module `video-editor`; the owner, 2026-12-21): the whole timeline's sound as it plays,
its left and right, beside the picture on the side away from the hand that holds the controls (Settings,
Handedness). Each bar is the sound's peak, in dB below full scale, from −60 at its foot to 0 at its head, in the
warning colour over −6; a line holds its highest peak a moment, then falls; and the mark over the bars lights where
the sound reached full scale (it would distort in the export), until tapped. Under them, the higher held peak in
dBFS. Read from the page's mix (`mixer.ts`, `meter.ts`). Where the mix can't read the sound (the browser hasn't let it
run yet, or a film couldn't be mixed, or there is no Web Audio here) the bars stand dimmed and the line says so. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import { Channel, dbWords, HOT, share, TICKS } from './meter';
	import type { Player } from './player.svelte';

	type Props = { player: Player | null; playing: boolean };
	let { player, playing }: Props = $props();

	const channels = [new Channel(), new Channel()];
	let bars = $state([
		{ level: -Infinity, held: -Infinity },
		{ level: -Infinity, held: -Infinity }
	]);
	let clipped = $state(false);
	let reading = $state<'on' | 'off' | 'partial' | 'none'>('on');
	let raf = 0;

	function read(now: number) {
		raf = requestAnimationFrame(read);
		if (!player) return;
		reading = player.metering();
		const p = player.mixer.peaks();
		if (!p) {
			for (const c of channels) c.quiet();
		} else {
			channels[0].take(p.left, now);
			channels[1].take(p.right, now);
		}
		bars = channels.map((c) => ({ level: c.level, held: c.held }));
		if (channels.some((c) => c.clipped)) clipped = true;
	}
	$effect(() => {
		if (!playing || !player) return;
		player.mixer.forget();
		raf = requestAnimationFrame(read);
		return () => {
			cancelAnimationFrame(raf);
			// The bars come down once the sound stops; the held peak and the clip mark stay to be read.
			for (const c of channels) c.level = -Infinity;
			bars = channels.map((c) => ({ level: c.level, held: c.held }));
		};
	});
	onDestroy(() => cancelAnimationFrame(raf));

	function clear() {
		clipped = false;
		for (const c of channels) {
			c.clipped = false;
			c.quiet();
		}
		bars = channels.map((c) => ({ level: c.level, held: c.held }));
	}

	const top = $derived(Math.max(bars[0].held, bars[1].held));
	const why = $derived(
		reading === 'off'
			? 'Not measured yet: the browser lets the page read the sound after a tap'
			: reading === 'partial'
				? 'Not all measured: a clip’s sound can’t be read here, and is heard as it is'
				: reading === 'none'
					? 'Not measured: this browser can’t read the sound'
					: ''
	);
	const words = $derived(`Left ${dbWords(bars[0].level)}, right ${dbWords(bars[1].level)} dBFS; peak ${dbWords(top)}${clipped ? ', clipped' : ''}`);
	const pct = (db: number) => `${share(db) * 100}%`;
</script>

<div class="flex h-full w-7 shrink-0 flex-col items-center gap-1 select-none" role="group" aria-label="Sound level" data-meter={reading} title={why || 'The timeline’s sound, left and right, in dBFS'}>
	<button
		type="button"
		class="relative size-2.5 shrink-0 rounded-full after:absolute after:-inset-2 after:content-[''] pointer-coarse:after:-inset-4 {clipped ? 'bg-danger' : 'bg-raised'}"
		aria-label={clipped ? 'The sound clipped: tap to clear' : 'The sound hasn’t clipped'}
		title={clipped ? 'The sound reached full scale (it would distort): tap to clear' : 'Lights if the sound reaches full scale'}
		data-meter-clip={clipped || undefined}
		onclick={clear}
	></button>
	<div class="relative flex min-h-0 w-full flex-1 justify-center gap-0.5 {why ? 'opacity-40' : ''}" role="meter" aria-label={words} aria-valuemin={-60} aria-valuemax={0} aria-valuenow={Number.isFinite(top) ? Math.round(top) : -60} aria-valuetext={why || words}>
		{#each bars as bar, i (i)}
			<div class="relative h-full w-1.5 overflow-hidden rounded-full bg-raised" data-meter-bar={i ? 'right' : 'left'} data-db={Number.isFinite(bar.level) ? bar.level.toFixed(1) : '-inf'}>
				<div class="absolute inset-x-0 bottom-0 bg-fg-2" style:height={pct(Math.min(bar.level, HOT))}></div>
				{#if bar.level > HOT}<div class="absolute inset-x-0 bg-warning" style:bottom={pct(HOT)} style:height="calc({pct(bar.level)} - {pct(HOT)})"></div>{/if}
				{#if Number.isFinite(bar.held)}<div class="absolute inset-x-0 h-0.5 {bar.held > HOT ? 'bg-warning' : 'bg-fg'}" style:bottom="calc({pct(bar.held)} - 1px)"></div>{/if}
			</div>
		{/each}
		{#each TICKS as tick (tick)}
			<div class="pointer-events-none absolute inset-x-0.5 h-px bg-line" style:bottom={pct(tick)} aria-hidden="true"></div>
		{/each}
	</div>
	<span class="h-4 shrink-0 text-xs leading-4 text-fg-2 tabular-nums" aria-hidden="true">{why ? '–' : dbWords(top)}</span>
</div>
