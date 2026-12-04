// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// J, M, h from CAM16 (Li, Luo, Li, Xu, Melgosa, Brill, Cui, Hou, Color Research & Application 42(6), 2017) on linear
// Rec.2020 with white at 1, under a display's viewing conditions. `tonality_color::jmh` is the reference and computes
// these constants (its test `the_shader_has_these_constants` keeps them current).
//
// Matrices are written as rows and applied with dot products, so there is no column-order ambiguity.

const JMH_IN_0 = vec3f(43.709755436, 50.987830805, 5.302413761);
const JMH_IN_1 = vec3f(15.444390512, 76.900909283, 7.654700208);
const JMH_IN_2 = vec3f(1.063189878, 5.497354400, 93.439455725);
const JMH_OUT_0 = vec3f(0.029877755, -0.019804712, -0.000073043);
const JMH_OUT_1 = vec3f(-0.006001806, 0.017058695, -0.001056889);
const JMH_OUT_2 = vec3f(0.000013146, -0.000778274, 0.010765129);
const JMH_FL = 0.464159067;
const JMH_FL4 = 0.825404267;
const JMH_AW = 31.739314277;
const JMH_NBB = 1.000304005;
const JMH_CZ = 1.137056021;
const JMH_NC = 0.900000000;
const JMH_TK = 0.895217885;
const JMH_MIX_CENTRES = array<f32, 8>(0.401029, 0.913919, 1.745626, 2.468817, 3.425141, 4.601849, 5.237861, 5.839686);
const JMH_MIX_GUARD = vec2f(3.000000, 12.000000);
const JMH_VIBRANCE_REACH = 40.000000;
const JMH_VIBRANCE_GAIN = 0.600000;
const JMH_TO_WHITE_FROM = 0.620000000;
const JMH_TO_WHITE_TO = 0.980000000;

fn jmh_adapt(x: f32) -> f32 {
  let t = pow(JMH_FL * abs(x) / 100.0, 0.42);
  return sign(x) * 400.0 * t / (t + 27.13) + 0.1;
}

fn jmh_unadapt(y: f32) -> f32 {
  let v = y - 0.1;
  let a = min(abs(v), 399.999);
  return sign(v) * (100.0 / JMH_FL) * pow(27.13 * a / (400.0 - a), 1.0 / 0.42);
}

/// Linear Rec.2020 (white at 1) → J (0…100 for white), M, h (radians).
fn rec2020_to_jmh(c: vec3f) -> vec3f {
  let ra = vec3f(jmh_adapt(dot(JMH_IN_0, c)), jmh_adapt(dot(JMH_IN_1, c)), jmh_adapt(dot(JMH_IN_2, c)));
  let a = ra.x - 12.0 * ra.y / 11.0 + ra.z / 11.0;
  let b = (ra.x + ra.y - 2.0 * ra.z) / 9.0;
  let h = atan2(b, a);
  let big_a = (2.0 * ra.x + ra.y + ra.z / 20.0 - 0.305) * JMH_NBB;
  let j = 100.0 * pow(max(big_a / JMH_AW, 0.0), JMH_CZ);
  let e_t = 0.25 * (cos(h + 2.0) + 3.8);
  let t = (50000.0 / 13.0 * JMH_NC * JMH_NBB * e_t * sqrt(a * a + b * b)) / (ra.x + ra.y + 21.0 / 20.0 * ra.z);
  let chroma = pow(max(t, 0.0), 0.9) * sqrt(j / 100.0) * JMH_TK;
  return vec3f(j, chroma * JMH_FL4, h);
}

/// J, M, h → linear Rec.2020.
fn jmh_to_rec2020(jmh: vec3f) -> vec3f {
  let j = jmh.x;
  if (j <= 0.0) { return vec3f(0.0); }
  let chroma = max(jmh.y, 0.0) / JMH_FL4;
  let t = pow(chroma / (sqrt(j / 100.0) * JMH_TK), 1.0 / 0.9);
  let big_a = JMH_AW * pow(j / 100.0, 1.0 / JMH_CZ);
  let p2 = big_a / JMH_NBB + 0.305;
  let p3 = 21.0 / 20.0;
  var a = 0.0;
  var b = 0.0;
  if (t > 0.0) {
    let e_t = 0.25 * (cos(jmh.z + 2.0) + 3.8);
    let p1 = 50000.0 / 13.0 * JMH_NC * JMH_NBB * e_t / t;
    let s = sin(jmh.z);
    let co = cos(jmh.z);
    if (abs(s) >= abs(co)) {
      b = p2 * (2.0 + p3) * (460.0 / 1403.0)
        / (p1 / s + (2.0 + p3) * (220.0 / 1403.0) * (co / s) - 27.0 / 1403.0 + p3 * (6300.0 / 1403.0));
      a = b * co / s;
    } else {
      a = p2 * (2.0 + p3) * (460.0 / 1403.0)
        / (p1 / co + (2.0 + p3) * (220.0 / 1403.0) - (27.0 / 1403.0 - p3 * (6300.0 / 1403.0)) * (s / co));
      b = a * s / co;
    }
  }
  let ra = vec3f(
    (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0,
    (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0,
    (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0,
  );
  let rgb = vec3f(jmh_unadapt(ra.x), jmh_unadapt(ra.y), jmh_unadapt(ra.z));
  return vec3f(dot(JMH_OUT_0, rgb), dot(JMH_OUT_1, rgb), dot(JMH_OUT_2, rgb));
}
