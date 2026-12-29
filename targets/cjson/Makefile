# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
#   cjson-cov  ASan + coverage + the dumbfuzz runtime and shared main.
# Only cJSON.c gets $(COV), so the edge counts describe cJSON alone.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../runtime
OBJECTS = cJSON.o harness.o driver.o cov_runtime.o

all: cjson-cov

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

cjson-cov: $(OBJECTS)
	$(CC) $(CFLAGS) $(COV) -o $@ $(OBJECTS) -lm

.PHONY: all clean
clean:
	rm -f cjson-cov $(OBJECTS)
