#pragma once
/* Force-included exclusively for the two pinned SDKs' spiffs_gc.c. */
#include "spiffs.h"
_Static_assert(CONFIG_SPIFFS_PAGE_SIZE == 512, "review SPIFFS page geometry");
/* Keep the original relative weights of useful (deleted) and costly (live)
 * pages. Retain the SDK erase age as a tie-breaker, not a reason to evict
 * fully active blocks ahead of fully reclaimable ones. */
_Static_assert(sizeof(spiffs_obj_id)==2, "expected 16-bit SPIFFS erase count");
_Static_assert(SPIFFS_GC_HEUR_W_DELET == 5 && SPIFFS_GC_HEUR_W_USED == -1 &&
               SPIFFS_GC_HEUR_W_ERASE_AGE == 50, "review changed SPIFFS policy");
#undef SPIFFS_GC_HEUR_W_DELET
#undef SPIFFS_GC_HEUR_W_USED
#undef SPIFFS_GC_HEUR_W_ERASE_AGE
#define SPIFFS_GC_HEUR_W_DELET (5*65536)
#define SPIFFS_GC_HEUR_W_USED (-65536)
#define SPIFFS_GC_HEUR_W_ERASE_AGE (1)
