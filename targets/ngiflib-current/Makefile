# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
#   ngiflib-current-cov  ASan + coverage + the dumbfuzz runtime and shared main.
# Only ngiflib.c gets $(COV), so the edge counts describe ngiflib alone.
#
# This is the CURRENT ngiflib, for a robustness/coverage baseline (no planted
# bug). The old, known-bug target is ../ngiflib. ngiflib has no license
# ("all rights reserved"), so its code is never committed: this downloads it
# from GitHub at a fixed commit and checks the SHA-256 of the two files it
# uses. On a mismatch the build stops; see the message in the vendor rule.
# `make distclean` removes the download too.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../runtime
OBJECTS = ngiflib.o harness.o driver.o cov_runtime.o

# The target version: current master as of 2025-03-16.
COMMIT = cfbedecfeca66e22b62c37b85fcad5aa825625d7
URL = https://github.com/miniupnp/ngiflib/archive/$(COMMIT).tar.gz
# SHA-256 of the two files as that commit has them. Overridable, so the
# failure path can be tested: `make NGIFLIB_C_SHA256=0000`.
NGIFLIB_C_SHA256 = de2df465173a8acf6f376d6b264c0e1d74903901d683368c8cd2a7f2bf499b33
NGIFLIB_H_SHA256 = 3f585dc029479541ff1ac1dde749c4f346170ea06b9d99731a81e7086e7f05cd

all: ngiflib-current-cov

# One download gives both files. The .h rule just waits for the .c rule.
vendor/ngiflib.h: vendor/ngiflib.c
	@test -f $@

vendor/ngiflib.c:
	@echo "ngiflib-current: downloading $(COMMIT)"
	@tmp=$$(mktemp -d) || exit 1; \
	trap 'rm -rf "$$tmp"' EXIT; \
	if ! curl -fsSL --retry 5 --retry-delay 2 --retry-connrefused \
	        --connect-timeout 20 --max-time 180 "$(URL)" -o "$$tmp/src.tar.gz"; then \
		echo "ngiflib-current: download failed from $(URL); check your network and the commit in the Makefile" >&2; \
		exit 1; \
	fi; \
	tar xzf "$$tmp/src.tar.gz" -C "$$tmp" --strip-components=1 \
		"ngiflib-$(COMMIT)/ngiflib.c" "ngiflib-$(COMMIT)/ngiflib.h" || { \
		echo "ngiflib-current: could not unpack ngiflib.c and ngiflib.h from the archive" >&2; \
		exit 1; \
	}; \
	echo "$(NGIFLIB_C_SHA256)  $$tmp/ngiflib.c" | sha256sum -c - >/dev/null 2>&1 && \
	echo "$(NGIFLIB_H_SHA256)  $$tmp/ngiflib.h" | sha256sum -c - >/dev/null 2>&1 || { \
		echo "ngiflib-current: checksum mismatch; the download does not match the commit in the Makefile." >&2; \
		echo "ngiflib-current: delete targets/ngiflib-current/vendor and run make again, or fix COMMIT/the hashes." >&2; \
		exit 1; \
	}; \
	mkdir -p vendor && mv "$$tmp/ngiflib.c" "$$tmp/ngiflib.h" vendor/
	@echo "ngiflib-current: vendor/ ready"

# -w: old code we do not change, so its warnings are only noise.
ngiflib.o: vendor/ngiflib.c vendor/ngiflib.h
	$(CC) $(CFLAGS) $(COV) -w -c -o $@ $<

harness.o: harness.c vendor/ngiflib.h
	$(CC) $(CFLAGS) -c -o $@ $<

driver.o: $(RUNTIME)/driver.c
	$(CC) $(CFLAGS) -c -o $@ $<

# Never with $(COV): its own callback would call itself.
cov_runtime.o: $(RUNTIME)/cov_runtime.c
	$(CC) -O1 -g -c -o $@ $<

ngiflib-current-cov: $(OBJECTS)
	$(CC) $(CFLAGS) $(COV) -o $@ $(OBJECTS)

# Benchmark builds (scripts/benchmark): the SAME harness and vendored source
# under three engines, plus a neutral coverage-measure binary (libFuzzer main
# reused only as a replay driver; coverage mapping filtered to ngiflib.c in the
# report). Not built by `all`; scripts/benchmark builds them on demand.
BENCH_SRC = harness.c vendor/ngiflib.c
BENCH_DEPS = harness.c vendor/ngiflib.c vendor/ngiflib.h

ngiflib-current-libfuzzer: $(BENCH_DEPS)
	clang -O1 -g -fsanitize=fuzzer,address -I. $(BENCH_SRC) -o $@

ngiflib-current-afl: $(BENCH_DEPS)
	AFL_USE_ASAN=1 afl-clang-fast -O1 -g -fsanitize=fuzzer -I. $(BENCH_SRC) -o $@

ngiflib-current-cov-measure: $(BENCH_DEPS)
	clang -O0 -g -fsanitize=fuzzer -fprofile-instr-generate -fcoverage-mapping -I. $(BENCH_SRC) -o $@

.PHONY: all clean distclean
clean:
	rm -f ngiflib-current-cov ngiflib-current-libfuzzer ngiflib-current-afl ngiflib-current-cov-measure $(OBJECTS)

# Also removes the download, so the next build fetches and re-checks it.
distclean: clean
	rm -rf vendor
