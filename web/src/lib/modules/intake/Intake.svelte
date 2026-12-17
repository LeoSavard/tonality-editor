<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Home → a photo from this device (module `intake`): uploaded into the editing folder, or with the module `immich` into
the Immich library, then opened like any other; and the editing folder's own photos, which is the one place a photo can be taken out of it.
Renders nothing where there is neither a library nor an editing folder. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '$lib/api';
	import { destinations, importPhoto, loadFolder, type Destination, type Folder, type FolderItem } from './intake';
	import { keepList } from '$lib/editor/photo-list';

	let folder = $state<Folder | null>(null);
	onMount(async () => (folder = await loadFolder()));
	const where = $derived(destinations(folder));

	/** The file (`FolderItem.at`) whose Remove button is armed: removing takes two taps, and the first one only says so. */
	let armed = $state<string | null>(null);
	let armedTimer: ReturnType<typeof setTimeout> | undefined;
	/** The full-folder message stands between the import button and the file picker. */
	let blocked = $state(false);
	let folderBusy = $state('');
	let intakeName = $state('');
	let intakeError = $state('');
	let dragging = $state(false);
	/** Size, whether it has been exported, and Remove, under each imported thumbnail. Off by default; the
	 *  full-folder message turns it on, since that is where the answer to it is. */
	let moreInfo = $state(false);

	function arm(at: string) {
		clearTimeout(armedTimer);
		armed = at;
		// A tap that was meant for something else shouldn't leave a loaded button behind.
		armedTimer = setTimeout(() => (armed = null), 4000);
	}

	async function remove(item: FolderItem) {
		clearTimeout(armedTimer);
		armed = null;
		folderBusy = item.at;
		try {
			await api(`/api/intake/folder/${item.assetKey}`, { method: 'DELETE' });
			// The home page's Recent list held it too.
			location.reload();
		} catch (e) {
			intakeError = e instanceof Error ? e.message : String(e);
		}
		folderBusy = '';
	}

	const mb = (n: number) => `${(n / 1e6).toFixed(1)} MB`;

	/**
	 * Where an imported photo goes. On a desktop the library when there is one; on a phone the editing folder where
	 * there is one: a photo from the phone is one being worked on.
	 */
	let intakeTo = $state<Destination>(typeof matchMedia !== 'undefined' && matchMedia('(pointer: coarse)').matches ? 'folder' : 'immich');
	/** One destination needs no question asked. */
	const destination = $derived(where.includes(intakeTo) ? intakeTo : where[0]);
	const folderName = $derived(folder?.name ?? 'the editing folder');

	async function intake(file: File) {
		intakeName = file.name;
		intakeError = '';
		try {
			location.href = `/edit/${await importPhoto(file, destination)}${location.search}`;
		} catch (e) {
			intakeError = e instanceof Error ? e.message : String(e);
			intakeName = '';
		}
	}

	function chosen(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		// Cleared so choosing the same file twice in a row still fires a change event.
		input.value = '';
		if (file) intake(file);
	}

	let picker = $state<HTMLInputElement | null>(null);

	/**
	 * Is there room for one more? Only the editing folder is bounded, so a library import is never stopped. The
	 * server asks the same question when the bytes arrive; this is so the answer comes before the file picker
	 * rather than after a photo has been chosen and uploaded.
	 */
	const noRoom = $derived(destination === 'folder' && !!folder?.full);

	/** The import button: the message first when the folder is full, the picker only once it is dismissed. */
	function choose() {
		if (noRoom) {
			blocked = true;
			moreInfo = true;
			return;
		}
		picker?.click();
	}

	/** Dismissing the message is the consent: what goes is named in it, and the import takes it. */
	function proceedAnyway() {
		blocked = false;
		picker?.click();
	}

	function dropped(e: DragEvent) {
		e.preventDefault();
		dragging = false;
		if (noRoom) {
			blocked = true;
			moreInfo = true;
			return;
		}
		const file = e.dataTransfer?.files?.[0];
		if (file) intake(file);
	}
</script>

{#if where.length}
	<section class="mt-6" aria-labelledby="intake-heading">
		<h2 id="intake-heading" class="text-sm font-medium text-fg-2">From this device</h2>
		<div
			role="group"
			aria-label="Import a photo"
			class="mt-2 rounded border border-dashed p-4 text-sm {dragging ? 'border-fg bg-panel' : 'border-line'}"
			ondragover={(e) => (e.preventDefault(), (dragging = true))}
			ondragleave={() => (dragging = false)}
			ondrop={dropped}
		>
			{#if intakeName}
				<p role="status">
					Adding <span class="font-mono">{intakeName}</span>
					to {destination === 'folder' ? folderName : 'your library'}…
				</p>
			{:else}
				<input bind:this={picker} id="intake-file" type="file" class="sr-only" tabindex="-1" aria-hidden="true" onchange={chosen} />
				<button type="button" class="h-control rounded-control bg-raised px-4" onclick={choose}>Import a photo</button>
				<span class="ml-2 text-fg-2">or drop one here</span>
				{#if where.length > 1}
					<fieldset class="mt-3 flex gap-1 text-xs">
						<legend class="sr-only">Where the photo goes</legend>
						{#each [{ v: 'immich', label: 'Into my library' }, { v: 'folder', label: folder?.name ?? 'Editing folder' }] as o (o.v)}
							<label class="cursor-pointer rounded-full px-2.5 py-1 {destination === o.v ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}">
								<input type="radio" class="sr-only" name="intake-to" value={o.v} checked={destination === o.v} onchange={() => (intakeTo = o.v as Destination)} />
								{o.label}
							</label>
						{/each}
					</fieldset>
				{/if}
				<p class="mt-1 text-xs text-fg-2">
					{#if destination === 'immich'}It goes into your Immich library first, then opens in the editor.
					{:else}It is written to <span class="font-mono">{folderName}</span> and opens in the editor. Immich never sees it.{/if}
				</p>
			{/if}
		</div>
		{#if blocked && folder?.configured}
			<!-- The folder is full. Nothing is chosen, uploaded or deleted until this is answered: the point of
			     saying it here is that the photo hasn't been picked yet, so backing out costs nothing. -->
			<div role="alertdialog" aria-labelledby="full-title" class="mt-2 rounded border border-muted bg-panel p-3 text-sm">
				<p id="full-title" class="font-medium">{folder.name ?? 'The editing folder'} is full — {folder.items?.length ?? 0} of {folder.limit}.</p>
				{#if folder.nextOut}
					<p class="mt-1 text-fg-2">
						Importing another photo will remove <span class="font-mono">{folder.nextOut}</span>, the oldest one you have already exported. The
						exported file is unaffected; what goes is the original in this folder, and its edits with it.
					</p>
					<div class="mt-2 flex flex-wrap gap-2">
						<button type="button" class="h-9 rounded bg-raised px-3" onclick={proceedAnyway}>Remove it and import</button>
						<button type="button" class="h-9 rounded px-3 text-fg-2 underline underline-offset-4" onclick={() => (blocked = false)}>Cancel</button>
					</div>
				{:else}
					<p class="mt-1 text-fg-2">
						Nothing in it has been exported yet, so there is no photo Tonalité is willing to remove for you — each one is the only copy of its
						own work. Export what you want to keep, or remove one below.
					</p>
					<div class="mt-2">
						<button type="button" class="h-9 rounded px-3 text-fg-2 underline underline-offset-4" onclick={() => (blocked = false)}>Close</button>
					</div>
				{/if}
			</div>
		{/if}
		{#if intakeError}<p class="mt-2 text-sm text-danger">{intakeError}</p>{/if}

		{#if folder?.configured}
			<!-- The imported photos, one row of thumbnails high. The folder is bounded, so this is also the only place
			     a photo can be taken out of it — behind More info, which is off by default. -->
			<div class="mt-6 mb-3 flex items-baseline gap-2">
				<h3 class="text-sm font-medium text-fg-2">Imported</h3>
				<span class="text-xs text-fg-2">{#if folder.limit}{folder.items?.length ?? 0} of {folder.limit}{folder.full ? ', full' : ''}{:else}{folder.items?.length ?? 0} {folder.items?.length === 1 ? 'photo' : 'photos'}{/if}</span>
				{#if folder.items?.length}
					<button type="button" aria-pressed={moreInfo} class="ml-auto text-xs text-fg-2 underline underline-offset-4" onclick={() => (moreInfo = !moreInfo)}>
						{moreInfo ? 'Less' : 'More'} info
					</button>
				{/if}
			</div>
			{#if folder.items?.length}
				<ul class="flex gap-3 overflow-x-auto pb-1">
					<!-- Keyed by the file, not the photo: the same bytes under two names are two files with one asset key, and
					     a duplicate key throws, taking the whole section — the import button with it. -->
					{#each folder.items as f (f.at)}
						<li class="w-40 shrink-0 overflow-hidden rounded bg-panel sm:w-[calc((100%-2.25rem)/4)]">
							<a href="/edit/{f.assetKey}" class="block hover:bg-raised" onclick={() => keepList({ items: (folder?.items ?? []).map((x) => ({ key: x.assetKey, name: x.fileName })) })}>
								<img src="/api/assets/{f.assetKey}/thumb" alt="" class="aspect-[3/2] w-full bg-raised object-cover" loading="lazy" />
								<span class="block truncate p-2 text-sm">{f.fileName}</span>
							</a>
							{#if moreInfo}
								<div class="flex items-center gap-2 px-2 pb-2 text-xs">
									<span class="text-fg-2">{mb(f.bytes)}</span>
									{#if f.exported}
										<span class="rounded-full bg-raised px-1.5 py-0.5 text-fg-2" title="A render of this photo exists elsewhere, so it is the first one removed when room is needed">exported</span>
									{/if}
									<button
										type="button"
										class="inline-flex min-h-control min-w-control items-center justify-center ml-auto rounded-control px-2 py-0.5 {armed === f.at ? 'bg-danger text-ground' : 'bg-raised text-fg-2'}"
										disabled={folderBusy === f.at}
										aria-label={armed === f.at ? `Confirm removing ${f.fileName} from the folder` : `Remove ${f.fileName} from the folder`}
										onclick={() => (armed === f.at ? remove(f) : arm(f.at))}>{folderBusy === f.at ? 'Removing…' : armed === f.at ? 'Remove?' : 'Remove'}</button
									>
								</div>
							{/if}
						</li>
					{/each}
				</ul>
				{#if moreInfo}
					<p class="mt-2 text-xs text-fg-2">
						Removing takes two taps and deletes the original and its edits from this folder. Anything you have exported is already elsewhere and
						is not touched.
					</p>
				{/if}
			{:else}
				<p class="text-sm text-muted">A photo imported into this folder appears here.</p>
			{/if}
		{/if}
	</section>
{/if}
