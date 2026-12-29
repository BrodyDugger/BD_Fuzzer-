# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# -O0 so the compiler cannot optimise the planted bugs away.
#   toy      ASan only. Used by dumb mode.
#   toy-cov  ASan + coverage + the dumbfuzz runtime. Used by --guided.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../runtime/cov_runtime.c

all: toy toy-cov

toy: toy.c
	$(CC) $(CFLAGS) -o $@ $<

# The runtime is compiled without $(COV): its own callback must not be
# instrumented, or it would call itself.
cov_runtime.o: $(RUNTIME)
	$(CC) -O1 -g -c -o $@ $<

toy-cov: toy.c cov_runtime.o
	$(CC) $(CFLAGS) $(COV) -o $@ toy.c cov_runtime.o

.PHONY: all clean
clean:
	rm -f toy toy-cov cov_runtime.o

