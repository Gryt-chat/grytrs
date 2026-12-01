/* android/core's gryt_jni.c has the real one, through TlsPipe.kt. Linked without it, wss fails and the engine stays on UDP or ws://. */
__attribute__((weak)) int gv_android_tls_fd(const char *host, const char *port, int timeout_ms) {
  (void)host, (void)port, (void)timeout_ms;
  return -1;
}
