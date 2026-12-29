#include "coremark.h"

volatile ee_s32 seed1_volatile = 0, seed2_volatile = 0, seed3_volatile = 0x66;
volatile ee_s32 seed4_volatile = ITERATIONS, seed5_volatile = 0;
ee_u32 default_num_contexts = 1;

static ee_u32 cycles(void) {
  unsigned long now;
  __asm__ volatile("csrr %0, mcycle" : "=r"(now));
  return now;
}

static CORETIMETYPE begun, ended;
void start_time(void) { begun = cycles(); }
void stop_time(void) { ended = cycles(); }
CORE_TICKS get_time(void) { return ended - begun; }
secs_ret time_in_secs(CORE_TICKS ticks) { return ticks / 1000; }

void portable_init(core_portable *p, int *argc, char *argv[]) { p->portable_id = 1; }
void portable_fini(core_portable *p) { p->portable_id = 0; }
int ee_printf(const char *fmt, ...) { return 0; }

void *memset(void *to, int c, size_t n) {
  for (char *at = to; n--;) *at++ = c;
  return to;
}

void *memcpy(void *to, const void *from, size_t n) {
  const char *of = from;
  for (char *at = to; n--;) *at++ = *of++;
  return to;
}
