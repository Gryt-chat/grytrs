/* Calls the library the way Swift and the JNI shim will. Run by tests/abi.sh. */
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include "gryt.h"

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "failed: %s\n", #c); return 1; } } while (0)

static char *wait_for(GrytSession *s, const char *needle, int seconds) {
    for (int i = 0; i < seconds * 20; i++) {
        char *e;
        while ((e = gryt_session_poll_event_json(s)) != NULL) {
            if (strstr(e, needle) != NULL) return e;
            gryt_string_free(e);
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
    snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"nickname\":\"abi\",\"secret\":\"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc\"}", host);
    CHECK(gryt_session_send_json(s, command) == 0);
    char *e = wait_for(s, "\"type\":\"channels\"", 20);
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
    gryt_string_free(e);
    snprintf(command, sizeof command, "{\"type\":\"join\",\"conversation_id\":\"%s\"}", channel);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for(s, "\"type\":\"history\"", 10)) != NULL);
    gryt_string_free(e);
    snprintf(said, sizeof said, "abi %ld %d", (long)time(NULL), (int)getpid());
    snprintf(command, sizeof command, "{\"type\":\"send\",\"conversation_id\":\"%s\",\"text\":\"%s\"}", channel, said);
    CHECK(gryt_session_send_json(s, command) == 0);
    CHECK((e = wait_for(s, said, 10)) != NULL);
    CHECK(strstr(e, "\"type\":\"message\"") != NULL && strstr(e, "\"type\":\"history\"") == NULL);
    gryt_string_free(e);
    CHECK(gryt_session_send_json(s, "{\"type\":\"dms\"}") == 0);
    CHECK((e = wait_for(s, "\"type\":\"dms\"", 10)) != NULL);
    gryt_string_free(e);
    gryt_session_free(s);
    printf("joined %s and read back \"%s\" in %s\n", host, said, channel);
    return 0;
}

int main(int argc, char **argv) {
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
