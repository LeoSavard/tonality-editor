// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The tools the editor offers: the catalogue (`$lib/editor/catalog.ts`) with each tool's panel, filtered by what this
// server was built with and can run — as the core's modules are (docs/MODULES.md). A tool this server can't run is
// left out rather than shown with a sentence saying so (owner's call, 2026-10-26). Panels load the first time they
// are opened, so a phone downloads only the tools it uses.
import type { Component } from 'svelte';
import { FILM_LABEL, FILM_TERMS, GROUPS, TOOLS, type Group, type Tool, type ToolId } from '$lib/editor/catalog';
import { hasModule, type ModuleCapabilities } from '$lib/modules';
import type { Editor } from '$lib/editor/editor.svelte';

export type PanelModule = { default: Component<{ ed: Editor }> };

const PANELS: Record<ToolId, () => Promise<PanelModule>> = {
	crop: () => import('./crop/Panel.svelte'),
	rendering: () => import('./rendering/Panel.svelte'),
	light: () => import('./light/Panel.svelte'),
	presence: () => import('./presence/Panel.svelte'),
	curve: () => import('./curve/Panel.svelte'),
	wb: () => import('./wb/Panel.svelte'),
	color: () => import('./color/Panel.svelte'),
	grading: () => import('./grading/Panel.svelte'),
	lut: () => import('./lut/Panel.svelte'),
	mono: () => import('./mono/Panel.svelte'),
	channels: () => import('./channels/Panel.svelte'),
	depth: () => import('./depth/Panel.svelte'),
	detail: () => import('./detail/Panel.svelte'),
	retouch: () => import('./retouch/Panel.svelte'),
	lens: () => import('./lens/Panel.svelte'),
	masks: () => import('./masks/Panel.svelte'),
	history: () => import('./history/Panel.svelte')
};

const loaded = new Map<ToolId, Promise<PanelModule>>();
/** A tool's panel: loaded once, then the same promise, so reopening it is immediate. */
export function panel(id: ToolId): Promise<PanelModule> {
	let p = loaded.get(id);
	if (!p) loaded.set(id, (p = PANELS[id]()));
	return p;
}

export type Capabilities = ModuleCapabilities & { gpu?: boolean };

/** What decides whether a tool is offered, beyond the server's module list. */
export type Offer = { capabilities: Capabilities | null; depth: boolean };

export function offered(id: ToolId, { capabilities, depth }: Offer): boolean {
	const tool = TOOLS.find((t) => t.id === id)!;
	// Depth is nothing without its model: left out where the worker has none, as it is without the module.
	if (id === 'depth') return capabilities ? depth : true;
	if (tool.module) return hasModule(capabilities, tool.module);
	// Sharpening and noise is judged in the loupe, which the worker renders on its GPU.
	return !capabilities || id !== 'detail' || capabilities.gpu !== false;
}

/** The tools as this server offers them: with the film module, Black and white is the film tool too. */
export function tools(o: Offer): Tool[] {
	const film = hasModule(o.capabilities, 'film');
	return TOOLS.filter((t) => offered(t.id, o)).map((t) => (t.id === 'mono' && film ? { ...t, ...FILM_LABEL, terms: [...t.terms, ...FILM_TERMS] } : t));
}

/** The groups as this server offers them: each with the tools it has here; a group left with none is left out. */
export function groups(o: Offer): Group[] {
	const here = new Set(tools(o).map((t) => t.id));
	return GROUPS.map((g) => ({ ...g, tools: g.tools.filter((id) => here.has(id)) })).filter((g) => g.tools.length > 0);
}
