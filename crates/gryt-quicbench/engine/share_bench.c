#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "share_capture.h"

struct gv_share {
  int frames;
  gv_share_fn fn;
  void *user;
  atomic_int stop;
  pthread_t thread;
};

static void chirp(double t, float *l, float *r) {
  double u = fmod(t, 0.5);
  *l = *r = 0;
  if (u >= 0.3) return;
  double w = 0.5 - 0.5 * cos(2 * M_PI * u / 0.3), k = (6000.0 - 200.0) / 0.3;
  *l = (float)(0.3 * w * sin(2 * M_PI * (200.0 * u + k * u * u / 2)));
  *r = (float)(0.3 * w * sin(2 * M_PI * (6000.0 * u - k * u * u / 2)));
}

static long long now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (long long)t.tv_sec * 1000000000LL + t.tv_nsec;
}

static void *run(void *arg) {
  gv_share *s = arg;
  const char *b = getenv("GV_SHARE_BURST_MS");
  long long burst = (long long)((b ? atof(b) : 10) * 1e6), t0 = (now_ns() + 200000000LL) / burst * burst;
  while (now_ns() < t0) nanosleep(&(struct timespec){0, 500000}, NULL);
  fprintf(stderr, "clock %lld\n", t0);
  float block[4096 * 2];
  long long at = 0;
  for (long long next = t0; !atomic_load(&s->stop); next += burst) {
    while (now_ns() < next) nanosleep(&(struct timespec){0, 200000}, NULL);
    long long until = (next - t0 + burst) * 48 / 1000000;
    for (; at + s->frames <= until; at += s->frames) {
      for (int i = 0; i < s->frames; i++) chirp((double)(at + i) / 48000, &block[2 * i], &block[2 * i + 1]);
      s->fn(s->user, block, s->frames);
    }
  }
  return NULL;
}

gv_share *gv_share_start(unsigned long pid, int include, int frames, gv_share_fn fn, void *user) {
  (void)pid, (void)include;
  gv_share *s = calloc(1, sizeof *s);
  if (!s) return NULL;
  s->frames = frames, s->fn = fn, s->user = user;
  atomic_init(&s->stop, 0);
  if (pthread_create(&s->thread, NULL, run, s)) return free(s), NULL;
  return s;
}

void gv_share_stop(gv_share *s) {
  if (!s) return;
  atomic_store(&s->stop, 1);
  pthread_join(s->thread, NULL);
  free(s);
}
