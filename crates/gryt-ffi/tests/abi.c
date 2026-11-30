/* Calls the library the way Swift and the JNI shim will. Run by tests/abi.sh. */
#include <stdio.h>
#include <string.h>
#include "gryt.h"

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "failed: %s\n", #c); return 1; } } while (0)

int main(void) {
    CHECK(gryt_session_new("nope") == NULL);
    GrytSession *s = gryt_session_new("{}");
    CHECK(s != NULL);
    CHECK(gryt_session_send_json(s, "{\"type\":\"ping\",\"id\":1}") == 0);
    char *e = gryt_session_poll_event_json(s);
    CHECK(e != NULL);
    CHECK(strcmp(e, "{\"id\":1,\"type\":\"pong\"}") == 0);
    gryt_string_free(e);
    CHECK(gryt_session_poll_event_json(s) == NULL);
    gryt_session_free(s);
    puts("abi ok");
    return 0;
}
