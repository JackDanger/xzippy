/* 7-Zip's LZMA2 encoder (LzmaEnc.c + Lzma2Enc.c + LzFind.c, all
 * single-thread under Z7_ST): the encoder the 7zz binary ships, as the
 * encode-side competitor leg behind --features ffi-anchor. The sources
 * compile as their own translation units from build.rs; this file holds
 * the one-shot entry, the encode-side counterpart of anchor_common.h.
 * Bench/test oracle only: never part of the production crate. */
#include <stddef.h>

#include "Lzma2Enc.h"
#include "LzmaEnc.h"

static void *JzEncAlloc(ISzAllocPtr p, size_t size) { (void)p; return malloc(size); }
static void JzEncFree(ISzAllocPtr p, void *addr) { (void)p; free(addr); }
static const ISzAlloc g_JzEncAlloc = { JzEncAlloc, JzEncFree };

/* One-shot raw LZMA2 encode at the matched envelope: dictSize = `dict`
 * (the exact dictionary the props byte names), effort = the 7-Zip level
 * ladder value `level` (its own mLc/mLp... defaults per LzmaEncProps).
 * Writes the 1-byte 7z props blob (Lzma2Enc_WriteProperties) to *props,
 * the chunk stream to dest; returns SZ_OK (0) on success. */
int jz_7z_lzma2_encode(const unsigned char *src, size_t src_len,
                       unsigned dict, int level, unsigned char *props_out,
                       unsigned char *dest, size_t dest_cap, size_t *dest_len)
{
  CLzma2EncHandle p = Lzma2Enc_Create(&g_JzEncAlloc, &g_JzEncAlloc);
  if (!p)
    return -1;
  CLzma2EncProps props;
  Lzma2EncProps_Init(&props);
  props.lzmaProps.level = level;
  props.lzmaProps.dictSize = dict;
  props.numTotalThreads = 1;
  const SRes set = Lzma2Enc_SetProps(p, &props);
  if (set != SZ_OK)
  {
    Lzma2Enc_Destroy(p);
    return (int)set;
  }
  *props_out = Lzma2Enc_WriteProperties(p);
  size_t written = dest_cap;
  const SRes res = Lzma2Enc_Encode2(p, NULL, dest, &written, NULL, src, src_len,
                                    NULL);
  Lzma2Enc_Destroy(p);
  *dest_len = written;
  return (int)res;
}
