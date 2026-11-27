package org.ruhos.ruhi.ime.config

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject

data class RuhiImeSettings(
  val westernLanguages: Set<String> = setOf("en", "sa_am"),
  val capsLockToggleMode: Boolean = true,
  val shiftSpaceAction: String = SHIFT_SPACE_PASSTHROUGH,
  val altSpaceToggleMode: Boolean = true,
  val halfwidthPunctMode: String = "fullwidth",
  val punctuationCommitMode: String = "C",
  val candidateQuickKey: String = "auto",
  val tabKeyMode: String = "associative",
  val tildeToggleMode: String = "punct",
  val preferredInitialMode: String = "hsu",
  val deskDisplayMode: String = DESK_MODE_CURSOR_FOLLOW,
  val deskFontSizeSp: Int = 22,
  val candidateFontSizeSp: Int = 20,
  val deskOpacityPercent: Int = 95,
  val variantMemoryEnabled: Boolean = true,
  val variantPreset: String = "general",
  val classicalMode: String = "auto",
  val floatingXFraction: Float = 0.5f,
  val floatingYFraction: Float = 0.78f,
  val configVersion: Long = 1L,
) {
  val isFloatingDesk: Boolean
    get() = deskDisplayMode == DESK_MODE_CURSOR_FOLLOW || deskDisplayMode == DESK_MODE_FLOATING

  fun toEngineConfigJson(initialModeOverride: String? = null): String {
    val orderedLangs = listOf("en", "sa_am", "fr", "de", "es").filter { westernLanguages.contains(it) }
    val langsJson = JSONArray()
    if (orderedLangs.isEmpty()) {
      langsJson.put("en")
    } else {
      orderedLangs.forEach { langsJson.put(it) }
    }

    return JSONObject()
      .put("western_languages", langsJson)
      .put("halfwidth_punct_mode", halfwidthPunctMode)
      .put("punctuation_commit_mode", punctuationCommitMode)
      .put("candidate_quick_key", candidateQuickKey)
      .put("tab_key_mode", tabKeyMode)
      .put("tilde_toggle_mode", tildeToggleMode)
      .put("shift_space_toggle_fullwidth", shiftSpaceAction == SHIFT_SPACE_TOGGLE_FULLWIDTH)
      .put("enable_mixed_english", false)
      .put("initial_keyboard_mode", initialModeOverride ?: preferredInitialMode)
      .put("variant_memory_enabled", variantMemoryEnabled)
      .put("variant_preset", variantPreset)
      .put("classical_mode", classicalMode)
      .toString()
  }

  companion object {
    const val SHIFT_SPACE_PASSTHROUGH = "passthrough"
    const val SHIFT_SPACE_TOGGLE_MODE = "toggle_mode"
    const val SHIFT_SPACE_TOGGLE_FULLWIDTH = "toggle_fullwidth"

    const val DESK_MODE_CURSOR_FOLLOW = "cursor_follow"
    const val DESK_MODE_FLOATING = "floating"
    const val DESK_MODE_DOCK_BOTTOM = "dock_bottom"
  }
}

object RuhiPrefs {
  private const val PREF_NAME = "ruhi_ime_prefs"
  private const val KEY_WESTERN_LANGS = "western_languages"
  private const val KEY_CAPSLOCK_TOGGLE = "caps_lock_toggle_mode"
  private const val KEY_SHIFT_SPACE_ACTION = "shift_space_action"
  private const val KEY_ALT_SPACE_TOGGLE = "alt_space_toggle_mode"
  private const val KEY_HALFWIDTH_PUNCT = "halfwidth_punct_mode"
  private const val KEY_PUNCT_COMMIT_MODE = "punctuation_commit_mode"
  private const val KEY_QUICK_KEY = "candidate_quick_key"
  private const val KEY_TAB_KEY_MODE = "tab_key_mode"
  private const val KEY_TILDE_MODE = "tilde_toggle_mode"
  private const val KEY_INITIAL_MODE = "preferred_initial_mode"
  private const val KEY_DESK_DISPLAY_MODE = "desk_display_mode"
  private const val KEY_DESK_FONT_SIZE_SP = "desk_font_size_sp"
  private const val KEY_CANDIDATE_FONT_SIZE_SP = "candidate_font_size_sp"
  private const val KEY_DESK_OPACITY_PERCENT = "desk_opacity_percent"
  private const val KEY_VARIANT_MEMORY_ENABLED = "variant_memory_enabled"
  private const val KEY_VARIANT_PRESET = "variant_preset"
  private const val KEY_CLASSICAL_MODE = "classical_mode"
  private const val KEY_FLOATING_X_FRACTION = "floating_x_fraction"
  private const val KEY_FLOATING_Y_FRACTION = "floating_y_fraction"
  private const val KEY_VERSION = "config_version"

  fun prefs(context: Context): SharedPreferences =
    context.getSharedPreferences(PREF_NAME, Context.MODE_PRIVATE)

  private fun normalizeDeskMode(raw: String?): String =
    when (raw) {
      RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW,
      RuhiImeSettings.DESK_MODE_FLOATING,
      RuhiImeSettings.DESK_MODE_DOCK_BOTTOM -> raw
      else -> RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW
    }

  private fun normalizeVariantPreset(raw: String?): String =
    when (raw) {
      "general",
      "official_tw",
      "custom" -> raw
      else -> "general"
    }

  private fun normalizeClassicalMode(raw: String?): String =
    when (raw) {
      "auto",
      "off",
      "explicit" -> raw
      else -> "auto"
    }

  private fun normalizePunctCommitMode(raw: String?): String =
    when (raw) {
      "C",
      "B",
      "A" -> raw
      else -> "C"
    }

  private fun clampFraction(value: Float, fallback: Float): Float =
    if (value.isFinite()) value.coerceIn(0f, 1f) else fallback

  private fun normalizeSettings(s: RuhiImeSettings): RuhiImeSettings =
    s.copy(
      westernLanguages = if (s.westernLanguages.isEmpty()) setOf("en") else s.westernLanguages,
      punctuationCommitMode = normalizePunctCommitMode(s.punctuationCommitMode),
      deskDisplayMode = normalizeDeskMode(s.deskDisplayMode),
      deskFontSizeSp = s.deskFontSizeSp.coerceIn(15, 34),
      candidateFontSizeSp = s.candidateFontSizeSp.coerceIn(13, 30),
      deskOpacityPercent = s.deskOpacityPercent.coerceIn(60, 100),
      variantPreset = normalizeVariantPreset(s.variantPreset),
      classicalMode = normalizeClassicalMode(s.classicalMode),
      floatingXFraction = clampFraction(s.floatingXFraction, 0.5f),
      floatingYFraction = clampFraction(s.floatingYFraction, 0.78f),
    )

  fun load(context: Context): RuhiImeSettings {
    val sp = prefs(context)
    val langs = sp.getStringSet(KEY_WESTERN_LANGS, null)?.toSet() ?: setOf("en", "sa_am")
    return normalizeSettings(
      RuhiImeSettings(
        westernLanguages = if (langs.isEmpty()) setOf("en") else langs,
        capsLockToggleMode = sp.getBoolean(KEY_CAPSLOCK_TOGGLE, true),
        shiftSpaceAction =
          sp.getString(KEY_SHIFT_SPACE_ACTION, RuhiImeSettings.SHIFT_SPACE_PASSTHROUGH)
            ?: RuhiImeSettings.SHIFT_SPACE_PASSTHROUGH,
        altSpaceToggleMode = sp.getBoolean(KEY_ALT_SPACE_TOGGLE, true),
        halfwidthPunctMode = sp.getString(KEY_HALFWIDTH_PUNCT, "fullwidth") ?: "fullwidth",
        punctuationCommitMode =
          normalizePunctCommitMode(sp.getString(KEY_PUNCT_COMMIT_MODE, "C")),
        candidateQuickKey = sp.getString(KEY_QUICK_KEY, "auto") ?: "auto",
        tabKeyMode = sp.getString(KEY_TAB_KEY_MODE, "associative") ?: "associative",
        tildeToggleMode = sp.getString(KEY_TILDE_MODE, "punct") ?: "punct",
        preferredInitialMode = sp.getString(KEY_INITIAL_MODE, "hsu") ?: "hsu",
        deskDisplayMode =
          normalizeDeskMode(sp.getString(KEY_DESK_DISPLAY_MODE, RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW)),
        deskFontSizeSp = sp.getInt(KEY_DESK_FONT_SIZE_SP, 22),
        candidateFontSizeSp = sp.getInt(KEY_CANDIDATE_FONT_SIZE_SP, 20),
        deskOpacityPercent = sp.getInt(KEY_DESK_OPACITY_PERCENT, 95),
        variantMemoryEnabled = sp.getBoolean(KEY_VARIANT_MEMORY_ENABLED, true),
        variantPreset = normalizeVariantPreset(sp.getString(KEY_VARIANT_PRESET, "general")),
        classicalMode = normalizeClassicalMode(sp.getString(KEY_CLASSICAL_MODE, "auto")),
        floatingXFraction = sp.getFloat(KEY_FLOATING_X_FRACTION, 0.5f),
        floatingYFraction = sp.getFloat(KEY_FLOATING_Y_FRACTION, 0.78f),
        configVersion = sp.getLong(KEY_VERSION, 1L),
      )
    )
  }

  fun update(context: Context, transform: (RuhiImeSettings) -> RuhiImeSettings): RuhiImeSettings {
    val cur = load(context)
    val next = normalizeSettings(transform(cur)).copy(configVersion = cur.configVersion + 1L)
    prefs(context)
      .edit()
      .putStringSet(KEY_WESTERN_LANGS, next.westernLanguages)
      .putBoolean(KEY_CAPSLOCK_TOGGLE, next.capsLockToggleMode)
      .putString(KEY_SHIFT_SPACE_ACTION, next.shiftSpaceAction)
      .putBoolean(KEY_ALT_SPACE_TOGGLE, next.altSpaceToggleMode)
      .putString(KEY_HALFWIDTH_PUNCT, next.halfwidthPunctMode)
      .putString(KEY_PUNCT_COMMIT_MODE, next.punctuationCommitMode)
      .putString(KEY_QUICK_KEY, next.candidateQuickKey)
      .putString(KEY_TAB_KEY_MODE, next.tabKeyMode)
      .putString(KEY_TILDE_MODE, next.tildeToggleMode)
      .putString(KEY_INITIAL_MODE, next.preferredInitialMode)
      .putString(KEY_DESK_DISPLAY_MODE, next.deskDisplayMode)
      .putInt(KEY_DESK_FONT_SIZE_SP, next.deskFontSizeSp)
      .putInt(KEY_CANDIDATE_FONT_SIZE_SP, next.candidateFontSizeSp)
      .putInt(KEY_DESK_OPACITY_PERCENT, next.deskOpacityPercent)
      .putBoolean(KEY_VARIANT_MEMORY_ENABLED, next.variantMemoryEnabled)
      .putString(KEY_VARIANT_PRESET, next.variantPreset)
      .putString(KEY_CLASSICAL_MODE, next.classicalMode)
      .putFloat(KEY_FLOATING_X_FRACTION, next.floatingXFraction)
      .putFloat(KEY_FLOATING_Y_FRACTION, next.floatingYFraction)
      .putLong(KEY_VERSION, next.configVersion)
      .apply()
    return next
  }

  fun saveFloatingPosition(context: Context, xFraction: Float, yFraction: Float) {
    val safeX = clampFraction(xFraction, 0.5f)
    val safeY = clampFraction(yFraction, 0.78f)
    prefs(context)
      .edit()
      .putFloat(KEY_FLOATING_X_FRACTION, safeX)
      .putFloat(KEY_FLOATING_Y_FRACTION, safeY)
      .apply()
  }

  fun saveLastKeyboardMode(context: Context, mode: String) {
    val norm = if (mode == "english") "english" else "hsu"
    prefs(context).edit().putString(KEY_INITIAL_MODE, norm).apply()
  }
}
