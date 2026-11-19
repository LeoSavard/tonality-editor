<!-- SPDX-License-Identifier: Apache-2.0
An icon button: always named (`label`, for screen readers and as the tooltip), and with the name visible beside the icon
when `show` is set — a touch screen has no hover, so an icon whose meaning isn't obvious shows its word. 44 × 44 on touch,
32 × 32 with a mouse. -->
<script lang="ts">
	import type { HTMLButtonAttributes } from 'svelte/elements';
	import Icon, { type IconName } from './Icon.svelte';

	type Props = HTMLButtonAttributes & { icon: IconName; label: string; show?: boolean; pressed?: boolean; tone?: 'over-photo' | 'panel' };
	let { icon, label, show = false, pressed, tone = 'panel', class: extra = '', type = 'button', ...rest }: Props = $props();
	// Over the photo the button is solid: a translucent one can't promise its contrast on a bright picture.
	const base = $derived(tone === 'over-photo' ? (pressed ? 'bg-fg text-ground' : 'bg-ground text-fg') : pressed ? 'bg-fg text-ground' : 'bg-raised text-fg');
</script>

<button {type} aria-label={show ? undefined : label} aria-pressed={pressed} title={label} class="inline-flex min-h-11 min-w-11 items-center justify-center gap-1.5 rounded-full text-sm disabled:opacity-40 pointer-fine:min-h-8 pointer-fine:min-w-8 {show ? 'px-3' : ''} {base} {extra}" {...rest}>
	<Icon name={icon} />
	{#if show}<span>{label}</span>{/if}
</button>
