<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
An icon button: always named (`label`, for screen readers and as the tooltip), and with the name visible beside the icon
when `show` is set — a touch screen has no hover, so an icon whose meaning isn't obvious shows its word. A square of the
control height (docs/STYLE.md). `panel` sits on a panel, `quiet` in a bar, `over-photo` on the photo. -->
<script lang="ts">
	import type { HTMLButtonAttributes } from 'svelte/elements';
	import Icon, { type IconName } from './Icon.svelte';

	type Props = HTMLButtonAttributes & { icon: IconName; label: string; show?: boolean; pressed?: boolean; tone?: 'over-photo' | 'panel' | 'quiet' };
	let { icon, label, show = false, pressed, tone = 'panel', class: extra = '', type = 'button', ...rest }: Props = $props();
	// Over the photo the button lets the photo through (the owner's call, 2026-11-19): the ground's grey at 55 % and a
	// blur behind it, which keeps the icon's contrast on a bright picture while the picture still shows.
	const base = $derived(
		pressed
			? 'border border-pick bg-pick-ground text-fg'
			: tone === 'over-photo'
				? 'border border-transparent bg-ground/55 text-fg backdrop-blur-sm'
				: tone === 'quiet'
					? 'text-fg hover:bg-raised'
					: 'border border-line bg-raised text-fg'
	);
</script>

<button {type} aria-label={show ? undefined : label} aria-pressed={pressed} title={label} class="inline-flex min-h-control min-w-control items-center justify-center gap-1.5 rounded-control text-sm active:scale-[0.97] disabled:opacity-40 {show ? 'px-3' : ''} {base} {extra}" {...rest}>
	<Icon name={icon} class="size-[18px] pointer-fine:size-4" />
	{#if show}<span>{label}</span>{/if}
</button>
