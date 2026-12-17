<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A history's versions, newest first, drawn as a tree: the line through the current version is the leftmost lane, and
each branch (an older version edited again, or another device saving at the same time) gets a lane of its own, a line
joining each version to the one it was made from. The photo's History (HistoryPanel) and a timeline's (the timeline
page) draw theirs with it, as the iPhone app's do with its VersionTreeList; what a row says is theirs (`row`). A tap
selects a version (again: unselects it), for its actions, which open right under its row where `actions` is given, the
rows below moving down to make room; a double tap opens it (`onopen`). On a phone (`$lib/ui/kit/phone`), where `menu` is
given, it is the phone app's (`VersionTreeList.swift`): a tap opens a version, and its ⋯, or a long press on its row,
opens its menu (docs/UI.md, "The owner's calls of 2026-12-17 on History"). -->
<script lang="ts" generics="N extends { id: string; parent?: string | null; kind?: string }">
	import type { Snippet } from 'svelte';
	import ActionMenu, { type MenuEntry } from './kit/ActionMenu.svelte';
	import Icon from './kit/Icon.svelte';
	import { phone } from './kit/phone.svelte';

	type Props = {
		/** Oldest first: a version always comes after the one it was made from. */
		nodes: N[];
		head: string;
		selected: string | null;
		onselect: (id: string | null) => void;
		/** What a version's row says. */
		row: Snippet<[N]>;
		/** The selected version's actions, drawn under its row. */
		actions?: Snippet<[N]>;
		/** A double tap on a row: open that version; on a phone, a tap. */
		onopen?: (id: string) => void;
		/** On a phone, a version's menu, from its ⋯ or a long press, in place of `actions`. */
		menu?: (n: N) => MenuEntry[];
		/** The ⋯'s name for a version, for screen readers: "What to do with Clip 2 trimmed". */
		menuLabel?: (n: N) => string;
	};
	let { nodes, head, selected, onselect, row, actions, onopen, menu, menuLabel = () => 'What to do with this version' }: Props = $props();

	/** The phone's way: a tap opens, the ⋯ and a long press give the menu, nothing opens under a row. */
	const phoneWay = $derived(!!menu && phone.current);
	/** The version whose menu is open, and the ⋯ it hangs from. */
	let menuOf = $state<{ node: N; anchor: HTMLElement } | null>(null);
	/** Each row's ⋯, by version, for the menu a long press opens. */
	const dots = new Map<string, HTMLElement>();
	function dotsOf(el: HTMLElement, id: string) {
		dots.set(id, el);
		return () => dots.get(id) === el && dots.delete(id);
	}

	/** A long press on a row (half a second, the finger still) opens its menu, as the phone's press and hold. */
	const HOLD_MS = 500;
	const HOLD_SLOP = 10;
	let hold: { id: string; x: number; y: number; timer: ReturnType<typeof setTimeout> } | null = null;
	/** The long press opened the menu: the click its release makes doesn't open the version too. */
	let held = false;
	function pressStart(e: PointerEvent, n: N) {
		if (!phoneWay || (e.pointerType === 'mouse' && e.button !== 0)) return;
		pressEnd();
		held = false;
		hold = { id: n.id, x: e.clientX, y: e.clientY, timer: setTimeout(() => ((held = true), (hold = null), showMenu(n)), HOLD_MS) };
	}
	function pressMove(e: PointerEvent) {
		if (hold && Math.hypot(e.clientX - hold.x, e.clientY - hold.y) > HOLD_SLOP) pressEnd();
	}
	function pressEnd() {
		if (hold) clearTimeout(hold.timer);
		hold = null;
	}
	function showMenu(n: N) {
		const anchor = dots.get(n.id);
		if (anchor) menuOf = { node: n, anchor };
	}

	const ROW = 60;
	const LANE = 14;
	const DOT = 5;
	/** The most of the panel's width the lanes may take: past it they draw closer together, so a history with many
	 *  branches keeps its rows readable. */
	const GRAPH_SHARE = 0.3;

	let panelWidth = $state(320);
	/** The height the selected version's actions take under its row: the rows after it move down by as much. */
	let gap = $state(0);
	/** The last tap, to tell a double tap: which row, and when. */
	let lastTap = { id: '', at: 0 };
	const DOUBLE_TAP_MS = 400;

	/**
	 * Scrolls what just opened into view, once the rows below have made room for it — and once a double tap could
	 * have come, so the row doesn't move from under its second tap.
	 */
	function reveal(el: HTMLElement) {
		const t = setTimeout(() => el.isConnected && el.scrollIntoView({ block: 'nearest', behavior: 'smooth' }), DOUBLE_TAP_MS);
		return () => clearTimeout(t);
	}

	function tap(id: string) {
		if (phoneWay) {
			if (held) held = false;
			else onopen?.(id);
			return;
		}
		const now = performance.now();
		const double = !!onopen && lastTap.id === id && now - lastTap.at < DOUBLE_TAP_MS;
		lastTap = double ? { id: '', at: 0 } : { id, at: now };
		if (double) {
			// The first tap selected it, the second would unselect it: it stays selected, and opens.
			onselect(id);
			onopen(id);
		} else onselect(selected === id ? null : id);
	}

	/** Lanes: the current version's ancestry is lane 0; a node's first child continues its lane, the rest branch. */
	const graph = $derived.by(() => {
		const byId = new Map(nodes.map((n) => [n.id, n]));
		const order = new Map(nodes.map((n, i) => [n.id, i]));
		const children = new Map<string, N[]>();
		for (const n of nodes) if (n.parent && byId.has(n.parent)) children.set(n.parent, [...(children.get(n.parent) ?? []), n]);
		const current = new Set<string>();
		for (let at: N | undefined = byId.get(head); at; at = at.parent ? byId.get(at.parent) : undefined) current.add(at.id);

		const lane = new Map<string, number>();
		let lanes = 0;
		const stack: [N, number][] = nodes.filter((n) => !n.parent || !byId.has(n.parent)).map((n) => [n, lanes++] as [N, number]);
		stack.reverse();
		while (stack.length) {
			const [n, l] = stack.pop()!;
			lane.set(n.id, l);
			const kids = [...(children.get(n.id) ?? [])].sort((a, b) => Number(current.has(b.id)) - Number(current.has(a.id)) || order.get(a.id)! - order.get(b.id)!);
			kids.forEach((k, i) => stack.push([k, i === 0 ? l : lanes++]));
		}

		const rows = [...nodes].reverse();
		const row = new Map(rows.map((n, i) => [n.id, i]));
		const step = Math.max(2, Math.min(LANE, (panelWidth * GRAPH_SHARE - LANE) / Math.max(lanes - 1, 1)));
		const x = (l: number) => LANE / 2 + l * step;
		/** Where row `r` starts: after the selected row, below its actions. */
		const open = actions && !phoneWay && selected !== null ? (row.get(selected) ?? -1) : -1;
		const top = (r: number) => r * ROW + (open >= 0 && r > open ? gap : 0);
		const y = (r: number) => top(r) + ROW / 2;
		const edges = nodes
			.filter((n) => n.parent && row.has(n.parent))
			.map((n) => {
				const [x1, y1, x2, y2] = [x(lane.get(n.id)!), y(row.get(n.id)!), x(lane.get(n.parent!)!), y(row.get(n.parent!)!)];
				const d = x1 === x2 ? `M${x1},${y1}V${y2}` : `M${x1},${y1}V${y2 - ROW / 2}C${x1},${y2 - ROW / 4} ${x2},${y2 - ROW / 4} ${x2},${y2}`;
				return { d, main: current.has(n.id) };
			});
		return { rows, lane, edges, width: x(Math.max(lanes - 1, 0)) + LANE / 2, x, y, top, open, height: rows.length * ROW + (open >= 0 ? gap : 0) };
	});
</script>

<div class="relative overflow-hidden" style:height="{graph.height}px" bind:clientWidth={panelWidth}>
	<svg class="pointer-events-none absolute top-0 left-0" width={graph.width} height={graph.height} aria-hidden="true">
		{#each graph.edges as e, i (i)}
			<path d={e.d} fill="none" stroke="currentColor" stroke-width="1.5" class={e.main ? 'text-fg-2' : 'text-muted'} />
		{/each}
		{#each graph.rows as n, r (n.id)}
			<circle
				cx={graph.x(graph.lane.get(n.id) ?? 0)}
				cy={graph.y(r)}
				r={n.id === head ? DOT + 1 : DOT}
				class={n.id === head ? 'fill-fg' : n.kind === 'auto' ? 'fill-panel stroke-fg-2' : 'fill-fg-2'}
				stroke-width="1.5"
			/>
		{/each}
	</svg>
	{#each graph.rows as n, r (n.id)}
		<button
			type="button"
			class="absolute flex min-w-0 touch-manipulation flex-col justify-center overflow-hidden rounded pr-2 text-left {phoneWay ? 'right-11 select-none [-webkit-touch-callout:none]' : 'right-0'} {selected === n.id && !phoneWay ? 'bg-raised' : n.id === head && phoneWay ? 'bg-raised/60' : 'hover:bg-raised/60'}"
			style:top="{graph.top(r)}px"
			style:height="{ROW}px"
			style:left="{graph.width + 6}px"
			aria-current={n.id === head ? 'true' : undefined}
			aria-expanded={phoneWay ? undefined : selected === n.id}
			onclick={() => tap(n.id)}
			onpointerdown={(e) => pressStart(e, n)}
			onpointermove={pressMove}
			onpointerup={pressEnd}
			onpointercancel={pressEnd}
			onpointerleave={pressEnd}
			oncontextmenu={(e) => {
				// A long press on a touch screen, or a right click: the menu, never the browser's own.
				if (!phoneWay) return;
				e.preventDefault();
				if (menuOf?.node.id !== n.id) ((held = !!hold), pressEnd(), showMenu(n));
			}}
		>
			{@render row(n)}
		</button>
		{#if phoneWay}
			<button
				type="button"
				class="absolute right-0 inline-flex min-h-control min-w-control items-center justify-center rounded-control text-fg-2 hover:bg-raised"
				style:top="{graph.top(r) + ROW / 2}px"
				style:translate="0 -50%"
				aria-label={menuLabel(n)}
				title={menuLabel(n)}
				aria-haspopup="menu"
				aria-expanded={menuOf?.node.id === n.id}
				onclick={() => (menuOf?.node.id === n.id ? (menuOf = null) : showMenu(n))}
				{@attach (el) => dotsOf(el, n.id)}
			>
				<Icon name="more" />
			</button>
		{/if}
		{#if actions && r === graph.open}
			<div class="absolute right-0" style:top="{(r + 1) * ROW}px" style:left="{graph.width + 6}px" bind:clientHeight={gap} {@attach reveal}>
				{@render actions(n)}
			</div>
		{/if}
	{/each}
</div>
{#if menuOf && menu}
	<ActionMenu label={menuLabel(menuOf.node)} entries={menu(menuOf.node)} anchor={menuOf.anchor} onclose={() => (menuOf = null)} />
{/if}
