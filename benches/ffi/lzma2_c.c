/* 7-Zip's portable C LZMA2 decoder (LzmaDec.c + Lzma2Dec.c), every external
 * symbol renamed so it links beside the asm variant. */
#define LzmaProps_Decode jzc_LzmaProps_Decode
#define LzmaDec_Init jzc_LzmaDec_Init
#define LzmaDec_InitDicAndState jzc_LzmaDec_InitDicAndState
#define LzmaDec_DecodeToDic jzc_LzmaDec_DecodeToDic
#define LzmaDec_DecodeToBuf jzc_LzmaDec_DecodeToBuf
#define LzmaDec_FreeProbs jzc_LzmaDec_FreeProbs
#define LzmaDec_Free jzc_LzmaDec_Free
#define LzmaDec_AllocateProbs jzc_LzmaDec_AllocateProbs
#define LzmaDec_Allocate jzc_LzmaDec_Allocate
#define LzmaDecode jzc_LzmaDecode
#define LzmaDec_DecodeReal_3 jzc_LzmaDec_DecodeReal_3
#define Lzma2Dec_AllocateProbs jzc_Lzma2Dec_AllocateProbs
#define Lzma2Dec_Allocate jzc_Lzma2Dec_Allocate
#define Lzma2Dec_Init jzc_Lzma2Dec_Init
#define Lzma2Dec_DecodeToDic jzc_Lzma2Dec_DecodeToDic
#define Lzma2Dec_DecodeToBuf jzc_Lzma2Dec_DecodeToBuf
#define Lzma2Dec_Parse jzc_Lzma2Dec_Parse
#define Lzma2Decode jzc_Lzma2Decode
#include "LzmaDec.c"
#include "Lzma2Dec.c"
#define JZ_ENTRY jz_c_lzma2_decode
#include "anchor_common.h"
