<!-- SPDX-License-Identifier: Apache-2.0
A chip: a toggle (`pressed`) or one choice of several (`checked`, inside a `role="radiogroup"`). 44 tall on touch,
28 with a mouse (WCAG 2.2's 24 with room to spare); its text is 14 px on touch and never under 12. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';

	type Props = HTMLButtonAttributes & { pressed?: boolean; checked?: boolean; tone?: 'over-photo' | 'panel'; children: Snippet };
	let { pressed, checked, tone = 'panel', children, class: extra = '', type = 'button', ...rest }: Props = $props();
	const on = $derived(pressed ?? checked ?? false);
</script>

<button
	{type}
	role={checked === undefined ? undefined : 'radio'}
	aria-checked={checked}
	aria-pressed={checked === undefined ? pressed : undefined}
	class="inline-flex min-h-11 items-center rounded-full px-3 text-sm whitespace-nowrap disabled:opacity-40 pointer-fine:min-h-7 pointer-fine:px-2.5 pointer-fine:text-xs {on ? 'bg-fg text-ground' : tone === 'over-photo' ? 'bg-ground text-fg' : 'bg-raised text-fg'} {extra}"
	{...rest}
>
	{@render children()}
</button>
