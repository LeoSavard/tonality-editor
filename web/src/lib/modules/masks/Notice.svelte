<!-- SPDX-License-Identifier: Apache-2.0
Under Masks → Add (module `masks`): that the models are still making this photo's masks, or the faces they found. -->
<script lang="ts">
	import type { MaskSet } from './library';

	let { set }: { set: MaskSet | null } = $props();
</script>

{#if set === null}
	<p class="text-xs text-fg-2">Finding the subject, skin, hair and depth in this photo… The first time on a new server takes a few minutes while the models tune themselves to its GPU.</p>
{:else if set.faces.length}
	<p class="text-[11px] text-muted">{set.faces.length} {set.faces.length === 1 ? 'face' : 'faces'} found.</p>
{/if}
