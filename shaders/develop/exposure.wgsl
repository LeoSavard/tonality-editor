// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Module 2 — exposure. No clamp: values above 1.0 are real scene range for the tone map to compress.

fn exposure(c: vec3f, gain: f32) -> vec3f {
  return c * gain;
}
