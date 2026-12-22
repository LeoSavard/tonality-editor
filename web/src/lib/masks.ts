// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Mask layers as the editor names and paints them: the kinds the core renders (brush, gradient, colour range),
// a layer's range as the composite takes it, and the brush's settings. Masks made by models are a module
// (`$lib/modules/masks`); without it an edit with a layer on one is not rendered (`tonality_color::needs`).
import type { MaskRange } from '$lib/types';

export const MASK_LABELS: Record<string, string> = {
	subject: 'Subject',
	skin: 'Skin',
	'face-skin': 'Face skin',
	'body-skin': 'Body skin',
	hair: 'Hair',
	clothes: 'Clothes',
	depth: 'Depth',
	sky: 'Sky',
	brush: 'Brush',
	gradient: 'Gradient',
	color: 'Colour range'
};

/** A mask's name as the editor shows it: "Person 2" for `person-2`, a person's own mask (the add-on `segment-sam21`). */
export function maskLabel(name: string): string {
	const person = /^person-([1-9][0-9]*)$/.exec(name);
	return person ? `Person ${person[1]}` : (MASK_LABELS[name] ?? name);
}

/** Whether layers need the models' masks to render: one on a model's mask, or a colour range kept to one (`within`). */
export function usesModelMasks(layers: { mask: string; color?: { within?: string } | null }[] | undefined): boolean {
	return (layers ?? []).some((l) => (l.mask !== BRUSH && l.mask !== GRADIENT && l.mask !== COLOR) || !!l.color?.within);
}

/** A colour-range layer: selected by colour (`tonality_color::color_range`). */
export const COLOR = 'color';

/** A layer's range as the brush composite takes it — mirrors `MaskRange::uniform` in crates/color. */
export function rangeUniform(r: MaskRange | undefined): number[] {
	if (!r) return [0, 0, 0, 0];
	const clamp = (v: number) => Math.min(100, Math.max(0, v));
	const [a, b] = [clamp(r.from), clamp(r.to)];
	return [Math.min(a, b) / 100, Math.max(a, b) / 100, clamp(r.feather) / 100, 1];
}

/** A layer whose mask is a drawn shape (`Gradient`). */
export const GRADIENT = 'gradient';

/** A layer painted from nothing. */
export const BRUSH = 'brush';

export type BrushMode = 'off' | 'paint' | 'erase';
/** The brush as the panel sets it: size, feather and flow on 0…100 sliders (`brushStroke` turns them into a stroke). */
export type BrushSettings = { mode: BrushMode; size: number; feather: number; flow: number };

/** A stroke's settings from the panel's: size 0…100 is a radius from 0.3 % to 25 % of the long edge, evenly in ratio. */
export function brushStroke(b: BrushSettings) {
	return { erase: b.mode === 'erase', radius: 0.003 * (0.25 / 0.003) ** (b.size / 100), feather: b.feather / 100, flow: b.flow / 100 };
}

/** A greyscale PNG's values, decoded without any colour management touching them. */
export async function decodeGrey(png: ArrayBuffer): Promise<{ width: number; height: number; data: Uint8Array }> {
	const bitmap = await createImageBitmap(new Blob([png], { type: 'image/png' }), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
	const { width, height } = bitmap; // close() zeroes these
	const ctx = new OffscreenCanvas(width, height).getContext('2d')!;
	ctx.drawImage(bitmap, 0, 0);
	const rgba = ctx.getImageData(0, 0, width, height).data;
	bitmap.close();
	const data = new Uint8Array(width * height);
	for (let i = 0; i < data.length; i++) data[i] = rgba[i * 4];
	return { width, height, data };
}

/** A greyscale PNG as an `r8unorm` texture. */
export async function greyTexture(device: GPUDevice, png: ArrayBuffer, label: string): Promise<GPUTexture> {
	const { width, height, data } = await decodeGrey(png);
	const texture = device.createTexture({ label, size: [width, height], format: 'r8unorm', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST });
	device.queue.writeTexture({ texture }, data, { bytesPerRow: width }, [width, height]);
	return texture;
}
