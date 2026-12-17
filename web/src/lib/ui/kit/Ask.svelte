<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A question before something is done, the phone's alert: a title, a sentence, a name to type where one is asked (it
opens selected, so typing replaces it), and the answer or Cancel. `danger` for one that deletes. Modal, above
everything; Escape cancels without closing the sheet it was asked from. What it asks besides a name (sections to tick)
goes in `children`. -->
<script lang="ts">
	import { untrack, type Snippet } from 'svelte';
	import Button from './Button.svelte';
	import { selectName } from './select';

	type Props = {
		title: string;
		message?: string;
		/** A name to ask for: the field's label and what it starts as. */
		field?: { label: string; value: string };
		/** The answer's word: "Save", "Keep", "Make it", "Delete 3 versions". */
		confirm: string;
		danger?: boolean;
		/** The answer can't be given yet (nothing ticked). */
		disabled?: boolean;
		onconfirm: (value: string) => void;
		oncancel: () => void;
		children?: Snippet;
	};
	let { title, message, field, confirm, danger = false, disabled = false, onconfirm, oncancel, children }: Props = $props();

	/** The name typed, starting from the one given. */
	let value = $state(untrack(() => field?.value ?? ''));
	const blocked = $derived(disabled || (!!field && !value.trim()));
	const id = `ask-${Math.random().toString(36).slice(2, 8)}`;

	function shown(el: HTMLDialogElement) {
		el.showModal();
		if (!field) el.querySelector<HTMLButtonElement>('button')?.focus();
		return () => el.open && el.close();
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!blocked) onconfirm(value.trim());
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
	aria-labelledby={id}
	class="m-auto w-[min(22rem,calc(100vw-2rem))] rounded-card border border-line bg-panel p-4 text-sm text-fg backdrop:bg-ground/60"
	oncancel={(e) => (e.preventDefault(), oncancel())}
	onkeydown={(e) => e.key === 'Escape' && (e.stopPropagation(), e.preventDefault(), oncancel())}
	onclick={(e) => e.stopPropagation()}
	{@attach shown}
>
	<form class="grid gap-3" onsubmit={submit}>
		<h2 {id} class="text-base font-medium">{title}</h2>
		{#if message}<p class="text-fg-2">{message}</p>{/if}
		{#if children}{@render children()}{/if}
		{#if field}
			<input class="min-h-control min-w-0 rounded-control bg-raised px-2 text-base text-fg" aria-label={field.label} placeholder={field.label} bind:value {@attach selectName} />
		{/if}
		<div class="flex justify-end gap-1.5">
			<Button onclick={oncancel}>Cancel</Button>
			{#if danger}
				<button type="submit" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-danger px-3 text-sm text-ground active:scale-[0.97] disabled:opacity-40" disabled={blocked}>{confirm}</button>
			{:else}
				<Button type="submit" variant="primary" disabled={blocked}>{confirm}</Button>
			{/if}
		</div>
	</form>
</dialog>
