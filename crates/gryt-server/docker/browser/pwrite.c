// musl's pwrite uses pwritev2, which Chromium's GPU sandbox kills. This is the call the sandbox allows, and glibc's.
#include <sys/syscall.h>
#include <unistd.h>

ssize_t pwrite(int fd, const void *from, size_t size, off_t at) {
    return syscall(SYS_pwrite64, fd, from, size, at);
}
