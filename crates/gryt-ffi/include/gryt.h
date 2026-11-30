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

void gryt_string_free(char *s);
void gryt_session_free(GrytSession *session);

#ifdef __cplusplus
}
#endif

#endif
