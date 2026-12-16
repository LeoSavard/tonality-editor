// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The GPU for a test, one test at a time.
//!
//! Each test opens a device of its own, and the tests run on threads of one process. The Vulkan loader cannot have
//! one thread name an object (what wgpu does for every object in a debug build) while another destroys a device:
//! naming looks the device up in a list the destroy frees an entry of, under a different lock, and the process
//! dies with a segfault now and then, on a hardware driver and on Mesa's lavapipe alike. So a test holds the GPU's
//! turn from opening the device to dropping it, as the worker's tests do; the develop itself only ever opens one.

use std::ops::Deref;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tonality_capture::gpu;
use tonality_engine::Gpu;

static TURN: Mutex<()> = Mutex::new(());

/// A device opened in this test's turn: the turn ends once the device is dropped.
pub struct Turn {
    // Fields drop in order: the device first, then the turn.
    gpu: Gpu,
    _turn: MutexGuard<'static, ()>,
}

impl Deref for Turn {
    type Target = Gpu;

    fn deref(&self) -> &Gpu {
        &self.gpu
    }
}

/// The GPU `TONALITY_CAPTURE_GPU` names (`software` is Mesa's lavapipe), or the best there is, once the tests
/// before have dropped theirs; `None`, said on stderr, where there is none.
pub fn open() -> Option<Turn> {
    // A test that failed in its turn leaves no harm behind: its device is gone.
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    match gpu::open(std::env::var("TONALITY_CAPTURE_GPU").ok().as_deref()) {
        Ok(gpu) => Some(Turn { gpu, _turn: turn }),
        Err(e) => {
            eprintln!("skipped, with no GPU: {e:#}");
            None
        }
    }
}
