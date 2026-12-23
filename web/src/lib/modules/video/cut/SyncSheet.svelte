<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What Sync audio found (docs/AUDIO-SYNC.md, §6; the phone's `SyncSheet`): a line a clip, how sure the match is in a
plain word, each check of the series with what it found, and, for a match the checks weren't sure of, a button that
lays it all the same, to be judged by ear. Sure and likely matches are laid already; Undo takes them back. -->
<script lang="ts">
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import type { Editor, SyncLine } from './editor.svelte';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();

	const word = (l: SyncLine) => (l.state === 'failed' ? 'Not synced' : l.report?.verdict === 'sure' ? 'Sure' : l.report?.verdict === 'likely' ? 'Likely' : 'Unsure');
	const mark = (pass: boolean | null) => (pass === null ? '–' : pass ? '✓' : '✕');
	const said = (pass: boolean | null) => (pass === null ? 'Not checked' : pass ? 'Passed' : 'Failed');
</script>

<Sheet title="Sync audio" {onclose}>
	<ul class="grid gap-3" data-testid="video.sync.lines">
		{#each editor.synced ?? [] as line, i (i)}
			<li class="grid gap-2 rounded-card bg-raised p-3" data-state={line.state}>
				<div class="flex items-baseline gap-2">
					<span class="min-w-0 flex-1 truncate text-sm font-medium">{line.name}</span>
					<span class="shrink-0 text-xs {line.state === 'failed' ? 'text-danger' : line.state === 'unsure' ? 'text-warning' : 'text-fg-2'}">{word(line)}{line.state === 'laid' ? ' · synced' : ''}</span>
				</div>
				{#if line.why}<p class="text-sm text-fg-2">{line.why}</p>{/if}
				{#if line.report}
					<ul class="grid gap-1">
						{#each line.report.checks as c (c.id)}
							<li class="flex gap-2 text-xs text-fg-2"><span class="w-3 shrink-0 text-center {c.pass === false ? 'text-warning' : ''}" role="img" aria-label={said(c.pass)}>{mark(c.pass)}</span><span>{c.words}</span></li>
						{/each}
					</ul>
				{/if}
				{#if line.state === 'unsure'}
					<div class="flex items-center justify-end gap-2">
						<span class="min-w-0 flex-1 text-xs text-fg-2">Not sure enough to lay it without asking.</span>
						<Button onclick={() => editor.useSynced(line)}>Use it</Button>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
	<p class="mt-3 text-xs text-fg-2">A synced sound is moved, whole, to line up with its clip; the clip’s own sound stays, muted. A sound already lined up with one clip stays for the next: that clip moves to it, onto a lane if it was in the storyline. Undo takes it back.</p>
</Sheet>
