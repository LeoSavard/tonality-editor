<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Versions, snapshots, copies and the look taken elsewhere: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import LookTools from '$lib/ui/LookTools.svelte';
	import HistoryPanel from '$lib/ui/HistoryPanel.svelte';
	import SnapshotsBar from '$lib/ui/SnapshotsBar.svelte';
	import { hasModule } from '$lib/modules';
	import VirtualCopies from '$lib/modules/copies/VirtualCopies.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

<!-- The versions first, so opening History shows them; the look, snapshots and copies after them. -->
{#if ed.session.versions}
	<HistoryPanel history={ed.session.versions} compareId={ed.compare?.id ?? null} busy={ed.session.versionsBusy || ed.session.saving} onopen={(id) => ed.session.openVersion(id)} oncompare={(id) => ed.session.setCompare(id)} onpick={(id, which) => ed.session.pickFrom(id, which)} onlabel={(id, label) => ed.session.labelVersion(id, label)} ondelete={ed.readOnly ? undefined : (id) => ed.session.deleteAfter(id)} copyId={ed.session.copy?.id ?? null} offers={(m) => hasModule(ed.capabilities, m)} />
{:else}
	<p class="text-xs text-fg-2">Loading history…</p>
{/if}
<div class="mt-3 border-t border-line pt-3">
	<!-- The look taken elsewhere: copied, pasted, kept as presets (`$lib/ui/LookTools`). -->
	{#if ed.edit && ed.meta}<LookTools edit={() => $state.snapshot(ed.edit!)} defaults={() => ed.defaults} fileName={ed.meta.fileName} readOnly={ed.readOnly} onchange={ed.update} oncommit={ed.committed} offers={(m) => hasModule(ed.capabilities, m)} />{/if}
	<SnapshotsBar history={ed.session.versions} readOnly={ed.readOnly} ontake={(name) => ed.session.snapshot(name)} onopen={(id) => ed.session.openVersion(id)} onsplit={(id) => { ed.session.setCompare(id); ed.setSplit(true); }} onrename={(id, name) => ed.session.labelVersion(id, name)} />
	{#if ed.meta && hasModule(ed.capabilities, 'copies')}
		<VirtualCopies photoKey={ed.key} fileName={ed.meta.fileName} current={ed.session.copy} copies={ed.session.copies} readOnly={ed.readOnly} onnew={async (name) => { const k = await ed.session.newCopy(ed.key, name); if (k) location.assign(`/edit/${k}`); }} onrename={(id, name) => ed.session.renameCopy(ed.key, id, name)} onremove={(id) => ed.session.removeCopy(ed.key, id)} />
	{/if}
</div>
