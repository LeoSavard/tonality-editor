<!-- SPDX-License-Identifier: Apache-2.0
A button of the design kit (docs/UX-PLAN.md, A2.1). Its size is its own business: at least 44 × 44 on a touch screen
(Apple's HIG; Material's 48 dp is the same in CSS pixels at 1×), 32 tall with a mouse, so no screen can make it
smaller than WCAG 2.2's 24. `primary` is the one strong action on a screen; `quiet` sits in a toolbar. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';

	type Props = HTMLButtonAttributes & { variant?: 'primary' | 'secondary' | 'quiet'; children: Snippet };
	let { variant = 'secondary', children, class: extra = '', type = 'button', ...rest }: Props = $props();
	const look = {
		primary: 'bg-fg text-ground font-medium disabled:bg-raised disabled:text-muted-raised',
		secondary: 'bg-raised text-fg disabled:opacity-40',
		quiet: 'text-fg-2 hover:bg-raised disabled:opacity-40'
	};
</script>

<button {type} class="inline-flex min-h-11 min-w-11 items-center justify-center gap-1.5 rounded px-3 text-sm pointer-fine:min-h-8 pointer-fine:min-w-8 {look[variant]} {extra}" {...rest}>
	{@render children()}
</button>
