<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Under the tools while a clip, an overlay or a sound is chosen (the phone's `TimingRow`, the owner, 2026-12-17): a
clip's speed, and the fades over which it comes in and goes out (its picture from and to black, its sound from and to
silence; an overlay's from and to nothing). Each a menu of the phone's choices, pressed where it isn't its default. -->
<script lang="ts">
	import CutIcon from './CutIcon.svelte';
	import Menu from './Menu.svelte';
	import { FADE_CHOICES, SPEED_CHOICES, secondsWords, speedWords } from './model';

	type Props = {
		timing: { speed: number | null; fadeIn: number; fadeOut: number };
		onspeed: (speed: number) => void;
		onfades: (fades: { in?: number; out?: number }) => void;
	};
	let { timing, onspeed, onfades }: Props = $props();

	const fadeEntries = (value: number, set: (v: number) => void) =>
		FADE_CHOICES.map((v) => ({ label: v === 0 ? 'None' : secondsWords(v), checked: Math.abs(v - value) < 1e-6, onclick: () => set(v) }));
</script>

<div class="flex items-center gap-2" role="group" aria-label="Timing">
	{#if timing.speed !== null}
		<Menu
			label="Speed, {speedWords(timing.speed)}"
			pressed={timing.speed !== 1}
			testid="timing.speed"
			entries={SPEED_CHOICES.map((v) => ({ label: speedWords(v), checked: Math.abs(v - (timing.speed ?? 1)) < 1e-6, onclick: () => onspeed(v) }))}
		>
			<CutIcon name="gauge" /><span class="tabular-nums">{speedWords(timing.speed)}</span>
		</Menu>
	{/if}
	<Menu label="Fade in, {timing.fadeIn ? secondsWords(timing.fadeIn) : 'none'}" pressed={timing.fadeIn > 0} testid="timing.fadeIn" entries={fadeEntries(timing.fadeIn, (v) => onfades({ in: v }))}>
		<CutIcon name="fade-in" /><span class="tabular-nums">{timing.fadeIn ? `In ${secondsWords(timing.fadeIn)}` : 'Fade in'}</span>
	</Menu>
	<Menu label="Fade out, {timing.fadeOut ? secondsWords(timing.fadeOut) : 'none'}" pressed={timing.fadeOut > 0} testid="timing.fadeOut" entries={fadeEntries(timing.fadeOut, (v) => onfades({ out: v }))}>
		<CutIcon name="fade-out" /><span class="tabular-nums">{timing.fadeOut ? `Out ${secondsWords(timing.fadeOut)}` : 'Fade out'}</span>
	</Menu>
</div>
