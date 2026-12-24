// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor's tools as data: what each is called, which group it sits in, which module it needs and which glossary
// entries its ⓘ links to. Plain data with no imports, so the smoke scripts and the release check read the same
// list the editor draws (web/scripts/*.mjs import this file directly). Each tool's panel is in
// `$lib/tools/<id>/Panel.svelte`; `$lib/tools/registry.ts` pairs the two and filters by what the server offers.

/** A tool of the editor: one section of controls. */
export type ToolId = 'crop' | 'rendering' | 'light' | 'presence' | 'curve' | 'wb' | 'color' | 'grading' | 'lut' | 'mono' | 'channels' | 'depth' | 'detail' | 'retouch' | 'lens' | 'masks' | 'history';

/** A group of tools: one entry of the phone's tool strip, one heading of the desktop panel. */
export type GroupId = 'crop' | 'rendering' | 'light' | 'colour' | 'effects' | 'detail' | 'lens' | 'masks' | 'history';

export type Tool = {
	id: ToolId;
	/** Its name, as the panel and the tabs show it. */
	label: string;
	/** A shorter name where space is tight (a tab on a phone). */
	short: string;
	group: GroupId;
	/** The module of deploy/options.toml it belongs to; shown only when the server has it. */
	module?: string;
	/** The glossary entries its ⓘ buttons open (`$lib/glossary`). */
	terms: string[];
};

export type Group = {
	id: GroupId;
	label: string;
	/** A shorter name for the phone's tool strip, where nine share the width. */
	short?: string;
	/** Its tools, in order. */
	tools: ToolId[];
};

/**
 * In the order a photo is usually worked on, the most-used first (the owner's choice, 2026-11-18): crop, then
 * light, then colour; the effects and repairs after; local adjustments and history last.
 */
export const GROUPS: Group[] = [
	{ id: 'crop', label: 'Crop', tools: ['crop'] },
	// The math of the tone stage, chosen on a pad (the owner's call, 2026-11-21): the base every other tool grades.
	{ id: 'rendering', label: 'Rendering', short: 'Render', tools: ['rendering'] },
	{ id: 'light', label: 'Light', tools: ['light', 'presence', 'curve'] },
	{ id: 'colour', label: 'Colour', tools: ['wb', 'color', 'grading', 'lut'] },
	{ id: 'effects', label: 'Effects', tools: ['mono', 'depth', 'channels'] },
	{ id: 'detail', label: 'Detail', tools: ['detail', 'retouch'] },
	{ id: 'lens', label: 'Lens', tools: ['lens'] },
	{ id: 'masks', label: 'Masks', tools: ['masks'] },
	{ id: 'history', label: 'History', tools: ['history'] }
];

export const TOOLS: Tool[] = [
	{ id: 'crop', label: 'Crop and straighten', short: 'Crop', group: 'crop', terms: ['crop', 'keystone'] },
	{ id: 'rendering', label: 'Tone rendering', short: 'Rendering', group: 'rendering', terms: ['tone-rendering', 'gamut-mapping'] },
	{ id: 'light', label: 'Light', short: 'Light', group: 'light', terms: ['exposure', 'contrast', 'highlights-shadows', 'whites-blacks'] },
	// Local contrast and haze: their own tool beside Light (the owner's call, 2026-11-19), not a fold inside it.
	{ id: 'presence', label: 'Texture, Clarity, Dehaze', short: 'Texture, Clarity, Dehaze', group: 'light', terms: ['texture', 'clarity', 'dehaze'] },
	{ id: 'curve', label: 'Curve', short: 'Curve', group: 'light', terms: ['tone-curve'] },
	{ id: 'wb', label: 'White balance', short: 'White balance', group: 'colour', terms: ['white-balance'] },
	// Not "Colour": that is the group it sits in, and a tool named after its group reads as the same thing.
	{ id: 'color', label: 'Mixer', short: 'Mixer', group: 'colour', terms: ['mixer', 'hue-chroma-luminance', 'vibrance', 'primaries'] },
	{ id: 'grading', label: 'Colour grading', short: 'Grading', group: 'colour', terms: ['colour-grading'] },
	{ id: 'lut', label: 'LUT', short: 'LUT', group: 'colour', module: 'luts', terms: ['lut'] },
	{ id: 'mono', label: 'Black and white', short: 'Black and white', group: 'effects', terms: ['black-and-white', 'spectral-sensitivity', 'grain'] },
	{ id: 'depth', label: 'Depth', short: 'Depth', group: 'effects', module: 'depth', terms: ['depth-effects'] },
	// Channels turned off, or fed by one another (the owner, 2026-12-24, of a fault that had red and blue in each other's place).
	{ id: 'channels', label: 'Channels', short: 'Channels', group: 'effects', terms: ['channel-swap'] },
	{ id: 'detail', label: 'Sharpening and noise', short: 'Sharpening', group: 'detail', terms: ['sharpening', 'noise-reduction'] },
	{ id: 'retouch', label: 'Retouch', short: 'Retouch', group: 'detail', terms: ['retouch'] },
	{ id: 'lens', label: 'Lens', short: 'Lens', group: 'lens', terms: ['lens-distortion', 'chromatic-aberration', 'vignetting'] },
	{ id: 'masks', label: 'Masks', short: 'Masks', group: 'masks', terms: ['masks'] },
	{ id: 'history', label: 'History', short: 'History', group: 'history', terms: [] }
];

/** With the film module, Black and white is the film tool too (negatives, colour film, stocks, processes). */
export const FILM_LABEL = { label: 'Black & white and film', short: 'B&W and film' } as const;
export const FILM_TERMS = ['characteristic-curve', 'negative', 'interlayer-effects', 'halation', 'developer', 'alternative-processes'];

export const toolById = (id: ToolId): Tool => TOOLS.find((t) => t.id === id)!;
export const groupOf = (id: ToolId): Group => GROUPS.find((g) => g.tools.includes(id))!;

/** What a group's heading says under its name: its tools, when it has more than one. */
export const subtitle = (g: Group, tools: Tool[] = TOOLS): string =>
	g.tools.length > 1 ? g.tools.map((id) => tools.find((t) => t.id === id)?.label).filter(Boolean).join(', ') : '';
