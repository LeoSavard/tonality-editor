// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! How much of the GPU the models take, so that a small GPU, or one shared with other work, still answers every
//! task at the scale it can afford.
//!
//! Three things, from the cheapest:
//!
//! - **The pools** ([`pools`]). burn's own layout gives every allocation over 256 MB a page of exactly its size
//!   and keeps it, so a model holds a page for each large size it ever asked for: BiRefNet HR 11.1 GB, BiRefNet
//!   lite 6.0 GB. With those allocations sharing pages of the largest size the device allows, the same models hold
//!   6.4 GB and 3.1 GB, at the same speed and with the same results.
//! - **Room** ([`fit`]). Before a model runs, what it needs ([`Needs`], measured) is compared with what is free.
//!   When it doesn't fit beside what earlier tasks left, that is given back; when it still doesn't, the other
//!   models are unloaded, to be loaded again when asked for. On a GPU with room for everything, neither happens.
//! - **Scale.** When a model doesn't fit even alone, the task is answered by the next one down: the subject by
//!   BiRefNet HR, then by BiRefNet lite with ViTMatte, then without, then at 768² (the add-on `subject-small`);
//!   depth by Depth Anything 3, then V2. A task is refused only when its smallest model doesn't fit, and says how
//!   much it would take.
//!
//! What is free is asked of the driver where it can say (Vulkan's `VK_EXT_memory_budget`: what this process may
//! still take, other programs counted), and otherwise taken as three quarters of the GPU's memory less what is
//! held here. `--gpu-memory` sets a ceiling on top of either.
//!
//! All of it rests on a model taking what it is said to need, on its first run too: on a cache this program made,
//! burn tunes without measuring the device, which took 2 GB at moments nobody chooses
//! (`tunes_every_candidate` in the crate's root).

use burn::tensor::SlicedPool;

const MB: u64 = 1 << 20;

/// What the process takes on the GPU beyond burn's own count (staging buffers, compiled kernels, the driver's
/// context): up to 200 MB measured, kept out of what the models may take.
pub const OVERHEAD: u64 = 256 * MB;

/// What a model needs on the GPU, in the precision it runs in on a GPU with f16: its weights, and the most burn
/// holds for one run beyond them, its first run with a new cache included (that one tunes the model's kernels,
/// and BiRefNet HR's takes 0.5 GB more than its others). Measured with [`pools`] installed, and held to by a
/// test: with [`OVERHEAD`], it is the most the process takes of the GPU while the model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needs {
    pub weights: u64,
    pub scratch: u64,
}

impl Needs {
    /// From megabytes.
    pub const fn mb(weights: u64, scratch: u64) -> Self {
        Self {
            weights: weights * MB,
            scratch: scratch * MB,
        }
    }

    /// The whole of it: what the model takes when it is alone on the GPU.
    pub const fn alone(&self) -> u64 {
        self.weights + self.scratch
    }

    /// The same model in f32 where it would have run in f16: twice everything.
    pub const fn doubled(&self) -> Self {
        Self {
            weights: self.weights * 2,
            scratch: self.scratch * 2,
        }
    }
}

/// What has to be done before a model runs so that it fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Nothing: it fits beside everything held now.
    AsIs,
    /// Give back what earlier tasks left (their working memory, not the models).
    GiveBack,
    /// Unload the other models too.
    Unload,
    /// It doesn't fit even alone.
    No,
}

/// Whether a model fits, and at what cost. `free` is what may still be taken, `held` what burn holds now and
/// `in_use` the part of it that is live (the loaded models' weights), `loaded` whether this model's weights are
/// among them. The worst case is assumed: that none of what is held can serve the new model. It usually can, so
/// this gives back a little early rather than run out, which burn doesn't recover from.
pub fn fit(free: u64, held: u64, in_use: u64, loaded: bool, needs: Needs) -> Fit {
    let more = needs.scratch + if loaded { 0 } else { needs.weights };
    if more <= free {
        Fit::AsIs
    } else if more <= free + held.saturating_sub(in_use) {
        Fit::GiveBack
    } else if needs.alone() <= free + held {
        Fit::Unload
    } else {
        Fit::No
    }
}

/// burn's pools, with the allocations too large for its ladder sharing pages of the largest size the device
/// allows (`max_page`) instead of taking a page each. The ladder itself is burn's (`SubSlices` in CubeCL: pages
/// of a quarter of the largest, then a quarter of that, down to 8 MB, each taking allocations up to a fraction
/// of its page), so nothing changes for the small allocations. Smallest first, as burn wants them.
pub fn pools(max_page: u64, alignment: u64) -> Vec<SlicedPool> {
    let alignment = alignment.max(1);
    let (mut ladder, mut page, mut step) = (Vec::new(), max_page, 1u32);
    while page >= 32 * MB {
        page = (page / 4).next_multiple_of(alignment);
        ladder.push(SlicedPool {
            page_size: page,
            pages: None,
            max_slice: Some((page >> step).next_multiple_of(alignment)),
        });
        step += 1;
    }
    ladder.reverse();
    // Rounded down: a page can't be larger than the device's largest allocation.
    let top = max_page / alignment * alignment;
    ladder.push(SlicedPool {
        page_size: top,
        pages: None,
        max_slice: Some(top),
    });
    ladder
}

/// Bytes as a person reads them.
pub fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

/// The GPU's own account of its memory, where the driver gives one.
pub struct Gpu {
    /// The GPU's memory (its largest device-local heap), as CubeCL reads it.
    pub total: Option<u64>,
    budget: Option<vulkan::Heap>,
}

impl Gpu {
    /// For the GPU whose memory is `total` bytes.
    pub fn new(total: Option<u64>) -> Self {
        Self {
            total,
            budget: total.and_then(vulkan::Heap::find),
        }
    }

    /// Whether the driver says what is free (and so counts other programs).
    pub fn asks_the_driver(&self) -> bool {
        self.budget.is_some()
    }

    /// What the driver counts for this process on the GPU now: burn's pools and everything around them. `None`
    /// where it doesn't say.
    pub fn used(&self) -> Option<u64> {
        self.budget.as_ref().map(|heap| heap.budget().1)
    }

    /// What this process may still take on the GPU, given that burn holds `held` now; `None` when nothing is
    /// known of the GPU's memory. From the driver where it says; otherwise three quarters of the GPU, less what
    /// is held, less [`OVERHEAD`]: the driver's figure already counts the overhead, as part of what is used.
    pub fn free(&self, held: u64) -> Option<u64> {
        match (&self.budget, self.total) {
            (Some(heap), _) => {
                let (budget, used) = heap.budget();
                Some(budget.saturating_sub(used).saturating_sub(OVERHEAD / 2))
            }
            (None, Some(total)) => Some((total / 4 * 3).saturating_sub(held + OVERHEAD)),
            (None, None) => None,
        }
    }
}

/// Vulkan's `VK_EXT_memory_budget`, asked through an instance of our own: burn's doesn't pass it on.
mod vulkan {
    use ash::vk;

    pub struct Heap {
        // Kept loaded for as long as the instance is used.
        _entry: ash::Entry,
        instance: ash::Instance,
        device: vk::PhysicalDevice,
        heap: usize,
    }

    impl Heap {
        /// The GPU whose largest device-local heap is `size` bytes (which is how CubeCL sizes the one burn runs
        /// on), if its driver has the extension. With two such GPUs, the first: they are the same model.
        pub fn find(size: u64) -> Option<Self> {
            // SAFETY: loads the system's Vulkan library, which burn has loaded already.
            let entry = unsafe { ash::Entry::load() }.ok()?;
            let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
            let create = vk::InstanceCreateInfo::default().application_info(&application);
            // SAFETY: `create` is a valid description, without layers or extensions.
            let instance = unsafe { entry.create_instance(&create, None) }.ok()?;
            let found = Self::device(&instance, size);
            match found {
                Some((device, heap)) => Some(Self {
                    _entry: entry,
                    instance,
                    device,
                    heap,
                }),
                None => {
                    // SAFETY: nothing was made from the instance.
                    unsafe { instance.destroy_instance(None) };
                    None
                }
            }
        }

        fn device(instance: &ash::Instance, size: u64) -> Option<(vk::PhysicalDevice, usize)> {
            // SAFETY: the instance is live; the calls only read the devices' properties.
            let devices = unsafe { instance.enumerate_physical_devices() }.ok()?;
            devices.into_iter().find_map(|device| {
                let extensions =
                    unsafe { instance.enumerate_device_extension_properties(device) }.ok()?;
                extensions
                    .iter()
                    .any(|e| e.extension_name_as_c_str() == Ok(ash::ext::memory_budget::NAME))
                    .then_some(())?;
                let memory = unsafe { instance.get_physical_device_memory_properties(device) };
                let (heap, largest) = memory.memory_heaps[..memory.memory_heap_count as usize]
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
                    .max_by_key(|(_, h)| h.size)?;
                (largest.size == size).then_some((device, heap))
            })
        }

        /// What this process may hold on the heap in all, and what it holds now, by the driver's estimate.
        pub fn budget(&self) -> (u64, u64) {
            let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
            let mut memory = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
            // SAFETY: the instance and the device are live, and `memory` is chained as the extension asks.
            unsafe {
                self.instance
                    .get_physical_device_memory_properties2(self.device, &mut memory)
            };
            (budget.heap_budget[self.heap], budget.heap_usage[self.heap])
        }
    }

    impl Drop for Heap {
        fn drop(&mut self) {
            // SAFETY: nothing made from the instance outlives it.
            unsafe { self.instance.destroy_instance(None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn fits_as_it_is_then_gives_back_then_unloads_then_refuses() {
        let model = Needs::mb(500, 6000);
        // Loaded already, 7 GB free: nothing to do.
        assert_eq!(fit(7 * GB, GB, GB, true, model), Fit::AsIs);
        // 4 GB free, and 3 GB left by an earlier task: given back, it fits.
        assert_eq!(fit(4 * GB, 4 * GB, GB, true, model), Fit::GiveBack);
        // Not loaded: its weights count too, 6500 MB in all.
        assert_eq!(fit(6000 * MB, 0, 0, false, model), Fit::No);
        assert_eq!(fit(6499 * MB, 0, 0, false, model), Fit::No);
        assert_eq!(fit(6500 * MB, 0, 0, false, model), Fit::AsIs);
        // 5 GB free and 2 GB of other models' weights: only without them.
        assert_eq!(fit(5 * GB, 2 * GB, 2 * GB, false, model), Fit::Unload);
        // A 4 GB GPU never fits it.
        assert_eq!(fit(3 * GB, GB, GB, false, model), Fit::No);
        // What fits alone fits a GPU that is empty.
        assert_eq!(fit(model.alone(), 0, 0, false, model), Fit::AsIs);
    }

    #[test]
    fn the_pools_are_burns_ladder_with_a_shared_top() {
        // A device whose largest allocation is 2 GB less 4 bytes, as the lab's GPU says, aligned to 64 KB.
        let pools = pools(2147483644, 1 << 16);
        let sizes: Vec<(u64, u64)> = pools
            .iter()
            .map(|p| (p.page_size / MB, p.max_slice.unwrap() / MB))
            .collect();
        assert_eq!(
            sizes,
            [(8, 0), (32, 4), (128, 32), (512, 256), (2047, 2047)],
            "{pools:?}"
        );
        assert!(pools.iter().all(|p| p.pages.is_none()
            && p.page_size % (1 << 16) == 0
            && p.max_slice.unwrap() <= p.page_size));
        assert!(pools.last().unwrap().page_size <= 2147483644);
    }

    #[test]
    fn a_gpu_without_a_figure_is_not_limited() {
        let gpu = Gpu {
            total: None,
            budget: None,
        };
        assert_eq!(gpu.free(0), None);
        let gpu = Gpu {
            total: Some(8 * GB),
            budget: None,
        };
        assert_eq!(gpu.free(GB), Some(6 * GB - GB - OVERHEAD));
        assert_eq!(gpu.free(7 * GB), Some(0));
    }
}
