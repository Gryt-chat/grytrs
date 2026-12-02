/* Two sessions in one process DM each other over MLS, are freed, come back on the same stores, read the earlier
   conversation and keep going, then ring each other. With a relay port, Bo registers push through a fake relay on it (the server's
   GRYT_PUSH_RELAY_URL) and opens the preview Ada sealed to him. Usage: dm <server host:port> [relay port]. */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <pthread.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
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

static int arrives_once(GrytSession *b, const char *text) {
    char *e = wait_for(b, "\"type\":\"dm_message\"", text, 60);
    if (e == NULL) return 0;
    gryt_string_free(e);
    if ((e = wait_for(b, text, NULL, 5)) != NULL) {
        fprintf(stderr, "arrived again: %s\n", e);
        gryt_string_free(e);
        return 0;
    }
    return 1;
}

static int send_while_down(GrytSession *a, const char *conversation, const char *text) {
    char command[512];
    if (system(getenv("GRYT_STOP_SERVER")) != 0) return 0;
    char *e = wait_for(a, "\"type\":\"dropped\"", NULL, 10);
    if (e == NULL) return 0;
    gryt_string_free(e);
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"text\":\"%s\"}", conversation, text);
    if (gryt_session_send_json(a, command) != 0 || (e = wait_for(a, "\"type\":\"dm_", NULL, 10)) == NULL) return 0;
    int waiting = strstr(e, "\"type\":\"dm_waiting\"") != NULL;
    if (!waiting) fprintf(stderr, "not held: %s\n", e);
    gryt_string_free(e);
    return waiting;
}

static int held_until_the_server_is_back(Store *a_store, GrytSession *a, GrytSession *b, const char *host, const char *conversation) {
    char text[64], me[128], device[128];
    snprintf(text, sizeof text, "sent while the server was down %d", (int)getpid());
    CHECK(send_while_down(a, conversation, text));
    CHECK(system(getenv("GRYT_START_SERVER")) == 0);
    char *e = wait_for(a, "\"type\":\"dm_sent\"", NULL, 60);
    CHECK(e != NULL);
    gryt_string_free(e);
    CHECK(arrives_once(b, text));
    snprintf(text, sizeof text, "kept in the outbox over a restart %d", (int)getpid());
    CHECK(send_while_down(a, conversation, text));
    gryt_session_free(a);
    CHECK(system(getenv("GRYT_START_SERVER")) == 0);
    a = connect_with_store(a_store, host, "Ada", me, sizeof me, device, sizeof device);
    CHECK(a != NULL);
    CHECK(arrives_once(b, text));
    gryt_session_free(a);
    printf("a DM sent while the server was down arrived once after it came back, and after the app started over\n");
    return 0;
}

static int me_on(Store *st, const char *host, const char *scope, char *me, size_t size) {
    char command[256];
    GrytStorage storage = { st, store_get, store_put, store_delete, seed_get, seed_put };
    GrytSession *s = gryt_session_new("{}", &storage);
    if (scope != NULL) snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"Cy\",\"scope\":\"%s\"}", host, scope);
    else snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"Cy\"}", host);
    if (s == NULL || gryt_session_send_json(s, command) != 0) return 0;
    char *e = wait_for(s, "\"type\":\"ready\"", NULL, 20);
    int ok = e != NULL && field(e, "me", me, size);
    gryt_string_free(e);
    gryt_session_free(s);
    return ok;
}

static int a_given_scope_holds_after_the_pin(const char *host) {
    static Store st = { PTHREAD_MUTEX_INITIALIZER };
    for (int i = 0; i < 32; i++) st.seed[i] = (uint8_t)(i * 3 + getpid());
    st.seed_len = 32;
    char first[128], again[128], pinned[128];
    CHECK(me_on(&st, host, host, first, sizeof first));
    CHECK(slot(&st, "server-pins", 0) >= 0);
    CHECK(me_on(&st, host, host, again, sizeof again));
    CHECK(me_on(&st, host, NULL, pinned, sizeof pinned));
    CHECK(strcmp(first, again) == 0 && strcmp(first, pinned) != 0);
    printf("a connect with the app's scope joins as the same member once the server is pinned\n");
    return 0;
}

static int sent_ok(GrytSession *s, const char *command) {
    if (gryt_session_send_json(s, command) != 0) return 0;
    char *e = wait_for(s, "\"type\":\"dm_", NULL, 30);
    int sent = e != NULL && strstr(e, "\"type\":\"dm_sent\"") != NULL;
    if (!sent) fprintf(stderr, "not sent: %s\n", e != NULL ? e : "nothing");
    gryt_string_free(e);
    return sent;
}

static int edits_replies_and_reactions(GrytSession *a, GrytSession *b, const char *b_id, const char *conversation) {
    char command[512], id[64], edited[64], answer[64];
    snprintf(command, sizeof command, "{\"type\":\"dm_mode\",\"conversation_id\":\"%s\",\"peer\":\"%s\"}", conversation, b_id);
    CHECK(gryt_session_send_json(a, command) == 0);
    char *e = wait_for(a, "\"type\":\"dm_mode\"", NULL, 10);
    CHECK(e != NULL && strstr(e, "\"mode\":\"mls\"") != NULL);
    gryt_string_free(e);
    snprintf(id, sizeof id, "ada-%d", (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"id\":\"%s\",\"text\":\"to be edited\"}", conversation, id);
    CHECK(sent_ok(a, command));
    CHECK((e = wait_for(b, "\"type\":\"dm_message\"", id, 30)) != NULL);
    gryt_string_free(e);
    snprintf(edited, sizeof edited, "edited by Ada %d", (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"content\":{\"type\":\"edit\",\"id\":\"%s\",\"text\":\"%s\"}}", conversation, id, edited);
    CHECK(sent_ok(a, command));
    CHECK((e = wait_for(b, "\"type\":\"dm_change\"", edited, 30)) != NULL && strstr(e, "\"type\":\"edit\"") != NULL);
    gryt_string_free(e);
    CHECK(history_has(b, conversation, edited, id));
    snprintf(answer, sizeof answer, "answer from Bo %d", (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"text\":\"%s\",\"reply_to\":\"%s\"}", conversation, answer, id);
    CHECK(sent_ok(b, command));
    CHECK((e = wait_for(a, "\"type\":\"dm_message\"", answer, 30)) != NULL);
    char replied[128];
    snprintf(replied, sizeof replied, "\"reply_to\":\"%s\"", id);
    CHECK(strstr(e, replied) != NULL);
    gryt_string_free(e);
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"content\":{\"type\":\"reaction\",\"id\":\"%s\",\"emoji\":\":owl:\",\"action\":\"add\"}}", conversation, id);
    CHECK(sent_ok(b, command));
    CHECK((e = wait_for(a, "\"type\":\"dm_change\"", ":owl:", 30)) != NULL && strstr(e, b_id) != NULL);
    gryt_string_free(e);
    snprintf(command, sizeof command, "{\"type\":\"dm_send\",\"conversation_id\":\"%s\",\"content\":{\"type\":\"history\",\"id\":\"x\",\"entries\":[]}}", conversation);
    CHECK(gryt_session_send_json(a, command) == 0);
    CHECK((e = wait_for(a, "\"type\":\"error\"", "dm_send takes", 5)) != NULL);
    gryt_string_free(e);
    printf("an edit, a reply and a reaction went both ways, and dm_mode says mls\n");
    return 0;
}

#define CAPABILITY "p_ccccccccccccccccccccccccccccccccccccccccccc"
#define CAPABILITY_TAG "fb643c9bd9fe1937"

static int friends_both_ways(GrytSession *a, GrytSession *b, const char *a_id, const char *b_id) {
    char command[256], who[160];
    snprintf(command, sizeof command, "{\"type\":\"friend\",\"action\":\"request\",\"server_user_id\":\"%s\"}", b_id);
    CHECK(gryt_session_send_json(a, command) == 0);
    snprintf(who, sizeof who, "\"incoming\":[{\"id\":\"%s\"", a_id);
    char *e = wait_for(b, "\"type\":\"friends\"", who, 10);
    CHECK(e != NULL);
    gryt_string_free(e);
    snprintf(command, sizeof command, "{\"type\":\"friend\",\"action\":\"accept\",\"server_user_id\":\"%s\"}", a_id);
    CHECK(gryt_session_send_json(b, command) == 0);
    snprintf(who, sizeof who, "\"confirmed\":[{\"id\":\"%s\"", b_id);
    CHECK((e = wait_for(a, "\"type\":\"friends\"", who, 10)) != NULL);
    gryt_string_free(e);
    snprintf(who, sizeof who, "\"confirmed\":[{\"id\":\"%s\"", a_id);
    CHECK((e = wait_for(b, "\"type\":\"friends\"", who, 10)) != NULL);
    gryt_string_free(e);
    return 0;
}

static int rings_end_for_both(GrytSession *a, GrytSession *b, const char *a_id, const char *conversation) {
    char command[256], from[160];
    const char *answers[] = { "call_decline", "call_cancel" }, *reasons[] = { "\"reason\":\"declined\"", "\"reason\":\"cancelled\"" };
    snprintf(from, sizeof from, "\"from\":{\"id\":\"%s\"", a_id);
    for (int i = 0; i < 2; i++) {
        snprintf(command, sizeof command, "{\"type\":\"call_ring\",\"conversation_id\":\"%s\"}", conversation);
        CHECK(gryt_session_send_json(a, command) == 0);
        char *e = wait_for(b, "\"type\":\"call_incoming\"", from, 10);
        CHECK(e != NULL && strstr(e, conversation) != NULL);
        gryt_string_free(e);
        CHECK((e = wait_for(a, "\"type\":\"call_ringing\"", conversation, 10)) != NULL);
        gryt_string_free(e);
        snprintf(command, sizeof command, "{\"type\":\"%s\",\"conversation_id\":\"%s\"}", answers[i], conversation);
        CHECK(gryt_session_send_json(i == 0 ? b : a, command) == 0);
        CHECK((e = wait_for(a, "\"type\":\"call_withdrawn\"", reasons[i], 10)) != NULL);
        CHECK(i == 1 || strstr(e, "\"message\":\"Call declined\"") != NULL);
        gryt_string_free(e);
        CHECK((e = wait_for(b, "\"type\":\"call_withdrawn\"", reasons[i], 10)) != NULL);
        gryt_string_free(e);
    }
    return 0;
}

static pthread_mutex_t relay_lock = PTHREAD_MUTEX_INITIALIZER;
static char relay_push[4096];

static void *relay(void *arg) {
    int server = socket(AF_INET, SOCK_STREAM, 0), on = 1;
    struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons((uint16_t)*(int *)arg), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    setsockopt(server, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
    if (bind(server, (struct sockaddr *)&at, sizeof at) != 0 || listen(server, 8) != 0) { perror("relay"); return NULL; }
    for (;;) {
        int c = accept(server, NULL, NULL);
        if (c < 0) continue;
        char req[8192];
        size_t got = 0;
        char *body = NULL;
        long want = -1;
        while (got < sizeof req - 1) {
            ssize_t n = read(c, req + got, sizeof req - 1 - got);
            if (n <= 0) break;
            got += (size_t)n;
            req[got] = 0;
            if (body == NULL && (body = strstr(req, "\r\n\r\n")) != NULL) {
                body += 4;
                char *len = strcasestr(req, "content-length:");
                want = len != NULL ? strtol(len + 15, NULL, 10) : 0;
            }
            if (body != NULL && (long)(req + got - body) >= want) break;
        }
        const char *answer = "{}";
        if (strncmp(req, "POST /v1/devices", 16) == 0) answer = "{\"capability\":\"" CAPABILITY "\"}";
        if (strncmp(req, "POST /v1/push", 13) == 0 && body != NULL) {
            pthread_mutex_lock(&relay_lock);
            snprintf(relay_push, sizeof relay_push, "%s", body);
            pthread_mutex_unlock(&relay_lock);
        }
        char reply[512];
        int n = snprintf(reply, sizeof reply, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: %zu\r\nConnection: close\r\n\r\n%s", strlen(answer), answer);
        if (write(c, reply, (size_t)n) < 0) perror("relay write");
        close(c);
    }
}

static int register_push(GrytSession *s, int relay_port) {
    char command[256];
    snprintf(command, sizeof command, "{\"type\":\"push_register\",\"token\":\"device-token\",\"relay\":\"http://127.0.0.1:%d\",\"sandbox\":true}", relay_port);
    if (gryt_session_send_json(s, command) != 0) return 0;
    char *e = wait_for(s, "\"type\":\"push_registered\"", NULL, 10);
    int ok = e != NULL && strstr(e, "\"dm_preview\":true") != NULL;
    gryt_string_free(e);
    return ok;
}

static int preview_opens(GrytSession *a, Store *b_store, const char *conversation) {
    char line[64], blob[2048] = "", command[2400];
    snprintf(line, sizeof line, "bare for Bo %d", (int)getpid());
    for (int attempt = 0; attempt < 10 && blob[0] == 0; attempt++) {
        if (!send_until_sent(a, conversation, line)) return 0;
        for (int i = 0; i < 40 && blob[0] == 0; i++) {
            usleep(100000);
            pthread_mutex_lock(&relay_lock);
            if (!field(relay_push, "preview", blob, sizeof blob)) blob[0] = 0;
            pthread_mutex_unlock(&relay_lock);
        }
    }
    if (blob[0] == 0) { fprintf(stderr, "relay saw: %s\n", relay_push); return 0; }
    GrytStorage storage = { b_store, store_get, store_put, store_delete, seed_get, seed_put };
    GrytSession *extension = gryt_session_new("{}", &storage);
    snprintf(command, sizeof command, "{\"type\":\"push_open\",\"tag\":\"%s\",\"blob\":\"%s\"}", CAPABILITY_TAG, blob);
    if (extension == NULL || gryt_session_send_json(extension, command) != 0) return 0;
    char *e = gryt_session_poll_event_json(extension);
    int ok = e != NULL && strstr(e, "\"type\":\"push_preview\"") != NULL && strstr(e, line) != NULL && strstr(e, "\"dm\":true") != NULL && strstr(e, conversation) != NULL && strstr(e, "\"host\":\"") != NULL && strstr(e, "\"to\":\"conversation\"") != NULL;
    if (!ok) fprintf(stderr, "push: %s\n", e != NULL ? e : "no event");
    gryt_string_free(e);
    gryt_session_free(extension);
    return ok;
}

int main(int argc, char **argv) {
    CHECK(argc > 1);
    static int relay_port;
    pthread_t relay_thread;
    if (argc > 2) {
        relay_port = atoi(argv[2]);
        CHECK(pthread_create(&relay_thread, NULL, relay, &relay_port) == 0);
    }
    char a_id[128], b_id[128], a_device[128], b_device[128], again[128], conversation[128], command[256], hello[64], reply[64], hello2[64], reply2[64];
    static Store a_store = { PTHREAD_MUTEX_INITIALIZER }, b_store = { PTHREAD_MUTEX_INITIALIZER };
    GrytSession *a = connect_with_store(&a_store, argv[1], "Ada", a_id, sizeof a_id, a_device, sizeof a_device);
    GrytSession *b = connect_with_store(&b_store, argv[1], "Bo", b_id, sizeof b_id, b_device, sizeof b_device);
    CHECK(a != NULL && b != NULL);
    if (argc > 2) CHECK(register_push(b, relay_port));

    snprintf(command, sizeof command, "{\"type\":\"dm_open\",\"server_user_id\":\"%s\"}", b_id);
    CHECK(gryt_session_send_json(a, command) == 0);
    char *e = wait_for(a, "\"type\":\"dms\"", "\"id\":\"", 10);
    CHECK(e != NULL && field(e, "id", conversation, sizeof conversation));
    snprintf(command, sizeof command, "\"other\":{\"id\":\"%s\"", b_id);
    CHECK(strstr(e, command) != NULL);
    gryt_string_free(e);
    CHECK(exchange(a, b, a_id, b_id, conversation, "1", hello, reply, sizeof hello));

    gryt_session_free(b);
    if (argc > 2) CHECK(preview_opens(a, &b_store, conversation));
    gryt_session_free(a);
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
    CHECK(edits_replies_and_reactions(a, b, b_id, conversation) == 0);
    CHECK(friends_both_ways(a, b, a_id, b_id) == 0);
    CHECK(rings_end_for_both(a, b, a_id, conversation) == 0);
    CHECK(a_given_scope_holds_after_the_pin(argv[1]) == 0);

    printf("Ada and Bo read each other over MLS in %s, and again after starting over on the same stores\n", conversation);
    if (getenv("GRYT_STOP_SERVER") != NULL && getenv("GRYT_START_SERVER") != NULL) CHECK(held_until_the_server_is_back(&a_store, a, b, argv[1], conversation) == 0);
    else gryt_session_free(a);
    gryt_session_free(b);
    return 0;
}
