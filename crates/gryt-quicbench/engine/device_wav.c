/* Bench device, no mic or speakers: GV_SIGNAL=chirp plays a stereo chirp every 500 ms, GV_WAV=<path>
   records the output. "clock <ns>" on stderr is CLOCK_MONOTONIC at sample 0. */
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "device.h"

#define RATE 48000
#define PERIOD_S 0.5
#define CHIRP_S 0.3
#define F0 200.0
#define F1 6000.0

struct gv_device {
  gv_engine *engine;
  unsigned period;
  atomic_int stop;
  pthread_t thread;
  FILE *wav;
  uint32_t frames;
};

/* The same formula as the analyzer's: a Hann-windowed linear chirp, up on the left, down on the right. */
static void chirp(double t, float *l, float *r) {
  double u = fmod(t, PERIOD_S);
  *l = *r = 0;
  if (u >= CHIRP_S) return;
  double w = 0.5 - 0.5 * cos(2 * M_PI * u / CHIRP_S), k = (F1 - F0) / CHIRP_S;
  *l = (float)(0.3 * w * sin(2 * M_PI * (F0 * u + k * u * u / 2)));
  *r = (float)(0.3 * w * sin(2 * M_PI * (F1 * u - k * u * u / 2)));
}

static void wav_header(FILE *f, uint32_t frames) {
  uint32_t data = frames * 4, riff = 36 + data, fmt = 16, rate = RATE, bps = RATE * 4;
  uint16_t pcm = 1, ch = 2, align = 4, bits = 16;
  fseek(f, 0, SEEK_SET);
  fwrite("RIFF", 1, 4, f), fwrite(&riff, 4, 1, f), fwrite("WAVEfmt ", 1, 8, f), fwrite(&fmt, 4, 1, f);
  fwrite(&pcm, 2, 1, f), fwrite(&ch, 2, 1, f), fwrite(&rate, 4, 1, f), fwrite(&bps, 4, 1, f);
  fwrite(&align, 2, 1, f), fwrite(&bits, 2, 1, f), fwrite("data", 1, 4, f), fwrite(&data, 4, 1, f);
}

static void *run(void *arg) {
  gv_device *d = arg;
  const char *sig = getenv("GV_SIGNAL");
  int on = sig && !strcmp(sig, "chirp");
  float mic[4096 * 2], out[4096 * 2];
  int16_t pcm[4096 * 2];
  unsigned n = d->period > 4096 ? 4096 : d->period;
  uint64_t at = 0;
  struct timespec next;
  clock_gettime(CLOCK_MONOTONIC, &next);
  /* Start on a whole period of the monotonic clock, so two processes run in the same phase. */
  long long p = (long long)n * 1000000000LL / RATE, t0 = ((long long)next.tv_sec * 1000000000LL + next.tv_nsec) / p * p + 2 * p;
  next.tv_sec = t0 / 1000000000LL, next.tv_nsec = t0 % 1000000000LL;
  for (struct timespec now;;) {
    clock_gettime(CLOCK_MONOTONIC, &now);
    long long left = t0 - ((long long)now.tv_sec * 1000000000LL + now.tv_nsec);
    if (left <= 0) break;
    nanosleep(&(struct timespec){0, left > 200000 ? left - 100000 : 1000}, NULL);
  }
  fprintf(stderr, "clock %lld\n", (long long)next.tv_sec * 1000000000LL + next.tv_nsec);
  while (!atomic_load(&d->stop)) {
    for (unsigned i = 0; i < n; i++) {
      if (on) chirp((double)(at + i) / RATE, &mic[2 * i], &mic[2 * i + 1]);
      else mic[2 * i] = mic[2 * i + 1] = 0;
    }
    gv_engine_capture(d->engine, mic, n, 2);
    gv_engine_render(d->engine, out, n);
    if (d->wav) {
      for (unsigned i = 0; i < 2 * n; i++) {
        float v = out[i] > 1 ? 1 : out[i] < -1 ? -1 : out[i];
        pcm[i] = (int16_t)lrintf(v * 32767);
      }
      fwrite(pcm, 4, n, d->wav);
      d->frames += n;
    }
    at += n;
    next.tv_nsec += (long)n * 1000000000L / RATE;
    while (next.tv_nsec >= 1000000000L) next.tv_nsec -= 1000000000L, next.tv_sec++;
    struct timespec now, wait;
    clock_gettime(CLOCK_MONOTONIC, &now);
    long ns = (next.tv_sec - now.tv_sec) * 1000000000L + (next.tv_nsec - now.tv_nsec);
    if (ns > 0) wait.tv_sec = ns / 1000000000L, wait.tv_nsec = ns % 1000000000L, nanosleep(&wait, NULL);
  }
  return NULL;
}

gv_device *gv_device_start(gv_engine *engine, const char *capture, const char *playback, unsigned period, gv_tap_fn tap, void *user) {
  (void)capture, (void)playback, (void)tap, (void)user;
  gv_device *d = calloc(1, sizeof *d);
  if (!d) return NULL;
  d->engine = engine;
  d->period = period ? period : 960;
  const char *path = getenv("GV_WAV");
  if (path && (d->wav = fopen(path, "wb"))) wav_header(d->wav, 0);
  atomic_init(&d->stop, 0);
  if (pthread_create(&d->thread, NULL, run, d)) return free(d), NULL;
  return d;
}

int gv_device_list(void (*each)(void *user, int capture, const char *name), void *user) {
  each(user, 1, "Bench chirp");
  each(user, 0, "Bench wav");
  return 2;
}

void gv_device_stop(gv_device *d) {
  if (!d) return;
  atomic_store(&d->stop, 1);
  pthread_join(d->thread, NULL);
  if (d->wav) wav_header(d->wav, d->frames), fclose(d->wav);
  free(d);
}

int gv_device_mic_channels(const gv_device *d) { (void)d; return 2; }
