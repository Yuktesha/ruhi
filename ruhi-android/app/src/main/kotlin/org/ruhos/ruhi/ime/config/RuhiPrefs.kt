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
  val candidatePriority: String = CANDIDATE_PRIORITY_FREQUENCY,
  val tabKeyMode: String = "associative",
  val tildeToggleMode: String = "punct",
  val preferredInitialMode: String = "hsu",
  val hardwareChineseMode: String = "hsu",
  val softChineseMode: String = "standard",
  val softAutoKeyLayout: String = SOFT_AUTO_LAYOUT_STANDARD,
  val softAutoKeyCornerOrder: String = SOFT_AUTO_CORNER_EN_TOP_LEFT,
  val softAutoEnScalePercent: Int = SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
  val softAutoBopoScalePercent: Int = SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
  val softFuncKeyScalePercent: Int = SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
  val softKeycapBgHex: String = "",
  val softKeycapToneBgHex: String = "",
  val softKeycapEnColorHex: String = "",
  val softKeycapBopoColorHex: String = "",
  val koreanLayout: String = "romaja",
  val softKeyboardVisibilityMode: String = SOFT_KB_AUTO,
  val softKeyboardHeightScale: String = SOFT_KB_HEIGHT_NORMAL,
  val softKeyboardHapticEnabled: Boolean = true,
  val softKeyboardErrorCorrectionMode: String = SOFT_KB_ERROR_CORRECTION_STANDARD,
  val softKeyboardForceRotateLandscape: Boolean = true,
  val softKeyboardLandscapeSplitMode: String = SOFT_KB_LANDSCAPE_SPLIT_RIGHT,
  val softKeyboardAutoHeadcodeCandidates: Boolean = true,
  val hardwareSendShortcut: String = HARDWARE_SEND_CTRL_OR_FN_ENTER,
  val hardwareSendStrategy: String = HARDWARE_SEND_STRATEGY_AUTO,
  val clipboardHistoryEnabled: Boolean = true,
  val deskDisplayMode: String = DESK_MODE_AUTO,
  val deskAppAwareAutoSwitch: Boolean = true,
  val perAppDeskModes: Map<String, String> = emptyMap(),
  val perAppSendStrategies: Map<String, String> = emptyMap(),
  val deskFontSizeSp: Int = 22,
  val candidateFontSizeSp: Int = 20,
  val deskLineSpacingPercent: Int = DESK_LINE_SPACING_DEFAULT_PERCENT,
  val deskOpacityPercent: Int = 95,
  val variantMemoryEnabled: Boolean = true,
  val variantPreset: String = "general",
  val classicalMode: String = "auto",
  val enableNeuralReranker: Boolean = false,
  val glmWifiOnlyDownload: Boolean = true,
  val glmReloadEpoch: Long = 0L,
  val floatingXFraction: Float = 0.5f,
  val floatingYFraction: Float = 0.78f,
  val configVersion: Long = 1L,
) {
  val isFloatingDesk: Boolean
    get() = deskDisplayMode == DESK_MODE_CURSOR_FOLLOW || deskDisplayMode == DESK_MODE_FLOATING

  fun effectiveDeskDisplayMode(
    isTabletOrLargeScreen: Boolean,
    packageName: String = "",
  ): String =
    org.ruhos.ruhi.ime.ui.DeskDisplayModeResolver.resolve(
      configuredMode = deskDisplayMode,
      isTabletOrLargeScreen = isTabletOrLargeScreen,
      appAwareAutoSwitch = deskAppAwareAutoSwitch,
      packageName = packageName,
      perAppDeskModes = perAppDeskModes,
    )

  fun isFloatingDeskFor(
    isTabletOrLargeScreen: Boolean,
    packageName: String = "",
  ): Boolean =
    org.ruhos.ruhi.ime.ui.DeskDisplayModeResolver.isFloatingEffective(
      configuredMode = deskDisplayMode,
      isTabletOrLargeScreen = isTabletOrLargeScreen,
      appAwareAutoSwitch = deskAppAwareAutoSwitch,
      packageName = packageName,
      perAppDeskModes = perAppDeskModes,
    )

  fun shouldShowSoftKeyboard(hasHardKeyboard: Boolean): Boolean =
    when (softKeyboardVisibilityMode) {
      SOFT_KB_ALWAYS_SHOW -> true
      SOFT_KB_ALWAYS_HIDE -> false
      else -> !hasHardKeyboard
    }

  fun effectiveChineseMode(softKeyboardVisible: Boolean): String =
    if (softKeyboardVisible) softChineseMode else hardwareChineseMode

  fun toEngineConfigJson(
    initialModeOverride: String? = null,
    chineseModeOverride: String? = null,
    autoLiveHeadcodeOverride: Boolean? = null,
    neuralRerankerEnabledOverride: Boolean? = null,
    enableMixedEnglishOverride: Boolean? = null,
    autoPreferStandardOverride: Boolean? = null,
  ): String {
    val orderedLangs = listOf("en", "sa_am", "fr", "de", "es").filter { westernLanguages.contains(it) }
    val langsJson = JSONArray()
    if (orderedLangs.isEmpty()) {
      langsJson.put("en")
    } else {
      orderedLangs.forEach { langsJson.put(it) }
    }
    val effectiveCn = chineseModeOverride ?: hardwareChineseMode

    return JSONObject()
      .put("western_languages", langsJson)
      .put("halfwidth_punct_mode", halfwidthPunctMode)
      .put("punctuation_commit_mode", punctuationCommitMode)
      .put("candidate_quick_key", candidateQuickKey)
      .put("candidate_priority", candidatePriority)
      .put("tab_key_mode", tabKeyMode)
      .put("tilde_toggle_mode", tildeToggleMode)
      .put("shift_space_toggle_fullwidth", shiftSpaceAction == SHIFT_SPACE_TOGGLE_FULLWIDTH)
      .put("enable_mixed_english", enableMixedEnglishOverride ?: (effectiveCn == "auto"))
      .put("auto_prefer_standard", autoPreferStandardOverride ?: false)
      .put("initial_keyboard_mode", initialModeOverride ?: preferredInitialMode)
      .put("chinese_keyboard_mode", effectiveCn)
      .put("korean_layout", koreanLayout)
      .put("variant_memory_enabled", variantMemoryEnabled)
      .put("variant_preset", variantPreset)
      .put("classical_mode", classicalMode)
      .put("enable_neural_reranker", neuralRerankerEnabledOverride ?: enableNeuralReranker)
      .put("neural_reranker_lambda", 4.5)
      .put("neural_reranker_timeout_ms", 35)
      .put("glm_reload_epoch", glmReloadEpoch)
      .put("auto_live_headcode_candidates", autoLiveHeadcodeOverride ?: false)
      .toString()
  }

  companion object {
    const val SHIFT_SPACE_PASSTHROUGH = "passthrough"
    const val SHIFT_SPACE_TOGGLE_MODE = "toggle_mode"
    const val SHIFT_SPACE_TOGGLE_FULLWIDTH = "toggle_fullwidth"

    const val DESK_MODE_AUTO = "auto"
    const val DESK_MODE_CURSOR_FOLLOW = "cursor_follow"
    const val DESK_MODE_FLOATING = "floating"
    const val DESK_MODE_DOCK_BOTTOM = "dock_bottom"

    const val DESK_LINE_SPACING_MIN_PERCENT = 90
    const val DESK_LINE_SPACING_MAX_PERCENT = 160
    const val DESK_LINE_SPACING_DEFAULT_PERCENT = 115

    const val CANDIDATE_PRIORITY_FREQUENCY = "frequency"
    const val CANDIDATE_PRIORITY_WORD_FIRST = "word_first"
    const val CANDIDATE_PRIORITY_CHAR_FIRST = "char_first"

    const val SOFT_AUTO_LAYOUT_STANDARD = "standard"
    const val SOFT_AUTO_LAYOUT_HSU = "hsu"

    const val SOFT_AUTO_CORNER_EN_TOP_LEFT = "en_top_left"
    const val SOFT_AUTO_CORNER_BOPO_TOP_LEFT = "bopo_top_left"

    const val SOFT_KEYCAP_SCALE_MIN_PERCENT = 60
    const val SOFT_KEYCAP_SCALE_MAX_PERCENT = 220
    const val SOFT_KEYCAP_SCALE_DEFAULT_PERCENT = 100

    const val SOFT_KB_AUTO = "auto"
    const val SOFT_KB_ALWAYS_SHOW = "always_show"
    const val SOFT_KB_ALWAYS_HIDE = "always_hide"

    const val SOFT_KB_HEIGHT_COMPACT = "compact"
    const val SOFT_KB_HEIGHT_NORMAL = "normal"
    const val SOFT_KB_HEIGHT_TALL = "tall"

    const val SOFT_KB_ERROR_CORRECTION_OFF = "off"
    const val SOFT_KB_ERROR_CORRECTION_STANDARD = "standard"
    const val SOFT_KB_ERROR_CORRECTION_STRONG = "strong"

    const val SOFT_KB_LANDSCAPE_SPLIT_RIGHT = "right"
    const val SOFT_KB_LANDSCAPE_SPLIT_LEFT = "left"
    const val SOFT_KB_LANDSCAPE_SPLIT_FULL = "full"

    const val HARDWARE_SEND_CTRL_OR_FN_ENTER = "ctrl_or_fn_enter"
    const val HARDWARE_SEND_CTRL_ENTER = "ctrl_enter"
    const val HARDWARE_SEND_FN_ENTER = "fn_enter"
    const val HARDWARE_SEND_ALT_ENTER = "alt_enter"
    const val HARDWARE_SEND_SHIFT_ENTER = "shift_enter"
    const val HARDWARE_SEND_OFF = "off"

    const val HARDWARE_SEND_STRATEGY_AUTO = "auto"
    const val HARDWARE_SEND_STRATEGY_EDITOR_ACTION = "editor_action"
    const val HARDWARE_SEND_STRATEGY_CTRL_ENTER = "ctrl_enter"
    const val HARDWARE_SEND_STRATEGY_ALT_ENTER = "alt_enter"
    const val HARDWARE_SEND_STRATEGY_FN_ENTER = "fn_enter"
    const val HARDWARE_SEND_STRATEGY_RAW_ENTER = "raw_enter"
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
  private const val KEY_CANDIDATE_PRIORITY = "candidate_priority"
  private const val KEY_TAB_KEY_MODE = "tab_key_mode"
  private const val KEY_TILDE_MODE = "tilde_toggle_mode"
  private const val KEY_INITIAL_MODE = "preferred_initial_mode"
  private const val KEY_HARDWARE_CHINESE_MODE = "hardware_chinese_mode"
  private const val KEY_SOFT_CHINESE_MODE = "soft_chinese_mode"
  private const val KEY_SOFT_AUTO_KEY_LAYOUT = "soft_auto_key_layout"
  private const val KEY_SOFT_AUTO_KEY_CORNER_ORDER = "soft_auto_key_corner_order"
  private const val KEY_SOFT_AUTO_EN_SCALE_PERCENT = "soft_auto_en_scale_percent"
  private const val KEY_SOFT_AUTO_BOPO_SCALE_PERCENT = "soft_auto_bopo_scale_percent"
  private const val KEY_SOFT_FUNC_KEY_SCALE_PERCENT = "soft_func_key_scale_percent"
  private const val KEY_SOFT_KEYCAP_BG_HEX = "soft_keycap_bg_hex"
  private const val KEY_SOFT_KEYCAP_TONE_BG_HEX = "soft_keycap_tone_bg_hex"
  private const val KEY_SOFT_KEYCAP_EN_COLOR_HEX = "soft_keycap_en_color_hex"
  private const val KEY_SOFT_KEYCAP_BOPO_COLOR_HEX = "soft_keycap_bopo_color_hex"
  private const val KEY_KOREAN_LAYOUT = "korean_layout"
  private const val KEY_SOFT_KB_VISIBILITY = "soft_keyboard_visibility_mode"
  private const val KEY_SOFT_KB_HEIGHT_SCALE = "soft_keyboard_height_scale"
  private const val KEY_SOFT_KB_HAPTIC = "soft_keyboard_haptic_enabled"
  private const val KEY_SOFT_KB_ERROR_CORRECTION = "soft_keyboard_error_correction_mode"
  private const val KEY_SOFT_KB_FORCE_ROTATE_LANDSCAPE = "soft_keyboard_force_rotate_landscape"
  private const val KEY_SOFT_KB_LANDSCAPE_SPLIT_MODE = "soft_keyboard_landscape_split_mode"
  private const val KEY_SOFT_KB_AUTO_HEADCODE = "soft_keyboard_auto_headcode_candidates"
  private const val KEY_HARDWARE_SEND_SHORTCUT = "hardware_send_shortcut"
  private const val KEY_HARDWARE_SEND_STRATEGY = "hardware_send_strategy"
  private const val KEY_CLIPBOARD_HISTORY_ENABLED = "clipboard_history_enabled"
  private const val KEY_DESK_DISPLAY_MODE = "desk_display_mode"
  private const val KEY_DESK_APP_AWARE_AUTO_SWITCH = "desk_app_aware_auto_switch"
  private const val KEY_PER_APP_DESK_MODES = "per_app_desk_modes_json"
  private const val KEY_PER_APP_SEND_STRATEGIES = "per_app_send_strategies_json"
  private const val KEY_DESK_MODE_MIGRATED_AUTO_V1 = "desk_mode_migrated_auto_v1"
  private const val KEY_DESK_FONT_SIZE_SP = "desk_font_size_sp"
  private const val KEY_CANDIDATE_FONT_SIZE_SP = "candidate_font_size_sp"
  private const val KEY_DESK_LINE_SPACING_PERCENT = "desk_line_spacing_percent"
  private const val KEY_DESK_OPACITY_PERCENT = "desk_opacity_percent"
  private const val KEY_VARIANT_MEMORY_ENABLED = "variant_memory_enabled"
  private const val KEY_VARIANT_PRESET = "variant_preset"
  private const val KEY_CLASSICAL_MODE = "classical_mode"
  private const val KEY_ENABLE_NEURAL_RERANKER = "enable_neural_reranker"
  private const val KEY_GLM_WIFI_ONLY_DOWNLOAD = "glm_wifi_only_download"
  private const val KEY_GLM_RELOAD_EPOCH = "glm_reload_epoch"
  private const val KEY_FLOATING_X_FRACTION = "floating_x_fraction"
  private const val KEY_FLOATING_Y_FRACTION = "floating_y_fraction"
  private const val KEY_VERSION = "config_version"

  fun prefs(context: Context): SharedPreferences =
    context.getSharedPreferences(PREF_NAME, Context.MODE_PRIVATE)

  private fun normalizeChineseMode(raw: String?, fallback: String): String =
    when (raw) {
      "auto",
      "hsu",
      "standard",
      "et26",
      "pinyin" -> raw
      else -> fallback
    }

  private fun normalizeSoftAutoKeyLayout(raw: String?): String =
    when (raw?.trim()?.lowercase()) {
      RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU -> RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU
      else -> RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD
    }

  private fun normalizeCandidatePriority(raw: String?): String =
    when (raw?.trim()?.lowercase()) {
      RuhiImeSettings.CANDIDATE_PRIORITY_WORD_FIRST -> RuhiImeSettings.CANDIDATE_PRIORITY_WORD_FIRST
      RuhiImeSettings.CANDIDATE_PRIORITY_CHAR_FIRST -> RuhiImeSettings.CANDIDATE_PRIORITY_CHAR_FIRST
      else -> RuhiImeSettings.CANDIDATE_PRIORITY_FREQUENCY
    }

  fun normalizeHexColor(raw: String?): String {
    val clean = raw?.trim()?.removePrefix("#")?.uppercase() ?: return ""
    if (clean.length != 6) return ""
    return if (clean.all { it in '0'..'9' || it in 'A'..'F' }) "#$clean" else ""
  }

  private fun normalizeSoftAutoKeyCornerOrder(raw: String?): String =
    when (raw?.trim()?.lowercase()) {
      RuhiImeSettings.SOFT_AUTO_CORNER_BOPO_TOP_LEFT -> RuhiImeSettings.SOFT_AUTO_CORNER_BOPO_TOP_LEFT
      else -> RuhiImeSettings.SOFT_AUTO_CORNER_EN_TOP_LEFT
    }

  fun normalizeKoreanLayout(raw: String?): String =
    when (raw?.trim()?.lowercase()) {
      "dubeolsik",
      "korean_2set",
      "2set",
      "ko_2set" -> "dubeolsik"
      else -> "romaja"
    }

  private fun normalizeKeyboardMode(raw: String?): String =
    when (raw) {
      "english",
      "auto",
      "hsu",
      "standard",
      "et26",
      "pinyin" -> raw
      else -> "hsu"
    }

  private fun normalizeSoftKbVisibility(raw: String?): String =
    when (raw) {
      RuhiImeSettings.SOFT_KB_AUTO,
      RuhiImeSettings.SOFT_KB_ALWAYS_SHOW,
      RuhiImeSettings.SOFT_KB_ALWAYS_HIDE -> raw
      else -> RuhiImeSettings.SOFT_KB_AUTO
    }

  private fun normalizeSoftKbHeightScale(raw: String?): String =
    when (raw) {
      RuhiImeSettings.SOFT_KB_HEIGHT_COMPACT,
      RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
      RuhiImeSettings.SOFT_KB_HEIGHT_TALL -> raw
      else -> RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL
    }

  private fun normalizeSoftKbErrorCorrectionMode(raw: String?): String =
    when (raw) {
      RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_OFF,
      RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STANDARD,
      RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STRONG -> raw
      else -> RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STANDARD
    }

  private fun normalizeSoftKbLandscapeSplitMode(raw: String?): String =
    when (raw) {
      RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_RIGHT,
      RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_LEFT,
      RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_FULL -> raw
      else -> RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_RIGHT
    }

  private fun normalizeHardwareSendShortcut(raw: String?): String =
    when (raw) {
      RuhiImeSettings.HARDWARE_SEND_CTRL_OR_FN_ENTER,
      RuhiImeSettings.HARDWARE_SEND_CTRL_ENTER,
      RuhiImeSettings.HARDWARE_SEND_FN_ENTER,
      RuhiImeSettings.HARDWARE_SEND_ALT_ENTER,
      RuhiImeSettings.HARDWARE_SEND_SHIFT_ENTER,
      RuhiImeSettings.HARDWARE_SEND_OFF -> raw
      else -> RuhiImeSettings.HARDWARE_SEND_CTRL_OR_FN_ENTER
    }

  private fun normalizeHardwareSendStrategy(raw: String?): String =
    org.ruhos.ruhi.ime.service.HardwareSendStrategy.fromId(raw).id

  private fun parseStringMapJson(raw: String?, validator: (String) -> String?): Map<String, String> {
    if (raw.isNullOrBlank()) return emptyMap()
    return try {
      val obj = JSONObject(raw)
      val out = linkedMapOf<String, String>()
      val keys = obj.keys()
      while (keys.hasNext()) {
        val k = keys.next().trim()
        val v = validator(obj.optString(k, ""))
        if (k.isNotEmpty() && v != null) {
          out[k] = v
        }
      }
      out
    } catch (_: Throwable) {
      emptyMap()
    }
  }

  private fun encodeStringMapJson(map: Map<String, String>): String {
    val obj = JSONObject()
    map.forEach { (k, v) ->
      if (k.isNotBlank() && v.isNotBlank()) {
        obj.put(k.trim(), v)
      }
    }
    return obj.toString()
  }

  private fun normalizeDeskMode(raw: String?): String =
    when (raw) {
      RuhiImeSettings.DESK_MODE_AUTO,
      RuhiImeSettings.DESK_MODE_DOCK_BOTTOM,
      RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW,
      RuhiImeSettings.DESK_MODE_FLOATING -> raw
      else -> RuhiImeSettings.DESK_MODE_AUTO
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
      preferredInitialMode = normalizeKeyboardMode(s.preferredInitialMode),
      hardwareChineseMode = normalizeChineseMode(s.hardwareChineseMode, "hsu"),
      softChineseMode = normalizeChineseMode(s.softChineseMode, "standard"),
      softAutoKeyLayout = normalizeSoftAutoKeyLayout(s.softAutoKeyLayout),
      softAutoKeyCornerOrder = normalizeSoftAutoKeyCornerOrder(s.softAutoKeyCornerOrder),
      softAutoEnScalePercent =
        s.softAutoEnScalePercent.coerceIn(
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
        ),
      softAutoBopoScalePercent =
        s.softAutoBopoScalePercent.coerceIn(
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
        ),
      softKeycapBgHex = normalizeHexColor(s.softKeycapBgHex),
      softKeycapToneBgHex = normalizeHexColor(s.softKeycapToneBgHex),
      softKeycapEnColorHex = normalizeHexColor(s.softKeycapEnColorHex),
      softKeycapBopoColorHex = normalizeHexColor(s.softKeycapBopoColorHex),
      koreanLayout = normalizeKoreanLayout(s.koreanLayout),
      softKeyboardVisibilityMode = normalizeSoftKbVisibility(s.softKeyboardVisibilityMode),
      softKeyboardHeightScale = normalizeSoftKbHeightScale(s.softKeyboardHeightScale),
      softKeyboardErrorCorrectionMode =
        normalizeSoftKbErrorCorrectionMode(s.softKeyboardErrorCorrectionMode),
      softKeyboardLandscapeSplitMode =
        normalizeSoftKbLandscapeSplitMode(s.softKeyboardLandscapeSplitMode),
      hardwareSendShortcut = normalizeHardwareSendShortcut(s.hardwareSendShortcut),
      hardwareSendStrategy = normalizeHardwareSendStrategy(s.hardwareSendStrategy),
      deskDisplayMode = normalizeDeskMode(s.deskDisplayMode),
      perAppDeskModes =
        s.perAppDeskModes.mapNotNull { (k, v) ->
          val pkg = k.trim()
          val m =
            when (v) {
              RuhiImeSettings.DESK_MODE_DOCK_BOTTOM,
              RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW,
              RuhiImeSettings.DESK_MODE_FLOATING -> v
              else -> null
            }
          if (pkg.isNotEmpty() && m != null) pkg to m else null
        }.toMap(),
      perAppSendStrategies =
        s.perAppSendStrategies.mapNotNull { (k, v) ->
          val pkg = k.trim()
          val st = org.ruhos.ruhi.ime.service.HardwareSendStrategy.fromId(v)
          if (pkg.isNotEmpty() && st != org.ruhos.ruhi.ime.service.HardwareSendStrategy.AUTO) {
            pkg to st.id
          } else {
            null
          }
        }.toMap(),
      deskFontSizeSp = s.deskFontSizeSp.coerceIn(15, 34),
      candidateFontSizeSp = s.candidateFontSizeSp.coerceIn(13, 30),
      deskLineSpacingPercent =
        s.deskLineSpacingPercent.coerceIn(
          RuhiImeSettings.DESK_LINE_SPACING_MIN_PERCENT,
          RuhiImeSettings.DESK_LINE_SPACING_MAX_PERCENT,
        ),
      deskOpacityPercent = s.deskOpacityPercent.coerceIn(60, 100),
      variantPreset = normalizeVariantPreset(s.variantPreset),
      classicalMode = normalizeClassicalMode(s.classicalMode),
      floatingXFraction = clampFraction(s.floatingXFraction, 0.5f),
      floatingYFraction = clampFraction(s.floatingYFraction, 0.78f),
    )

  fun load(context: Context): RuhiImeSettings {
    val sp = prefs(context)
    if (!sp.getBoolean(KEY_DESK_MODE_MIGRATED_AUTO_V1, false)) {
      val existingMode = sp.getString(KEY_DESK_DISPLAY_MODE, null)
      val migratedMode =
        if (existingMode == null || existingMode == RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW) {
          RuhiImeSettings.DESK_MODE_AUTO
        } else {
          normalizeDeskMode(existingMode)
        }
      sp
        .edit()
        .putString(KEY_DESK_DISPLAY_MODE, migratedMode)
        .putBoolean(KEY_DESK_MODE_MIGRATED_AUTO_V1, true)
        .apply()
    }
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
        candidatePriority = normalizeCandidatePriority(sp.getString(KEY_CANDIDATE_PRIORITY, RuhiImeSettings.CANDIDATE_PRIORITY_FREQUENCY)),
        tabKeyMode = sp.getString(KEY_TAB_KEY_MODE, "associative") ?: "associative",
        tildeToggleMode = sp.getString(KEY_TILDE_MODE, "punct") ?: "punct",
        preferredInitialMode = normalizeKeyboardMode(sp.getString(KEY_INITIAL_MODE, "hsu")),
        hardwareChineseMode =
          normalizeChineseMode(sp.getString(KEY_HARDWARE_CHINESE_MODE, "hsu"), "hsu"),
        softChineseMode =
          normalizeChineseMode(sp.getString(KEY_SOFT_CHINESE_MODE, "standard"), "standard"),
        softAutoKeyLayout =
          normalizeSoftAutoKeyLayout(
            sp.getString(KEY_SOFT_AUTO_KEY_LAYOUT, RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD)
          ),
        softAutoKeyCornerOrder =
          normalizeSoftAutoKeyCornerOrder(
            sp.getString(
              KEY_SOFT_AUTO_KEY_CORNER_ORDER,
              RuhiImeSettings.SOFT_AUTO_CORNER_EN_TOP_LEFT,
            )
          ),
        softAutoEnScalePercent =
          sp.getInt(
            KEY_SOFT_AUTO_EN_SCALE_PERCENT,
            RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
          ),
        softAutoBopoScalePercent =
          sp.getInt(
            KEY_SOFT_AUTO_BOPO_SCALE_PERCENT,
            RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
          ),
        softFuncKeyScalePercent =
          sp.getInt(
            KEY_SOFT_FUNC_KEY_SCALE_PERCENT,
            RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
          ).coerceIn(
            RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
            RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
          ),
        softKeycapBgHex = normalizeHexColor(sp.getString(KEY_SOFT_KEYCAP_BG_HEX, "")),
        softKeycapToneBgHex = normalizeHexColor(sp.getString(KEY_SOFT_KEYCAP_TONE_BG_HEX, "")),
        softKeycapEnColorHex = normalizeHexColor(sp.getString(KEY_SOFT_KEYCAP_EN_COLOR_HEX, "")),
        softKeycapBopoColorHex = normalizeHexColor(sp.getString(KEY_SOFT_KEYCAP_BOPO_COLOR_HEX, "")),
        koreanLayout = normalizeKoreanLayout(sp.getString(KEY_KOREAN_LAYOUT, "romaja")),
        softKeyboardVisibilityMode =
          normalizeSoftKbVisibility(
            sp.getString(KEY_SOFT_KB_VISIBILITY, RuhiImeSettings.SOFT_KB_AUTO)
          ),
        softKeyboardHeightScale =
          normalizeSoftKbHeightScale(
            sp.getString(KEY_SOFT_KB_HEIGHT_SCALE, RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL)
          ),
        softKeyboardHapticEnabled = sp.getBoolean(KEY_SOFT_KB_HAPTIC, true),
        softKeyboardErrorCorrectionMode =
          normalizeSoftKbErrorCorrectionMode(
            sp.getString(
              KEY_SOFT_KB_ERROR_CORRECTION,
              RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STANDARD,
            )
          ),
        softKeyboardForceRotateLandscape =
          sp.getBoolean(KEY_SOFT_KB_FORCE_ROTATE_LANDSCAPE, true),
        softKeyboardLandscapeSplitMode =
          normalizeSoftKbLandscapeSplitMode(
            sp.getString(
              KEY_SOFT_KB_LANDSCAPE_SPLIT_MODE,
              RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_RIGHT,
            )
          ),
        softKeyboardAutoHeadcodeCandidates =
          sp.getBoolean(KEY_SOFT_KB_AUTO_HEADCODE, true),
        hardwareSendShortcut =
          normalizeHardwareSendShortcut(
            sp.getString(
              KEY_HARDWARE_SEND_SHORTCUT,
              RuhiImeSettings.HARDWARE_SEND_CTRL_OR_FN_ENTER,
            )
          ),
        hardwareSendStrategy =
          normalizeHardwareSendStrategy(
            sp.getString(
              KEY_HARDWARE_SEND_STRATEGY,
              RuhiImeSettings.HARDWARE_SEND_STRATEGY_AUTO,
            )
          ),
        clipboardHistoryEnabled = sp.getBoolean(KEY_CLIPBOARD_HISTORY_ENABLED, true),
        deskDisplayMode =
          normalizeDeskMode(
            sp.getString(KEY_DESK_DISPLAY_MODE, RuhiImeSettings.DESK_MODE_AUTO)
          ),
        deskAppAwareAutoSwitch = sp.getBoolean(KEY_DESK_APP_AWARE_AUTO_SWITCH, true),
        perAppDeskModes =
          parseStringMapJson(sp.getString(KEY_PER_APP_DESK_MODES, null)) { v ->
            when (v) {
              RuhiImeSettings.DESK_MODE_DOCK_BOTTOM,
              RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW,
              RuhiImeSettings.DESK_MODE_FLOATING -> v
              else -> null
            }
          },
        perAppSendStrategies =
          parseStringMapJson(sp.getString(KEY_PER_APP_SEND_STRATEGIES, null)) { v ->
            val st = org.ruhos.ruhi.ime.service.HardwareSendStrategy.fromId(v)
            if (st != org.ruhos.ruhi.ime.service.HardwareSendStrategy.AUTO) st.id else null
          },
        deskFontSizeSp = sp.getInt(KEY_DESK_FONT_SIZE_SP, 22),
        candidateFontSizeSp = sp.getInt(KEY_CANDIDATE_FONT_SIZE_SP, 20),
        deskLineSpacingPercent =
          sp.getInt(
            KEY_DESK_LINE_SPACING_PERCENT,
            RuhiImeSettings.DESK_LINE_SPACING_DEFAULT_PERCENT,
          ),
        deskOpacityPercent = sp.getInt(KEY_DESK_OPACITY_PERCENT, 95),
        variantMemoryEnabled = sp.getBoolean(KEY_VARIANT_MEMORY_ENABLED, true),
        variantPreset = normalizeVariantPreset(sp.getString(KEY_VARIANT_PRESET, "general")),
        classicalMode = normalizeClassicalMode(sp.getString(KEY_CLASSICAL_MODE, "auto")),
        enableNeuralReranker = sp.getBoolean(KEY_ENABLE_NEURAL_RERANKER, false),
        glmWifiOnlyDownload = sp.getBoolean(KEY_GLM_WIFI_ONLY_DOWNLOAD, true),
        glmReloadEpoch = sp.getLong(KEY_GLM_RELOAD_EPOCH, 0L),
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
      .putString(KEY_CANDIDATE_PRIORITY, normalizeCandidatePriority(next.candidatePriority))
      .putString(KEY_TAB_KEY_MODE, next.tabKeyMode)
      .putString(KEY_TILDE_MODE, next.tildeToggleMode)
      .putString(KEY_INITIAL_MODE, next.preferredInitialMode)
      .putString(KEY_HARDWARE_CHINESE_MODE, next.hardwareChineseMode)
      .putString(KEY_SOFT_CHINESE_MODE, next.softChineseMode)
      .putString(KEY_SOFT_AUTO_KEY_LAYOUT, next.softAutoKeyLayout)
      .putString(KEY_SOFT_AUTO_KEY_CORNER_ORDER, next.softAutoKeyCornerOrder)
      .putInt(KEY_SOFT_AUTO_EN_SCALE_PERCENT, next.softAutoEnScalePercent)
      .putInt(KEY_SOFT_AUTO_BOPO_SCALE_PERCENT, next.softAutoBopoScalePercent)
      .putInt(
        KEY_SOFT_FUNC_KEY_SCALE_PERCENT,
        next.softFuncKeyScalePercent.coerceIn(
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
          RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
        ),
      )
      .putString(KEY_SOFT_KEYCAP_BG_HEX, next.softKeycapBgHex)
      .putString(KEY_SOFT_KEYCAP_TONE_BG_HEX, next.softKeycapToneBgHex)
      .putString(KEY_SOFT_KEYCAP_EN_COLOR_HEX, next.softKeycapEnColorHex)
      .putString(KEY_SOFT_KEYCAP_BOPO_COLOR_HEX, next.softKeycapBopoColorHex)
      .putString(KEY_KOREAN_LAYOUT, next.koreanLayout)
      .putString(KEY_SOFT_KB_VISIBILITY, next.softKeyboardVisibilityMode)
      .putString(KEY_SOFT_KB_HEIGHT_SCALE, next.softKeyboardHeightScale)
      .putBoolean(KEY_SOFT_KB_HAPTIC, next.softKeyboardHapticEnabled)
      .putString(KEY_SOFT_KB_ERROR_CORRECTION, next.softKeyboardErrorCorrectionMode)
      .putBoolean(KEY_SOFT_KB_FORCE_ROTATE_LANDSCAPE, next.softKeyboardForceRotateLandscape)
      .putString(KEY_SOFT_KB_LANDSCAPE_SPLIT_MODE, next.softKeyboardLandscapeSplitMode)
      .putBoolean(KEY_SOFT_KB_AUTO_HEADCODE, next.softKeyboardAutoHeadcodeCandidates)
      .putString(KEY_HARDWARE_SEND_SHORTCUT, next.hardwareSendShortcut)
      .putString(KEY_HARDWARE_SEND_STRATEGY, next.hardwareSendStrategy)
      .putBoolean(KEY_CLIPBOARD_HISTORY_ENABLED, next.clipboardHistoryEnabled)
      .putString(KEY_DESK_DISPLAY_MODE, next.deskDisplayMode)
      .putBoolean(KEY_DESK_APP_AWARE_AUTO_SWITCH, next.deskAppAwareAutoSwitch)
      .putString(KEY_PER_APP_DESK_MODES, encodeStringMapJson(next.perAppDeskModes))
      .putString(KEY_PER_APP_SEND_STRATEGIES, encodeStringMapJson(next.perAppSendStrategies))
      .putBoolean(KEY_DESK_MODE_MIGRATED_AUTO_V1, true)
      .putInt(KEY_DESK_FONT_SIZE_SP, next.deskFontSizeSp)
      .putInt(KEY_CANDIDATE_FONT_SIZE_SP, next.candidateFontSizeSp)
      .putInt(KEY_DESK_LINE_SPACING_PERCENT, next.deskLineSpacingPercent)
      .putInt(KEY_DESK_OPACITY_PERCENT, next.deskOpacityPercent)
      .putBoolean(KEY_VARIANT_MEMORY_ENABLED, next.variantMemoryEnabled)
      .putString(KEY_VARIANT_PRESET, next.variantPreset)
      .putString(KEY_CLASSICAL_MODE, next.classicalMode)
      .putBoolean(KEY_ENABLE_NEURAL_RERANKER, next.enableNeuralReranker)
      .putBoolean(KEY_GLM_WIFI_ONLY_DOWNLOAD, next.glmWifiOnlyDownload)
      .putLong(KEY_GLM_RELOAD_EPOCH, next.glmReloadEpoch)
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
    val norm = normalizeKeyboardMode(mode)
    prefs(context).edit().putString(KEY_INITIAL_MODE, norm).apply()
  }

  fun savePerAppDeskMode(context: Context, packageName: String, mode: String): RuhiImeSettings =
    update(context) { cur ->
      val pkg = packageName.trim()
      if (pkg.isEmpty()) {
        cur.copy(deskDisplayMode = mode)
      } else {
        cur.copy(perAppDeskModes = cur.perAppDeskModes + (pkg to mode))
      }
    }

  fun savePerAppSendStrategy(
    context: Context,
    packageName: String,
    strategyId: String,
  ): RuhiImeSettings =
    update(context) { cur ->
      val pkg = packageName.trim()
      val st = org.ruhos.ruhi.ime.service.HardwareSendStrategy.fromId(strategyId)
      if (pkg.isEmpty()) {
        cur.copy(hardwareSendStrategy = st.id)
      } else if (st == org.ruhos.ruhi.ime.service.HardwareSendStrategy.AUTO) {
        cur.copy(perAppSendStrategies = cur.perAppSendStrategies - pkg)
      } else {
        cur.copy(perAppSendStrategies = cur.perAppSendStrategies + (pkg to st.id))
      }
    }

  fun clearPerAppDeskModes(context: Context): RuhiImeSettings =
    update(context) { it.copy(perAppDeskModes = emptyMap()) }

  fun clearPerAppSendStrategies(context: Context): RuhiImeSettings =
    update(context) { it.copy(perAppSendStrategies = emptyMap()) }
}
