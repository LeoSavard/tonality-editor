<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Settings → Account (module `immich`): who is signed in, and signing out. Nothing where there is no sign-in. -->
<script lang="ts">
	import { onMount } from 'svelte';

	let session = $state<{ name: string; email: string; authRequired: boolean } | null>(null);

	onMount(async () => {
		session = await fetch('/api/session')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
	});

	async function signOut() {
		await fetch('/api/session', { method: 'DELETE' });
		location.href = '/signin';
	}
</script>

{#if session?.authRequired}
	<section class="mt-8" aria-labelledby="account-heading">
		<h2 id="account-heading" class="text-sm font-medium">Account</h2>
		<p class="mt-1 text-sm text-fg-2">Signed in as {session.name}{session.email ? ` (${session.email})` : ''}, with your Immich account.</p>
		<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center mt-2 rounded-control bg-raised px-3 py-1.5 text-sm" onclick={signOut}>Sign out</button>
	</section>
{/if}
