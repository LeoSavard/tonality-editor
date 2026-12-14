// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): Tonalité NLE's project, as the phone keeps it
 * (`Cut/Project.swift`) and the server reads it (`tonality_video::timeline`). Mirrors `tonality_api::video::timelines`.
 * The storyline's edits are in `storyline.ts`.
 */
import { api } from '$lib/api';
import type { Clip, Codec } from './video';
import type { Timeline } from './storyline';

export * from './storyline';

/** A timeline as the list shows it. */
export type Summary = { id: string; name: string; width: number; height: number; fps: number; items: number; duration: number; updated: number; first: string | null };

/** The frames offered (`timeline::FRAMES`), and the rates. */
export const FRAMES: { size: [number, number]; label: string }[] = [
	{ size: [3840, 2160], label: '4K · 3840 × 2160' },
	{ size: [1920, 1080], label: 'HD · 1920 × 1080' },
	{ size: [2160, 3840], label: '4K upright · 2160 × 3840' },
	{ size: [1080, 1920], label: 'HD upright · 1080 × 1920' }
];
export const RATES = [24, 25, 30, 50, 60];

export async function list(): Promise<Summary[]> {
	return (await (await api('/api/video/timelines')).json()).timelines;
}

export async function create(name: string): Promise<Timeline> {
	return (await api('/api/video/timelines', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name }) })).json();
}

export async function get(id: string): Promise<{ timeline: Timeline; clips: Record<string, Clip> }> {
	return (await api(`/api/video/timelines/${id}`)).json();
}

/** Keep `t`; answered with what the server kept. */
export async function save(t: Timeline): Promise<Timeline> {
	return (await api(`/api/video/timelines/${t.id}`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(t) })).json();
}

export async function remove(id: string): Promise<void> {
	await api(`/api/video/timelines/${id}`, { method: 'DELETE' });
}

/** The timeline exported; its progress is a render's (`follow`), its film `/api/video/renders/{id}/file`. */
export async function exportTimeline(id: string, codec: Codec = 'av1'): Promise<{ jobId: string; file: string }> {
	return (await api(`/api/video/timelines/${id}/export`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ codec }) })).json();
}
