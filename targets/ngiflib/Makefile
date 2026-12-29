# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
#   ngiflib-cov  ASan + coverage + the dumbfuzz runtime and shared main.
# Only ngiflib.c gets $(COV), so the edge counts describe ngiflib alone.
#
# ngiflib has no license ("all rights reserved"), so its code is never
# committed. This downloads it from GitHub at a fixed commit and checks the
# SHA-256 of the two files it uses. On a mismatch the build stops; see the
# message in the vendor rule. `make distclean` removes the download too.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../runtime
OBJECTS = ngiflib.o harness.o driver.o cov_runtime.o

# The target version: commit 3bb9980, the parent of the deinterlacing fix.
COMMIT = 3bb9980edf43087335058e2a3a66a25eed185859
URL = https://github.com/miniupnp/ngiflib/archive/$(COMMIT).tar.gz
# SHA-256 of the two files as that commit has them. Overridable, so the
# failure path can be tested: `make NGIFLIB_C_SHA256=0000`.
NGIFLIB_C_SHA256 = d6f02ad428754341f2ac263efbd5369b98f9bcd51ff956e6cba18d6496c9e854
NGIFLIB_H_SHA256 = 0d205bd180abb89ebbeac8d0aff7d5c70e6268a17482679048ecfd685e6789c5

all: ngiflib-cov

# One download gives both files. The .h rule just waits for the .c rule.
vendor/ngiflib.h: vendor/ngiflib.c
	@test -f $@

vendor/ngiflib.c:
	@echo "ngiflib: downloading $(COMMIT)"
	@tmp=$$(mktemp -d) || exit 1; \
	trap 'rm -rf "$$tmp"' EXIT; \
	if ! curl -fsSL --retry 5 --retry-delay 2 --retry-connrefused \
	        --connect-timeout 20 --max-time 180 "$(URL)" -o "$$tmp/src.tar.gz"; then \
		echo "ngiflib: download failed from $(URL); check your network and the commit in the Makefile" >&2; \
		exit 1; \
	fi; \
	tar xzf "$$tmp/src.tar.gz" -C "$$tmp" --strip-components=1 \
		"ngiflib-$(COMMIT)/ngiflib.c" "ngiflib-$(COMMIT)/ngiflib.h" || { \
		echo "ngiflib: could not unpack ngiflib.c and ngiflib.h from the archive" >&2; \
		exit 1; \
	}; \
	echo "$(NGIFLIB_C_SHA256)  $$tmp/ngiflib.c" | sha256sum -c - >/dev/null 2>&1 && \
	echo "$(NGIFLIB_H_SHA256)  $$tmp/ngiflib.h" | sha256sum -c - >/dev/null 2>&1 || { \
		echo "ngiflib: checksum mismatch; the download does not match the commit in the Makefile." >&2; \
		echo "ngiflib: delete targets/ngiflib/vendor and run make again, or fix COMMIT/the hashes." >&2; \
		exit 1; \
	}; \
	mkdir -p vendor && mv "$$tmp/ngiflib.c" "$$tmp/ngiflib.h" vendor/
	@echo "ngiflib: vendor/ ready"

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

ngiflib-cov: $(OBJECTS)
	$(CC) $(CFLAGS) $(COV) -o $@ $(OBJECTS)

.PHONY: all clean distclean
clean:
	rm -f ngiflib-cov $(OBJECTS)

# Also removes the download, so the next build fetches and re-checks it.
distclean: clean
	rm -rf vendor
