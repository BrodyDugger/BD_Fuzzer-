# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# C fixture targets for the coverage and forkserver tests, built like
# targets/toy/toy-cov: ASan, coverage, and the dumbfuzz runtime. The DRIVEN
# ones have no main of their own: they use the shared one, driver.c.
CC = clang
CFLAGS = -O0 -g -fsanitize=address -fno-omit-frame-pointer
COV = -fsanitize-coverage=trace-pc-guard,pc-table
RUNTIME = ../../../../targets/runtime/cov_runtime.c
DRIVER = ../../../../targets/runtime/driver.c

FIXTURES = branches bugs overflow_on_x hang boom_file never hog starved
DRIVEN = one_past_end exact_read

all: $(FIXTURES) $(DRIVEN)

# The runtime is compiled without $(COV): its own callback must not be
# instrumented, or it would call itself.
cov_runtime.o: $(RUNTIME)
	$(CC) -O1 -g -c -o $@ $<

driver.o: $(DRIVER)
	$(CC) $(CFLAGS) -c -o $@ $<

$(DRIVEN): %: %.c driver.o cov_runtime.o
	$(CC) $(CFLAGS) $(COV) -o $@ $< driver.o cov_runtime.o

%: %.c cov_runtime.o
	$(CC) $(CFLAGS) $(COV) -o $@ $< cov_runtime.o

.PHONY: all clean
clean:
	rm -f $(FIXTURES) $(DRIVEN) driver.o cov_runtime.o

