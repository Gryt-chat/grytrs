#ifndef GRYT_H
#define GRYT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GrytSession GrytSession;
typedef struct GrytValue GrytValue;

/* Where the app keeps what the session saves. Each callback returns 0 on success. get and get_seed
   call gryt_value_set on out when there's a value, and leave it alone when there's none. The library
   calls them one at a time, from any thread, so ctx must stay valid until gryt_session_free. */
typedef struct {
    void *ctx;
    int (*get)(void *ctx, const char *key, GrytValue *out);
    int (*put)(void *ctx, const char *key, const uint8_t *bytes, size_t len);
    int (*delete_key)(void *ctx, const char *key);
    int (*get_seed)(void *ctx, GrytValue *out);
    int (*put_seed)(void *ctx, const uint8_t *seed, size_t len);
} GrytStorage;

/* get_seed returns this when the backed-up seed can't be read: a backup_unreachable event follows, and no new seed is made. */
#define GRYT_SEED_UNREACHABLE 1

/* Copies bytes into out. Only valid inside a get or get_seed callback. */
void gryt_value_set(GrytValue *out, const uint8_t *bytes, size_t len);

/* NULL when config_json isn't a JSON object or a callback is NULL. storage may be NULL: nothing is
   saved and a connect without a secret uses a new identity. The struct is copied. Free with gryt_session_free. */
GrytSession *gryt_session_new(const char *config_json, const GrytStorage *storage);

/* 0 when queued, -1 when the command isn't JSON or handling it failed. What it did comes back as events. */
int gryt_session_send_json(GrytSession *session, const char *command_json);

/* The next event as JSON, or NULL when there's none. Free it with gryt_string_free. */
char *gryt_session_poll_event_json(GrytSession *session);

typedef void (*GrytEventCallback)(void *user_data, const char *event_json);

/* Events go to callback instead of the poll queue, queued ones first; NULL goes back to polling. */
/* Threads: called one at a time on the session's thread (or the caller's, inside gryt_session_send_json and this call), never after gryt_session_free returns; event_json lives for the call, and the callback must not call into this library. */
void gryt_session_set_event_callback(GrytSession *session, GrytEventCallback callback, void *user_data);

typedef void (*GrytVideoCallback)(void *user_data, const char *user, uint8_t track, uint8_t codec, int keyframe, const uint8_t *data, size_t len);

/* Whole frames of the video you watch, asked for with {"type":"video_watch","user":...,"track":n,"on":true}. Track 0 is a
   camera, 1 and up a shared window. codec 1 is H.264 in Annex B, and each stream starts on a keyframe. */
/* Threads: called one at a time from the call's thread, never after gryt_session_free returns; user and data live for the call. */
void gryt_session_set_video_callback(GrytSession *session, GrytVideoCallback callback, void *user_data);

/* Your own video, already encoded: H.264 in Annex B, one whole frame per call, on track 0 for the camera. Say the camera is on first
   with {"type":"camera","on":true}. Returns -1 outside a call, 1 when the next frame should be a keyframe, else 0. Any thread. */
int gryt_session_send_video(GrytSession *session, uint8_t track, int keyframe, const uint8_t *data, size_t len);

/* The app's language, for tr and its friends. request_json is {"choice":"system" or a code,"system":["nb-NO",...],"unfinished":bool,"dir":theme_store's dir}
   and the answer {"code","spoken":what "system" comes to,"settling":true while the system's own language may still arrive,"languages":[{"code","name"}],"offers":[offer],"lines":{english:[forms]}}, freed with gryt_string_free. English has no lines.
   Languages are downloads: languages has those that are here, offers every one there is, as {"code","name","english","hello","done":percent translated,"size":"540 KB",
   "state":"away"|"getting"|"failed"|"here"|"wanted","percent":n while getting}. Choosing one that's away downloads it. One that's wanted
   needs translators first: it can't be chosen, and its size means nothing.
   {"get":code} or {"remove":code} instead of a choice does that and answers only {"offers"}.
   A session told theme_store sends {"type":"language"} when the text changed, and then you ask again and draw everything again, and
   {"type":"languages","offers":[offer]} when only the offers did.
   Text in events follows from the next one on. No session needed; any thread. */
char *gryt_lang(const char *request_json);

/* The accounts on this phone. request_json is {"dir":<the folder with accounts.json and one folder per account>,"do":...} and the
   answer the list, {"active","accounts":[{"id","name","line","signed_in","signed_out","in_use","before_removing"}],"removing":[ids],
   "then"} or {"error"}, freed with gryt_string_free. do is list, start (takes "then"), note (name, mail: the one in use), add (id,
   signed_out), use (id, then), signed_out (id), remove (id: then erase it and say removed) or new_id. When another account comes
   into use, everything held in memory starts empty for sessions made after it, so free the old ones first. Any thread. */
char *gryt_accounts(const char *request_json);

/* Which of a line's forms the number n takes in the language set last. Any thread. */
unsigned gryt_lang_form(uint64_t n);

void gryt_string_free(char *s);
void gryt_session_free(GrytSession *session);

#ifdef __cplusplus
}
#endif

#endif
