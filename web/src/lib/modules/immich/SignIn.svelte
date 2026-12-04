<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Sign-in with an Immich API key (module `immich`): the key is checked by Immich and kept, sealed, on the server. -->
<script lang="ts">
	import { page } from '$app/state';

	let apiKey = $state('');
	let error = $state('');
	let busy = $state(false);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = '';
		const r = await fetch('/api/session', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ apiKey }) });
		busy = false;
		if (!r.ok) {
			error = (await r.text()) || 'Sign-in failed.';
			return;
		}
		const next = page.url.searchParams.get('next') ?? '/';
		location.href = next.startsWith('/') ? next : '/';
	}
</script>


<main class="mx-auto flex min-h-dvh max-w-md flex-col justify-center gap-6 bg-ground px-6 py-10 text-fg">
	<div>
		<h1 class="text-xl">Sign in to Tonalité</h1>
		<p class="mt-2 text-sm text-fg-2">Tonalité uses your Immich account. Paste an Immich API key; it's stored encrypted on your server and never kept in this browser.</p>
	</div>
	<form class="grid gap-3" onsubmit={submit}>
		<label class="grid gap-1 text-sm text-fg-2" for="api-key">
			Immich API key
			<input id="api-key" bind:value={apiKey} autocomplete="off" autocapitalize="off" spellcheck="false" class="h-control rounded-control bg-panel px-3 font-mono text-fg outline-none focus:ring-2 focus:ring-fg" required />
		</label>
		{#if error}<p class="text-sm text-danger">{error}</p>{/if}
		<button disabled={busy || !apiKey} class="h-control rounded-control bg-fg font-medium text-ground disabled:opacity-40">{busy ? 'Checking…' : 'Sign in'}</button>
	</form>
	<details class="text-sm text-fg-2">
		<summary class="cursor-pointer text-fg">Create a key in Immich</summary>
		<p class="mt-2">In Immich, open <em>Account settings → API keys → New API key</em> and give it these permissions:</p>
		<ul class="mt-2 list-disc pl-5 font-mono text-xs leading-6">
			<li>user.read</li><li>asset.read</li><li>asset.view</li><li>asset.upload</li><li>asset.update</li><li>stack.create</li>
		</ul>
	</details>
</main>
