<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Sync across a selection (DESIGN.md §15, "Presets, copy and paste, sync"): the copied look, or a preset (as it is
chosen), applied to every photo chosen, each saved as a version of its own. Where the photos are Recent's, they can be
taken off it: a second tap on the same button confirms (docs/UI.md, "Interaction rules"); the files stay. -->
<script lang="ts">
	import { applyToPhotos, type BatchResult } from '$lib/state/batch';
	import { describeSections, pasteLook, readLookClipboard } from '$lib/state/look-clipboard';
	import * as presets from '$lib/state/presets';
	import type { Preset } from '$lib/state/presets';

	let { keys, names, ondone, onclear, onremove }: { keys: string[]; names: Record<string, string>; ondone: (changed: string[]) => void; onclear: () => void; onremove?: () => Promise<void> } = $props();
	/** Remove from Recent asked once: the next tap on it removes. Any other change of the selection asks again. */
	let removing = $state(false);
	$effect(() => {
		void keys.length;
		removing = false;
	});

	const clipboard = readLookClipboard();
	let list = $state<Preset[]>([]);
	let presetId = $state('');
	/** The preset last applied, for the line that says so. */
	let applied = $state<Preset | null>(null);
	let busy = $state(false);
	let results = $state<BatchResult[] | null>(null);

	$effect(() => {
		presets.list().then((l) => (list = l)).catch(() => (list = []));
	});

	async function run(change: Parameters<typeof applyToPhotos>[1]) {
		(busy = true), (results = []);
		const done = await applyToPhotos(keys, change, (r) => (results = r));
		busy = false;
		ondone(done.filter((r) => r.ok).map((r) => r.key));
	}

	/** A preset applied as it is chosen; the menu then reads "Apply a preset…" again, so it can be applied again. */
	async function applyPreset(id: string) {
		presetId = id;
		const p = list.find((x) => x.id === id);
		if (!p) return;
		const plain = $state.snapshot(p) as Preset;
		applied = p;
		await run((e) => presets.apply(e, plain));
		presetId = '';
	}
	const failed = $derived(results?.filter((r) => !r.ok) ?? []);
	const pill = 'rounded-full bg-raised px-3 py-1.5 text-fg disabled:opacity-40';
</script>

<div class="sticky bottom-[max(0.75rem,env(safe-area-inset-bottom))] mt-4 grid gap-2 rounded-lg bg-panel p-3 text-sm shadow-lg" role="region" aria-label="Selected photos">
	<div class="flex flex-wrap items-center gap-2">
		<span class="text-fg-2">{keys.length} selected</span>
		<button type="button" class={pill} disabled={busy || !clipboard} title={clipboard ? `${describeSections(clipboard.sections)}, from ${clipboard.from}` : 'Copy a look in the editor first'} onclick={() => { applied = null; run((e) => pasteLook(e)); }}>Paste look</button>
		<label class="sr-only" for="batch-preset">Apply a preset</label>
		<select id="batch-preset" class="min-w-0 rounded-md bg-raised px-2 py-1.5 text-fg" value={presetId} onchange={(e) => applyPreset(e.currentTarget.value)} disabled={busy || !list.length}>
			<option value="">{list.length ? 'Apply a preset…' : 'No presets yet'}</option>
			{#each list as p (p.id)}<option value={p.id} title={describeSections(p.sections)}>{p.name}</option>{/each}
		</select>
		{#if onremove}
			<button
				type="button"
				class="{pill} {removing ? 'text-danger' : ''}"
				disabled={busy}
				title="Takes them off Recent; the photos and their edits stay"
				onclick={async () => {
					if (!removing) return (removing = true);
					busy = true;
					await onremove();
					busy = false;
				}}>{removing ? `Remove ${keys.length}? Tap again` : 'Remove from Recent'}</button
			>
		{/if}
		<button type="button" class="ml-auto text-fg-2 underline underline-offset-4" disabled={busy} onclick={onclear}>Done</button>
	</div>
	{#if results}
		<p class="text-fg-2" aria-live="polite">
			{busy ? `Applying… ${results.length} of ${keys.length}` : `Applied ${applied ? `“${applied.name}” ` : ''}to ${results.length - failed.length} of ${keys.length}.`}
		</p>
		{#each failed as f (f.key)}<p class="text-warning">{names[f.key] ?? f.key}: {f.reason}</p>{/each}
	{/if}
</div>
