/* Shared one-shot wrapper body for the 7-Zip LZMA2 decode anchor.
 * Included by lzma2_c.c / lzma2_asm.c after the 7-Zip sources. Bench/test
 * oracle only: never linked into the production crate. */
#include <stdlib.h>

static void *JzAlloc(ISzAllocPtr p, size_t size) { (void)p; return malloc(size); }
static void JzFree(ISzAllocPtr p, void *addr) { (void)p; free(addr); }
static const ISzAlloc g_JzAlloc = { JzAlloc, JzFree };

/* Returns the SRes; *dest_len / *src_len are updated, *status gets ELzmaStatus. */
int JZ_ENTRY(Byte *dest, SizeT *dest_len, const Byte *src, SizeT *src_len, Byte prop, int *status)
{
  ELzmaStatus st = LZMA_STATUS_NOT_SPECIFIED;
  SRes res = Lzma2Decode(dest, dest_len, src, src_len, prop, LZMA_FINISH_ANY, &st, &g_JzAlloc);
  *status = (int)st;
  return (int)res;
}
