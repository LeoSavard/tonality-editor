// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! requires: common/jmh.wgsl
// The look stage on the scene's light, before the tone curve, in J, M, h (docs/research/rendering-pipeline.md): the
// mixer's eight bands when the edit asks for them there (`Mixer::scene`), then Vibrance. Band weights are raised
// cosines between neighbouring centres, as the OKLab mixer's (`develop/mixer.wgsl`), with the centres taken to h
// (`tonality_color::jmh::mix_centres`). `tonality_color::jmh::scene_look` is the reference.

const LOOK_TAU = 6.283185307;
const LOOK_PI = 3.141592654;

fn scene_look(c: vec3f, mixer: array<vec4f, 8>, bands_on: bool, vibrance: f32) -> vec3f {
  let jmh = rec2020_to_jmh(c);
  if (jmh.y < 1e-4) { return c; }
  var h = jmh.z;
  if (h < 0.0) { h += LOOK_TAU; }
  var j2 = jmh.x;
  var m2 = jmh.y;
  var h2 = h;
  if (bands_on) {
    let centres = JMH_MIX_CENTRES;
    var adj = vec3f(0.0);
    for (var i = 0u; i < 8u; i++) {
      let k = (i + 1u) % 8u;
      let c0 = centres[i];
      var c1 = centres[k];
      var hh = h;
      if (k == 0u) {
        c1 += LOOK_TAU;
        if (hh < c0) { hh += LOOK_TAU; }
      }
      if (hh >= c0 && hh < c1) {
        let t = (hh - c0) / (c1 - c0);
        let w0 = 0.5 + 0.5 * cos(LOOK_PI * t);
        adj = w0 * mixer[i].xyz + (1.0 - w0) * mixer[k].xyz;
        break;
      }
    }
    let guard = smoothstep(JMH_MIX_GUARD.x, JMH_MIX_GUARD.y, jmh.y);
    h2 = h + adj.x * guard;
    m2 = jmh.y * max(1.0 + adj.y * guard, 0.0);
    j2 = max(jmh.x + adj.z * 100.0 * guard, 0.0);
  }
  if (vibrance != 0.0) {
    let weak = 1.0 - smoothstep(0.0, JMH_VIBRANCE_REACH, m2);
    m2 = m2 * max(1.0 + JMH_VIBRANCE_GAIN * vibrance * weak, 0.0);
  }
  return jmh_to_rec2020(vec3f(j2, m2, h2));
}
