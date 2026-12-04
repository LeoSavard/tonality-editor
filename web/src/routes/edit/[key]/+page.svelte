<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The editor's route: the edit named in the address, laid out for this screen. The editor itself is `$lib/editor`; its
tools `$lib/tools`; the layouts `$lib/surfaces`. -->
<script lang="ts">
	import { page } from '$app/state';
	import { createEditor } from '$lib/editor/editor.svelte';
	import EditorSurface from '$lib/surfaces/EditorSurface.svelte';

	const ed = createEditor(page.params.key!, () => page.url);
</script>

<EditorSurface {ed} />
