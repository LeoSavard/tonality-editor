// SPDX-License-Identifier: Apache-2.0
//! Where a start goes. With `TONALITY_ML_PROFILE` set, loading and running each model is timed by phase and reported
//! on stderr (`tonality-ml: profile <phase>: <ms> ms`), CubeCL names each kernel it compiles (`[Compiling kernel] …`)
//! and what it tunes, and its own environment switches (`CUBECL_…`) apply even with `--cache`. Unset, a phase costs
//! one check.
//!
//! The GPU works behind a queue, so what one phase asks for could finish inside a later one. When profiling, the
//! device is synchronised at the end of each phase so the time lands where it was caused. A profiled run is therefore
//! a little slower than a plain one: totals are compared without it.

use burn::prelude::Device;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Whether `TONALITY_ML_PROFILE` is set.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TONALITY_ML_PROFILE").is_some())
}

/// One line for a phase that took `took`, when profiling.
pub fn report(phase: &str, took: Duration) {
    if on() {
        eprintln!(
            "tonality-ml: profile {phase}: {:.1} ms",
            took.as_secs_f64() * 1e3
        );
    }
}

/// Runs `work`; when profiling, waits for the GPU to finish what it queued and reports the time as `name`.
pub(crate) fn phase<T>(name: &str, device: &Device, work: impl FnOnce() -> T) -> T {
    if !on() {
        return work();
    }
    let started = Instant::now();
    let out = work();
    let _ = device.sync();
    report(name, started.elapsed());
    out
}

/// Time spent in the adapter that casts weights as they load, since the last [`take_cast`].
static CAST_NANOS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn add_cast(took: Duration) {
    CAST_NANOS.fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
}

pub(crate) fn take_cast() -> Duration {
    Duration::from_nanos(CAST_NANOS.swap(0, Ordering::Relaxed))
}
