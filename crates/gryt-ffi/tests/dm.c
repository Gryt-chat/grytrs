/* Two sessions in one process DM each other over MLS, are freed, come back on the same stores, read the earlier
   conversation and keep going. Usage: dm <server host:port>. Run by tests/abi.sh. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <pthread.h>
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

#define SLOTS 32

typedef struct {
    pthread_mutex_t lock;
    uint8_t seed[32];
    size_t seed_len;
    char keys[SLOTS][160];
    uint8_t *values[SLOTS];
    size_t lens[SLOTS];
} Store;

static int slot(Store *st, const char *key, int make) {
    for (int i = 0; i < SLOTS; i++) if (strcmp(st->keys[i], key) == 0) return i;
    if (!make || strlen(key) >= sizeof st->keys[0]) return -1;
    for (int i = 0; i < SLOTS; i++) if (st->keys[i][0] == 0) { strcpy(st->keys[i], key); return i; }
    return -1;
}

static int store_get(void *ctx, const char *key, GrytValue *out) {
    Store *st = ctx;
    pthread_mutex_lock(&st->lock);
    int i = slot(st, key, 0);
    if (i >= 0) gryt_value_set(out, st->values[i], st->lens[i]);
    pthread_mutex_unlock(&st->lock);
    return 0;
}

static int store_put(void *ctx, const char *key, const uint8_t *bytes, size_t len) {
    Store *st = ctx;
    pthread_mutex_lock(&st->lock);
    int i = slot(st, key, 1);
    if (i >= 0) {
        free(st->values[i]);
        st->values[i] = malloc(len > 0 ? len : 1);
        memcpy(st->values[i], bytes, len);
        st->lens[i] = len;
    }
    pthread_mutex_unlock(&st->lock);
    return i >= 0 ? 0 : -1;
}

static int store_delete(void *ctx, const char *key) {
    Store *st = ctx;
    pthread_mutex_lock(&st->lock);
    int i = slot(st, key, 0);
    if (i >= 0) { free(st->values[i]); st->values[i] = NULL; st->keys[i][0] = 0; }
    pthread_mutex_unlock(&st->lock);
    return 0;
}

static int seed_get(void *ctx, GrytValue *out) {
    Store *st = ctx;
    if (st->seed_len > 0) gryt_value_set(out, st->seed, st->seed_len);
    return 0;
}

static int seed_put(void *ctx, const uint8_t *seed, size_t len) {
    Store *st = ctx;
    if (len != sizeof st->seed) return -1;
    memcpy(st->seed, seed, len);
    st->seed_len = len;
    return 0;
}

static GrytSession *connect_with_store(Store *st, const char *host, const char *nickname, char *me, size_t size, char *device, size_t device_size) {
    char command[256];
    GrytStorage storage = { st, store_get, store_put, store_delete, seed_get, seed_put };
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
    ok = field(e, "device_id", device, device_size);
    gryt_string_free(e);
    return ok ? s : NULL;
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

static int history_has(GrytSession *s, const char *conversation, const char *a, const char *b) {
    char command[256];
    snprintf(command, sizeof command, "{\"type\":\"dm_history\",\"conversation_id\":\"%s\"}", conversation);
    if (gryt_session_send_json(s, command) != 0) return 0;
    char *e = wait_for(s, "\"type\":\"dm_history\"", NULL, 10);
    if (e == NULL) return 0;
    int ok = strstr(e, a) != NULL && strstr(e, b) != NULL;
    if (!ok) fprintf(stderr, "history: %s\n", e);
    gryt_string_free(e);
    return ok;
}

static int exchange(GrytSession *a, GrytSession *b, const char *a_id, const char *b_id, const char *conversation, const char *round, char *hello, char *reply, size_t size) {
    snprintf(hello, size, "hei fra Ada %s %d", round, (int)getpid());
    if (!send_until_sent(a, conversation, hello)) return 0;
    char *e = wait_for(b, "\"type\":\"dm_message\"", hello, 30);
    if (e == NULL || strstr(e, a_id) == NULL || strstr(e, conversation) == NULL) return 0;
    gryt_string_free(e);
    snprintf(reply, size, "hei tilbake fra Bo %s %d", round, (int)getpid());
    if (!send_until_sent(b, conversation, reply)) return 0;
    if ((e = wait_for(a, "\"type\":\"dm_message\"", reply, 30)) == NULL || strstr(e, b_id) == NULL) return 0;
    gryt_string_free(e);
    return 1;
}

int main(int argc, char **argv) {
    CHECK(argc > 1);
    char a_id[128], b_id[128], a_device[128], b_device[128], again[128], conversation[128], command[256], hello[64], reply[64], hello2[64], reply2[64];
    static Store a_store = { PTHREAD_MUTEX_INITIALIZER }, b_store = { PTHREAD_MUTEX_INITIALIZER };
    GrytSession *a = connect_with_store(&a_store, argv[1], "Ada", a_id, sizeof a_id, a_device, sizeof a_device);
    GrytSession *b = connect_with_store(&b_store, argv[1], "Bo", b_id, sizeof b_id, b_device, sizeof b_device);
    CHECK(a != NULL && b != NULL);

    snprintf(command, sizeof command, "{\"type\":\"dm_open\",\"server_user_id\":\"%s\"}", b_id);
    CHECK(gryt_session_send_json(a, command) == 0);
    char *e = wait_for(a, "\"type\":\"dms\"", "\"id\":\"", 10);
    CHECK(e != NULL && field(e, "id", conversation, sizeof conversation));
    gryt_string_free(e);
    CHECK(exchange(a, b, a_id, b_id, conversation, "1", hello, reply, sizeof hello));

    gryt_session_free(a);
    gryt_session_free(b);
    char a_again[128], b_again[128];
    a = connect_with_store(&a_store, argv[1], "Ada", again, sizeof again, a_again, sizeof a_again);
    CHECK(a != NULL && strcmp(again, a_id) == 0);
    b = connect_with_store(&b_store, argv[1], "Bo", again, sizeof again, b_again, sizeof b_again);
    CHECK(b != NULL && strcmp(again, b_id) == 0);
    CHECK(strcmp(a_device, a_again) == 0 && strcmp(b_device, b_again) == 0);
    CHECK(history_has(a, conversation, hello, reply));
    CHECK(history_has(b, conversation, hello, reply));
    CHECK(exchange(a, b, a_id, b_id, conversation, "2", hello2, reply2, sizeof hello2));
    CHECK(history_has(b, conversation, hello, reply2));

    gryt_session_free(a);
    gryt_session_free(b);
    printf("Ada and Bo read each other over MLS in %s, and again after starting over on the same stores\n", conversation);
    return 0;
}
