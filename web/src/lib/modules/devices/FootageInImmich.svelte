<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Footage in Immich (modules `devices`, `immich` and `video`, `GET`/`PUT /api/devices/footage/immich`; docs/DEVICES.md,
"Footage in Immich"): whether the videos a phone brings in from Photos or Files, and the films developed from its takes,
go to each person's own Immich rather than the videos folder. Off unless chosen; the administrator's to change, over
`[devices] videos_in_immich`. Nothing where there is no Immich, or no such module. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';

	type Setting = { on: boolean; setHere: boolean; config: boolean; available: boolean; mayChange: boolean };

	let { class: klass = '' }: { class?: string } = $props();
	let setting = $state<Setting | null>(null);
	let saving = $state(false);
	let error = $state('');

	onMount(async () => {
		try {
			const r = await fetch('/api/devices/footage/immich');
			setting = r.ok ? await r.json() : null;
		} catch {
			setting = null;
		}
	});

	async function set(on: boolean | null) {
		saving = true;
		error = '';
		try {
			const r = await fetch('/api/devices/footage/immich', {
				method: 'PUT',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({ on })
			});
			if (!r.ok) throw new Error((await r.text()) || r.statusText);
			setting = await r.json();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		saving = false;
	}
</script>

{#if setting?.available}
	<div class="text-sm {klass}">
		<label class="flex min-h-control items-center gap-2">
			<input type="checkbox" aria-describedby="footage-immich-hint" checked={setting.on} disabled={!setting.mayChange || saving} onchange={(e) => set(e.currentTarget.checked)} />
			Send phone videos to Immich
		</label>
		<p id="footage-immich-hint" class="mt-1 text-xs text-muted">
			A video brought in from a phone's Photos or Files, and each film developed from a take, go into its person's own Immich library, filed there
			as Immich files everything sent to it. A take's mosaic and its other files stay in the videos folder; its films are still opened, steadied and
			cut here. Off: they are filed in the videos folder.
		</p>
		{#if setting.mayChange && setting.setHere}
			<Button class="mt-1" type="button" disabled={saving} onclick={() => set(null)}>Use the configuration's ({setting.config ? 'on' : 'off'})</Button>
		{/if}
		{#if error}<p class="mt-1 text-sm text-warning" role="alert">{error}</p>{/if}
	</div>
{/if}
