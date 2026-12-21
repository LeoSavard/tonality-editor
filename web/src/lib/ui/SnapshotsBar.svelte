<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Snapshots (DESIGN.md §15, "Snapshots"): named versions of this photo's edit, taken in one click, to go back to or
to set beside the edit in the split view. A snapshot is a labelled version in the photo's history, so it is in
the sidecar with everything else and is never folded into a later step. It is taken as "Snapshot N" on the first
tap, and renamed after if wanted. -->
<script lang="ts">
	import type { HistoryState } from '$lib/types';
	import { selectName } from '$lib/ui/kit/select';

	let {
		history,
		readOnly,
		ontake,
		onopen,
		onsplit,
		onrename
	}: { history: HistoryState | null; readOnly: boolean; ontake: (name: string) => Promise<boolean>; onopen: (id: string) => void; onsplit: (id: string) => void; onrename: (id: string, name: string) => void } = $props();

	/** The snapshot being renamed, and the name typed. */
	let renaming = $state<string | null>(null);
	let name = $state('');
	let busy = $state(false);

	const snapshots = $derived((history?.nodes ?? []).filter((n) => n.label).reverse());

	async function take() {
		busy = true;
		await ontake(`Snapshot ${snapshots.length + 1}`);
		busy = false;
	}

	/** Keeps the name typed (on Enter, Rename or leaving the field), unless it is empty or unchanged. */
	function rename(e?: Event) {
		e?.preventDefault();
		const id = renaming;
		renaming = null;
		const was = snapshots.find((s) => s.id === id)?.label;
		if (id && name.trim() && name.trim() !== was) onrename(id, name.trim());
	}

	const pill = 'rounded-full bg-raised px-2.5 py-1 text-fg disabled:opacity-40';
</script>

<div class="mb-3 grid gap-1.5 text-xs">
	<div class="flex flex-wrap items-center gap-1.5">
		<span class="text-fg-2">Snapshots</span>
		<button type="button" class={pill} disabled={readOnly || busy} onclick={take}>{busy ? 'Taking…' : 'Take snapshot'}</button>
	</div>
	{#if snapshots.length}
		<ul class="grid gap-1">
			{#each snapshots as s (s.id)}
				<li class="flex items-center gap-1.5">
					{#if renaming === s.id}
						<form class="flex min-w-0 flex-1 gap-1.5" onsubmit={rename}>
							<label class="sr-only" for="snapshot-name">Snapshot name</label>
							<input id="snapshot-name" class="min-w-0 flex-1 rounded-md bg-raised px-2 py-1 text-fg" bind:value={name} onblur={() => rename()} onkeydown={(e) => e.key === 'Escape' && (renaming = null)} {@attach selectName} />
							<button type="submit" class={pill} disabled={!name.trim()}>Rename</button>
						</form>
					{:else}
						<span class="min-w-0 flex-1 truncate text-fg" title={s.created}>{s.label}{s.id === history?.head ? ' · current' : ''}</span>
						<button type="button" class="px-1.5 text-fg-2" aria-label="Open {s.label}" onclick={() => onopen(s.id)}>Open</button>
						<button type="button" class="px-1.5 text-fg-2" aria-label="{s.label} beside the edit" onclick={() => onsplit(s.id)}>Side by side</button>
						<button type="button" class="px-1.5 text-fg-2" disabled={readOnly} aria-label="Rename {s.label}" onclick={() => ((renaming = s.id), (name = s.label ?? ''))}>Rename</button>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>
