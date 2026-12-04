// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// A compute pipeline from composed WGSL and a list of what it binds, as `crates/engine/src/compute.rs` builds
// them on the server.

/** A compute binding, as `crates/engine/src/compute.rs`'s `B` names them: `storage` alone is an RGBA16F target. */
export type Binding = 'uniform' | 'texture' | 'texture3d' | 'filtered' | 'uint' | 'sampler' | 'storage' | { storage: GPUTextureFormat };

export async function kernel(device: GPUDevice, label: string, code: string, bindings: Binding[]): Promise<GPUComputePipeline> {
	const module = device.createShaderModule({ label, code });
	const errors = (await module.getCompilationInfo()).messages.filter((m) => m.type === 'error');
	if (errors.length) throw new Error(`${label}: ${errors.map((e) => `${e.lineNum}:${e.linePos} ${e.message}`).join('; ')}`);
	const visibility = GPUShaderStage.COMPUTE;
	const layout = device.createBindGroupLayout({
		label,
		entries: bindings.map((b, binding): GPUBindGroupLayoutEntry => {
			if (typeof b === 'object') return { binding, visibility, storageTexture: { access: 'write-only', format: b.storage } };
			switch (b) {
				case 'uniform':
					return { binding, visibility, buffer: { type: 'uniform' } };
				case 'texture':
					return { binding, visibility, texture: { sampleType: 'unfilterable-float' } };
				case 'texture3d':
					return { binding, visibility, texture: { sampleType: 'unfilterable-float', viewDimension: '3d' } };
				case 'filtered':
					return { binding, visibility, texture: { sampleType: 'float' } };
				case 'uint':
					return { binding, visibility, texture: { sampleType: 'uint' } };
				case 'sampler':
					return { binding, visibility, sampler: { type: 'filtering' } };
				case 'storage':
					return { binding, visibility, storageTexture: { access: 'write-only', format: 'rgba16float' } };
			}
		})
	});
	return device.createComputePipelineAsync({ label, layout: device.createPipelineLayout({ bindGroupLayouts: [layout] }), compute: { module, entryPoint: 'main' } });
}
