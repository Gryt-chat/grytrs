/* Calls the library the way Swift and the JNI shim will. Run by tests/abi.sh. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include "gryt.h"

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "failed: %s\n", #c); return 1; } } while (0)

static pthread_mutex_t inbox_lock = PTHREAD_MUTEX_INITIALIZER;
static char *inbox[1024];
static int inbox_head, inbox_tail, off_main;
static pthread_t main_thread;

static void on_event(void *user_data, const char *event_json) {
    pthread_mutex_lock(&inbox_lock);
    if (inbox_tail - inbox_head < 1024) inbox[inbox_tail++ % 1024] = strdup(event_json);
    if (!pthread_equal(pthread_self(), main_thread)) off_main++;
    pthread_mutex_unlock(&inbox_lock);
}

static char *take(void) {
    pthread_mutex_lock(&inbox_lock);
    char *e = inbox_head < inbox_tail ? inbox[inbox_head++ % 1024] : NULL;
    pthread_mutex_unlock(&inbox_lock);
    return e;
}

static char *wait_for(const char *needle, int seconds) {
    for (int i = 0; i < seconds * 20; i++) {
        char *e;
        while ((e = take()) != NULL) {
            if (strstr(e, needle) != NULL) return e;
            free(e);
        }
        usleep(50000);
    }
    return NULL;
}

typedef struct {
    char *keys[8];
    uint8_t *values[8];
    size_t lens[8], count, seed_len, seed_puts;
    uint8_t seed[32];
} Store;

static int find(Store *st, const char *key) {
    for (size_t i = 0; i < st->count; i++)
        if (strcmp(st->keys[i], key) == 0) return (int)i;
    return -1;
}

static int store_get(void *ctx, const char *key, GrytValue *out) {
    Store *st = ctx;
    int i = find(st, key);
    if (i >= 0) gryt_value_set(out, st->values[i], st->lens[i]);
    return 0;
}

static int store_put(void *ctx, const char *key, const uint8_t *bytes, size_t len) {
    Store *st = ctx;
    int i = find(st, key);
    if (i < 0) {
        if (st->count == 8) return -1;
        i = (int)st->count++;
        st->keys[i] = strdup(key);
        st->values[i] = NULL;
    }
    free(st->values[i]);
    st->values[i] = malloc(len + 1);
    memcpy(st->values[i], bytes, len);
    st->values[i][len] = 0;
    st->lens[i] = len;
    return 0;
}

static int store_delete(void *ctx, const char *key) {
    Store *st = ctx;
    int i = find(st, key);
    if (i >= 0) {
        free(st->keys[i]);
        free(st->values[i]);
        st->count--;
        st->keys[i] = st->keys[st->count];
        st->values[i] = st->values[st->count];
        st->lens[i] = st->lens[st->count];
    }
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
    st->seed_puts++;
    return 0;
}

/* One identity for every run, so it stays the owner a fresh server lets in. */
static const char *SECRET = "\"secret\":\"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc\"";

static int connect_to(GrytSession *s, const char *host, int with_secret) {
    char command[512];
    snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"abi\"%s%s}", host, with_secret ? "," : "", with_secret ? SECRET : "");
    return gryt_session_send_json(s, command);
}

static int answers(GrytSession *s, const char *command, const char *needle) {
    if (gryt_session_send_json(s, command) != 0) return 0;
    char *e = gryt_session_poll_event_json(s);
    int found = e != NULL && strstr(e, needle) != NULL;
    gryt_string_free(e);
    return found;
}

static int join_and_talk(const char *host, const GrytStorage *storage) {
    char command[512], said[64], channel[128], message[128];
    GrytSession *s = gryt_session_new("{}", storage);
    CHECK(s != NULL);
    gryt_session_set_event_callback(s, on_event, NULL);
    CHECK(connect_to(s, host, 1) == 0);
    char *e = wait_for("\"type\":\"channels\"", 20);
    CHECK(e != NULL);
    char *text = strstr(e, "\"kind\":\"text\"");
    CHECK(text != NULL);
    char *start = text;
    while (start > e && *start != '{') start--;
    char *id = strstr(start, "\"id\":\"");
    CHECK(id != NULL);
    id += 6;
    char *end = strchr(id, '"');
    CHECK(end != NULL && end - id < (long)sizeof channel);
    snprintf(channel, sizeof channel, "%.*s", (int)(end - id), id);
    free(e);
    CHECK((e = wait_for("\"type\":\"sidebar\"", 10)) != NULL);
    CHECK(strstr(e, channel) && strstr(e, "\"depth\":0") && strstr(e, "\"in_voice\":0") && strstr(e, "\"voice\":[]"));
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"join\",\"conversation_id\":\"%s\"}", channel);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"sidebar\"", 10)) != NULL);
    free(e);
    CHECK((e = wait_for("\"type\":\"history\"", 10)) != NULL);
    CHECK(strstr(e, channel) != NULL);
    free(e);
    snprintf(said, sizeof said, "abi %ld %d", (long)time(NULL), (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"send\",\"conversation_id\":\"%s\",\"text\":\"%s\"}", channel, said);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for(said, 10)) != NULL);
    CHECK(strstr(e, "\"type\":\"message\"") != NULL && strstr(e, "\"type\":\"history\"") == NULL);
    CHECK(strstr(e, "\"created_at\":null") == NULL && strstr(e, "\"created_at\":") != NULL);
    char *mid = strstr(e, "\"message_id\":\"");
    CHECK(mid != NULL);
    mid += 14;
    end = strchr(mid, '"');
    CHECK(end != NULL && end - mid < (long)sizeof message);
    snprintf(message, sizeof message, "%.*s", (int)(end - mid), mid);
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"pin\",\"conversation_id\":\"%s\",\"message_id\":\"%s\"}", channel, message);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"pinned\"", 10)) != NULL);
    CHECK(strstr(e, message) != NULL && strstr(e, "\"pinned\":true") != NULL);
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"pins\",\"conversation_id\":\"%s\"}", channel);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"pins\"", 10)) != NULL);
    CHECK(strstr(e, message) != NULL);
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"search\",\"query\":\"%s\"}", said);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"search\"", 10)) != NULL);
    CHECK(strstr(e, message) != NULL);
    free(e);
    GrytSession *other = gryt_session_new("{}", NULL);
    CHECK(other != NULL);
    gryt_session_set_event_callback(other, on_event, NULL);
    CHECK(connect_to(other, host, 1) == 0);
    CHECK((e = wait_for("\"type\":\"ready\"", 20)) != NULL);
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"typing\",\"conversation_id\":\"%s\"}", channel);
    CHECK(gryt_session_send_json(other, command) == 0);
    CHECK((e = wait_for("\"type\":\"typing\"", 10)) != NULL);
    CHECK(strstr(e, channel) != NULL && strstr(e, "\"abi\"") != NULL);
    free(e);
    gryt_session_free(other);
    CHECK(gryt_session_send_json(s, "{\"type\":\"unread\"}") == 0);
    CHECK((e = wait_for("\"type\":\"unread\"", 10)) != NULL);
    CHECK(strstr(e, "\"mentions\"") != NULL);
    free(e);
    CHECK(gryt_session_send_json(s, "{\"type\":\"dms\"}") == 0);
    CHECK((e = wait_for("\"type\":\"dms\"", 10)) != NULL);
    free(e);
    snprintf(command, sizeof command, "{\"type\":\"lookup\",\"input\":\"https://gryt.chat/invite?host=%s&code=Friends\"}", host);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"lookup\"", 20)) != NULL);
    CHECK(strstr(e, "\"status\":\"info\"") && strstr(e, "\"code\":\"friends\"") && strstr(e, "\"secure\":false") && strstr(e, "\"name\":\"abi test\""));
    free(e);
    CHECK(gryt_session_send_json(s, "{\"type\":\"reconnect\"}") == 0);
    gryt_session_free(s);
    CHECK(off_main > 0);
    printf("joined %s and read back \"%s\" in %s\n", host, said, channel);
    return 0;
}

static int join_with_a_store(const char *host) {
    Store st = {0};
    GrytStorage storage = { &st, store_get, store_put, store_delete, seed_get, seed_put };
    CHECK(join_and_talk(host, &storage) == 0);
    int pins = find(&st, "server-pins");
    CHECK(pins >= 0 && strstr((char *)st.values[pins], host) != NULL);
    int schemes = find(&st, "serverSchemeOverrides");
    CHECK(schemes >= 0 && strstr((char *)st.values[schemes], "\"http\"") != NULL);
    char *e;
    while ((e = take()) != NULL) free(e);
    GrytSession *s = gryt_session_new("{}", &storage);
    gryt_session_set_event_callback(s, on_event, NULL);
    char command[512];
    snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"abi\",\"invite\":\" Friends \",\"note\":\"hi\",%s}", host, SECRET);
    CHECK(gryt_session_send_json(s, command) == 0);
    e = wait_for("\"type\":\"ready\"", 20);
    CHECK(e != NULL && strstr(e, "\"secure\":false") != NULL);
    free(e);
    gryt_session_free(s);
    CHECK(st.seed_puts == 0);
    s = gryt_session_new("{}", &storage);
    CHECK(answers(s, "{\"type\":\"profile\"}", "\"type\":\"profile\""));
    CHECK(find(&st, "profile") >= 0);
    CHECK(answers(s, "{\"type\":\"set_nickname\",\"nickname\":\" abi store \"}", "\"nickname\":\"abi store\""));
    CHECK(answers(s, "{\"type\":\"set_nickname\",\"nickname\":\" \"}", "\"type\":\"error\""));
    gryt_session_free(s);
    for (int i = 0; i < 2; i++) {
        s = gryt_session_new("{}", &storage);
        CHECK(connect_to(s, host, 0) == 0 && st.seed_len == 32 && st.seed_puts == 1);
        gryt_session_free(s);
    }
    GrytStorage missing = storage;
    missing.put_seed = NULL;
    CHECK(gryt_session_new("{}", &missing) == NULL);
    printf("kept the server's pin and one seed in the app's store\n");
    return 0;
}

static int two_servers_one_store(const char *one, const char *two) {
    Store st = {0};
    GrytStorage storage = { &st, store_get, store_put, store_delete, seed_get, seed_put };
    char *e;
    while ((e = take()) != NULL) free(e);
    GrytSession *a = gryt_session_new("{}", &storage), *b = gryt_session_new("{}", &storage);
    CHECK(a != NULL && b != NULL);
    gryt_session_set_event_callback(a, on_event, NULL);
    gryt_session_set_event_callback(b, on_event, NULL);
    CHECK(connect_to(a, one, 1) == 0 && connect_to(b, two, 1) == 0);
    for (int i = 0; i < 2; i++) {
        CHECK((e = wait_for("\"type\":\"ready\"", 20)) != NULL);
        free(e);
    }
    gryt_session_free(a);
    gryt_session_free(b);
    int pins = find(&st, "server-pins");
    CHECK(pins >= 0 && strstr((char *)st.values[pins], one) != NULL && strstr((char *)st.values[pins], two) != NULL);
    printf("kept both servers' pins in one store\n");
    return 0;
}

int main(int argc, char **argv) {
    main_thread = pthread_self();
    CHECK(gryt_session_new("nope", NULL) == NULL);
    GrytSession *s = gryt_session_new("{}", NULL);
    CHECK(s != NULL);
    CHECK(gryt_session_send_json(s, "{\"type\":\"ping\",\"id\":1}") == 0);
    char *e = gryt_session_poll_event_json(s);
    CHECK(e != NULL);
    CHECK(strstr(e, "\"type\":\"pong\"") != NULL && strstr(e, "\"id\":1") != NULL);
    gryt_string_free(e);
    CHECK(gryt_session_poll_event_json(s) == NULL);
    CHECK(answers(s, "{\"type\":\"owl\",\"nickname\":\"Kari\",\"px\":32}", "\"png\":\"iVBOR"));
    CHECK(answers(s, "{\"type\":\"owl\",\"nickname\":\"Kari\"}", "\"svg\":\"<svg"));
    CHECK(answers(s, "{\"type\":\"planet\",\"name\":\"Lan party\",\"px\":32}", "\"kind\":\"planet\""));
    CHECK(answers(s, "{\"type\":\"profile\"}", "needs a session with storage"));
    CHECK(answers(s, "{\"type\":\"lookup\",\"input\":\" \"}", "\"type\":\"error\""));
    CHECK(answers(s, "{\"type\":\"reconnect\"}", "not connected"));
    CHECK(gryt_session_send_json(s, "{\"type\":\"lookup\",\"input\":\"127.0.0.1:1\"}") == 0);
    for (int i = 0; i < 200 && (e = gryt_session_poll_event_json(s)) == NULL; i++) usleep(50000);
    CHECK(e != NULL && strstr(e, "\"status\":\"error\"") && strstr(e, "\"secure\":null"));
    gryt_string_free(e);
    CHECK((e = gryt_lang("{\"choice\":\"nb\",\"system\":[],\"unfinished\":true}")) != NULL);
    CHECK(strstr(e, "\"code\":\"nb\"") && strstr(e, "\"Today\":[\"I dag\"]") && gryt_lang_form(1) == 0 && gryt_lang_form(2) == 1);
    gryt_string_free(e);
    gryt_session_free(s);
    if (argc > 1 && (join_and_talk(argv[1], NULL) != 0 || join_with_a_store(argv[1]) != 0)) return 1;
    const char *second = getenv("GRYT_SECOND_SERVER");
    if (argc > 1 && second != NULL && two_servers_one_store(argv[1], second) != 0) return 1;
    puts("abi ok");
    return 0;
}
