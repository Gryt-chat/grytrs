#include <jni.h>
#include <pthread.h>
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

static JavaVM *vm;
static pthread_key_t attached;
static jclass tls_pipe;
static jmethodID tls_open;

static void detach(void *env) {
    (*vm)->DetachCurrentThread(vm);
}

JNIEXPORT jint JNI_OnLoad(JavaVM *loaded, void *reserved) {
    vm = loaded;
    if (pthread_key_create(&attached, detach) != 0) return JNI_ERR;
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    /* Only here does FindClass see the app's classes. A missing TlsPipe costs wss://, not the library. */
    jclass c = (*env)->FindClass(env, "chat/gryt/core/TlsPipe");
    if (c) tls_open = (*env)->GetStaticMethodID(env, c, "open", "(Ljava/lang/String;II)I");
    if (tls_open) tls_pipe = (*env)->NewGlobalRef(env, c);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    return JNI_VERSION_1_6;
}

typedef struct {
    jobject receiver;
    jmethodID on_event;
} Receiver;

static JNIEnv *attach(void) {
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) == JNI_EDETACHED) {
        if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return NULL;
        pthread_setspecific(attached, env);
    }
    return env;
}

/* The voice engine's tls_android.c asks for wss:// here, from its receive thread: our end of TlsPipe's socket pair, or -1. */
int gv_android_tls_fd(const char *host, const char *port, int timeout_ms) {
    JNIEnv *env = tls_pipe ? attach() : NULL;
    if (env == NULL) return -1;
    jstring h = (*env)->NewStringUTF(env, host);
    int fd = h ? (*env)->CallStaticIntMethod(env, tls_pipe, tls_open, h, atoi(port), timeout_ms) : -1;
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env), fd = -1;
    if (h) (*env)->DeleteLocalRef(env, h);
    return fd;
}

static void deliver(void *user_data, const char *event_json) {
    Receiver *r = user_data;
    JNIEnv *env = attach();
    if (env == NULL) return;
    jsize n = (jsize)strlen(event_json);
    jbyteArray bytes = (*env)->NewByteArray(env, n);
    if (bytes == NULL) return;
    (*env)->SetByteArrayRegion(env, bytes, 0, n, (const jbyte *)event_json);
    (*env)->CallVoidMethod(env, r->receiver, r->on_event, bytes);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, bytes);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionSetEventReceiver(JNIEnv *env, jobject self, jlong session, jobject receiver) {
    Receiver *r = malloc(sizeof *r);
    if (r == NULL) return 0;
    r->receiver = (*env)->NewGlobalRef(env, receiver);
    jclass cls = (*env)->GetObjectClass(env, receiver);
    r->on_event = (*env)->GetMethodID(env, cls, "onEvent", "([B)V");
    (*env)->DeleteLocalRef(env, cls);
    if (r->on_event == NULL) {
        (*env)->DeleteGlobalRef(env, r->receiver);
        free(r);
        return 0;
    }
    gryt_session_set_event_callback((GrytSession *)(intptr_t)session, deliver, r);
    return (jlong)(intptr_t)r;
}

static void frame(void *user_data, const char *user, uint8_t track, uint8_t codec, int keyframe, const uint8_t *data, size_t len) {
    Receiver *r = user_data;
    JNIEnv *env = attach();
    if (env == NULL) return;
    jstring who = (*env)->NewStringUTF(env, user);
    jbyteArray bytes = (*env)->NewByteArray(env, (jsize)len);
    if (who != NULL && bytes != NULL) {
        (*env)->SetByteArrayRegion(env, bytes, 0, (jsize)len, (const jbyte *)data);
        (*env)->CallVoidMethod(env, r->receiver, r->on_event, who, (jint)track, (jint)codec, bytes);
        if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    }
    if (who) (*env)->DeleteLocalRef(env, who);
    if (bytes) (*env)->DeleteLocalRef(env, bytes);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionSetVideoReceiver(JNIEnv *env, jobject self, jlong session, jobject receiver) {
    Receiver *r = malloc(sizeof *r);
    if (r == NULL) return 0;
    r->receiver = (*env)->NewGlobalRef(env, receiver);
    jclass cls = (*env)->GetObjectClass(env, receiver);
    r->on_event = (*env)->GetMethodID(env, cls, "onFrame", "(Ljava/lang/String;II[B)V");
    (*env)->DeleteLocalRef(env, cls);
    if (r->on_event == NULL) {
        (*env)->DeleteGlobalRef(env, r->receiver);
        free(r);
        return 0;
    }
    gryt_session_set_video_callback((GrytSession *)(intptr_t)session, frame, r);
    return (jlong)(intptr_t)r;
}

JNIEXPORT void JNICALL Java_chat_gryt_core_GrytNative_receiverFree(JNIEnv *env, jobject self, jlong receiver) {
    Receiver *r = (Receiver *)(intptr_t)receiver;
    if (r == NULL) return;
    (*env)->DeleteGlobalRef(env, r->receiver);
    free(r);
}

typedef struct {
    jobject store;
    jmethodID get, put, delete_key, get_seed, put_seed;
} Store;

static jbyteArray byte_array(JNIEnv *env, const void *bytes, size_t len) {
    jbyteArray a = (*env)->NewByteArray(env, (jsize)len);
    if (a != NULL) (*env)->SetByteArrayRegion(env, a, 0, (jsize)len, bytes);
    return a;
}

static int failed(JNIEnv *env) {
    if (!(*env)->ExceptionCheck(env)) return 0;
    (*env)->ExceptionDescribe(env);
    (*env)->ExceptionClear(env);
    return 1;
}

/* Runs on the session's own threads too, which never return to Java, so every local ref goes in a frame. */
static int call(Store *s, jmethodID method, const char *key, const uint8_t *bytes, size_t len, GrytValue *out) {
    JNIEnv *env = attach();
    if (env == NULL || (*env)->PushLocalFrame(env, 4) != JNI_OK) return -1;
    jbyteArray k = key == NULL ? NULL : byte_array(env, key, strlen(key));
    jbyteArray v = bytes == NULL ? NULL : byte_array(env, bytes, len);
    int status = -1;
    if (!failed(env)) {
        if (out == NULL) {
            if (key == NULL) (*env)->CallVoidMethod(env, s->store, method, v);
            else if (bytes == NULL) (*env)->CallVoidMethod(env, s->store, method, k);
            else (*env)->CallVoidMethod(env, s->store, method, k, v);
            status = failed(env) ? -1 : 0;
        } else {
            jbyteArray got = key == NULL ? (*env)->CallObjectMethod(env, s->store, method) : (*env)->CallObjectMethod(env, s->store, method, k);
            if (!failed(env)) {
                status = 0;
                if (got != NULL) {
                    jbyte *b = (*env)->GetByteArrayElements(env, got, NULL);
                    if (b == NULL) status = -1;
                    else {
                        gryt_value_set(out, (const uint8_t *)b, (size_t)(*env)->GetArrayLength(env, got));
                        (*env)->ReleaseByteArrayElements(env, got, b, JNI_ABORT);
                    }
                }
            }
        }
    }
    (*env)->PopLocalFrame(env, NULL);
    return status;
}

static int store_get(void *ctx, const char *key, GrytValue *out) {
    return call(ctx, ((Store *)ctx)->get, key, NULL, 0, out);
}

static int store_put(void *ctx, const char *key, const uint8_t *bytes, size_t len) {
    return call(ctx, ((Store *)ctx)->put, key, bytes, len, NULL);
}

static int store_delete(void *ctx, const char *key) {
    return call(ctx, ((Store *)ctx)->delete_key, key, NULL, 0, NULL);
}

static int store_get_seed(void *ctx, GrytValue *out) {
    return call(ctx, ((Store *)ctx)->get_seed, NULL, NULL, 0, out) == 0 ? 0 : GRYT_SEED_UNREACHABLE;
}

static int store_put_seed(void *ctx, const uint8_t *seed, size_t len) {
    return call(ctx, ((Store *)ctx)->put_seed, NULL, seed, len, NULL);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_storeNew(JNIEnv *env, jobject self, jobject store) {
    Store *s = malloc(sizeof *s);
    if (s == NULL) return 0;
    jclass cls = (*env)->GetObjectClass(env, store);
    s->get = (*env)->GetMethodID(env, cls, "get", "([B)[B");
    s->put = s->get ? (*env)->GetMethodID(env, cls, "put", "([B[B)V") : NULL;
    s->delete_key = s->put ? (*env)->GetMethodID(env, cls, "delete", "([B)V") : NULL;
    s->get_seed = s->delete_key ? (*env)->GetMethodID(env, cls, "seed", "()[B") : NULL;
    s->put_seed = s->get_seed ? (*env)->GetMethodID(env, cls, "putSeed", "([B)V") : NULL;
    (*env)->DeleteLocalRef(env, cls);
    if (s->put_seed == NULL) {
        free(s);
        return 0;
    }
    s->store = (*env)->NewGlobalRef(env, store);
    return (jlong)(intptr_t)s;
}

JNIEXPORT void JNICALL Java_chat_gryt_core_GrytNative_storeFree(JNIEnv *env, jobject self, jlong store) {
    Store *s = (Store *)(intptr_t)store;
    if (s == NULL) return;
    (*env)->DeleteGlobalRef(env, s->store);
    free(s);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionNew(JNIEnv *env, jobject self, jbyteArray config, jlong store) {
    char *c = nul_terminated(env, config);
    GrytStorage storage = {(void *)(intptr_t)store, store_get, store_put, store_delete, store_get_seed, store_put_seed};
    GrytSession *s = gryt_session_new(c, store == 0 ? NULL : &storage);
    free(c);
    return (jlong)(intptr_t)s;
}

static jbyteArray answered(JNIEnv *env, jbyteArray request, char *(*ask)(const char *)) {
    char *c = nul_terminated(env, request);
    char *answer = ask(c);
    free(c);
    if (answer == NULL) return NULL;
    jbyteArray out = byte_array(env, answer, strlen(answer));
    gryt_string_free(answer);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_chat_gryt_core_GrytNative_lang(JNIEnv *env, jobject self, jbyteArray request) {
    return answered(env, request, gryt_lang);
}

JNIEXPORT jbyteArray JNICALL Java_chat_gryt_core_GrytNative_accounts(JNIEnv *env, jobject self, jbyteArray request) {
    return answered(env, request, gryt_accounts);
}

JNIEXPORT jint JNICALL Java_chat_gryt_core_GrytNative_langForm(JNIEnv *env, jobject self, jlong n) {
    return (jint)gryt_lang_form((uint64_t)n);
}

JNIEXPORT jint JNICALL Java_chat_gryt_core_GrytNative_sessionSendJson(JNIEnv *env, jobject self, jlong session, jbyteArray command) {
    char *c = nul_terminated(env, command);
    int r = gryt_session_send_json((GrytSession *)(intptr_t)session, c);
    free(c);
    return r;
}

JNIEXPORT jint JNICALL Java_chat_gryt_core_GrytNative_sessionSendVideo(JNIEnv *env, jobject self, jlong session, jint track, jboolean keyframe, jbyteArray data) {
    jsize n = (*env)->GetArrayLength(env, data);
    jbyte *bytes = (*env)->GetByteArrayElements(env, data, NULL);
    if (bytes == NULL) return -1;
    int r = gryt_session_send_video((GrytSession *)(intptr_t)session, (uint8_t)track, keyframe ? 1 : 0, (const uint8_t *)bytes, (size_t)n);
    (*env)->ReleaseByteArrayElements(env, data, bytes, JNI_ABORT);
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
