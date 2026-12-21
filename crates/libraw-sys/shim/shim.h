/* SPDX-License-Identifier: Apache-2.0
 * Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
 * Flat C interface over the parts of LibRaw that Tonalité uses. Keeps Rust free of LibRaw's struct layout. */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct sc_info {
  int32_t width, height;         /* visible sensor area, before orientation */
  int32_t flip;                  /* LibRaw flip: 0, 3 (180°), 5 (90° CCW), 6 (90° CW) */
  int32_t colors;
  uint32_t filters;              /* 9 = X-Trans, 0 = no CFA */
  int32_t is_dng;
  float black, maximum;
  float cam_mul[4], pre_mul[4];
  float cam_xyz[4][3];           /* XYZ -> camera, from LibRaw's colour data */
  uint16_t dng_illuminant[2];
  float dng_colormatrix[2][4][3];
  float dng_analogbalance[4];    /* DNG AnalogBalance (1 where the file has none) */
  float dng_calibration[2][4][4];/* DNG CameraCalibration1/2, beside dng_colormatrix */
  float iso, shutter, aperture, focal_len;
  int64_t timestamp;
  char make[64], model[64], lens[128];
  int32_t crop[4];               /* a DNG's DefaultCrop in the visible area: x, y, width, height; width 0 for none */
} sc_info;

typedef struct sc_image {
  int32_t width, height;         /* after orientation */
  uint16_t *data;                /* RGB, 16 bits, row-major */
  void *handle;
} sc_image;

void *sc_new(void);
void sc_free(void *raw);
int sc_open(void *raw, const char *path);
/* The same, from bytes already in memory (the browser's build has no file paths). LibRaw reads `data` in place,
 * so it must outlive `raw`. */
int sc_open_buffer(void *raw, const void *data, size_t size);
int sc_unpack(void *raw);
void sc_get_info(void *raw, sc_info *info);
/* Demosaic to linear camera RGB, no white balance, sensor saturation at 65535, orientation applied.
 * half_size = 1 skips interpolation (2×2 binning); quality selects LibRaw's demosaic (11 = DHT). */
int sc_develop_linear(void *raw, int half_size, int quality, sc_image *out);
void sc_image_free(sc_image *img);

typedef struct sc_mosaic {
  int32_t width, height;         /* visible area, before orientation */
  uint16_t *data;                /* one sample per pixel, row-major; free with sc_mosaic_free */
  float black[4];                /* per CFA colour index 0..3 (R, G, B, G2), raw units; whatever varies within a
                                    colour (a DNG's per-row or per-column deltas) is already out of `data` */
  float white;                   /* raw saturation level */
  uint8_t pattern[6][6];         /* colour index of visible (row % n, col % n): n = 6 for X-Trans, 2 for Bayer */
  int32_t period;                /* 2 or 6 */
  int32_t crop[4];               /* the picture within it, as sc_info's: cropped after the demosaic, which needs the
                                    pixels around it */
  int32_t adjusted;              /* 1 where `data` differs from LibRaw's own samples: a black level that varies within
                                    a colour was taken out of them; 0 where they are LibRaw's, as unpacked */
} sc_mosaic;

/* Copy the visible mosaic. Fails for images without a single-channel CFA (sRAW, linear DNG, Foveon). */
int sc_get_mosaic(void *raw, sc_mosaic *out);
void sc_mosaic_free(sc_mosaic *m);
const char *sc_strerror(int code);

/* LibRaw's own numbers, as it holds them at the moment of the call, for checking another reader against it
 * (`tonality-dev raw-readings`). Sizes are before orientation. */
#define SC_CBLACK_SIZE 4104
typedef struct sc_readings {
  int32_t raw_width, raw_height;   /* the whole sensor readout */
  int32_t width, height;           /* the visible area within it */
  int32_t left_margin, top_margin; /* where the visible area starts */
  int32_t inset_crops[2][4];       /* raw_inset_crops: left, top, width, height each */
  int32_t flip, colors, is_dng;
  uint32_t filters;                /* LibRaw's packed CFA pattern: 9 = X-Trans, 0 = none */
  int8_t xtrans[6][6];             /* the X-Trans pattern, relative to the visible area */
  uint32_t black, maximum;
  uint32_t cblack[SC_CBLACK_SIZE]; /* per channel 0..3, the pattern's size at 4, 5 and the pattern from 6 */
  float cam_mul[4], pre_mul[4];
  float rgb_cam[3][4];
  char make[64], model[64];        /* as LibRaw names the camera */
  char normalized_make[64], normalized_model[64];
} sc_readings;

void sc_get_readings(void *raw, sc_readings *out);
/* The LibRaw release compiled in, such as "0.22.2-Release". */
const char *sc_libraw_version(void);

#ifdef __cplusplus
}
#endif
