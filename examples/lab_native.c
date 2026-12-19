/* Bundled C FFI source for Laghu Lab (0.11.0, spec §10.1).
   Declared in lab.laghu as:
     extern "C" fun labCrc32(text: String) -> Int source "lab_native.c"
     extern "C" fun labReverse(text: String) -> String source "lab_native.c"
   Plain values only across the boundary. String results live in a
   thread-local buffer; Laghu copies them into owned storage
   immediately at the call site, so ownership never crosses. */
#include <stddef.h>
#include <string.h>

long long labCrc32(const char* text) {
    /* IEEE CRC-32. Known vector: "123456789" -> 0xCBF43926. */
    unsigned int crc = 0xFFFFFFFFu;
    if (!text) return -1;
    for (const unsigned char* p = (const unsigned char*)text; *p; p++) {
        crc ^= *p;
        for (int i = 0; i < 8; i++)
            crc = (crc >> 1) ^ (0xEDB88320u & (unsigned int)-(int)(crc & 1u));
    }
    return (long long)(crc ^ 0xFFFFFFFFu);
}

const char* labReverse(const char* text) {
    static _Thread_local char buf[512];
    if (!text) return "";
    size_t n = strlen(text);
    if (n >= sizeof(buf)) n = sizeof(buf) - 1;
    for (size_t i = 0; i < n; i++) buf[i] = text[n - 1 - i];
    buf[n] = 0;
    return buf;
}
