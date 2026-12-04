<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Home → Open from Immich (module `immich`): a photo link pasted from Immich opens that photo here. Shown only to a
signed-in person, since the link is opened with their Immich account. -->
<script lang="ts">
	import { onMount } from 'svelte';

	let signedIn = $state(false);
	let link = $state('');
	let linkError = $state('');

	onMount(async () => {
		const s = await fetch('/api/session')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
		signedIn = !!s?.authRequired;
	});

	const UUID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';

	/**
	 * The photo's own id in an Immich link. Several of Immich's views put the id of whatever was being browsed in
	 * front of it — `/people/<person>/photos/<asset>`, an album, a shared link — so the first id in the link is not
	 * the photo. The one after `/photo/` or `/photos/` is; in a shape this doesn't know, the photo's id is the last
	 * one (`?assetId=`, `?at=`), which is still better than the first.
	 */
	function assetIdIn(url: string): string | undefined {
		const path = url.match(new RegExp(`/photos?/(${UUID})`, 'i'));
		if (path) return path[1];
		const all = url.match(new RegExp(UUID, 'gi'));
		return all?.[all.length - 1];
	}

	function openLink(e: SubmitEvent) {
		e.preventDefault();
		const id = assetIdIn(link);
		if (!id) {
			linkError = "That doesn't look like an Immich photo link. Copy it from the photo's page in Immich.";
			return;
		}
		location.href = `/open?immich=${id}`;
	}
</script>

{#if signedIn}
	<section class="mt-6" aria-labelledby="immich-heading">
		<h2 id="immich-heading" class="text-sm font-medium text-fg-2">Open from Immich</h2>
		<p class="mt-1 text-sm text-fg-2">Paste a photo link from Immich, or share a photo from the Immich app (<a href="/setup" class="underline">on an iPhone, with a shortcut</a>).</p>
		<form class="mt-2 flex gap-2" onsubmit={openLink}>
			<label class="sr-only" for="immich-link">Immich photo link</label>
			<input id="immich-link" bind:value={link} placeholder="https://immich…/photos/…" class="h-control min-w-0 flex-1 rounded-control bg-panel px-3 text-sm outline-none focus:ring-2 focus:ring-fg" />
			<button class="h-control rounded-control bg-fg px-4 text-sm text-ground disabled:opacity-40" disabled={!link}>Open</button>
		</form>
		{#if linkError}<p class="mt-1 text-sm text-danger">{linkError}</p>{/if}
	</section>
{/if}
