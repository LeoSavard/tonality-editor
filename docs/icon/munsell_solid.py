# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
"""
Munsell colour solid, rendered headless in Blender (Cycles, GPU).

    blender -b --factory-startup -P munsell_solid.py -- [--out DIR] [--samples N] [--no-render]

Writes munsell_solid[_p3].blend and .png to DIR (default: next to this
script), then samples clean camera-facing top/bottom pixels of the PNG and checks them against
the computed values in GAMUT (within +-1/255).

Colour pipeline: Munsell -> xyY (colour.munsell_colour_to_xyY, renotation,
illuminant C) -> XYZ -> linear RGB in GAMUT (sRGB or Display P3) with Bradford C->D65. A block exists only
if all three linear channels are inside [0, 1]. Blender gets the linear values
(converted to WORKING_SPACE); the view is Standard / look None / exposure 0 /
gamma 1 / display matching GAMUT, so a camera-facing top/bottom face renders as the exact sRGB-encoded value.
"""

# ----------------------------------------------------------------------------
# Parameters
# ----------------------------------------------------------------------------
GAMUT = "Display P3"                       # "sRGB" or "Display P3": which blocks exist and how the PNG is encoded
WORKING_SPACE = "Linear Rec.2020"          # Blender scene-linear space; wide enough that P3 colours stay positive
HUE_FAMILIES = ["R", "YR", "Y", "GY", "G", "BG", "B", "PB", "P", "RP"]
HUE_STEPS = [2.5, 5.0, 7.5, 10.0]          # 4 x 10 = 40 hues, 9 deg each
HUE_ANGLE_FIRST = 0.0                      # angle (deg) of the first hue (2.5R); hues go counterclockwise
VALUES = range(1, 10)                      # Munsell values 1..9 (N1..N9)
CHROMA_STEP = 2
CHROMA_MAX = 40                            # search limit; the gamut stops far below

# Height of one value step, per gamut: the server's sRGB icon keeps its proportions (1.75); the phone's Display P3
# icon stands taller (1.98, the owner's pick of 2026-12-27).
H = {"sRGB": 1.75, "Display P3": 1.98}[GAMUT]
K = 0.42                                   # radius per chroma unit
CYL_RADIUS = 0.9                           # neutral cylinder radius
GAP = 0.02                                 # gap between blocks
SEGMENTS_PER_HUE = 12                      # arc segments per 9 deg hue sector (>= 8)

# Skin wedge (opaque when SKIN_OPAQUE is True)
SKIN_HUES = ["10R", "2.5YR", "5YR", "7.5YR", "10YR"]
SKIN_VALUES = (2, 9)                       # inclusive
SKIN_CHROMA_MAX = 6
SKIN_OPAQUE = True                         # False: the wedge uses the same alpha as the rest
NEUTRAL_OPAQUE = True                      # neutral cylinder fully opaque

# Transparency of everything else.
# "uniform": every non-skin, non-neutral block gets UNIFORM_ALPHA (see all around the cylinder).
# "depth":   alpha = A0 + A1 * t**GAMMA_T, with occluders of the wedge/cylinder cleared,
# t = 1 nearest the camera, 0 farthest (by block centroid depth)
ALPHA_MODE = "depth"
UNIFORM_ALPHA = 0.15
ALPHA_FLOOR = 0.03
ALPHA_RANGE = 0.42
ALPHA_GAMMA = 2.2
OCCLUDER_ALPHA = ALPHA_FLOOR               # blocks between camera and wedge
OCCLUDER_FEATHER = 1.2                     # 2D distance (scene units) over which occluder alpha eases back
CLEAR_IN_FRONT_OF_NEUTRAL = True           # also keep blocks in front of the neutral cylinder nearly invisible

# Camera
CAM_ANCHOR_HUE = "5YR"
CAM_AZIMUTH_OFFSET = 32.0                  # deg, counterclockwise from the anchor hue direction
CAM_ELEVATION = 22.0                       # deg above the horizontal (negative = looking up from below)
FRAME_FILL = 0.90                          # solid fills this fraction of the frame

# Side darkening (emission multiplier). The horizontal faces that face the camera
# (tops when looking down, bottoms when looking up) stay at 1.0 = exact colour.
SHADE_CAP = 1.0
SHADE_OTHER_CAP = 0.55
GLOW_BOOST = 1.0                           # extra glow on shaded faces only (clamped to 1.0 so the
                                           # camera-facing faces keep the exact colour)
SHADE_SIDE_MIN = 0.70
SHADE_SIDE_MAX = 0.90
SHADE_LIGHT_AZIMUTH_OFFSET = 40.0          # deg, relative to camera azimuth (key from camera-left)

# Output
RESOLUTION = 2048
SAMPLES = 512
BACKGROUND_SRGB8 = (0x3A, 0x3A, 0x3A)
TRANSPARENT_BOUNCES = 1024

# ----------------------------------------------------------------------------
import math
import os
import sys
import warnings

import bpy
import numpy as np
from mathutils import Vector

warnings.filterwarnings("ignore")
import colour  # noqa: E402

colour.utilities.filter_warnings(colour_usage_warnings=True)


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    out = os.path.dirname(os.path.abspath(__file__))
    samples, render = SAMPLES, True
    i = 0
    while i < len(argv):
        if argv[i] == "--out":
            out = argv[i + 1]; i += 1
        elif argv[i] == "--samples":
            samples = int(argv[i + 1]); i += 1
        elif argv[i] == "--no-render":
            render = False
        i += 1
    return out, samples, render


# ----------------------------------------------------------------------------
# Colour
# ----------------------------------------------------------------------------
ILL_C = colour.CCS_ILLUMINANTS["CIE 1931 2 Degree Standard Observer"]["C"]
GAMUT_CS = colour.RGB_COLOURSPACES[GAMUT]
WORK_CS = colour.RGB_COLOURSPACES[{"Linear Rec.709": "sRGB", "Linear Rec.2020": "ITU-R BT.2020",
                                   "ACEScg": "ACEScg"}[WORKING_SPACE]]
DISPLAY = {"sRGB": "sRGB", "Display P3": "Display P3"}[GAMUT]
OUT_NAME = {"sRGB": "munsell_solid", "Display P3": "munsell_solid_p3"}[GAMUT]


def to_working(rgb_gamut_lin):
    """Linear gamut RGB -> Blender's linear working space (both D65)."""
    return np.asarray(colour.RGB_to_RGB(rgb_gamut_lin, GAMUT_CS, WORK_CS), dtype=np.float64)


def munsell_linear_srgb(spec):
    """Linear RGB in GAMUT (D65, Bradford from C) for a Munsell spec, or None if the
    renotation data does not cover it."""
    try:
        xyY = colour.munsell_colour_to_xyY(spec)
    except Exception:
        return None
    XYZ = colour.xyY_to_XYZ(xyY)
    rgb = colour.XYZ_to_RGB(XYZ, GAMUT_CS, illuminant=ILL_C,
                            chromatic_adaptation_transform="Bradford",
                            apply_cctf_encoding=False)
    return np.asarray(rgb, dtype=np.float64)


def in_gamut(rgb, eps=1e-9):
    return rgb is not None and bool(np.all(rgb >= -eps) and np.all(rgb <= 1 + eps))


def encode8(rgb_lin):
    enc = GAMUT_CS.cctf_encoding(np.clip(rgb_lin, 0, 1))
    return np.round(enc * 255).astype(int)


def hue_names():
    return [f"{s:g}{f}" for f in HUE_FAMILIES for s in HUE_STEPS]


# ----------------------------------------------------------------------------
# Blocks
# ----------------------------------------------------------------------------
class Block:
    __slots__ = ("kind", "spec", "hue_i", "value", "chroma", "rgb", "opaque",
                 "alpha", "verts", "faces", "face_kind", "corner_n")


def build_blocks():
    hues = hue_names()
    blocks, out_of_gamut_gaps = [], []
    for v in VALUES:
        b = Block()
        b.kind, b.spec, b.hue_i, b.value, b.chroma = "neutral", f"N{v}", -1, v, 0
        b.rgb = munsell_linear_srgb(f"N{v}")
        b.rgb = np.clip(b.rgb, 0, 1)  # neutrals are inside by construction; clip float dust
        b.opaque = True
        blocks.append(b)
    for hi, hn in enumerate(hues):
        for v in VALUES:
            seen_out = False
            for c in range(CHROMA_STEP, CHROMA_MAX + 1, CHROMA_STEP):
                spec = f"{hn} {v}/{c}"
                rgb = munsell_linear_srgb(spec)
                if not in_gamut(rgb):
                    seen_out = True
                    if rgb is None:
                        break
                    continue
                if seen_out:
                    out_of_gamut_gaps.append(spec)
                b = Block()
                b.kind, b.spec, b.hue_i, b.value, b.chroma, b.rgb = "chip", spec, hi, v, c, rgb
                b.opaque = (hn in SKIN_HUES and SKIN_VALUES[0] <= v <= SKIN_VALUES[1]
                            and c <= SKIN_CHROMA_MAX)
                blocks.append(b)
    return blocks, out_of_gamut_gaps


def hue_angle(i):
    return math.radians(HUE_ANGLE_FIRST + i * 360.0 / (len(HUE_FAMILIES) * len(HUE_STEPS)))


def geom_sector(b):
    n_h = len(HUE_FAMILIES) * len(HUE_STEPS)
    half = math.pi / n_h
    th0, th1 = hue_angle(b.hue_i) - half, hue_angle(b.hue_i) + half
    r_in = CYL_RADIUS + K * (b.chroma - CHROMA_STEP) + GAP / 2
    r_out = CYL_RADIUS + K * b.chroma - GAP / 2
    if b.chroma == CHROMA_STEP:
        r_in = CYL_RADIUS + GAP
    z0, z1 = (b.value - 1) * H + GAP / 2, b.value * H - GAP / 2
    S = SEGMENTS_PER_HUE

    def arc(r):
        d = math.asin((GAP / 2) / r)  # parallel offset of radial faces -> constant linear gap
        a0, a1 = th0 + d, th1 - d
        return [a0 + (a1 - a0) * k / S for k in range(S + 1)]

    ai, ao = arc(r_in), arc(r_out)
    verts = []
    idx = {}
    for name, r, angs in (("i", r_in, ai), ("o", r_out, ao)):
        for lvl, z in (("b", z0), ("t", z1)):
            for k, a in enumerate(angs):
                idx[(name, lvl, k)] = len(verts)
                verts.append((r * math.cos(a), r * math.sin(a), z))
    faces, kinds, cn = [], [], []
    up, dn = (0, 0, 1), (0, 0, -1)

    def rad(a, s):
        return (s * math.cos(a), s * math.sin(a), 0.0)

    for k in range(S):
        I = lambda n, l, kk: idx[(n, l, kk)]
        faces.append((I("i", "t", k), I("o", "t", k), I("o", "t", k + 1), I("i", "t", k + 1)))
        kinds.append("top"); cn.append([up] * 4)
        faces.append((I("i", "b", k), I("i", "b", k + 1), I("o", "b", k + 1), I("o", "b", k)))
        kinds.append("bottom"); cn.append([dn] * 4)
        faces.append((I("o", "b", k), I("o", "b", k + 1), I("o", "t", k + 1), I("o", "t", k)))
        kinds.append("side"); cn.append([rad(ao[k], 1), rad(ao[k + 1], 1), rad(ao[k + 1], 1), rad(ao[k], 1)])
        faces.append((I("i", "b", k), I("i", "t", k), I("i", "t", k + 1), I("i", "b", k + 1)))
        kinds.append("side"); cn.append([rad(ai[k], -1), rad(ai[k], -1), rad(ai[k + 1], -1), rad(ai[k + 1], -1)])
    I = lambda n, l, kk: idx[(n, l, kk)]
    n0 = (math.sin(th0), -math.cos(th0), 0.0)
    faces.append((I("i", "b", 0), I("o", "b", 0), I("o", "t", 0), I("i", "t", 0)))
    kinds.append("side"); cn.append([n0] * 4)
    n1 = (-math.sin(th1), math.cos(th1), 0.0)
    faces.append((I("i", "b", S), I("i", "t", S), I("o", "t", S), I("o", "b", S)))
    kinds.append("side"); cn.append([n1] * 4)
    b.verts, b.faces, b.face_kind, b.corner_n = verts, faces, kinds, cn


def geom_cylinder(b):
    N = SEGMENTS_PER_HUE * len(HUE_FAMILIES) * len(HUE_STEPS)
    z0, z1 = (b.value - 1) * H + GAP / 2, b.value * H - GAP / 2
    angs = [2 * math.pi * k / N for k in range(N)]
    verts = [(CYL_RADIUS * math.cos(a), CYL_RADIUS * math.sin(a), z) for z in (z0, z1) for a in angs]
    cb, ct = len(verts), len(verts) + 1
    verts += [(0, 0, z0), (0, 0, z1)]
    faces, kinds, cn = [], [], []
    for k in range(N):
        k1 = (k + 1) % N
        faces.append((N + k, N + k1, ct)); kinds.append("top"); cn.append([(0, 0, 1)] * 3)
        faces.append((k1, k, cb)); kinds.append("bottom"); cn.append([(0, 0, -1)] * 3)
        faces.append((k, k1, N + k1, N + k)); kinds.append("side")
        r = lambda a: (math.cos(a), math.sin(a), 0.0)
        cn.append([r(angs[k]), r(angs[k1]), r(angs[k1]), r(angs[k])])
    b.verts, b.faces, b.face_kind, b.corner_n = verts, faces, kinds, cn


# ----------------------------------------------------------------------------
# Camera and transparency
# ----------------------------------------------------------------------------
def camera_basis():
    az = hue_angle(hue_names().index(CAM_ANCHOR_HUE)) + math.radians(CAM_AZIMUTH_OFFSET)
    el = math.radians(CAM_ELEVATION)
    d = Vector((math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)))  # toward camera
    rot = (-d).to_track_quat("-Z", "Y")
    right, up = rot @ Vector((1, 0, 0)), rot @ Vector((0, 1, 0))
    return az, d, rot, right, up


def convex_hull(pts):
    pts = sorted(set(map(tuple, pts)))
    if len(pts) < 3:
        return pts
    cross = lambda o, a, b: (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    lo, hi = [], []
    for p in pts:
        while len(lo) >= 2 and cross(lo[-2], lo[-1], p) <= 0:
            lo.pop()
        lo.append(p)
    for p in reversed(pts):
        while len(hi) >= 2 and cross(hi[-2], hi[-1], p) <= 0:
            hi.pop()
        hi.append(p)
    return lo[:-1] + hi[:-1]


def poly_distance(a, b):
    """Separation distance between two convex polygons (0 if they overlap), via SAT."""
    best = -1e9
    for P, Q in ((a, b), (b, a)):
        for i in range(len(P)):
            p0, p1 = P[i], P[(i + 1) % len(P)]
            ex, ey = p1[0] - p0[0], p1[1] - p0[1]
            L = math.hypot(ex, ey)
            if L == 0:
                continue
            nx, ny = ey / L, -ex / L
            pa = [x * nx + y * ny for x, y in P]
            pb = [x * nx + y * ny for x, y in Q]
            best = max(best, min(pb) - max(pa), min(pa) - max(pb))
    return max(best, 0.0)


def assign_alpha(blocks, d, right, up):
    deps = {}
    for b in blocks:
        c = np.mean(np.asarray(b.verts), axis=0)
        deps[id(b)] = float(np.dot(c, d))
    smin, smax = min(deps.values()), max(deps.values())
    proj = lambda b: [(float(np.dot(p, right)), float(np.dot(p, up))) for p in b.verts]
    targets = [[b for b in blocks if b.opaque and b.kind == "chip"]]
    if CLEAR_IN_FRONT_OF_NEUTRAL:
        targets.append([b for b in blocks if b.kind == "neutral"])
    targets = [(convex_hull([q for b in grp for q in proj(b)]),
                float(np.mean([deps[id(b)] for b in grp]))) for grp in targets]
    n_occ = 0
    for b in blocks:
        if b.opaque:
            b.alpha = 1.0 if (NEUTRAL_OPAQUE if b.kind == "neutral" else SKIN_OPAQUE) else UNIFORM_ALPHA
            continue
        if ALPHA_MODE == "uniform":
            b.alpha = UNIFORM_ALPHA
            continue
        t = (deps[id(b)] - smin) / (smax - smin)
        a = ALPHA_FLOOR + ALPHA_RANGE * t ** ALPHA_GAMMA
        hull_b = None
        dist = math.inf
        for hull, depth in targets:
            if deps[id(b)] > depth:  # nearer the camera than the target
                hull_b = hull_b or convex_hull(proj(b))
                dist = min(dist, poly_distance(hull_b, hull))
        if dist < OCCLUDER_FEATHER:
            s = dist / OCCLUDER_FEATHER
            s = s * s * (3 - 2 * s)
            a = OCCLUDER_ALPHA + (a - OCCLUDER_ALPHA) * s if a > OCCLUDER_ALPHA else a
            n_occ += dist == 0
        b.alpha = a
    return n_occ


# ----------------------------------------------------------------------------
# Blender scene
# ----------------------------------------------------------------------------
def srgb8_to_linear(c8):
    return [float(colour.cctf_decoding(v / 255.0, function="sRGB")) for v in c8]


def build_mesh(blocks, light_dir_xy):
    cap = "top" if CAM_ELEVATION >= 0 else "bottom"  # horizontal face kind seen by the camera
    verts, faces, f_col, f_alpha, f_block, f_top, c_shade = [], [], [], [], [], [], []
    for bi, b in enumerate(blocks):
        off = len(verts)
        verts += b.verts
        for f, kind, ns in zip(b.faces, b.face_kind, b.corner_n):
            faces.append(tuple(off + i for i in f))
            f_col.append((*to_working(b.rgb), 1.0))
            f_alpha.append(b.alpha)
            f_block.append(bi)
            f_top.append(kind == cap)
            for n in ns:
                if kind == cap:
                    s = SHADE_CAP
                elif kind in ("top", "bottom"):
                    s = SHADE_OTHER_CAP
                else:
                    lam = 0.5 + 0.5 * (n[0] * light_dir_xy[0] + n[1] * light_dir_xy[1])
                    s = SHADE_SIDE_MIN + (SHADE_SIDE_MAX - SHADE_SIDE_MIN) * lam
                c_shade.append(min(1.0, s * GLOW_BOOST) if kind != cap else s)
    me = bpy.data.meshes.new("MunsellSolid")
    me.from_pydata(verts, [], faces)
    me.validate(clean_customdata=False)
    assert len(me.polygons) == len(faces), "mesh validation dropped faces"
    a = me.attributes.new("col", "FLOAT_COLOR", "FACE")
    a.data.foreach_set("color", np.asarray(f_col, np.float32).ravel())
    a = me.attributes.new("alpha", "FLOAT", "FACE")
    a.data.foreach_set("value", np.asarray(f_alpha, np.float32))
    a = me.attributes.new("block", "INT", "FACE")
    a.data.foreach_set("value", np.asarray(f_block, np.int32))
    a = me.attributes.new("shade", "FLOAT", "CORNER")
    a.data.foreach_set("value", np.asarray(c_shade, np.float32))
    for p in me.polygons:
        p.use_smooth = False
    return me, np.asarray(f_block), np.asarray(f_top)


def build_material():
    m = bpy.data.materials.new("MunsellEmission")
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    N = nt.nodes.new
    out = N("ShaderNodeOutputMaterial")
    col = N("ShaderNodeAttribute"); col.attribute_name = "col"
    shade = N("ShaderNodeAttribute"); shade.attribute_name = "shade"
    alpha = N("ShaderNodeAttribute"); alpha.attribute_name = "alpha"
    geo = N("ShaderNodeNewGeometry")
    scale = N("ShaderNodeVectorMath"); scale.operation = "SCALE"
    emit = N("ShaderNodeEmission"); emit.inputs["Strength"].default_value = 1.0
    transp = N("ShaderNodeBsdfTransparent")
    inv = N("ShaderNodeMath"); inv.operation = "SUBTRACT"; inv.inputs[0].default_value = 1.0
    fac = N("ShaderNodeMath"); fac.operation = "MULTIPLY"
    mix = N("ShaderNodeMixShader")
    L = nt.links.new
    L(col.outputs["Color"], scale.inputs[0])
    L(shade.outputs["Fac"], scale.inputs["Scale"])
    L(scale.outputs["Vector"], emit.inputs["Color"])
    # back faces of see-through blocks are skipped, so each block is one layer
    L(geo.outputs["Backfacing"], inv.inputs[1])
    L(alpha.outputs["Fac"], fac.inputs[0])
    L(inv.outputs["Value"], fac.inputs[1])
    L(fac.outputs["Value"], mix.inputs["Fac"])
    L(transp.outputs["BSDF"], mix.inputs[1])
    L(emit.outputs["Emission"], mix.inputs[2])
    L(mix.outputs["Shader"], out.inputs["Surface"])
    for i, n in enumerate((col, shade, alpha, geo, scale, inv, fac, emit, transp, mix, out)):
        n.location = (i * 200, 0)
    m.cycles.emission_sampling = "NONE"
    return m


def setup_gpu(scene):
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for backend in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = backend
        except TypeError:
            continue
        prefs.get_devices()
        devs = [d for d in prefs.devices if d.type == backend]
        if devs:
            for d in prefs.devices:
                d.use = d.type == backend
            scene.cycles.device = "GPU"
            return backend, [d.name for d in devs]
    raise RuntimeError("No OptiX or CUDA device available")


def setup_scene(samples):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    backend, devs = setup_gpu(scene)
    c = scene.cycles
    c.samples = samples
    c.use_adaptive_sampling = False
    c.use_denoising = False
    c.max_bounces = 0
    c.diffuse_bounces = c.glossy_bounces = c.transmission_bounces = c.volume_bounces = 0
    c.transparent_max_bounces = TRANSPARENT_BOUNCES
    c.film_exposure = 1.0
    c.seed = 0
    r = scene.render
    r.resolution_x = r.resolution_y = RESOLUTION
    r.resolution_percentage = 100
    r.film_transparent = False
    r.dither_intensity = 0.0
    r.image_settings.file_format = "PNG"
    r.image_settings.color_mode = "RGB"
    r.image_settings.color_depth = "8"
    r.image_settings.compression = 15
    vs = scene.view_settings
    bpy.ops.wm.set_working_color_space(working_space=WORKING_SPACE, convert_colors=False)
    assert bpy.data.colorspace.working_space == WORKING_SPACE
    scene.display_settings.display_device = DISPLAY
    vs.view_transform = "Standard"
    vs.look = "None"
    vs.exposure = 0.0
    vs.gamma = 1.0
    vs.use_curve_mapping = False
    vs.use_white_balance = False
    scene.sequencer_colorspace_settings.name = "sRGB"
    world = bpy.data.worlds.new("Background")
    world.use_nodes = True
    bg = world.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (*srgb8_to_linear(BACKGROUND_SRGB8), 1.0)
    bg.inputs["Strength"].default_value = 1.0
    scene.world = world
    return scene, backend, devs


def fix_png_colour_tags(png):
    """Blender tags a Display P3 PNG with cICP + a P3 ICC profile, but also writes an
    sRGB chunk and cHRM with sRGB primaries. Drop the sRGB chunk and rewrite cHRM to
    the gamut's primaries so every tag agrees. Pixel data is untouched."""
    import struct, zlib
    if GAMUT == "sRGB":
        return
    d = open(png, "rb").read()
    out, i = [d[:8]], 8
    wx, wy = GAMUT_CS.whitepoint
    prim = [v for xy in GAMUT_CS.primaries for v in xy]
    while i < len(d):
        n, t = struct.unpack(">I4s", d[i:i + 8])
        body = d[i + 8:i + 8 + n]
        if t == b"sRGB":
            pass
        elif t == b"cHRM":
            body = struct.pack(">8I", *[round(v * 1e5) for v in (wx, wy, *prim)])
            out.append(struct.pack(">I", len(body)) + t + body + struct.pack(">I", zlib.crc32(t + body)))
        else:
            out.append(d[i:i + 12 + n])
        i += 12 + n
    open(png, "wb").write(b"".join(out))


# ----------------------------------------------------------------------------
# Verification
# ----------------------------------------------------------------------------
def verify(scene, obj, png, blocks, f_block, f_top, cam_loc, d, right, up, ortho, centre):
    import OpenImageIO as oiio
    img = oiio.ImageBuf(png).get_pixels(oiio.UINT8)[:, :, :3].astype(int)
    Hh, Ww = img.shape[:2]
    dg = bpy.context.evaluated_depsgraph_get()

    def cast(px, py):
        u = centre[0] + ((px + 0.5) / Ww - 0.5) * ortho
        w = centre[1] + (0.5 - (py + 0.5) / Hh) * ortho
        o = right * u + up * w + d * 100.0
        hit, _, _, fi, ob, _ = scene.ray_cast(dg, o, -d)
        return fi if hit and ob == obj else None

    per_block = {}
    step = 8
    for py in range(4, Hh - 4, step):
        for px in range(4, Ww - 4, step):
            fi = cast(px, py)
            if fi is None or not f_top[fi]:
                continue
            b = blocks[f_block[fi]]
            if b.alpha < 1.0:
                continue
            # interior pixel: neighbours 3 px away hit the same block's top
            ok = True
            for dx, dy in ((3, 0), (-3, 0), (0, 3), (0, -3), (3, 3), (-3, -3), (3, -3), (-3, 3)):
                fj = cast(px + dx, py + dy)
                if fj is None or f_block[fj] != f_block[fi] or not f_top[fj]:
                    ok = False
                    break
            if ok:
                per_block.setdefault(f_block[fi], []).append((px, py))

    rows, worst = [], 0
    for bi, pts in sorted(per_block.items(), key=lambda kv: (blocks[kv[0]].kind, blocks[kv[0]].spec)):
        b = blocks[bi]
        exp = encode8(b.rgb)
        got = np.array([img[py, px] for px, py in pts])
        err = int(np.abs(got - exp).max())
        worst = max(worst, err)
        rows.append((b.spec, len(pts), tuple(exp), tuple(got[0]), err))
    bgpix = img[2, 2]
    bg_err = int(np.abs(bgpix - np.array(BACKGROUND_SRGB8)).max())
    print("\nVerification (clean cap pixels: first hit is the block's camera-facing top/bottom face, 3 px from any edge)")
    print(f"{'spec':<16}{'px':>5}  {'expected':<16}{'got':<16}max|err|")
    for spec, n, e, g, err in rows:
        print(f"{spec:<16}{n:>5}  {str(e):<16}{str(g):<16}{err}")
    print(f"background expected {BACKGROUND_SRGB8} got {tuple(bgpix)} err {bg_err}")
    if not rows:
        print("no opaque blocks in this render, so no face shows its colour unblended; "
              "set SKIN_OPAQUE or NEUTRAL_OPAQUE = True to check face colours")
    print(f"blocks checked: {len(rows)}, worst error {worst}/255 -> {'PASS' if worst <= 1 and bg_err <= 1 else 'FAIL'}")
    return worst, rows


# ----------------------------------------------------------------------------
def main():
    out_dir, samples, do_render = parse_args()
    os.makedirs(out_dir, exist_ok=True)
    scene, backend, devs = setup_scene(samples)
    print(f"Cycles on {backend}: {devs}")

    blocks, gaps = build_blocks()
    chips = [b for b in blocks if b.kind == "chip"]
    print(f"gamut {GAMUT}, working space {WORKING_SPACE}, display {DISPLAY}")
    print(f"{len(chips)} in-gamut chips, {sum(b.opaque for b in chips)} in the skin wedge, "
          f"max chroma {max(b.chroma for b in chips)}")
    if gaps:
        print(f"in-gamut chips beyond an out-of-gamut step (kept): {gaps}")
    for b in blocks:
        (geom_cylinder if b.kind == "neutral" else geom_sector)(b)

    az, d, rot, right, up = camera_basis()
    n_occ = assign_alpha(blocks, d, right, up)
    if ALPHA_MODE == "uniform":
        print(f"uniform alpha {UNIFORM_ALPHA} on all see-through blocks")
    else:
        print(f"{n_occ} blocks overlap the wedge/cylinder from the camera side (alpha {OCCLUDER_ALPHA})")

    la = az + math.radians(SHADE_LIGHT_AZIMUTH_OFFSET)
    me, f_block, f_top = build_mesh(blocks, (math.cos(la), math.sin(la)))
    obj = bpy.data.objects.new("MunsellSolid", me)
    scene.collection.objects.link(obj)
    obj.data.materials.append(build_material())

    # Orthographic camera, framed on the projected silhouette
    allv = np.asarray([p for b in blocks for p in b.verts])
    u = allv @ np.asarray(right)
    w = allv @ np.asarray(up)
    centre = ((u.min() + u.max()) / 2, (w.min() + w.max()) / 2)
    ortho = max(u.max() - u.min(), w.max() - w.min()) / FRAME_FILL
    cam_data = bpy.data.cameras.new("Camera")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = ortho
    cam_data.clip_start, cam_data.clip_end = 0.1, 400.0
    cam = bpy.data.objects.new("Camera", cam_data)
    cam.location = right * centre[0] + up * centre[1] + d * 100.0
    cam.rotation_mode = "QUATERNION"
    cam.rotation_quaternion = rot
    scene.collection.objects.link(cam)
    scene.camera = cam

    blend = os.path.join(out_dir, OUT_NAME + ".blend")
    png = os.path.join(out_dir, OUT_NAME + ".png")
    scene.render.filepath = png
    bpy.ops.wm.save_as_mainfile(filepath=blend)
    print(f"saved {blend}")
    if not do_render:
        return
    bpy.ops.render.render(write_still=True)
    fix_png_colour_tags(png)
    print(f"rendered {png}")
    worst, _ = verify(scene, obj, png, blocks, f_block, f_top, cam.location, d, right, up, ortho, centre)
    if worst > 1:
        sys.exit(1)


if __name__ == "__main__":
    main()
