/* The same decoder with Z7_LZMA_DEC_OPT: LzmaDec_DecodeReal_3 comes from
 * 7-Zip's Asm/arm64/LzmaDecOpt.S, the shape the 7zz arm64 binary ships.
 * Built only on aarch64 (build.rs). */
#include "LzmaDec.c"
#include "Lzma2Dec.c"
#define JZ_ENTRY jz_asm_lzma2_decode
#include "anchor_common.h"
