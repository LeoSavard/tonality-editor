// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Where a timeline's footage is fetched from to be shown (module `video-editor`; docs/VIDEO.md, "Timelines"): a
 * clip's preview to play, a frame of it through its edit, and a picture. Plain functions that make URLs.
 */
import type { EditParams } from '$lib/types';
import { posterUrl, type ClipEdit } from './video';

/** A clip's preview, to play (`GET /api/video/clips/{key}/proxy.mp4`): the stored picture, not graded, with its
 *  sound. Ask where it stands first (`proxy`). `own`: the server's own, where Immich's encode would be given and
 *  this browser shows no picture of it (`ownPreview`). */
export const previewUrl = (key: string, own = false) => `/api/video/clips/${key}/proxy.mp4${own ? '?own=1' : ''}`;

/** The widths pictures are asked at: a few, so the browser keeps each and a viewer resized asks for no new one. */
const WIDTHS = [320, 640, 1280, 1920, 2560];

/** A picture of a timeline (in its storyline or over it), `width` pixels wide or the next size up
 *  (`GET /api/video/pictures/{key}/preview`): the still the export lays, as a clip's poster shows its frames. */
export function pictureUrl(key: string, width = 1280): string {
	const w = WIDTHS.find((v) => v >= width) ?? WIDTHS[WIDTHS.length - 1];
	return `/api/video/pictures/${key}/preview?width=${w}`;
}

/** The grade a clip is shown with on a timeline: the piece's own (a storyline clip's or a video's on a lane) where it
 *  has one, an identity one too (as it came: the server develops nothing for it), else the clip's (an old edit's,
 *  its still's edit). docs/VIDEO.md, "A clip's grade". */
export function gradeOf(own: { edit: ClipEdit; grade: EditParams | null } | undefined, piece?: Record<string, unknown> | null): EditParams | null {
	return ((piece ?? (own?.edit.still ? own.grade : own?.edit.grade)) ?? null) as EditParams | null;
}

/** A frame of a clip through its edit at `at` seconds into the film, graded as the timeline shows it (the piece's
 *  own grade sent with it, where it has one), its long edge `longEdge` pixels: what the viewer shows while paused,
 *  and the tracks' thumbnails. */
export function frameUrl(key: string, own: { edit: ClipEdit; grade: EditParams | null }, at: number, longEdge = 1280, pieceGrade?: Record<string, unknown> | null): string {
	return posterUrl(key, own.edit, gradeOf(own, pieceGrade), Math.max(at, 0), longEdge, pieceGrade != null);
}
