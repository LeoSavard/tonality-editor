<!-- SPDX-License-Identifier: Apache-2.0
The editor's route: the edit named in the address, and its view. The editor itself is `$lib/editor`. -->
<script lang="ts">
	import { page } from '$app/state';
	import { createEditor } from '$lib/editor/editor.svelte';
	import EditorView from '$lib/editor/EditorView.svelte';

	const ed = createEditor(page.params.key!, () => page.url);
</script>

<EditorView {ed} />
