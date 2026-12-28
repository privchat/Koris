// Linux-only fault fixture for disposable peer-soak processes. Every sync
// still reaches the kernel. Never preload this library into production.
#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static void delay_sync(void) {
    const char *setting = getenv("KORIS_TEST_SYNC_MS");
    const char *gate = getenv("KORIS_TEST_SYNC_GATE");
    if (!setting || !gate || access(gate, F_OK) != 0) return;
    char *end;
    long ms = strtol(setting, &end, 10);
    if (*end || ms <= 0 || ms > 1000) return;
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0 || now.tv_sec % 15 >= 6) return;
    struct timespec remaining = {ms / 1000, (ms % 1000) * 1000000};
    while (nanosleep(&remaining, &remaining) < 0 && errno == EINTR) {}
}

int fdatasync(int fd) {
    delay_sync();
    return (int)syscall(SYS_fdatasync, fd);
}

int fsync(int fd) {
    delay_sync();
    return (int)syscall(SYS_fsync, fd);
}
