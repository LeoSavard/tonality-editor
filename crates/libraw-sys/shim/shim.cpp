/* SPDX-License-Identifier: Apache-2.0 */
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
#include "shim.h"
#include "libraw/libraw.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

namespace {

/* A TIFF read through LibRaw's own input stream (a file or bytes in memory), for the two DNG fields LibRaw folds
   into one number: BlackLevelDeltaH and BlackLevelDeltaV, a black level per column and per row of the active
   area, whose means it adds to the black level and whose arrays it drops (metadata/tiff.cpp, 0xc61b). */
struct Tiff {
  LibRaw_abstract_datastream *s;
  bool le = true;

  bool bytes(INT64 at, void *dst, size_t n) {
    s->seek(at, SEEK_SET);
    return s->read(dst, 1, n) == (int)n;
  }
  uint16_t u16(const unsigned char *b) const { return le ? b[0] | b[1] << 8 : b[1] | b[0] << 8; }
  uint32_t u32(const unsigned char *b) const {
    return le ? b[0] | b[1] << 8 | b[2] << 16 | (uint32_t)b[3] << 24
              : b[3] | b[2] << 8 | b[1] << 16 | (uint32_t)b[0] << 24;
  }

  /* `count` numbers of TIFF type `type` from an entry's value field (inline when they fit in its four bytes).
     False for a type that holds no numbers. */
  bool numbers(uint16_t type, uint32_t count, const unsigned char *field, std::vector<double> &out) {
    static const unsigned size[14] = {0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4};
    if (type == 0 || type > 13 || type == 1 || type == 2 || type == 6 || type == 7) return false;
    if (count == 0 || count > (1u << 20)) return false;
    const size_t n = (size_t)size[type] * count;
    std::vector<unsigned char> b(n);
    if (n <= 4)
      std::memcpy(b.data(), field, n);
    else if (!bytes(u32(field), b.data(), n))
      return false;
    out.resize(count);
    for (uint32_t i = 0; i < count; i++) {
      const unsigned char *p = b.data() + (size_t)i * size[type];
      double v = 0;
      switch (type) {
      case 3: v = u16(p); break;
      case 8: v = (int16_t)u16(p); break;
      case 4: case 13: v = u32(p); break;
      case 9: v = (int32_t)u32(p); break;
      case 5: { uint32_t den = u32(p + 4); v = den ? (double)u32(p) / den : 0; break; }
      case 10: { int32_t den = (int32_t)u32(p + 4); v = den ? (double)(int32_t)u32(p) / den : 0; break; }
      case 11: { uint32_t w = u32(p); float f; std::memcpy(&f, &w, 4); v = f; break; }
      case 12: {
        uint64_t w = le ? (uint64_t)u32(p) | (uint64_t)u32(p + 4) << 32 : (uint64_t)u32(p) << 32 | u32(p + 4);
        std::memcpy(&v, &w, 8);
        break;
      }
      }
      out[i] = v;
    }
    return true;
  }
};

/* What the raw image's IFD states that LibRaw doesn't keep as stated: BlackLevelDeltaH and DeltaV (LibRaw keeps their
   means), and DefaultCropOrigin and Size with the ActiveArea they are measured from (LibRaw moves the crop's corner
   onto the CFA's period, for its own cropping before the demosaic: an X100F's 16, 21 becomes 18, 24). */
struct RawIfd {
  std::vector<double> dh, dv, origin, size, active;
};

/* The raw image's IFD — full resolution (NewSubfileType 0), CFA or linear raw, the size of LibRaw's raw image where
   more than one is — in IFD0, a SubIFD, or further along either chain. False when the file has none. */
bool raw_ifd(LibRaw *r, RawIfd &out) {
  out = RawIfd{};
  const libraw_data_t &d = r->imgdata;
  LibRaw_abstract_datastream *s = r->get_internal_data_pointer()->internal_data.input;
  if (!s || !s->valid()) return false;
  Tiff t{s};
  const INT64 was = s->tell();
  unsigned char head[8];
  bool found = false;
  if (t.bytes(0, head, 8) && (head[0] == 'I' || head[0] == 'M') && head[0] == head[1]) {
    t.le = head[0] == 'I';
    std::vector<uint32_t> todo{t.u32(head + 4)}, seen;
    while (!todo.empty() && seen.size() < 64) {
      const uint32_t at = todo.back();
      todo.pop_back();
      if (!at || std::find(seen.begin(), seen.end(), at) != seen.end()) continue;
      seen.push_back(at);
      unsigned char nb[2];
      if (!t.bytes(at, nb, 2)) continue;
      const unsigned n = t.u16(nb);
      if (n == 0 || n > 4096) continue;
      std::vector<unsigned char> e((size_t)n * 12 + 4);
      if (!t.bytes((INT64)at + 2, e.data(), e.size())) continue;
      uint32_t width = 0, height = 0, kind = 0, photometric = 0;
      const unsigned char *field[5] = {nullptr, nullptr, nullptr, nullptr, nullptr};
      static const uint16_t wanted[5] = {50715, 50716, 50719, 50720, 50829};
      for (unsigned i = 0; i < n; i++) {
        const unsigned char *p = e.data() + (size_t)i * 12;
        const uint16_t tag = t.u16(p), type = t.u16(p + 2);
        const uint32_t value = type == 3 ? t.u16(p + 8) : t.u32(p + 8);
        if (tag == 254) kind = value;
        else if (tag == 256) width = value;
        else if (tag == 257) height = value;
        else if (tag == 262) photometric = value;
        else if (tag == 330) {
          std::vector<double> subs;
          if (t.numbers(type, t.u32(p + 4), p + 8, subs))
            for (double o : subs) todo.push_back((uint32_t)o);
        }
        for (int k = 0; k < 5; k++)
          if (tag == wanted[k]) field[k] = p;
      }
      todo.push_back(t.u32(e.data() + (size_t)n * 12)); /* the next IFD in this chain */
      if (kind != 0 || (photometric != 32803 && photometric != 34892)) continue;
      const bool exact = width == d.sizes.raw_width && height == d.sizes.raw_height;
      if (found && !exact) continue;
      RawIfd f;
      std::vector<double> *to[5] = {&f.dh, &f.dv, &f.origin, &f.size, &f.active};
      for (int k = 0; k < 5; k++)
        if (field[k]) t.numbers(t.u16(field[k] + 2), t.u32(field[k] + 4), field[k] + 8, *to[k]);
      out = f;
      found = true;
      if (exact) break;
    }
  }
  s->seek(was, SEEK_SET);
  return found;
}

/* The black level at visible (row, col) as LibRaw holds it, without per-row or per-column deltas: the scalar, the
   colour's own, and the repeat pattern (BlackLevelRepeatDim), whose origin is the visible area's corner as it is in
   LibRaw's own subtraction. `fractional` takes a DNG's levels from LibRaw's float copies (dng_levels), which keep a
   black of 16.5 that its integers truncate to 16. */
float black_at(const libraw_colordata_t &k, bool fractional, unsigned pr, unsigned pc, int c, unsigned row,
               unsigned col) {
  const unsigned p = pr && pc ? 6 + (row % pr) * pc + col % pc : 0;
  if (fractional)
    return k.dng_levels.dng_fblack + k.dng_levels.dng_fcblack[c] + (p ? k.dng_levels.dng_fcblack[p] : 0.f);
  return (float)k.black + (float)k.cblack[c] + (p ? (float)k.cblack[p] : 0.f);
}

unsigned gcd(unsigned a, unsigned b) { return b ? gcd(b, a % b) : a; }

/* A DNG's DefaultCrop, inside LibRaw's visible area: x, y, width, height, as the file states it (`raw_ifd`). The crop
   is measured from the ActiveArea's corner, where LibRaw's visible area starts unless it evened an odd margin. All
   zero when the file has none, or when it is the whole visible area. DNGs only: other formats' inset crops are their
   maker's own framing, which the DNG specification doesn't define. */
void default_crop(LibRaw *r, const RawIfd *known, int32_t crop[4]) {
  crop[0] = crop[1] = crop[2] = crop[3] = 0;
  const libraw_data_t &d = r->imgdata;
  if (!d.idata.dng_version) return;
  RawIfd read;
  if (!known) {
    if (!raw_ifd(r, read)) return;
    known = &read;
  }
  const RawIfd &f = *known;
  if (f.origin.size() != 2 || f.size.size() != 2) return;
  const double top = f.active.size() == 4 ? f.active[0] : 0, left = f.active.size() == 4 ? f.active[1] : 0;
  const int x = (int)std::lround(left + f.origin[0]) - (int)d.sizes.left_margin;
  const int y = (int)std::lround(top + f.origin[1]) - (int)d.sizes.top_margin;
  const int w = (int)std::lround(f.size[0]), h = (int)std::lround(f.size[1]);
  if (w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > (int)d.sizes.width || y + h > (int)d.sizes.height) return;
  if (w == (int)d.sizes.width && h == (int)d.sizes.height) return;
  crop[0] = x;
  crop[1] = y;
  crop[2] = w;
  crop[3] = h;
}

} // namespace

void *sc_new(void) { return new LibRaw(); }
void sc_free(void *raw) { delete static_cast<LibRaw *>(raw); }

int sc_open(void *raw, const char *path) {
  LibRaw *r = static_cast<LibRaw *>(raw);
  r->imgdata.rawparams.max_raw_memory_mb = 8192; /* panoramas and medium format */
  return r->open_file(path);
}
int sc_open_buffer(void *raw, const void *data, size_t size) {
  LibRaw *r = static_cast<LibRaw *>(raw);
  r->imgdata.rawparams.max_raw_memory_mb = 8192;
  return r->open_buffer(data, size);
}
int sc_unpack(void *raw) { return static_cast<LibRaw *>(raw)->unpack(); }

void sc_get_info(void *raw, sc_info *i) {
  LibRaw *r = static_cast<LibRaw *>(raw);
  libraw_data_t &d = r->imgdata;
  std::memset(i, 0, sizeof(*i));
  i->width = d.sizes.width;
  i->height = d.sizes.height;
  i->flip = d.sizes.flip;
  i->colors = d.idata.colors;
  i->filters = d.idata.filters;
  i->is_dng = d.idata.dng_version != 0;
  i->black = (float)d.color.black;
  i->maximum = (float)d.color.maximum;
  for (int c = 0; c < 4; c++) {
    i->cam_mul[c] = d.color.cam_mul[c];
    i->pre_mul[c] = d.color.pre_mul[c];
    for (int k = 0; k < 3; k++) i->cam_xyz[c][k] = d.color.cam_xyz[c][k];
  }
  for (int n = 0; n < 2; n++) {
    i->dng_illuminant[n] = d.color.dng_color[n].illuminant;
    for (int c = 0; c < 4; c++)
      for (int k = 0; k < 3; k++) i->dng_colormatrix[n][c][k] = d.color.dng_color[n].colormatrix[c][k];
    for (int c = 0; c < 4; c++)
      for (int k = 0; k < 4; k++) i->dng_calibration[n][c][k] = d.color.dng_color[n].calibration[c][k];
  }
  for (int c = 0; c < 4; c++) i->dng_analogbalance[c] = d.color.dng_levels.analogbalance[c];
  i->iso = d.other.iso_speed;
  i->shutter = d.other.shutter;
  i->aperture = d.other.aperture;
  i->focal_len = d.other.focal_len;
  i->timestamp = (int64_t)d.other.timestamp;
  std::strncpy(i->make, d.idata.make, sizeof(i->make) - 1);
  std::strncpy(i->model, d.idata.model, sizeof(i->model) - 1);
  std::strncpy(i->lens, d.lens.Lens, sizeof(i->lens) - 1);
  default_crop(r, nullptr, i->crop);
}

int sc_develop_linear(void *raw, int half_size, int quality, sc_image *out) {
  LibRaw *r = static_cast<LibRaw *>(raw);
  libraw_output_params_t &p = r->imgdata.params;
  p.half_size = half_size;
  p.user_qual = quality;
  p.use_camera_wb = 0;
  p.use_auto_wb = 0;
  for (int c = 0; c < 4; c++) p.user_mul[c] = 1.0f;
  p.no_auto_bright = 1;
  p.output_color = 0;     /* raw camera colour */
  p.output_bps = 16;
  p.gamm[0] = 1.0;
  p.gamm[1] = 1.0;
  p.highlight = 0;        /* clip at sensor saturation */
  int ret = r->dcraw_process();
  if (ret != LIBRAW_SUCCESS) return ret;
  int err = 0;
  libraw_processed_image_t *img = r->dcraw_make_mem_image(&err);
  if (!img) return err ? err : LIBRAW_UNSPECIFIED_ERROR;
  if (img->type != LIBRAW_IMAGE_BITMAP || img->colors != 3 || img->bits != 16) {
    LibRaw::dcraw_clear_mem(img);
    return LIBRAW_UNSPECIFIED_ERROR;
  }
  out->width = img->width;
  out->height = img->height;
  out->data = (uint16_t *)img->data;
  out->handle = img;
  return LIBRAW_SUCCESS;
}

void sc_image_free(sc_image *img) {
  if (img && img->handle) LibRaw::dcraw_clear_mem(static_cast<libraw_processed_image_t *>(img->handle));
  if (img) img->handle = nullptr;
}

const char *sc_strerror(int code) { return libraw_strerror(code); }

int sc_get_mosaic(void *raw, sc_mosaic *out) {
  LibRaw *r = static_cast<LibRaw *>(raw);
  libraw_data_t &d = r->imgdata;
  if (!d.rawdata.raw_image || !d.idata.filters) return LIBRAW_REQUEST_FOR_NONEXISTENT_IMAGE;
  const int w = d.sizes.width, h = d.sizes.height;
  const int top = d.sizes.top_margin, left = d.sizes.left_margin;
  /* Row stride in samples. LibRaw's own raw2image reads raw_pitch, which a decoder may set wider than
     raw_width (RawSpeed, some DNG paths); raw_width is the fallback for one that leaves it unset. */
  const size_t pitch = d.sizes.raw_pitch ? d.sizes.raw_pitch / sizeof(uint16_t) : (size_t)d.sizes.raw_width;
  if (w <= 0 || h <= 0 || (size_t)(left + w) > pitch) return LIBRAW_REQUEST_FOR_NONEXISTENT_IMAGE;
  uint16_t *buf = static_cast<uint16_t *>(malloc((size_t)w * h * sizeof(uint16_t)));
  if (!buf) return LIBRAW_UNSUFFICIENT_MEMORY;
  for (int y = 0; y < h; y++) std::memcpy(buf + (size_t)y * w, d.rawdata.raw_image + (size_t)(y + top) * pitch + left, w * sizeof(uint16_t));
  out->width = w;
  out->height = h;
  out->data = buf;
  out->white = (float)d.color.maximum;
  out->period = d.idata.filters == 9 ? 6 : 2;
  const unsigned period = out->period;
  for (int y = 0; y < 6; y++)
    for (int x = 0; x < 6; x++) out->pattern[y][x] = (uint8_t)r->COLOR(y, x);
  RawIfd ifd;
  const bool stated = d.idata.dng_version && raw_ifd(r, ifd);
  default_crop(r, stated ? &ifd : nullptr, out->crop);

  /* Black levels, as the DNG specification composes them: a level per CFA colour (`black`, which the ingest
     subtracts), and whatever varies within a colour — a repeat pattern that doesn't follow the CFA, per-row and
     per-column deltas — taken out of the samples here, rounded to the nearest unit. On a Bayer sensor a 2 × 2
     pattern is one level per colour (the second green is colour 3), so nothing is left to take out. */
  const libraw_colordata_t &k = d.color;
  unsigned pr = k.cblack[4], pc = k.cblack[5];
  if (!(pr && pc && pr * pc <= LIBRAW_CBLACK_SIZE - 6)) pr = pc = 0;
  /* One tile holds every combination of CFA colour and pattern position. */
  const unsigned ty = pr ? period / gcd(period, pr) * pr : period, tx = pc ? period / gcd(period, pc) * pc : period;
  const auto colour = [&](unsigned row, unsigned col) { return out->pattern[row % period][col % period]; };
  /* A DNG's float levels, where each agrees with the integer LibRaw made of it: the scalar to within two units (it
     truncates the level and rounds each delta array's mean), every per-colour and per-position level to within
     one (truncated). A file LibRaw reads through one of its special cases (Fuji's SuperCCD DNGs) keeps the integers
     it adjusted. */
  bool fractional = d.idata.dng_version != 0 && std::fabs(k.dng_levels.dng_fblack - (float)k.black) < 2.f;
  for (unsigned i = 0; i < 4 + pr * pc && fractional; i++) {
    const unsigned at = i < 4 ? i : 6 + (i - 4);
    fractional = std::fabs(k.dng_levels.dng_fcblack[at] - (float)k.cblack[at]) < 1.f;
  }
  double sum[4] = {0, 0, 0, 0}, lo[4], hi[4];
  unsigned count[4] = {0, 0, 0, 0};
  for (unsigned y = 0; y < ty; y++)
    for (unsigned x = 0; x < tx; x++) {
      const int c = colour(y, x);
      const double b = black_at(k, fractional, pr, pc, c, y, x);
      lo[c] = count[c] ? std::min(lo[c], b) : b;
      hi[c] = count[c] ? std::max(hi[c], b) : b;
      sum[c] += b;
      count[c]++;
    }
  bool varies = false;
  for (int c = 0; c < 4; c++) {
    if (count[c]) {
      out->black[c] = (float)(sum[c] / count[c]);
      if (hi[c] - lo[c] > 1e-3) varies = true;
      continue;
    }
    /* A colour the CFA never names (an X-Trans sensor's 3) has no samples to subtract from, but the clip level's
       scan takes the lowest of the four: its own level over the whole pattern, as for any colour (a Fujifilm's
       black is LibRaw's one-position pattern, 1022, with nothing in `black` itself). */
    double all = 0;
    for (unsigned y = 0; y < ty; y++)
      for (unsigned x = 0; x < tx; x++) all += black_at(k, fractional, pr, pc, c, y, x);
    out->black[c] = (float)(all / (ty * tx));
  }
  /* LibRaw added each delta array's mean to the scalar level; what is left is each row's and column's departure
     from it. An array that isn't one value per row (or column) of the visible area stays folded in. */
  std::vector<double> dh, dv;
  double mh = 0, mv = 0;
  if (fractional && stated) {
    dh = ifd.dh;
    dv = ifd.dv;
    if (dh.size() != (size_t)w) dh.clear();
    if (dv.size() != (size_t)h) dv.clear();
    for (double v : dh) mh += v / dh.size();
    for (double v : dv) mv += v / dv.size();
  }
  out->adjusted = varies || !dh.empty() || !dv.empty();
  if (out->adjusted) {
    std::vector<float> tile((size_t)ty * tx, 0.f);
    if (varies)
      for (unsigned y = 0; y < ty; y++)
        for (unsigned x = 0; x < tx; x++) {
          const int c = colour(y, x);
          tile[(size_t)y * tx + x] = black_at(k, fractional, pr, pc, c, y, x) - out->black[c];
        }
    for (int y = 0; y < h; y++) {
      uint16_t *row = buf + (size_t)y * w;
      const double rv = dv.empty() ? 0 : dv[y] - mv;
      const float *t = tile.data() + (size_t)(y % ty) * tx;
      for (int x = 0; x < w; x++) {
        const double excess = rv + (dh.empty() ? 0 : dh[x] - mh) + t[x % tx];
        if (excess != 0) row[x] = (uint16_t)std::min(65535.0, std::max(0.0, std::round(row[x] - excess)));
      }
    }
  }
  return LIBRAW_SUCCESS;
}

void sc_mosaic_free(sc_mosaic *m) {
  if (m && m->data) free(m->data);
  if (m) m->data = nullptr;
}

void sc_get_readings(void *raw, sc_readings *o) {
  const libraw_data_t &d = static_cast<LibRaw *>(raw)->imgdata;
  std::memset(o, 0, sizeof(*o));
  o->raw_width = d.sizes.raw_width;
  o->raw_height = d.sizes.raw_height;
  o->width = d.sizes.width;
  o->height = d.sizes.height;
  o->left_margin = d.sizes.left_margin;
  o->top_margin = d.sizes.top_margin;
  for (int n = 0; n < 2; n++) {
    const libraw_raw_inset_crop_t &c = d.sizes.raw_inset_crops[n];
    o->inset_crops[n][0] = c.cleft;
    o->inset_crops[n][1] = c.ctop;
    o->inset_crops[n][2] = c.cwidth;
    o->inset_crops[n][3] = c.cheight;
  }
  o->flip = d.sizes.flip;
  o->colors = d.idata.colors;
  o->is_dng = d.idata.dng_version != 0;
  o->filters = d.idata.filters;
  for (int y = 0; y < 6; y++)
    for (int x = 0; x < 6; x++) o->xtrans[y][x] = d.idata.xtrans[y][x];
  o->black = d.color.black;
  o->maximum = d.color.maximum;
  static_assert(SC_CBLACK_SIZE == LIBRAW_CBLACK_SIZE, "LibRaw's cblack changed size");
  for (int k = 0; k < SC_CBLACK_SIZE; k++) o->cblack[k] = d.color.cblack[k];
  for (int c = 0; c < 4; c++) {
    o->cam_mul[c] = d.color.cam_mul[c];
    o->pre_mul[c] = d.color.pre_mul[c];
    for (int k = 0; k < 3; k++) o->rgb_cam[k][c] = d.color.rgb_cam[k][c];
  }
  std::strncpy(o->make, d.idata.make, sizeof(o->make) - 1);
  std::strncpy(o->model, d.idata.model, sizeof(o->model) - 1);
  std::strncpy(o->normalized_make, d.idata.normalized_make, sizeof(o->normalized_make) - 1);
  std::strncpy(o->normalized_model, d.idata.normalized_model, sizeof(o->normalized_model) - 1);
}

const char *sc_libraw_version(void) { return LibRaw::version(); }
