# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
#   cjson-current-cov  ASan + coverage + the dumbfuzz runtime and shared main.
# Only cJSON.c gets $(COV), so the edge counts describe cJSON alone.
#
# cJSON is MIT-licensed, but for consistency with every other target its code
# is never committed here: this downloads it from GitHub at a fixed commit and
# checks the SHA-256 of the two files it uses. On a mismatch the build stops;
# see the message in the vendor rule. `make distclean` removes the download.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../runtime
OBJECTS = cJSON.o harness.o driver.o cov_runtime.o

# The target version: release v1.7.19 (2025-09-09), current cJSON.
COMMIT = c859b25da02955fef659d658b8f324b5cde87be3
URL = https://github.com/DaveGamble/cJSON/archive/$(COMMIT).tar.gz
# SHA-256 of the two files as that commit has them. Overridable, so the
# failure path can be tested: `make CJSON_C_SHA256=0000`.
CJSON_C_SHA256 = 298581a04a36c0165da4b0aade235c23088cb2faa58651d720ea2f3706ed0b0d
CJSON_H_SHA256 = 25b0145150d500498e4d209cec69c18c42cf818bffcc54690be3b895a2a16dee

all: cjson-current-cov

# One download gives both files. The .h rule just waits for the .c rule.
vendor/cJSON.h: vendor/cJSON.c
	@test -f $@

vendor/cJSON.c:
	@echo "cjson: downloading $(COMMIT)"
	@tmp=$$(mktemp -d) || exit 1; \
	trap 'rm -rf "$$tmp"' EXIT; \
	if ! curl -fsSL --retry 5 --retry-delay 2 --retry-connrefused \
	        --connect-timeout 20 --max-time 180 "$(URL)" -o "$$tmp/src.tar.gz"; then \
		echo "cjson: download failed from $(URL); check your network and the commit in the Makefile" >&2; \
		exit 1; \
	fi; \
	tar xzf "$$tmp/src.tar.gz" -C "$$tmp" --strip-components=1 \
		"cJSON-$(COMMIT)/cJSON.c" "cJSON-$(COMMIT)/cJSON.h" || { \
		echo "cjson: could not unpack cJSON.c and cJSON.h from the archive" >&2; \
		exit 1; \
	}; \
	echo "$(CJSON_C_SHA256)  $$tmp/cJSON.c" | sha256sum -c - >/dev/null 2>&1 && \
	echo "$(CJSON_H_SHA256)  $$tmp/cJSON.h" | sha256sum -c - >/dev/null 2>&1 || { \
		echo "cjson: checksum mismatch; the download does not match the commit in the Makefile." >&2; \
		echo "cjson: delete targets/cjson-current/vendor and run make again, or fix COMMIT/the hashes." >&2; \
		exit 1; \
	}; \
	mkdir -p vendor && mv "$$tmp/cJSON.c" "$$tmp/cJSON.h" vendor/
	@echo "cjson: vendor/ ready"

# -w: old code we do not change, so its warnings are only noise.
cJSON.o: vendor/cJSON.c vendor/cJSON.h
	$(CC) $(CFLAGS) $(COV) -w -c -o $@ $<

harness.o: harness.c vendor/cJSON.h
	$(CC) $(CFLAGS) -c -o $@ $<

driver.o: $(RUNTIME)/driver.c
	$(CC) $(CFLAGS) -c -o $@ $<

# Never with $(COV): its own callback would call itself.
cov_runtime.o: $(RUNTIME)/cov_runtime.c
	$(CC) -O1 -g -c -o $@ $<

cjson-current-cov: $(OBJECTS)
	$(CC) $(CFLAGS) $(COV) -o $@ $(OBJECTS) -lm

# Benchmark builds (scripts/benchmark): the SAME harness and vendored source
# under three engines, plus a neutral coverage-measure binary (libFuzzer main
# reused only as a replay driver; coverage mapping filtered to cJSON.c in the
# report). Not built by `all`; scripts/benchmark builds them on demand.
BENCH_SRC = harness.c vendor/cJSON.c
BENCH_DEPS = harness.c vendor/cJSON.c vendor/cJSON.h

cjson-current-libfuzzer: $(BENCH_DEPS)
	clang -O1 -g -fsanitize=fuzzer,address -I. $(BENCH_SRC) -lm -o $@

cjson-current-afl: $(BENCH_DEPS)
	AFL_USE_ASAN=1 afl-clang-fast -O1 -g -fsanitize=fuzzer -I. $(BENCH_SRC) -lm -o $@

cjson-current-cov-measure: $(BENCH_DEPS)
	clang -O0 -g -fsanitize=fuzzer -fprofile-instr-generate -fcoverage-mapping -I. $(BENCH_SRC) -lm -o $@

.PHONY: all clean distclean
clean:
	rm -f cjson-current-cov cjson-current-libfuzzer cjson-current-afl cjson-current-cov-measure $(OBJECTS)

# Also removes the download, so the next build fetches and re-checks it.
distclean: clean
	rm -rf vendor
