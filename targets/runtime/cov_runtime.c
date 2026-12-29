// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Runtime for dumbfuzz --guided, linked into targets built with
// -fsanitize-coverage=trace-pc-guard,pc-table. Two jobs:
//   1. Coverage: supply the callbacks clang's coverage points call, and
//      record each guard that runs in a map shared with the fuzzer.
//   2. Forkserver: start once, then fork a fresh child for each input, so
//      ASan's startup is paid once instead of on every run.
// Run by hand (no fuzzer), it does neither and the target behaves normally.
//
// Protocol (must match fuzzer/src/shm.rs and fuzzer/src/forkserver.rs):
//   DUMBFUZZ_SHM_ID  System V shared memory id of a MAP_SIZE-byte map.
//                    Byte g is set to 1 when guard g runs (guards are 1..N).
//                    Unset: a private buffer.
//   DUMBFUZZ_GUARDS  Path. At startup, one line per guard: "<g> 0x<offset>",
//                    offset = the guard's PC minus the module load address.
//   fd 198           control, fuzzer -> server: "go" (0) before each run.
//   fd 199           status, server -> fuzzer: "hello" (0) once; then per
//                    run the child's pid, then its raw wait status.
//                    Every message is a 4-byte little-endian int32.
//
// Compile this file WITHOUT coverage flags, or its own callback would call
// itself.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/shm.h>
#include <sys/wait.h>
#include <unistd.h>

#define MAP_SIZE 65536
#define CONTROL_FD 198
#define STATUS_FD 199

// ------------------------------------------------------------------ coverage

static uint8_t private_map[MAP_SIZE];
static uint8_t *map = private_map;
static uint32_t guard_count;

void __sanitizer_cov_trace_pc_guard_init(uint32_t *start, uint32_t *stop) {
    if (start == stop || *start != 0)
        return; // no guards, or already numbered
    for (uint32_t *guard = start; guard < stop; guard++)
        *guard = ++guard_count;
    if (guard_count >= MAP_SIZE) {
        fprintf(stderr, "cov_runtime: %u guards do not fit a %d-byte map\n", guard_count, MAP_SIZE);
        abort();
    }

    const char *id = getenv("DUMBFUZZ_SHM_ID");
    if (id != NULL) {
        void *shared = shmat(atoi(id), NULL, 0);
        if (shared == (void *)-1) {
            perror("cov_runtime: shmat");
            abort();
        }
        map = shared;
    }
}

void __sanitizer_cov_trace_pc_guard(uint32_t *guard) {
    map[*guard] = 1;
}

// pc-table: pairs of (PC, flags), one pair per guard, in guard order.
void __sanitizer_cov_pcs_init(const uintptr_t *pcs_beg, const uintptr_t *pcs_end) {
    const char *path = getenv("DUMBFUZZ_GUARDS");
    if (path == NULL || pcs_beg == pcs_end)
        return;
    Dl_info info;
    if (dladdr((void *)pcs_beg[0], &info) == 0) {
        fprintf(stderr, "cov_runtime: dladdr failed\n");
        abort();
    }
    FILE *out = fopen(path, "w");
    if (out == NULL) {
        perror("cov_runtime: DUMBFUZZ_GUARDS");
        abort();
    }
    uint32_t guard = 1;
    for (const uintptr_t *entry = pcs_beg; entry < pcs_end; entry += 2)
        fprintf(out, "%u 0x%lx\n", guard++, (unsigned long)(entry[0] - (uintptr_t)info.dli_fbase));
    fclose(out);
}

// ---------------------------------------------------------------- forkserver

static void send_int(int32_t value) {
    if (write(STATUS_FD, &value, sizeof value) != sizeof value)
        _exit(1); // the fuzzer is gone
}

// A constructor runs after ASan and the coverage guards are set up, so every
// child starts with that work already done.
__attribute__((constructor)) static void forkserver(void) {
    if (fcntl(CONTROL_FD, F_GETFD) == -1)
        return; // not started by the fuzzer

    send_int(0); // hello
    for (;;) {
        int32_t go;
        if (read(CONTROL_FD, &go, sizeof go) != sizeof go)
            _exit(0); // the fuzzer closed the pipe: we are done

        pid_t child = fork();
        if (child < 0)
            _exit(1);
        if (child == 0) {
            // The child runs main as a normal program would.
            close(CONTROL_FD);
            close(STATUS_FD);
            return;
        }
        send_int(child);
        int status;
        if (waitpid(child, &status, 0) < 0)
            _exit(1);
        send_int(status);
    }
}
