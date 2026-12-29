// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Feeds one input to cJSON. The first byte picks what to call: even parses
// the rest and uses the result, odd minifies it. By hand: 0[1,2] or 1[1,2].
// The shared main is ../runtime/driver.c.
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "vendor/cJSON.h"

// Print the tree every way there is.
static void print(cJSON *json) {
    // A 1-byte buffer, so that it has to grow.
    char *printed[] = {
        cJSON_Print(json),
        cJSON_PrintUnformatted(json),
        cJSON_PrintBuffered(json, 1, 1),
        cJSON_PrintBuffered(json, 1, 0),
    };
    for (size_t i = 0; i < sizeof printed / sizeof printed[0]; i++)
        free(printed[i]);
}

// Look up every item by its index and, in an object, by its key.
static void look_up(cJSON *json) {
    int size = cJSON_GetArraySize(json);
    for (int i = 0; i < size; i++) {
        cJSON *item = cJSON_GetArrayItem(json, i);
        // The items of an array have no key.
        if (json->type == cJSON_Object) {
            cJSON_GetObjectItem(json, item->string);
            cJSON_HasObjectItem(json, item->string);
        }
    }
}

// Parse the text and, if that works, use the tree without changing it.
static void parse(const char *text) {
    cJSON *json = cJSON_Parse(text);
    if (json == NULL)
        return;
    print(json);
    cJSON_Delete(cJSON_Duplicate(json, 1));
    if (json->type == cJSON_Array || json->type == cJSON_Object)
        look_up(json);
    cJSON_Delete(json);
}

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    if (size == 0)
        return 0;

    // cJSON takes a C string. Exactly the text and its NUL (size - 1 + 1
    // bytes), so ASan sees a read even one byte past the end.
    char *text = malloc(size);
    if (text == NULL)
        return 0;
    memcpy(text, data + 1, size - 1);
    text[size - 1] = '\0';

    if (data[0] & 1)
        cJSON_Minify(text);
    else
        parse(text);
    free(text);
    return 0;
}
