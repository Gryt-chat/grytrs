#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "gryt.h"

/* Bytes, not jstring: JNI's string calls use modified UTF-8, which mangles emoji. */
static char *nul_terminated(JNIEnv *env, jbyteArray bytes) {
    jsize n = (*env)->GetArrayLength(env, bytes);
    char *s = malloc((size_t)n + 1);
    if (s == NULL) return NULL;
    (*env)->GetByteArrayRegion(env, bytes, 0, n, (jbyte *)s);
    s[n] = '\0';
    return s;
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionNew(JNIEnv *env, jobject self, jbyteArray config) {
    char *c = nul_terminated(env, config);
    GrytSession *s = gryt_session_new(c);
    free(c);
    return (jlong)(intptr_t)s;
}

JNIEXPORT jint JNICALL Java_chat_gryt_core_GrytNative_sessionSendJson(JNIEnv *env, jobject self, jlong session, jbyteArray command) {
    char *c = nul_terminated(env, command);
    int r = gryt_session_send_json((GrytSession *)(intptr_t)session, c);
    free(c);
    return r;
}

JNIEXPORT jbyteArray JNICALL Java_chat_gryt_core_GrytNative_sessionPollEventJson(JNIEnv *env, jobject self, jlong session) {
    char *e = gryt_session_poll_event_json((GrytSession *)(intptr_t)session);
    if (e == NULL) return NULL;
    jsize n = (jsize)strlen(e);
    jbyteArray out = (*env)->NewByteArray(env, n);
    if (out != NULL) (*env)->SetByteArrayRegion(env, out, 0, n, (const jbyte *)e);
    gryt_string_free(e);
    return out;
}

JNIEXPORT void JNICALL Java_chat_gryt_core_GrytNative_sessionFree(JNIEnv *env, jobject self, jlong session) {
    gryt_session_free((GrytSession *)(intptr_t)session);
}
