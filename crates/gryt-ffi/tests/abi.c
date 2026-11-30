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

/* One identity for every run, so it stays the owner a fresh server lets in. */
static int join_and_talk(const char *host) {
    char command[512], said[64], channel[128];
    GrytSession *s = gryt_session_new("{}");
    CHECK(s != NULL);
    gryt_session_set_event_callback(s, on_event, NULL);
    snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"abi\",\"secret\":\"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc\"}", host);
    CHECK(gryt_session_send_json(s, command) == 0);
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
    snprintf(command, sizeof command, "{\"type\":\"join\",\"conversation_id\":\"%s\"}", channel);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for("\"type\":\"history\"", 10)) != NULL);
    free(e);
    snprintf(said, sizeof said, "abi %ld %d", (long)time(NULL), (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"send\",\"conversation_id\":\"%s\",\"text\":\"%s\"}", channel, said);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for(said, 10)) != NULL);
    CHECK(strstr(e, "\"type\":\"message\"") != NULL && strstr(e, "\"type\":\"history\"") == NULL);
    free(e);
    CHECK(gryt_session_send_json(s, "{\"type\":\"dms\"}") == 0);
    CHECK((e = wait_for("\"type\":\"dms\"", 10)) != NULL);
    free(e);
    gryt_session_free(s);
    CHECK(off_main > 0);
    printf("joined %s and read back \"%s\" in %s\n", host, said, channel);
    return 0;
}

int main(int argc, char **argv) {
    main_thread = pthread_self();
    CHECK(gryt_session_new("nope") == NULL);
    GrytSession *s = gryt_session_new("{}");
    CHECK(s != NULL);
    CHECK(gryt_session_send_json(s, "{\"type\":\"ping\",\"id\":1}") == 0);
    char *e = gryt_session_poll_event_json(s);
    CHECK(e != NULL);
    CHECK(strstr(e, "\"type\":\"pong\"") != NULL && strstr(e, "\"id\":1") != NULL);
    gryt_string_free(e);
    CHECK(gryt_session_poll_event_json(s) == NULL);
    gryt_session_free(s);
    if (argc > 1 && join_and_talk(argv[1]) != 0) return 1;
    puts("abi ok");
    return 0;
}
