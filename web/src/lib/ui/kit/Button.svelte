<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A button of the design kit (docs/STYLE.md): the control height (36 on touch, answering to 44 with layout.css's hit
extension; 32 with a mouse), a squircle. `primary` is the one strong action on a screen, white with dark words: blue is
only for what is chosen (the owner, 2026-12-25; docs/STYLE.md, "States"). `quiet` sits in a bar. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';
	import { PRIMARY } from './look';

	type Props = HTMLButtonAttributes & { variant?: 'primary' | 'secondary' | 'quiet'; children: Snippet };
	let { variant = 'secondary', children, class: extra = '', type = 'button', ...rest }: Props = $props();
	const look = {
		primary: `${PRIMARY} disabled:opacity-40`,
		secondary: 'border border-line bg-raised text-fg disabled:opacity-40',
		quiet: 'text-fg-2 hover:bg-raised disabled:opacity-40'
	};
</script>

<button {type} class="inline-flex min-h-control min-w-control items-center justify-center gap-1.5 rounded-control px-3 text-sm active:scale-[0.97] {look[variant]} {extra}" {...rest}>
	{@render children()}
</button>
