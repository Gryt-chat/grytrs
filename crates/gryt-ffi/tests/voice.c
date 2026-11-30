/* Members of a voice call on the library's engine. Run by tests/abi.sh when GRYT_VOICE_SRC is set; the tone feature fakes the device. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "gryt.h"

#define MAX_MEMBERS 4

typedef struct {
    GrytSession *s;
    const char *mic;
    char me[128], channel[128];
    int started, reports;
    double loudest;
} Member;

static int field(const char *json, const char *key, char *out, size_t cap) {
    char needle[64];
    snprintf(needle, sizeof needle, "\"%s\":\"", key);
    const char *at = strstr(json, needle);
    if (!at) return 0;
    at += strlen(needle);
    size_t n = strcspn(at, "\"");
    if (n >= cap) return 0;
    memcpy(out, at, n);
    out[n] = 0;
    return 1;
}

static int voice_channel(const char *json, char *out, size_t cap) {
    for (const char *at = strstr(json, "{\"id\":\""); at; at = strstr(at + 1, "{\"id\":\"")) {
        const char *end = strchr(at, '}');
        const char *kind = strstr(at, "\"kind\":\"voice\"");
        if (end && kind && kind < end) return field(at, "id", out, cap);
    }
    return 0;
}

static void louder(Member *m, const char *json) {
    const char *at = strstr(json, "\"levels\":{");
    if (!at) return;
    at += strlen("\"levels\":{");
    const char *end = strchr(at, '}');
    for (const char *c = strstr(at, "\":"); c && c < end; c = strstr(c + 2, "\":")) {
        double db = atof(c + 2);
        if (db > m->loudest) m->loudest = db;
    }
}

static void drain(Member *m) {
    char *e;
    while ((e = gryt_session_poll_event_json(m->s)) != NULL) {
        if (strstr(e, "\"type\":\"ready\"")) field(e, "me", m->me, sizeof m->me);
        if (strstr(e, "\"type\":\"channels\"") && !m->channel[0]) voice_channel(e, m->channel, sizeof m->channel);
        if (strstr(e, "\"type\":\"voice_started\"")) m->started = strstr(e, "\"ok\":true") != NULL;
        if (strstr(e, "\"type\":\"voice_report\"")) m->reports++, louder(m, e);
        if (strstr(e, "\"type\":\"voice_failed\"") || strstr(e, "\"type\":\"error\"") || strstr(e, "\"type\":\"refused\"")) fprintf(stderr, "%s: %s\n", m->mic, e);
        gryt_string_free(e);
    }
}

int main(int argc, char **argv) {
    if (argc < 4 || argc - 3 > MAX_MEMBERS) {
        fprintf(stderr, "usage: voice <host:port> <seconds> <mic>...\n");
        return 2;
    }
    int seconds = atoi(argv[2]), n = argc - 3, failed = 0;
    Member members[MAX_MEMBERS] = {0};
    char command[512];
    for (int i = 0; i < n; i++) {
        Member *m = &members[i];
        m->mic = argv[3 + i];
        m->loudest = -200;
        m->s = gryt_session_new("{}", NULL);
        snprintf(command, sizeof command, "{\"type\":\"connect\",\"host\":\"%s\",\"secure\":false,\"nickname\":\"Voice %d\"}", argv[1], i + 1);
        gryt_session_send_json(m->s, command);
    }
    for (int t = 0; t < 200; t++) {
        int waiting = 0;
        for (int i = 0; i < n; i++) drain(&members[i]), waiting += !members[i].channel[0] || !members[i].me[0];
        if (!waiting) break;
        usleep(50000);
    }
    for (int i = 0; i < n; i++) {
        Member *m = &members[i];
        if (!m->channel[0]) {
            fprintf(stderr, "%s: no voice channel\n", m->mic);
            return 1;
        }
        snprintf(command, sizeof command, "{\"type\":\"voice_join\",\"channel_id\":\"%s\",\"mic\":\"%s\"}", m->channel, m->mic);
        gryt_session_send_json(m->s, command);
    }
    for (int t = 0; t < seconds * 20; t++) {
        for (int i = 0; i < n; i++) drain(&members[i]);
        usleep(50000);
    }
    for (int i = 0; i < n; i++) {
        Member *m = &members[i];
        gryt_session_send_json(m->s, "{\"type\":\"voice_leave\"}");
        drain(m);
        printf("%s %s: started %d, %d reports, loudest %.1f dB\n", m->mic, m->me, m->started, m->reports, m->loudest);
        failed |= !m->started || m->loudest < -60;
        gryt_session_free(m->s);
    }
    return failed;
}
