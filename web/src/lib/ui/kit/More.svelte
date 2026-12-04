<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
A tool's specialist controls, folded under "More" (docs/UX-PLAN.md, B4): the usual ones first, the rest a tap away.
Whether it is open is remembered per device and per tool. Which controls fold is the owner's to choose, screen by
screen; `name` keeps each fold's memory apart. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let { name, label = 'More', children }: { name: string; label?: string; children: Snippet } = $props();
	const key = () => `tonality.more.${name}`;
	let open = $state(
		(() => {
			try {
				return localStorage.getItem(key()) === '1';
			} catch {
				return false;
			}
		})()
	);
	function toggle(e: Event) {
		open = (e.currentTarget as HTMLDetailsElement).open;
		try {
			localStorage.setItem(key(), open ? '1' : '0');
		} catch {
			// Remembered for this page only.
		}
	}
</script>

<!-- Looks like a submenu (a tool's name in the side panel): the same size, colour and drawn chevron. -->
<details class="group/m border-t border-line/60 pt-1" {open} ontoggle={toggle}>
	<summary class="flex min-h-control cursor-pointer list-none items-center gap-1.5 text-sm font-medium text-fg before:inline-block before:w-3 before:text-fg-2 before:transition-transform before:content-['›'] group-open/m:before:rotate-90">{label}</summary>
	<div class="grid gap-2 pt-1">{@render children()}</div>
</details>
