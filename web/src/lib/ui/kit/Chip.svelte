<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A chip: a toggle (`pressed`) or one choice of several (`checked`, inside a `role="radiogroup"`). The control height and
a squircle (docs/STYLE.md); 14 px text. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';
	import { CHOSEN, IDLE } from './look';

	type Props = HTMLButtonAttributes & { pressed?: boolean; checked?: boolean; tone?: 'over-photo' | 'panel'; children: Snippet };
	let { pressed, checked, tone = 'panel', children, class: extra = '', type = 'button', ...rest }: Props = $props();
	const on = $derived(pressed ?? checked ?? false);
</script>

<button
	{type}
	role={checked === undefined ? undefined : 'radio'}
	aria-checked={checked}
	aria-pressed={checked === undefined ? pressed : undefined}
	class="inline-flex min-h-control items-center rounded-control border px-3 text-sm whitespace-nowrap active:scale-[0.97] disabled:opacity-40 pointer-fine:px-2.5 {on ? CHOSEN : tone === 'over-photo' ? 'border-transparent bg-ground/55 text-fg backdrop-blur-sm' : IDLE} {extra}"
	{...rest}
>
	{@render children()}
</button>
