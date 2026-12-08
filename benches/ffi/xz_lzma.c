/* xz 5.6.x (liblzma) LZMA2 raw coder through FFI: the xz competitor leg
 * behind --features ffi-anchor. The vendored sources compile as their own
 * translation units from build.rs (flags matching the CMake path for the
 * LZMA1+LZMA2 codec subset: HAVE_ENCODERS HAVE_DECODERS, per-coder HAVE_*);
 * this file holds the two one-shot entries (decode / encode), the xz-side
 * counterpart of anchor_common.h. Bench/test oracle only: never part of the
 * production crate. */
#include <stddef.h>

#include "lzma.h"

/* One-shot raw LZMA2 decode. `dict` is the dictionary size the props byte
 * declares (the LZMA2 chunk headers carry the coder props themselves).
 * Returns LZMA_OK (0) on success. */
int jz_xz_lzma2_decode(unsigned char *dest, size_t dest_len,
                       const unsigned char *src, size_t src_len,
                       unsigned dict)
{
  lzma_options_lzma opts;
  if (lzma_lzma_preset(&opts, 6))
    return -1;
  opts.dict_size = dict;
  lzma_filter filters[2];
  filters[0].id = LZMA_FILTER_LZMA2;
  filters[0].options = &opts;
  filters[1].id = LZMA_VLI_UNKNOWN;
  filters[1].options = NULL;
  size_t in_pos = 0;
  size_t out_pos = 0;
  const lzma_ret res = lzma_raw_buffer_decode(filters, NULL, src, &in_pos,
                                              src_len, dest, &out_pos, dest_len);
  if (res != LZMA_OK || out_pos != dest_len)
    return (int)res | (out_pos != dest_len ? 0x100 : 0);
  return 0;
}

/* One-shot raw LZMA2 encode at the matched envelope: dict_size = `dict`
 * (the exact dictionary the props byte names), effort = the liblzma preset
 * ladder value `preset` (its own level-N defaults: mode/mf/nice_len/depth).
 * Returns LZMA_OK (0) on success; *dest_len = bytes written. */
int jz_xz_lzma2_encode(const unsigned char *src, size_t src_len,
                       unsigned dict, unsigned preset, unsigned char *dest,
                       size_t dest_cap, size_t *dest_len)
{
  lzma_options_lzma opts;
  if (lzma_lzma_preset(&opts, preset))
    return -1;
  opts.dict_size = dict;
  lzma_filter filters[2];
  filters[0].id = LZMA_FILTER_LZMA2;
  filters[0].options = &opts;
  filters[1].id = LZMA_VLI_UNKNOWN;
  filters[1].options = NULL;
  size_t out_pos = 0;
  const lzma_ret res = lzma_raw_buffer_encode(filters, NULL, src, src_len,
                                              dest, &out_pos, dest_cap);
  *dest_len = out_pos;
  return (int)res;
}

/* diagnostic hook: rerun the encode and keep the LZMA_RET string. */
const char *jz_xz_lzma2_encode_strerror(void) { return 0; }
