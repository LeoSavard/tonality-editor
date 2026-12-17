<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Above the timeline, while something waits (the phone's `WaitingArea`, the owner, 2026-12-16): what the + menu chose,
each piece dragged onto the timeline (held first on a touch screen, as on the phone; with a mouse, after 4 px), the
tracks showing where it would go (`carrying`, the pointer's place). A piece clicked or tapped offers to go into the
storyline or over it at the playhead, or out of the waiting area. While one is carried, it follows the pointer. -->
<script lang="ts">
	import { fade } from '$lib/ui/kit/fade';
	import CutIcon from './CutIcon.svelte';
	import Menu from './Menu.svelte';
	import type { Editor } from './editor.svelte';
	import { time, type Piece } from './model';

	let { editor }: { editor: Editor } = $props();

	/** A press on a piece: where it began, whether it was held long enough (touch) and whether it carries the piece. */
	let press: { piece: Piece; pointer: number; x: number; y: number; touch: boolean; held: boolean; carrying: boolean; timer?: ReturnType<typeof setTimeout> } | null = null;
	/** A drag just ended on this piece: its click is not a tap. */
	let dragged = false;

	function down(e: PointerEvent, piece: Piece) {
		if (e.button !== 0) return;
		const touch = e.pointerType !== 'mouse';
		press = { piece, pointer: e.pointerId, x: e.clientX, y: e.clientY, touch, held: !touch, carrying: false };
		dragged = false;
		if (touch) {
			const p = press;
			p.timer = setTimeout(() => {
				p.held = true;
				navigator.vibrate?.(10);
			}, 250);
		}
	}
	function moved(e: PointerEvent) {
		const p = press;
		if (!p || e.pointerId !== p.pointer) return;
		const far = Math.hypot(e.clientX - p.x, e.clientY - p.y);
		if (!p.carrying) {
			// On a touch screen, moving before the hold is a scroll of the row.
			if (!p.held) {
				if (far > 8) cancel();
				return;
			}
			if (far < 4) return;
			p.carrying = true;
			(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
			editor.playing = false;
		}
		e.preventDefault();
		editor.carrying = { piece: p.piece, x: e.clientX, y: e.clientY };
	}
	function up(e: PointerEvent) {
		const p = press;
		if (!p || e.pointerId !== p.pointer) return;
		clearTimeout(p.timer);
		press = null;
		if (!p.carrying) return;
		dragged = true;
		// The tracks hear the same let-go and take the piece where it is over them; after them, it is let go here.
		setTimeout(() => (editor.carrying = null), 0);
	}
	function cancel() {
		if (press) clearTimeout(press.timer);
		press = null;
		editor.carrying = null;
	}
	/** A click that ends a drag opens nothing. */
	function click(e: MouseEvent) {
		if (!dragged) return;
		dragged = false;
		e.stopPropagation();
		e.preventDefault();
	}
	const detail = (p: Piece) => (p.kind === 'video' ? time(p.seconds) : p.kind === 'title' ? 'Title' : 'Picture');
</script>

{#snippet look(p: Piece)}
	<span class="grid h-10 w-[71px] shrink-0 place-items-center overflow-hidden rounded-photo {p.kind === 'title' ? 'bg-black' : 'bg-raised'}">
		{#if p.kind !== 'title' && editor.thumb(p.key, 0, 160)}
			<img src={editor.thumb(p.key, 0, 160)} alt="" class="size-full object-cover" draggable="false" />
		{:else}
			<CutIcon name={p.kind === 'title' ? 'text' : p.kind === 'picture' ? 'picture' : 'film'} class="size-5 text-fg" />
		{/if}
	</span>
	<span class="grid max-w-28 min-w-0 text-left">
		<span class="truncate text-xs font-medium text-fg">{p.name}</span>
		<span class="text-xs text-fg-2 tabular-nums">{detail(p)}</span>
	</span>
{/snippet}

<section class="grid gap-1" aria-label="Waiting to go on the timeline">
	<div class="flex items-center gap-2">
		<p class="text-xs text-fg-2"><span class="pointer-fine:hidden">Hold one and drag it onto the timeline</span><span class="pointer-coarse:hidden">Drag one onto the timeline, or click it</span></p>
		<button type="button" class="ml-auto inline-flex min-h-control items-center rounded-control px-2 text-xs text-fg-2 hover:bg-raised" aria-label="Clear the waiting area" onclick={() => editor.clearWaiting()}>Clear</button>
	</div>
	<ul class="flex gap-2 overflow-x-auto" {@attach fade}>
		{#each editor.waiting as p, n (p.id)}
			<li
				class="flex shrink-0 touch-pan-x items-center rounded-card border border-line/60 bg-raised select-none {editor.carrying?.piece.id === p.id ? 'opacity-35' : ''}"
				data-testid="waiting.{n}"
				onpointerdown={(e) => down(e, p)}
				onpointermove={moved}
				onpointerup={up}
				onpointercancel={cancel}
				onclickcapture={click}
			>
				<Menu
					label="{p.name}, waiting"
					tone="quiet"
					entries={[
						{ label: 'Put in the storyline', icon: 'film', onclick: () => editor.putInStoryline(p.id) },
						{ label: 'Put over it at the playhead', icon: 'picture', onclick: () => editor.putOver(p.id) },
						{ label: 'Remove from the waiting area', icon: 'bin', onclick: () => editor.unwait(p.id) }
					]}
				>
					<span class="flex items-center gap-1.5 py-1">{@render look(p)}</span>
				</Menu>
				<button type="button" class="grid min-h-control w-7 place-items-center text-fg-2" aria-label="Remove {p.name} from the waiting area" onclick={() => editor.unwait(p.id)}>✕</button>
			</li>
		{/each}
	</ul>
</section>

{#if editor.carrying}
	<!-- The piece being carried, under the pointer. -->
	<div class="pointer-events-none fixed z-50 flex scale-90 items-center gap-1.5 rounded-card border border-line/60 bg-raised p-1 shadow-xl" style="left: {editor.carrying.x}px; top: {editor.carrying.y - 30}px; transform: translate(-50%, -100%)" aria-hidden="true">
		{@render look(editor.carrying.piece)}
	</div>
{/if}
