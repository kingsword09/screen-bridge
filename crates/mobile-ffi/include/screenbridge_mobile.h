// C functions exported by crates/mobile-ffi (ScreenBridgeMobileFFI.xcframework on iOS and
// libscreenbridge_mobile.so on Android). Viewer symbols match host/Sources/CScreenBridge/include/screenbridge.h
// so ScreenBridgeAppleCore can share the same Swift bindings across macOS and iOS.
// Strings are UTF-8; strings returned by these functions are freed with screenbridge_free_string.
#ifndef SCREENBRIDGE_MOBILE_H
#define SCREENBRIDGE_MOBILE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ScreenBridgeNet ScreenBridgeNet;
typedef uint64_t ScreenBridgeMobileHost;

enum {
    SCREENBRIDGE_EV_CURSOR_SHAPE = 1,    // a=id b=hot_x c=hot_y d=w e=h, data = straight-alpha BGRA
    SCREENBRIDGE_EV_CURSOR_SET = 2,      // a=id
    SCREENBRIDGE_EV_CLIPBOARD = 3,       // data = UTF-8 text
    SCREENBRIDGE_EV_PRIVACY = 4,         // a=state (0=off, 1=on, 2=unsupported, 3=displays off, 4=off at the host),
                                  // data = UTF-8 text for the user (toast; may be empty)
    SCREENBRIDGE_EV_STREAM_SIZE = 5,     // a=w b=h c=first frame id; sent right before that frame
    SCREENBRIDGE_EV_CLOSED = 6,          // a=flags (bit0: retry_recommended, bit1: by_host_bye),
                                  // data = reason (UTF-8); once, never after screenbridge_net_close
    SCREENBRIDGE_EV_CLIPBOARD_FILES = 7, // a=clip id, data = JSON {id, label, files, total, tops: [[name, is_dir]]}
    SCREENBRIDGE_EV_NOTICE = 8,          // data = UTF-8 text for the user (toast)
    SCREENBRIDGE_EV_TRANSFER = 9,        // data = UTF-8 JSON array [{dir, title, detail, fraction, cancelling}]
    SCREENBRIDGE_EV_CHROMA = 10,         // a=mode (0=4:2:0, 1=4:4:4)
};

typedef void (*screenbridge_frame_cb)(void *ctx, const uint8_t *data, size_t len, uint32_t id, bool key);
typedef void (*screenbridge_event_cb)(void *ctx, uint32_t kind, uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                               uint32_t e, const uint8_t *data, size_t len);
typedef void (*screenbridge_release_cb)(void *ctx);

void screenbridge_free_string(char *s);
void screenbridge_free_bytes(uint8_t *p, size_t len);

// ---- Mobile initialization, discovery, config & metadata ----

/// Initializes mobile directory overrides (config/data dir, downloads dir) and cleans old staged files.
/// Call once at app startup before config or file operations. Null/empty strings leave defaults.
void screenbridge_mobile_init(const char *data_dir, const char *download_dir);

/// Starts the experimental mobile view-only v3 host. Returns 0 on failure and writes an error
/// to `*err`; stop with screenbridge_mobile_host_stop. The caller must have obtained system
/// screen-sharing consent before starting this listener. `width`/`height` describe the encoded stream.
uint64_t screenbridge_mobile_host_start(const char *password, uint16_t port, uint16_t width,
                                       uint16_t height, uint16_t fps, uint32_t bitrate_kbps, char **err);
void screenbridge_mobile_host_stop(uint64_t handle);
/// Pushes one Annex-B H.264 access unit. capture_us=0 explicitly means timing is unavailable.
bool screenbridge_mobile_host_push_frame(uint64_t handle, const uint8_t *data, size_t len,
                                         bool keyframe, uint64_t capture_us);
bool screenbridge_mobile_host_take_keyframe_request(uint64_t handle);
uint64_t screenbridge_mobile_host_now_us(void);
bool screenbridge_mobile_host_has_viewer(uint64_t handle);

/// Discovers LAN hosts via UDP broadcast (control port + 2) and optional unicast probes to `saved_json`.
/// `port`: control port (0 defaults to 47800).
/// `saved_json`: optional JSON array [{"addr": "...", "port": 47800}, ...] (nullable).
/// `timeout_ms`: wait duration in milliseconds (0 defaults to 800 ms).
/// Returns JSON array [{addr, port, version, name, os, via, mac_via, displays: [{id, width, height, main, name}]}].
/// Free with screenbridge_free_string.
char *screenbridge_mobile_discover(uint16_t port, const char *saved_json, uint32_t timeout_ms);

/// Loads config.json as UTF-8 JSON (same schema as desktop screenbridge_core::config::Config).
/// Free with screenbridge_free_string.
char *screenbridge_mobile_config_load(void);

/// Saves config.json from UTF-8 JSON (partial fields fall back to defaults via serde(default)).
bool screenbridge_mobile_config_save(const char *json);

/// Returns key combos for `host_os` (0=Mac, 1=Windows) as JSON array:
/// [{index, label, keys, scancodes: [u16...]}]. Free with screenbridge_free_string.
char *screenbridge_mobile_combos(uint8_t host_os);

/// Returns stream/settings options metadata exported from screenbridge-core as JSON:
/// {resolutions: [{id, label, width, height}], fps_choices: [u16...], qualities: [{id, label}],
///  codecs: [{id, label}], appearances: [{id, label}]}. Free with screenbridge_free_string.
char *screenbridge_mobile_stream_options(void);

/// 检查更新：`releases_json` 是 https://api.github.com/repos/kingsword09/screen-bridge/releases 的内容（自己取），
/// `channel` "android" / "ios"，`current` 是 app 的版本（"0.1.0" 或 "0.1.0-nightly (abc1234)"）。
/// {"update": {version, nightly, url, date, notes: [String]} | null}，或 {"error": "..."}。
/// Free with screenbridge_free_string.
char *screenbridge_mobile_update_check(const char *releases_json, const char *channel, const char *current);

/// Builds connection params JSON for screenbridge_net_connect from Settings JSON + target metadata.
/// Free with screenbridge_free_string.
char *screenbridge_mobile_build_params(const char *settings_json, const char *password, uint32_t display_id,
                                uint32_t native_w, uint32_t native_h, bool hevc_available);

// ---- Viewer network session (compatible with screenbridge.h) ----

/// Blocking connect. `params`: JSON {host, port, password, width, height, fps, kbps, hevc, audio,
/// clipboard, chroma_444, display_id, cursor_in_video, swap_ctrl_cmd, viewport_w, viewport_h,
/// screen_w, screen_h, screen_scale, network_path, signal_url, invite_code} (screen_*: this
/// device's screen in pixels and its scale in percent; signal_url/invite_code enable the
/// configured self-hosted ICE/TURN path and keep the v3 session protocol unchanged).
/// NULL on failure, reason in *err (free with screenbridge_free_string).
ScreenBridgeNet *screenbridge_net_connect(const char *params, char **err);

/// HelloAck as JSON: {token, udp_port, width, height, fps, kbps, hevc, chroma_444, audio, clipboard,
/// file_clip, file_clip_bidir, file_browse, cursor_in_video, telemetry, display_id,
/// displays: [{id, width, height, main, name}], host_name, host_os, peer_ip, tcp_fd}.
char *screenbridge_net_info(const ScreenBridgeNet *h);

/// Starts video; callbacks come from two threads until `release(ctx)`, which is called once.
/// `on_frame` runs on the receive thread: copy the frame, queue it and return.
void screenbridge_net_start(const ScreenBridgeNet *h, void *ctx, screenbridge_frame_cb on_frame, screenbridge_event_cb on_event,
                     screenbridge_release_cb release);

/// Ends the session (no SCREENBRIDGE_EV_CLOSED follows). The handle stays valid until screenbridge_net_free.
void screenbridge_net_close(const ScreenBridgeNet *h);
void screenbridge_net_free(ScreenBridgeNet *h);

void screenbridge_net_key(const ScreenBridgeNet *h, uint16_t scancode, bool down);
bool screenbridge_net_is_paste(const ScreenBridgeNet *h, uint16_t scancode);
void screenbridge_net_mouse_move(const ScreenBridgeNet *h, uint16_t x, uint16_t y);
void screenbridge_net_mouse_relative(const ScreenBridgeNet *h, int32_t dx, int32_t dy);
void screenbridge_net_mouse_button(const ScreenBridgeNet *h, uint8_t button, bool down, uint16_t x, uint16_t y, bool here);
void screenbridge_net_scroll(const ScreenBridgeNet *h, int16_t dx, int16_t dy);
// TP1 local recognizer. Action 0 begin, 1 move/add finger, 2 first lift, 3 cancel, 4 flush tap.
// xy contains len floats (x,y pairs in logical points). Options 1 natural, 2 drag, 4 page swipe.
// Result 0 none, 1 schedule flush after 280 ms, 2 haptic, 3 drag with centroid, 4 right-click.
uint8_t screenbridge_net_trackpad(const ScreenBridgeNet *h, uint8_t action, const float *xy,
                                 size_t len, float width, uint8_t flags);
void screenbridge_net_release_all(const ScreenBridgeNet *h);
void screenbridge_net_clipboard(const ScreenBridgeNet *h, const char *text);
void screenbridge_net_clipboard_files(const ScreenBridgeNet *h, const char *clip_json);
void screenbridge_net_withdraw_clipboard_files(const ScreenBridgeNet *h);
void screenbridge_net_viewport(const ScreenBridgeNet *h, uint32_t w, uint32_t hgt);
void screenbridge_net_visible(const ScreenBridgeNet *h, bool visible);
void screenbridge_net_privacy(const ScreenBridgeNet *h, bool on); // older apps: the black cover or off
/// mode 0 off, 1 black cover (隐私屏), 2 displays dark (熄屏); the answer is SCREENBRIDGE_EV_PRIVACY.
void screenbridge_net_privacy_mode(const ScreenBridgeNet *h, uint8_t mode);
/// Syncs the viewer's saved privacy-screen picture to the host (live-updates if already shown).
void screenbridge_net_sync_privacy_image(const ScreenBridgeNet *h);
/// Saves or clears (NULL/0) the viewer's privacy-screen picture; returns NULL on success or error
/// text (free with screenbridge_free_string).
char *screenbridge_set_privacy_image(const uint8_t *data, size_t len);
bool screenbridge_has_privacy_image(void);
void screenbridge_net_file_pull(const ScreenBridgeNet *h);
void screenbridge_net_request_keyframe(const ScreenBridgeNet *h, bool throttled);

void screenbridge_net_stats(const ScreenBridgeNet *h, uint64_t *frames, uint64_t *bytes, uint64_t *rtt_us);
bool screenbridge_net_audio_format(const ScreenBridgeNet *h, uint32_t *rate, uint16_t *channels);
size_t screenbridge_net_audio_pop(const ScreenBridgeNet *h, int16_t *out, size_t n, uint32_t prebuffer_ms);

// ---- Clipboard files & file transfer ----

char *screenbridge_clip_decode(const uint8_t *data, size_t len);
char *screenbridge_files_fetch(uint64_t viewer, uint32_t clip);
char *screenbridge_files_list_clip(uint64_t viewer, uint32_t clip);
bool screenbridge_files_cancel_send(uint64_t viewer);
bool screenbridge_files_cancel_recv(uint64_t viewer);
bool screenbridge_files_cancel_all(uint64_t viewer);
/// Returns JSON array [{dir: "send"|"recv", title, detail, fraction (float|null), cancelling}].
/// Free with screenbridge_free_string.
char *screenbridge_files_transfer_status(uint64_t viewer);

char *screenbridge_viewer_offer_files(uint64_t viewer, const char *paths_json);
void screenbridge_viewer_clear_files(uint64_t viewer);
bool screenbridge_viewer_file_connect(uint64_t viewer, const char *host, uint16_t port, uint32_t token, char **err);
void screenbridge_viewer_file_close(uint64_t viewer);
/// Binds `viewer` file transfer/notice events to `h`'s event callback (SCREENBRIDGE_EV_TRANSFER / SCREENBRIDGE_EV_NOTICE).
void screenbridge_viewer_bind_net(uint64_t viewer, const ScreenBridgeNet *h);

char *screenbridge_files_list_dir(uint64_t viewer, const char *path, bool hidden);
bool screenbridge_files_download(uint64_t viewer, const char *paths_json);
bool screenbridge_files_send(uint64_t viewer, const char *paths_json);

#ifdef __cplusplus
}
#endif

#endif
