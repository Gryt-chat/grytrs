/* Two sessions with no storage link through a pairing relay: N shows a code, A claims it, both see the same emoji,
   A approves with an envelope, N hands it to the app and says ready, and both finish. Then N stops a link as a
   mismatch. Usage: pairing <relay origin>, for scripts/pairing-harness/relay.ts. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "gryt.h"

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "failed: %s\n", #c); return 1; } } while (0)

static char *wait_for(GrytSession *s, const char *a, const char *b, int seconds) {
    for (int i = 0; i < seconds * 20; i++) {
        char *e;
        while ((e = gryt_session_poll_event_json(s)) != NULL) {
            if (strstr(e, a) != NULL && (b == NULL || strstr(e, b) != NULL)) return e;
            if (strstr(e, "\"phase\":\"ended\"") != NULL || strstr(e, "\"type\":\"error\"") != NULL) fprintf(stderr, "%s\n", e);
            gryt_string_free(e);
        }
        usleep(50000);
    }
    return NULL;
}

static int field(const char *e, const char *key, char *out, size_t size) {
    char needle[64];
    snprintf(needle, sizeof needle, "\"%s\":\"", key);
    const char *v = strstr(e, needle);
    if (v == NULL) return 0;
    v += strlen(needle);
    const char *end = strchr(v, '"');
    if (end == NULL || (size_t)(end - v) >= size) return 0;
    snprintf(out, size, "%.*s", (int)(end - v), v);
    return 1;
}

static int emoji(const char *e, char *out, size_t size) {
    const char *v = strstr(e, "\"emoji\":[");
    const char *end = v ? strchr(v, ']') : NULL;
    if (end == NULL || (size_t)(end - v) >= size) return 0;
    snprintf(out, size, "%.*s", (int)(end - v), v);
    return 1;
}

static void base64url(const char *in, char *out) {
    static const char abc[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    size_t n = strlen(in), o = 0;
    for (size_t i = 0; i < n; i += 3) {
        unsigned v = (unsigned char)in[i] << 16 | (i + 1 < n ? (unsigned char)in[i + 1] << 8 : 0) | (i + 2 < n ? (unsigned char)in[i + 2] : 0);
        for (size_t k = 0; k < 4 && k <= n - i; k++) out[o++] = abc[(v >> (18 - 6 * k)) & 63];
    }
    out[o] = 0;
}

static int send(GrytSession *s, const char *json) {
    return gryt_session_send_json(s, json);
}

int main(int argc, char **argv) {
    CHECK(argc == 2);
    const char *relay = argv[1];
    GrytSession *n = gryt_session_new("{}", NULL);
    GrytSession *a = gryt_session_new("{}", NULL);
    CHECK(n != NULL && a != NULL);
    char cmd[2048], code[64], n_emoji[512], a_emoji[512];

    snprintf(cmd, sizeof cmd, "{\"type\":\"link_start\",\"relay\":\"%s\",\"name\":\"C N\",\"app\":\"abi test\",\"platform\":\"C\"}", relay);
    CHECK(send(n, cmd) == 0);
    char *e = wait_for(n, "\"type\":\"link\"", "\"phase\":\"showing\"", 10);
    CHECK(e != NULL && field(e, "code", code, sizeof code));
    gryt_string_free(e);

    snprintf(cmd, sizeof cmd, "{\"type\":\"approve_start\",\"relay\":\"%s\",\"code\":\"%s\"}", relay, code);
    CHECK(send(a, cmd) == 0);
    e = wait_for(a, "\"type\":\"approve\"", "\"phase\":\"confirming\"", 10);
    CHECK(e != NULL && strstr(e, "\"name\":\"C N\"") != NULL && emoji(e, a_emoji, sizeof a_emoji));
    gryt_string_free(e);
    e = wait_for(n, "\"type\":\"link\"", "\"phase\":\"comparing\"", 10);
    CHECK(e != NULL && emoji(e, n_emoji, sizeof n_emoji));
    gryt_string_free(e);
    CHECK(strcmp(a_emoji, n_emoji) == 0);
    CHECK(send(n, "{\"type\":\"link_match\"}") == 0);

    char envelope[1024];
    base64url("{\"v\":1,\"seed\":\"AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA\",\"keys\":[],\"servers\":[{\"host\":\"127.0.0.1:5013\",\"name\":\"Test\",\"scope\":\"s1\"}],\"pins\":{},\"from\":\"C A\"}", envelope);
    snprintf(cmd, sizeof cmd, "{\"type\":\"approve\",\"envelope\":\"%s\"}", envelope);
    CHECK(send(a, cmd) == 0);

    e = wait_for(n, "\"type\":\"link_commit\"", NULL, 10);
    CHECK(e != NULL && strstr(e, "\"tokens\":null") != NULL && field(e, "envelope", cmd, sizeof cmd));
    gryt_string_free(e);
    CHECK(send(n, "{\"type\":\"link_committed\",\"ok\":true}") == 0);
    e = wait_for(n, "\"phase\":\"joining\"", "\"host\":\"127.0.0.1:5013\"", 10);
    CHECK(e != NULL && strstr(e, "\"from\":\"C A\"") != NULL);
    gryt_string_free(e);
    CHECK(send(n, "{\"type\":\"link_ready\",\"devices\":[{\"host\":\"127.0.0.1:5013\",\"device_id\":\"dev-n\"}]}") == 0);

    e = wait_for(a, "\"type\":\"approve\"", "\"phase\":\"done\"", 20);
    CHECK(e != NULL);
    gryt_string_free(e);
    e = wait_for(n, "\"type\":\"link\"", "\"phase\":\"done\"", 20);
    CHECK(e != NULL && strstr(e, "\"from\":\"C A\"") != NULL);
    gryt_string_free(e);

    snprintf(cmd, sizeof cmd, "{\"type\":\"link_start\",\"relay\":\"%s\"}", relay);
    CHECK(send(n, cmd) == 0);
    e = wait_for(n, "\"type\":\"link\"", "\"phase\":\"showing\"", 10);
    CHECK(e != NULL);
    gryt_string_free(e);
    CHECK(send(n, "{\"type\":\"link_stop\",\"reason\":\"mismatch\"}") == 0);
    e = wait_for(n, "\"phase\":\"ended\"", "\"reason\":\"mismatch\"", 10);
    CHECK(e != NULL);
    gryt_string_free(e);

    gryt_session_free(n);
    gryt_session_free(a);
    printf("pairing ok\n");
    return 0;
}
