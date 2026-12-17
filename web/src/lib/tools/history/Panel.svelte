<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Versions, snapshots, copies and the look taken elsewhere: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. On a phone, snapshots and new copies come from a version's menu in History, as in
the phone app (docs/UI.md, "The owner's calls of 2026-12-17 on History"): the snapshot bar and New virtual copy give way
to it, and a snapshot is a named version in the tree. -->
<script lang="ts">
	import LookTools from '$lib/ui/LookTools.svelte';
	import HistoryPanel from '$lib/ui/HistoryPanel.svelte';
	import SnapshotsBar from '$lib/ui/SnapshotsBar.svelte';
	import { hasModule } from '$lib/modules';
	import VirtualCopies from '$lib/modules/copies/VirtualCopies.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';
	import type { EditParams } from '$lib/types';
	import { phone } from '$lib/ui/kit/phone.svelte';

	let { ed }: { ed: Editor } = $props();

	const copies = $derived(!!ed.meta && hasModule(ed.capabilities, 'copies'));
	/** A version's look asked for from its menu on a phone, for LookTools to copy or keep as a preset. */
	let lookRequest = $state<{ purpose: 'copy' | 'save'; edit: EditParams; version: string } | null>(null);

	/** Makes a copy named `name`, from version `from` (else the one on screen), and moves to it. */
	async function newCopy(name: string, from?: string) {
		const k = await ed.session.newCopy(ed.key, name, from);
		if (k) location.assign(`/edit/${k}`);
	}
	function askLook(purpose: 'copy' | 'save', id: string, version: string) {
		const n = ed.session.versions?.nodes.find((x) => x.id === id);
		if (n) lookRequest = { purpose, edit: $state.snapshot(n.edit), version };
	}
</script>

<!-- The versions first, so opening History shows them; the look, snapshots and copies after them. -->
{#if ed.session.versions}
	<HistoryPanel history={ed.session.versions} compareId={ed.compare?.id ?? null} busy={ed.session.versionsBusy || ed.session.saving} onopen={(id) => ed.session.openVersion(id)} oncompare={(id) => ed.session.setCompare(id)} onpick={(id, which) => ed.session.pickFrom(id, which)} onlabel={(id, label) => ed.session.labelVersion(id, label)} ondelete={ed.readOnly ? undefined : (id) => ed.session.deleteAfter(id)} copyId={ed.session.copy?.id ?? null} offers={(m) => hasModule(ed.capabilities, m)} onsplit={(id) => { ed.session.setCompare(id); ed.setSplit(true); }} ontake={ed.readOnly ? undefined : (name) => ed.session.snapshot(name)} oncopy={copies && !ed.readOnly ? newCopy : undefined} copyCount={ed.session.copies.length} onlook={ed.edit && ed.meta ? askLook : undefined} />
{:else}
	<p class="text-xs text-fg-2">Loading history…</p>
{/if}
<div class="mt-3 border-t border-line pt-3">
	<!-- The look taken elsewhere: copied, pasted, kept as presets (`$lib/ui/LookTools`). -->
	{#if ed.edit && ed.meta}<LookTools edit={() => $state.snapshot(ed.edit!)} defaults={() => ed.defaults} fileName={ed.meta.fileName} readOnly={ed.readOnly} onchange={ed.update} oncommit={ed.committed} offers={(m) => hasModule(ed.capabilities, m)} request={lookRequest} ondone={() => (lookRequest = null)} />{/if}
	{#if !phone.current}<SnapshotsBar history={ed.session.versions} readOnly={ed.readOnly} ontake={(name) => ed.session.snapshot(name)} onopen={(id) => ed.session.openVersion(id)} onsplit={(id) => { ed.session.setCompare(id); ed.setSplit(true); }} onrename={(id, name) => ed.session.labelVersion(id, name)} />{/if}
	{#if ed.meta && copies}
		<VirtualCopies photoKey={ed.key} fileName={ed.meta.fileName} current={ed.session.copy} copies={ed.session.copies} readOnly={ed.readOnly} offerNew={!phone.current} onnew={(name) => newCopy(name)} onrename={(id, name) => ed.session.renameCopy(ed.key, id, name)} onremove={(id) => ed.session.removeCopy(ed.key, id)} />
	{/if}
</div>
