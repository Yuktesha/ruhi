/* SPDX-License-Identifier: Apache-2.0 */
#ifndef RUHI_SESSION_H
#define RUHI_SESSION_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Opaque handle representing a thread-safe RuhI input session instance.
 */
typedef struct RuhiSessionHandle RuhiSessionHandle;

/**
 * Create a new RuhI input session initialized with data_dir and optional JSON configuration.
 * Passing NULL for config_json defaults to "{}".
 * Returns NULL on invalid arguments or initialization failure.
 */
RuhiSessionHandle *ruhi_session_create(const char *data_dir, const char *config_json);

/**
 * Destroy a previously created RuhI session handle and flush user preference caches.
 * Safe to call with NULL.
 */
void ruhi_session_destroy(RuhiSessionHandle *handle);

/**
 * Apply updated JSON configuration to an existing session.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_apply_config(RuhiSessionHandle *handle, const char *config_json);

/**
 * Process a key event string (e.g., "a", "Space", "Enter", "BackSpace", "Down", "Shift+Enter").
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_process_key_str(RuhiSessionHandle *handle, const char *key_str);

/**
 * Toggle between the last two keyboard modes (e.g., Chinese <-> English).
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_toggle_mode(RuhiSessionHandle *handle);

/**
 * Cycle through enabled keyboard modes (forward != 0 advances, forward == 0 moves backward).
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_cycle_mode(RuhiSessionHandle *handle, int32_t forward);

/**
 * Toggle fullwidth / halfwidth punctuation & character mode.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_toggle_fullwidth(RuhiSessionHandle *handle);

/**
 * Select candidate at zero-based index. Returns NULL if index < 0 or handle is NULL.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_select_candidate(RuhiSessionHandle *handle, int32_t index);

/**
 * Commit all buffered composition text and flush user preference caches.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_commit_all(RuhiSessionHandle *handle);

/**
 * Clear active composition buffers without committing.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_reset(RuhiSessionHandle *handle);

/**
 * Retrieve the current session state snapshot without mutating buffers.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_get_state(RuhiSessionHandle *handle);

/**
 * Switch directly to the specified keyboard mode identifier or alias.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_set_keyboard_mode(RuhiSessionHandle *handle, const char *mode_str);

/**
 * Insert direct text (such as punctuation or symbols) respecting punctuation commit policies.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_insert_direct_text(RuhiSessionHandle *handle, const char *text_str);

/**
 * Move composition cursor to the specified character position (clamped to >= 0).
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_set_cursor_pos(RuhiSessionHandle *handle, int32_t pos);

/**
 * Paste UTF-8 text into the composition desk at the current cursor / selection
 * without auto-committing.
 * Returned JSON string MUST be freed with ruhi_session_free_string().
 */
char *ruhi_session_paste_text(RuhiSessionHandle *handle, const char *text_str);

/**
 * Free a UTF-8 JSON string returned by any ruhi_session_* function.
 * Safe to call with NULL.
 */
void ruhi_session_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* RUHI_SESSION_H */
