// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Which optional modules the server was built with (docs/MODULES.md). `GET /api/capabilities` names them in
 * `modules`, by cargo feature; a module's controls are shown only when its name is there.
 */

/** The part of `GET /api/capabilities` this reads. */
export interface ModuleCapabilities {
	modules?: readonly string[];
	/** Whether the server has a photo folder: one of footage alone has none. Absent from an older server: yes. */
	photos?: boolean;
	/** Whether a folder can be sent here from a computer (Send footage, modules `devices` and `video`). */
	push?: boolean;
	/** The event stream (`$lib/events`; docs/DEVICES.md, "The event stream"): where it is and the kinds this server
	 *  sends (`edit` always; `timeline` with module `video-editor`). Absent from a server without one. */
	events?: { path: string; kinds: readonly string[]; resume: boolean } | null;
}

/** Whether the server has an event stream to listen to: unlike a module, nothing is assumed until it has answered. */
export function hasEvents(capabilities: ModuleCapabilities | null | undefined): boolean {
	return !!capabilities?.events;
}

/**
 * Whether the server has module `name`. Until the server has answered (`null`), or from a server that predates
 * the list, everything is shown — as the editor's `offered` already assumes for `gpu`.
 */
export function hasModule(capabilities: ModuleCapabilities | null | undefined, name: string): boolean {
	if (!capabilities?.modules) return true;
	return capabilities.modules.includes(name);
}
