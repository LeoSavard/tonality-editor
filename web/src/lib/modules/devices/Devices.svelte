<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Settings → Devices (module `devices`, docs/DEVICES.md): the phones paired with this server, each with its last use
and a way to remove it, and Connect a phone, which shows a pairing code as a QR code for the phone app to scan. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import FootageSpace from './FootageSpace.svelte';
	import FootageInImmich from './FootageInImmich.svelte';

	/** Mirrors `tonality_api::devices::Listed`. */
	type Device = { id: string; name: string; pairedAt: string; lastUsed: string | null; grants: string[] };
	/** Mirrors `tonality_api::devices::PairingCode`. */
	type Pairing = { code: string; server: string; link: string; qr: string; expiresIn: number };

	let devices = $state<Device[] | null>(null);
	let pairing = $state<Pairing | null>(null);
	let left = $state(0);
	let error = $state('');
	let timer: ReturnType<typeof setInterval> | undefined;

	async function load() {
		devices = await fetch('/api/devices')
			.then((r) => (r.ok ? r.json() : null))
			.catch(() => null);
	}

	function stop() {
		clearInterval(timer);
		timer = undefined;
		pairing = null;
	}

	/** A code, shown until it is used or runs out; the list is asked again every few seconds meanwhile, so the new
	 * phone appears as soon as it has paired. */
	async function connect() {
		error = '';
		const r = await fetch('/api/devices/pairings', { method: 'POST' }).catch(() => null);
		if (!r?.ok) {
			error = r ? await r.text() : 'The server did not answer.';
			return;
		}
		const before = new Set(devices?.map((d) => d.id) ?? []);
		pairing = await r.json();
		left = pairing!.expiresIn;
		clearInterval(timer);
		timer = setInterval(async () => {
			left -= 1;
			if (left <= 0) return stop();
			if (left % 3 === 0) {
				await load();
				if (devices?.some((d) => !before.has(d.id))) stop();
			}
		}, 1000);
	}

	async function remove(d: Device) {
		if (!confirm(`Remove ${d.name}? It will need a new pairing code to use this server again.`)) return;
		const r = await fetch(`/api/devices/${encodeURIComponent(d.id)}`, { method: 'DELETE' }).catch(() => null);
		if (!r?.ok) error = `Couldn't remove ${d.name}.`;
		await load();
	}

	/** Library mode: whether the device may browse and edit this server's photos and films, as here. */
	async function allowLibrary(d: Device, on: boolean) {
		error = '';
		const r = await fetch(`/api/devices/${encodeURIComponent(d.id)}/grants`, {
			method: 'PUT',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ library: on })
		}).catch(() => null);
		if (!r?.ok) error = `Couldn't change what ${d.name} may open.`;
		await load();
	}

	function ago(stamp: string): string {
		const s = (Date.now() - Date.parse(stamp)) / 1000;
		if (!Number.isFinite(s)) return '';
		if (s < 60) return 'just now';
		if (s < 3600) return `${Math.floor(s / 60)} min ago`;
		if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
		return new Date(stamp).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
	}

	const minutes = $derived(`${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}`);

	onMount(load);
	onDestroy(() => clearInterval(timer));
</script>

<section class="mt-8" aria-labelledby="devices-heading">
	<h2 id="devices-heading" class="text-sm font-medium">Devices</h2>
	<p class="mt-1 text-sm text-fg-2">
		Tonalité for iPhone can hand this server the work a phone does poorly: masks from the models, and full-size exports. A photo stays in the
		phone's library; the phone sends a copy for that work, and nothing is written into this server's folders. A device allowed to open this
		server's library also browses and edits its photos and films, on proxies, as here: the edits are the same ones, kept beside the files.
	</p>
	<FootageSpace class="mt-2" editable />
	<FootageInImmich class="mt-3" />
	{#if devices?.length}
		<ul class="mt-3 grid gap-2" aria-label="Paired devices">
			{#each devices as d (d.id)}
				<li class="rounded-card border border-line bg-raised p-3 text-sm">
					<div class="flex items-center justify-between gap-3">
						<span class="min-w-0">
							<span class="block truncate font-medium">{d.name}</span>
							<span class="mt-0.5 block text-xs text-fg-2">Paired {ago(d.pairedAt)} · {d.lastUsed ? `last used ${ago(d.lastUsed)}` : 'not used yet'}</span>
						</span>
						<Button onclick={() => remove(d)} aria-label="Remove {d.name}">Remove</Button>
					</div>
					<label class="mt-2 flex min-h-control items-center gap-2 text-sm">
						<input type="checkbox" checked={d.grants.includes('library')} onchange={(e) => allowLibrary(d, e.currentTarget.checked)} />
						Can open this server's photos and films
					</label>
				</li>
			{/each}
		</ul>
	{:else if devices}
		<p class="mt-3 text-sm text-fg-2">No device is paired with this server.</p>
	{/if}
	{#if pairing}
		<div class="mt-3 rounded-card border border-line bg-raised p-3 text-sm" role="group" aria-label="Pairing code">
			<p>Point your iPhone's camera at this code, then open the link in Tonalité.</p>
			<img class="mx-auto mt-3 size-48 rounded-control bg-white p-1" src="data:image/svg+xml,{encodeURIComponent(pairing.qr)}" alt="A QR code holding the server's address and the pairing code" />
			<p class="mt-3 text-xs text-fg-2">On the iPhone itself, <a class="underline" href={pairing.link}>open this in Tonalité</a>. Or, in Tonalité's Settings → Your server → Pair with a server, enter them by hand:</p>
			<dl class="mt-1 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
				<dt class="text-fg-2">Server</dt>
				<dd class="font-mono break-all select-all">{pairing.server}</dd>
				<dt class="text-fg-2">Code</dt>
				<dd class="font-mono break-all select-all">{pairing.code}</dd>
			</dl>
			<p class="mt-3 text-xs text-fg-2" role="timer">Works once, for {minutes} more.</p>
			<Button class="mt-2" onclick={stop}>Done</Button>
		</div>
	{:else}
		<Button class="mt-3" variant="primary" onclick={connect}>Connect a phone</Button>
	{/if}
	{#if error}<p class="mt-2 text-sm text-warning" role="alert">{error}</p>{/if}
</section>
