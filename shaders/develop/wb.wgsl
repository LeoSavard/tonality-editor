// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Module 1 — white balance: diagonal Von Kries scaling in camera space.

fn white_balance(c: vec3f, mul: vec3f) -> vec3f {
  return c * mul;
}
