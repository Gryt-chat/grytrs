/* Two sessions in one process DM each other over MLS. Usage: dm <server host:port>. Run by tests/abi.sh. */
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
            if (strstr(e, "\"type\":\"mls_error\"") != NULL) fprintf(stderr, "%s\n", e);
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

typedef struct { uint8_t seed[32]; size_t len; } Seed;

static int nothing_get(void *ctx, const char *key, GrytValue *out) { return 0; }
static int nothing_put(void *ctx, const char *key, const uint8_t *bytes, size_t len) { return 0; }
static int nothing_delete(void *ctx, const char *key) { return 0; }

static int seed_get(void *ctx, GrytValue *out) {
    Seed *st = ctx;
    if (st->len > 0) gryt_value_set(out, st->seed, st->len);
    return 0;
}

static int seed_put(void *ctx, const uint8_t *seed, size_t len) {
    Seed *st = ctx;
    if (len != sizeof st->seed) return -1;
    memcpy(st->seed, seed, len);
    st->len = len;
    return 0;
}

static GrytSession *connect_with_seed(Seed *st, const char *host, const char *nickname, char *me, size_t size) {
    char command[256];
    GrytStorage storage = { st, nothing_get, nothing_put, nothing_delete, seed_get, seed_put };
    GrytSession *s = gryt_session_new("{}", &storage);
    if (s == NULL) return NULL;
    snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"%s\"}", host, nickname);
    char *e;
    if (gryt_session_send_json(s, command) != 0) return NULL;
    gryt_session_send_json(s, "{\"type\":\"contact_prefs\",\"messages\":\"everyone\",\"calls\":\"everyone\"}");
    if ((e = wait_for(s, "\"type\":\"ready\"", NULL, 20)) == NULL) return NULL;
    int ok = field(e, "me", me, size);
    gryt_string_free(e);
    if (!ok || (e = wait_for(s, "\"type\":\"mls_ready\"", NULL, 20)) == NULL) return NULL;
    gryt_string_free(e);
    return s;
}

static int send_until_sent(GrytSession *s, const char *conversation, const char *text) {
    char command[512];
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"text\":\"%s\"}", conversation, text);
    for (int attempt = 0; attempt < 20; attempt++) {
        if (gryt_session_send_json(s, command) != 0) return 0;
        char *e = wait_for(s, "\"type\":\"dm_", NULL, 30);
        if (e == NULL) return 0;
        int sent = strstr(e, "\"type\":\"dm_sent\"") != NULL;
        if (!sent) fprintf(stderr, "retrying: %s\n", e);
        gryt_string_free(e);
        if (sent) return 1;
        usleep(500000);
    }
    return 0;
}

int main(int argc, char **argv) {
    CHECK(argc > 1);
    char a_id[128], b_id[128], conversation[128], command[256], hello[64], reply[64];
    static Seed a_seed, b_seed;
    GrytSession *a = connect_with_seed(&a_seed, argv[1], "Ada", a_id, sizeof a_id);
    GrytSession *b = connect_with_seed(&b_seed, argv[1], "Bo", b_id, sizeof b_id);
    CHECK(a != NULL && b != NULL);

    snprintf(command, sizeof command, "{\"type\":\"dm_open\",\"server_user_id\":\"%s\"}", b_id);
    CHECK(gryt_session_send_json(a, command) == 0);
    char *e = wait_for(a, "\"type\":\"dms\"", "\"id\":\"", 10);
    CHECK(e != NULL && field(e, "id", conversation, sizeof conversation));
    gryt_string_free(e);

    snprintf(hello, sizeof hello, "hei fra Ada %d", (int)getpid());
    CHECK(send_until_sent(a, conversation, hello));
    CHECK((e = wait_for(b, "\"type\":\"dm_message\"", hello, 30)) != NULL);
    CHECK(strstr(e, a_id) != NULL && strstr(e, conversation) != NULL);
    gryt_string_free(e);

    snprintf(reply, sizeof reply, "hei tilbake fra Bo %d", (int)getpid());
    CHECK(send_until_sent(b, conversation, reply));
    CHECK((e = wait_for(a, "\"type\":\"dm_message\"", reply, 30)) != NULL);
    CHECK(strstr(e, b_id) != NULL);
    gryt_string_free(e);

    gryt_session_free(a);
    gryt_session_free(b);
    printf("Ada and Bo read each other over MLS in %s\n", conversation);
    return 0;
}
