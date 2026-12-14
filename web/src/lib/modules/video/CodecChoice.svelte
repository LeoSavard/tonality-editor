<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What a film is encoded as: AV1 or HEVC, a choice of two chips, shown only where this server encodes HEVC (module
`video-formats`, its GPU's encoder); elsewhere nothing, and the film is AV1. The choice is remembered on this device. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import { codecs, rememberCodec, rememberedCodec, type Codec } from './video';

	let { value = $bindable('av1') }: { value?: Codec } = $props();
	let offered = $state<Codec[]>(['av1']);

	onMount(async () => {
		offered = await codecs();
		const kept = rememberedCodec();
		value = offered.includes(kept) ? kept : 'av1';
	});

	function choose(c: Codec) {
		value = c;
		rememberCodec(c);
	}
	const LABELS: Record<Codec, string> = { av1: 'AV1', hevc: 'HEVC' };
</script>

{#if offered.length > 1}
	<div class="mt-3 flex flex-wrap items-center gap-2" role="radiogroup" aria-label="Encoded as">
		{#each offered as c (c)}
			<Chip checked={value === c} onclick={() => choose(c)}>{LABELS[c]}</Chip>
		{/each}
		<span class="text-xs text-muted">{value === 'hevc' ? 'A QuickTime movie, as the phone writes: plays on any Apple device.' : 'Smaller, for the web; older devices may not play it.'}</span>
	</div>
{/if}
