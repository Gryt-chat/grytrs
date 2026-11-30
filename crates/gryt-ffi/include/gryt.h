#ifndef GRYT_H
#define GRYT_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GrytSession GrytSession;

/* NULL when config_json isn't a JSON object. Free with gryt_session_free. */
GrytSession *gryt_session_new(const char *config_json);

/* 0 when queued, -1 when the command isn't JSON. What it did comes back as events. */
int gryt_session_send_json(GrytSession *session, const char *command_json);

/* The next event as JSON, or NULL when there's none. Free it with gryt_string_free. */
char *gryt_session_poll_event_json(GrytSession *session);

typedef void (*GrytEventCallback)(void *user_data, const char *event_json);

/* Events go to callback instead of the poll queue, queued ones first; NULL goes back to polling. */
/* Threads: called one at a time on the session's thread (or the caller's, inside gryt_session_send_json and this call), never after gryt_session_free returns; event_json lives for the call, and the callback must not call into this library. */
void gryt_session_set_event_callback(GrytSession *session, GrytEventCallback callback, void *user_data);

void gryt_string_free(char *s);
void gryt_session_free(GrytSession *session);

#ifdef __cplusplus
}
#endif

#endif
