// C functions the Rust app (client/, which links ScreenBridgeMac) exports for the Swift code.
// Implemented in crates/mobile-ffi (shared with the phone apps): the viewer's connection
// (screenbridge_core::net, shared with the Windows viewer), and in client/src/mac/mod.rs: the host's
// copied files. Strings are UTF-8; strings returned here are freed with screenbridge_free_string.
#ifndef SCREENBRIDGE_H
#define SCREENBRIDGE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct ScreenBridgeNet ScreenBridgeNet;
typedef struct ScreenBridgeSecureHostConn ScreenBridgeSecureHostConn;
typedef struct ScreenBridgeRdpDesktop ScreenBridgeRdpDesktop;

enum {
    SCREENBRIDGE_EV_CURSOR_SHAPE = 1,  // a=id b=hot_x c=hot_y d=w e=h, data = straight-alpha BGRA
    SCREENBRIDGE_EV_CURSOR_SET = 2,    // a=id
    SCREENBRIDGE_EV_CLIPBOARD = 3,     // data = UTF-8 text
    SCREENBRIDGE_EV_PRIVACY = 4,       // a=state (P.privacy*), data = UTF-8 text for the user (may be empty)
    SCREENBRIDGE_EV_STREAM_SIZE = 5,   // a=w b=h c=first frame id; sent right before that frame
    SCREENBRIDGE_EV_CLOSED = 6,        // a=flags (bit0: retry_recommended, bit1: by_host_bye),
                                // data = reason (UTF-8); once, never after screenbridge_net_close
    SCREENBRIDGE_EV_CLIPBOARD_FILES = 7, // a=clip id, data = JSON {id, label, files, total, tops: [[name, is_dir]]}
    SCREENBRIDGE_EV_NOTICE = 8,        // data = UTF-8 text for the user (shown as a toast)
    SCREENBRIDGE_EV_TRANSFER = 9,      // data = UTF-8 JSON array [{dir, title, detail, fraction, cancelling}]
    SCREENBRIDGE_EV_CHROMA = 10,       // a=mode (0=4:2:0, 1=4:4:4)
};

typedef void (*screenbridge_frame_cb)(void *ctx, const uint8_t *data, size_t len, uint32_t id, bool key);
typedef void (*screenbridge_event_cb)(void *ctx, uint32_t kind, uint32_t a, uint32_t b, uint32_t c, uint32_t d,
                               uint32_t e, const uint8_t *data, size_t len);
typedef void (*screenbridge_release_cb)(void *ctx);

void screenbridge_free_string(char *s);

/// Blocking connect. `params`: JSON {host, port, password, width, height, fps, kbps, hevc, audio,
/// clipboard, chroma_444, display_id, cursor_in_video, viewport_w, viewport_h, screen_w, screen_h,
/// screen_scale}. NULL on failure, reason in *err.
ScreenBridgeNet *screenbridge_net_connect(const char *params, char **err);
/// HelloAck as JSON (see screenbridge_net_info in crates/mobile-ffi/src/lib.rs).
char *screenbridge_net_info(const ScreenBridgeNet *h);
/// Starts video; callbacks come from two threads until `release(ctx)`, which is called once.
/// `on_frame` runs on the receive thread: copy the frame, queue it and return.
void screenbridge_net_start(const ScreenBridgeNet *h, void *ctx, screenbridge_frame_cb on_frame, screenbridge_event_cb on_event,
                     screenbridge_release_cb release);
/// Ends the session (no SCREENBRIDGE_EV_CLOSED follows). The handle stays valid until screenbridge_net_free.
void screenbridge_net_close(const ScreenBridgeNet *h);
void screenbridge_net_free(ScreenBridgeNet *h);

void screenbridge_net_key(const ScreenBridgeNet *h, uint16_t scancode, bool down);
/// Would this key down (a scancode as sent, after any Ctrl/Cmd swap) paste on the host, given the
/// keys held now? (Ctrl+V on Windows, Cmd+V on a Mac.)
bool screenbridge_net_is_paste(const ScreenBridgeNet *h, uint16_t scancode);
void screenbridge_net_mouse_move(const ScreenBridgeNet *h, uint16_t x, uint16_t y);
void screenbridge_net_mouse_relative(const ScreenBridgeNet *h, int32_t dx, int32_t dy);
void screenbridge_net_mouse_button(const ScreenBridgeNet *h, uint8_t button, bool down, uint16_t x, uint16_t y, bool here);
void screenbridge_net_scroll(const ScreenBridgeNet *h, int16_t dx, int16_t dy);
void screenbridge_net_release_all(const ScreenBridgeNet *h);
void screenbridge_net_clipboard(const ScreenBridgeNet *h, const char *text);
/// Announces copied files on the viewer's clipboard to the host (JSON {id, label, files, total,
/// tops: [[name, is_dir]]}; empty tops withdraws).
void screenbridge_net_clipboard_files(const ScreenBridgeNet *h, const char *clip_json);
/// Withdraws any files previously announced by the viewer to the host.
void screenbridge_net_withdraw_clipboard_files(const ScreenBridgeNet *h);
void screenbridge_net_viewport(const ScreenBridgeNet *h, uint32_t w, uint32_t hgt);
void screenbridge_net_visible(const ScreenBridgeNet *h, bool visible);
void screenbridge_net_privacy(const ScreenBridgeNet *h, bool on);
/// mode 0 off, 1 black cover (隐私屏), 2 displays dark (熄屏); the answer is SCREENBRIDGE_EV_PRIVACY
/// (a = state, data = what to tell the user).
void screenbridge_net_privacy_mode(const ScreenBridgeNet *h, uint8_t mode);
/// Syncs the viewer's saved privacy-screen picture to the host (live-updates if already shown).
void screenbridge_net_sync_privacy_image(const ScreenBridgeNet *h);
/// Saves or clears (NULL/0) the viewer's privacy-screen picture; returns NULL on success or error
/// text (free with screenbridge_free_string).
char *screenbridge_set_privacy_image(const uint8_t *data, size_t len);
bool screenbridge_has_privacy_image(void);
void screenbridge_net_file_pull(const ScreenBridgeNet *h);
void screenbridge_net_request_keyframe(const ScreenBridgeNet *h, bool throttled);

/// Decodes a T_CLIPBOARD format-1 payload (bytes after format byte 1) into clip JSON
/// {id, label, files, total, tops: [[name, is_dir]]}, or NULL if invalid. Free with screenbridge_free_string.
char *screenbridge_clip_decode(const uint8_t *data, size_t len);

/// Blocking, off the main thread: has the host send the files it copied (`clip`, from
/// SCREENBRIDGE_EV_CLIPBOARD_FILES) to a staged folder here, over viewer `viewer`'s file connection.
/// JSON {"paths": [...]} (the copied items, in order) or {"error": "..."}.
char *screenbridge_files_fetch(uint64_t viewer, uint32_t clip);
/// Blocking, off the main thread: lists the files in `clip` over viewer `viewer`'s file connection.
/// JSON {"entries": [{rel, dir, size, modified_ms}]} or {"error": "..."}.
char *screenbridge_files_list_clip(uint64_t viewer, uint32_t clip);
/// Cancels an incoming file batch on viewer `viewer`'s file connection.
bool screenbridge_files_cancel_recv(uint64_t viewer);

/// Viewer, off the main thread: registers local copied files on viewer `viewer`'s ClipShelf and
/// returns clip JSON {id, label, files, total, tops} (or NULL on empty/error). Free with screenbridge_free_string.
char *screenbridge_viewer_offer_files(uint64_t viewer, const char *paths_json);
/// Clears viewer `viewer`'s ClipShelf.
void screenbridge_viewer_clear_files(uint64_t viewer);
/// Opens (or replaces) viewer `viewer`'s file connection directly (for standalone sessions / selftest).
bool screenbridge_viewer_file_connect(uint64_t viewer, const char *host, uint16_t port, uint32_t token, char **err);
/// Associates file-transfer events and secure file links with the viewer's active ScreenBridge session.
void screenbridge_viewer_bind_net(uint64_t viewer, const ScreenBridgeNet *h);
/// Closes viewer `viewer`'s file connection and clears its ClipShelf.
void screenbridge_viewer_file_close(uint64_t viewer);

/// Blocking, off the main thread: what is in the host's folder `path` ("" the top level: places,
/// drives / volumes). JSON {"dir", "parent" (null at the top level), "entries": [{name, path,
/// kind ("file" / "folder" / "drive" / "place"), size, modified_ms}]} or {"error": "..."}.
char *screenbridge_files_list_dir(uint64_t viewer, const char *path, bool hidden);
/// Has the host send `paths_json` (a JSON array of paths from screenbridge_files_list_dir) into this
/// Mac's Downloads; false if the file connection is gone. Errors come later, as toasts.
bool screenbridge_files_download(uint64_t viewer, const char *paths_json);

/// Host, off the main thread: files were copied on this Mac (`paths_json`: JSON array of paths).
/// Keeps them for the viewer and returns the Clipboard message payload that announces them
/// (*len bytes; free with screenbridge_free_bytes).
uint8_t *screenbridge_host_offer_files(const char *paths_json, size_t *len);
void screenbridge_free_bytes(uint8_t *p, size_t len);

/// Host-side PAKE and protected transport helpers used by the Swift macOS server.
ScreenBridgeSecureHostConn *screenbridge_host_secure_begin(int32_t fd, const char *password, uint8_t *purpose, char **err);
bool screenbridge_host_secure_read(ScreenBridgeSecureHostConn *handle, uint8_t *kind, uint8_t **data, size_t *len);
bool screenbridge_host_secure_write(ScreenBridgeSecureHostConn *handle, uint8_t kind, const uint8_t *data, size_t len);
bool screenbridge_host_secure_read_legacy(ScreenBridgeSecureHostConn *handle, uint8_t *kind, uint8_t **data, size_t *len);
bool screenbridge_host_secure_udp_open(ScreenBridgeSecureHostConn *handle, const uint8_t *packet, size_t packet_len,
                                uint8_t **data, size_t *len);
bool screenbridge_host_secure_udp_seal(ScreenBridgeSecureHostConn *handle, const uint8_t *packet, size_t packet_len,
                                uint8_t **data, size_t *len);
void screenbridge_host_secure_free(ScreenBridgeSecureHostConn *handle);
void *screenbridge_host_secure_into_file_stream(ScreenBridgeSecureHostConn *handle);
/// Clears the host's ClipShelf.
void screenbridge_host_clear_files(void);
/// Host: accepts an incoming, PAKE-authenticated file connection (takes ownership of fd and secure handle).
bool screenbridge_host_file_accept_secure(int32_t fd, uint32_t token, ScreenBridgeSecureHostConn *secure);
/// Host: ends the file connection for `token` and clears the host's ClipShelf.
void screenbridge_host_session_end(uint32_t token);
/// Host, off the main thread: lists the files in viewer's `clip` over host's file connection.
/// JSON {"entries": [{rel, dir, size, modified_ms}]} or {"error": "..."}.
char *screenbridge_host_files_list(uint32_t token, uint32_t clip);
/// Host, off the main thread: fetches viewer's `clip` into a staged folder over host's file connection.
/// JSON {"paths": [...]} or {"error": "..."}.
char *screenbridge_host_files_fetch(uint32_t token, uint32_t clip);
/// Host: cancels an incoming file batch on host's file connection.
bool screenbridge_host_files_cancel_recv(uint32_t token);
/// Host: sends a notice text to the viewer over the file connection.
void screenbridge_host_notice(uint32_t token, const char *text);

/// macOS RDP desktop bridge. Start only after RDP NLA has authenticated.
/// Permissions bitmask: bit 0 Screen Recording, bit 1 Accessibility, bit 2 Post Events.
uint32_t ls_rdp_desktop_permissions(void);
void ls_rdp_desktop_request_permissions(void);
bool ls_rdp_desktop_size(uint32_t *width, uint32_t *height);
ScreenBridgeRdpDesktop *ls_rdp_desktop_create(void);
bool ls_rdp_desktop_healthy(const ScreenBridgeRdpDesktop *desktop);
ScreenBridgeRdpDesktop *ls_rdp_desktop_start(ScreenBridgeRdpDesktop *desktop, uint32_t *width, uint32_t *height, char **err);
/// Copies a newer packed BGRA frame into caller-owned memory. `length` is always set to required bytes.
bool ls_rdp_desktop_copy_frame(const ScreenBridgeRdpDesktop *desktop, uint64_t after_sequence,
                               uint64_t *sequence, uint32_t *width, uint32_t *height,
                               uint32_t *stride, uint8_t *bytes, size_t capacity, size_t *length);
void ls_rdp_desktop_key(const ScreenBridgeRdpDesktop *desktop, uint8_t code, bool extended, bool extended1, bool down);
void ls_rdp_desktop_unicode(const ScreenBridgeRdpDesktop *desktop, uint16_t unit, bool down);
void ls_rdp_desktop_mouse_move(const ScreenBridgeRdpDesktop *desktop, uint16_t x, uint16_t y);
void ls_rdp_desktop_mouse_button(const ScreenBridgeRdpDesktop *desktop, uint8_t button, bool down, uint16_t x, uint16_t y);
void ls_rdp_desktop_mouse_button_relative(const ScreenBridgeRdpDesktop *desktop, uint8_t button, bool down, int32_t dx, int32_t dy);
void ls_rdp_desktop_mouse_relative(const ScreenBridgeRdpDesktop *desktop, int32_t dx, int32_t dy);
void ls_rdp_desktop_scroll(const ScreenBridgeRdpDesktop *desktop, int16_t dx, int16_t dy);
void ls_rdp_desktop_release_all(const ScreenBridgeRdpDesktop *desktop);
void ls_rdp_desktop_stop(ScreenBridgeRdpDesktop *desktop);
void ls_rdp_desktop_destroy(ScreenBridgeRdpDesktop *desktop);

void screenbridge_net_stats(const ScreenBridgeNet *h, uint64_t *frames, uint64_t *bytes, uint64_t *rtt_us);
bool screenbridge_net_audio_format(const ScreenBridgeNet *h, uint32_t *rate, uint16_t *channels);
/// Audio render thread: fills `n` interleaved samples, returns how many were real.
size_t screenbridge_net_audio_pop(const ScreenBridgeNet *h, int16_t *out, size_t n, uint32_t prebuffer_ms);

/// Candidate native raw-frame window, implemented by ScreenBridgeMac, independent of v3.
/// Open JSON has exactly {protocol: "windows_rdp"|"apple_screen_sharing", title, width, height};
/// no endpoint or credentials. Returns 0 on invalid input (no callbacks). All callbacks run on
/// main and must copy JSON / try-send to a bounded queue without blocking. JSON pointer is valid
/// only during the callback. Callbacks are synchronous and non-reentrant: they must not call back
/// into this connector-viewer ABI. Events: input with a typed input object, focus_lost, then one closed.
/// Input types: pointer_move {x,y} in desktop pixels; pointer_button {button,pressed} with
/// 0=left,1=right,2=middle; pointer_wheel {horizontal,vertical} in 120 units/notch, each axis
/// -256..255; key {code,pressed} with PC Set-1 code (optional E0/E1 high-byte prefix).
/// focus_lost asks the owning session pump to release all tracked keys and buttons.
/// `closed` is the last callback; retain ctx until that callback returns. Open itself never emits
/// inline. This presentation ABI does not bypass the connector's product acceptance gate.
typedef void (*ls_connector_viewer_event_cb)(void *ctx, const char *json);
uint64_t ls_connector_viewer_open(const char *json, ls_connector_viewer_event_cb cb, void *ctx);
/// RGBA byte order, opaque sRGB presentation. width/height > 0, stride >= width*4,
/// len == stride*height <= 64 MiB, all products checked. Copies before returning; false on bad
/// layout, unknown/closing handle or terminal state. No source pointer is retained.
bool ls_connector_viewer_push_rgba(uint64_t id, const uint8_t *data, size_t len,
                                 uint32_t width, uint32_t height, uint32_t stride);
/// State JSON has exactly {state: connecting|connected|failed|disconnected, reason: string,
/// mouse_input: bool, keyboard_input: bool}. Only connected permits input. Invalid JSON closes.
void ls_connector_viewer_set_state(uint64_t id, const char *json);
/// Rejects subsequent frames immediately; tears down on main and emits the final closed event.
void ls_connector_viewer_close(uint64_t id);

#endif
