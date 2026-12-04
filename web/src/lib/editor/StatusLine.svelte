<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Whether the edit is saved, as text under the photo's name (docs/UX-PLAN.md, B2): Saved, Saving…, Unsaved, Kept on this
device, Couldn't save. Edits save themselves; tapping the line saves now, or tries a failed save again. -->
<script lang="ts">
	import { saveStatus } from './save-status';
	import type { Editor } from './editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const s = $derived(
		saveStatus({
			readOnly: ed.readOnly,
			write: ed.session.write,
			dirty: ed.session.dirty,
			saving: ed.session.saving,
			failed: ed.session.saveFailed,
			retryIn: ed.session.retryIn,
			offline: ed.session.offline
		})
	);
	const tone = $derived(s.kind === 'failed' || s.kind === 'device' ? 'text-warning' : s.kind === 'saved' ? 'text-fg-2' : 'text-fg');
</script>

{#if s.action}
	<button type="button" class="-my-2 inline-flex min-h-control items-center gap-1 text-left text-xs underline decoration-dotted underline-offset-4 pointer-fine:-my-1 {tone}" title={s.detail} aria-label="{s.text}. {s.detail}" onclick={() => ed.session.commit()}>{s.text}</button>
{:else}
	<span class="text-xs {tone}" role="status" title={s.detail} aria-label="{s.text}. {s.detail}">{s.text}</span>
{/if}
