<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Local adjustments: brush, gradients, colour ranges and the model masks: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import MasksPanel from '$lib/ui/MasksPanel.svelte';
	import MaskLayerControls from '$lib/modules/masks/LayerControls.svelte';
	import MaskNotice from '$lib/modules/masks/Notice.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}
	<MasksPanel
		masks={ed.edit.masks ?? []}
		selected={ed.maskSelected}
		shown={ed.maskShown}
		brush={ed.brush}
		canPaint={!ed.fallback}
		curveLut={ed.maskCurves && ed.maskSelected !== null ? ed.maskCurves.subarray(ed.maskSelected * 4096, (ed.maskSelected + 1) * 4096) : null}
		disabled={ed.readOnly}
		onadd={ed.addMask}
		onremove={ed.removeMask}
		onselect={(i) => { ed.maskSelected = ed.maskSelected === i ? null : i; if (ed.maskSelected === null) ed.brush.mode = 'off'; ed.schedule(); }}
		onchange={ed.setMask}
		oncommit={ed.committed}
		onshow={(on) => { ed.maskShown = on; ed.schedule(); }}
		onbrush={(patch) => { Object.assign(ed.brush, patch); ed.schedule(); }}
		models={!ed.modelMasks ? [] : ed.maskSet ? (ed.maskSet.available ? ed.maskSet.names : []) : (ed.capabilities?.maskNames ?? [])}
		onmodel={ed.addModelMask}
		waiting={ed.maskSet ? [] : ed.maskPending}
		madeBy={ed.maskSet?.madeBy}
		>
		{#snippet notice()}{#if ed.modelMasks}<MaskNotice set={ed.maskSet} asked={ed.maskSetAsked} offered={!!ed.capabilities?.maskNames?.length} missing={ed.maskMissing} onask={ed.askMaskSet} refining={ed.refining} onrefine={ed.refineEdges} onretry={ed.retryMasks} disabled={ed.readOnly} />{/if}{/snippet}
		{#snippet layerExtra(layer, i)}{#if ed.modelMasks}<MaskLayerControls {layer} {i} set={ed.maskSet} disabled={ed.readOnly} onchange={ed.setMask} oncommit={ed.committed} />{/if}{/snippet}
	</MasksPanel>
{/if}
