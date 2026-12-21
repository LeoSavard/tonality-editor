<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Send footage: a folder from this computer sent to the server (modules `devices` and `video`; `$lib/modules/push`). -->
<script lang="ts">
	import Send from '$lib/modules/push/Send.svelte';
</script>

<Send back="/" />
