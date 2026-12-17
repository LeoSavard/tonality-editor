<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Home. With module `video`, two zones, Photos and Videos, each opening its page (docs/VIDEO.md, "The pages"), as the
phone's Home does; without it, the photos themselves, as before. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { hasModule, type ModuleCapabilities } from '$lib/modules';
	import Photos from '$lib/ui/Photos.svelte';
	import Zones from '$lib/modules/video/Zones.svelte';

	/** Which modules this server has; until it answers, nothing is drawn, so neither Home flashes before the other. */
	let capabilities = $state<ModuleCapabilities | null>(null);
	onMount(() => {
		fetch('/api/capabilities')
			.then((r) => (r.ok ? r.json() : null))
			.then((c) => (capabilities = c ?? { modules: [] }))
			.catch(() => (capabilities = { modules: [] }));
	});
</script>

{#if capabilities}
	{#if hasModule(capabilities, 'video')}<Zones photos={capabilities.photos !== false} send={!!capabilities.push} />{:else}<Photos />{/if}
{/if}
