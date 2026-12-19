// A deterministic adapter fixture. This is not the production Rust transport or a device probe.
#include "screenbridge_mobile.h"
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>
static _Atomic uint64_t starts, stops, frames;
static _Atomic bool valid_keyframe;
uint64_t screenbridge_mobile_host_start(const char *p, uint16_t port, uint16_t w, uint16_t h,
                                       uint16_t fps, uint32_t bitrate, char **err) {
    if (!p || port != 47800 || w != 320 || h != 240 || fps != 30 || bitrate != 4000) return 0;
    atomic_fetch_add(&starts, 1);
    return 1;
}
void screenbridge_mobile_host_stop(uint64_t handle) { if (handle == 1) atomic_fetch_add(&stops, 1); }
uint64_t screenbridge_mobile_host_now_us(void) {
    struct timespec now; clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000000 + now.tv_nsec / 1000;
}
bool screenbridge_mobile_host_has_viewer(uint64_t handle) { return handle == 1; }
bool screenbridge_mobile_host_take_keyframe_request(uint64_t handle) { return false; }
bool screenbridge_mobile_host_push_frame(uint64_t handle, const uint8_t *data, size_t len, bool key, uint64_t capture_us) {
    if (handle != 1 || !data || len < 5 || capture_us != 0) return false;
    bool sps = false, pps = false, idr = false;
    for (size_t i = 0; i + 4 < len; ++i) {
        if (data[i] == 0 && data[i+1] == 0 && data[i+2] == 0 && data[i+3] == 1) {
            unsigned nal = data[i+4] & 31; sps |= nal == 7; pps |= nal == 8; idr |= nal == 5;
        }
    }
    if (key && sps && pps && idr) atomic_store(&valid_keyframe, true);
    atomic_fetch_add(&frames, 1);
    return true;
}
void screenbridge_free_string(char *s) { free(s); }
uint64_t screenbridge_test_host_starts(void) { return atomic_load(&starts); }
uint64_t screenbridge_test_host_stops(void) { return atomic_load(&stops); }
uint64_t screenbridge_test_host_frames(void) { return atomic_load(&frames); }
bool screenbridge_test_host_valid_keyframe(void) { return atomic_load(&valid_keyframe); }
