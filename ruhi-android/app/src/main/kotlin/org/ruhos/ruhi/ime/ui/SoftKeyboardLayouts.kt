package org.ruhos.ruhi.ime.ui

import org.ruhos.ruhi.ime.config.RuhiImeSettings

enum class SoftPanelMode {
  ALPHA,
  SYMBOLS,
  NUMPAD,
  EDIT,
  CLIPBOARD,
  EMOJI,
}

enum class SoftKeyActionKind {
  ENGINE_KEY,
  DIRECT_TEXT,
  TOGGLE_MODE,
  SWITCH_TO_SYMBOLS,
  SWITCH_TO_ALPHA,
  SWITCH_TO_NUMPAD,
  SWITCH_TO_EDIT,
  SWITCH_TO_CLIPBOARD,
  SWITCH_TO_EMOJI,
  SHIFT,
  BACKSPACE,
  ENTER,
  TAB,
  UP,
  DOWN,
  LEFT,
  RIGHT,
  HOME,
  END,
  TOGGLE_SELECT,
  SELECT_ALL,
  COPY,
  CUT,
  PASTE,
  NEWLINE,
}

enum class SoftShiftState {
  OFF,
  ONCE,
  LOCKED,
}

data class SoftKeySpec(
  val label: String,
  val subLabel: String = "",
  val payload: String = "",
  val action: SoftKeyActionKind = SoftKeyActionKind.ENGINE_KEY,
  val weight: Float = 1f,
  val isAccent: Boolean = false,
  val isFunction: Boolean = false,
  val isLarge: Boolean = false,
  val isRepeatable: Boolean = false,
  val useDiagonalCorners: Boolean = false,
  val useQuadCorners: Boolean = false,
  val highlightSubLabel: Boolean = false,
  val opticalPadStartWeight: Float = 0f,
  val opticalPadEndWeight: Float = 0f,
)

data class AutoKeycapFontSpec(
  val enSp: Float,
  val bopoSp: Float,
  val toneSp: Float,
  val neutralToneSp: Float,
)

data class SoftKeyboardGrid(
  val utilityRow: List<SoftKeySpec>,
  val mainRows: List<List<SoftKeySpec>>,
  val isFourAlphaRows: Boolean,
  val rowStartSpacerWeights: List<Float> = emptyList(),
  val rowEndSpacerWeights: List<Float> = emptyList(),
)

data class SoftKeyboardMetrics(
  val isCompactLandscape: Boolean,
  val utilityRowHeightDp: Int,
  val mainRowHeightDp: Int,
  val rowVerticalGapDp: Int,
  val keyHorizontalGapWideDp: Int,
  val keyHorizontalGapNormalDp: Int,
  val boardSidePaddingDp: Int,
  val boardTopPaddingDp: Int,
  val boardBottomPaddingDp: Int,
  val daikienFontSp: Float,
  val normalKeyFontSp: Float,
  val largeKeyFontSp: Float,
  val utilityFontSp: Float,
  val showKeyPreviewPopup: Boolean,
  val totalEstimatedHeightDp: Int,
  val boardWidthDp: Int = 360,
)

object SoftKeyboardMetricsCalculator {
  fun compute(
    screenWidthDp: Int,
    screenHeightDp: Int,
    isLandscape: Boolean,
    heightScale: String,
    isFourAlphaRows: Boolean,
  ): SoftKeyboardMetrics {
    val isCompactLandscape = isLandscape || screenHeightDp < 480
    val numMainRows = if (isFourAlphaRows) 5 else 4

    if (!isCompactLandscape) {
      val boardSidePaddingDp = 2
      val boardTopPaddingDp = 4
      val boardBottomPaddingDp = 5
      val rowVerticalGapDp = 4
      val keyHorizontalGapWideDp = 2
      val keyHorizontalGapNormalDp = 3
      val showKeyPreviewPopup = true

      val utilityRowHeightDp =
        when (heightScale) {
          "compact" -> 30
          "tall" -> 38
          else -> 34
        }

      var mainRowHeightDp =
        if (isFourAlphaRows) {
          when (heightScale) {
            "compact" -> 46
            "tall" -> 58
            else -> 52
          }
        } else {
          when (heightScale) {
            "compact" -> 52
            "tall" -> 64
            else -> 58
          }
        }

      val maxBudgetDp = (screenHeightDp * 0.48f).toInt().coerceAtLeast(220)
      val fixedChrome =
        utilityRowHeightDp + numMainRows * rowVerticalGapDp + boardTopPaddingDp + boardBottomPaddingDp
      if (fixedChrome + numMainRows * mainRowHeightDp > maxBudgetDp) {
        mainRowHeightDp = ((maxBudgetDp - fixedChrome) / numMainRows).coerceAtLeast(38)
      }

      val totalEstimatedHeightDp =
        boardTopPaddingDp +
          utilityRowHeightDp +
          numMainRows * rowVerticalGapDp +
          numMainRows * mainRowHeightDp +
          boardBottomPaddingDp

      return SoftKeyboardMetrics(
        isCompactLandscape = false,
        utilityRowHeightDp = utilityRowHeightDp,
        mainRowHeightDp = mainRowHeightDp,
        rowVerticalGapDp = rowVerticalGapDp,
        keyHorizontalGapWideDp = keyHorizontalGapWideDp,
        keyHorizontalGapNormalDp = keyHorizontalGapNormalDp,
        boardSidePaddingDp = boardSidePaddingDp,
        boardTopPaddingDp = boardTopPaddingDp,
        boardBottomPaddingDp = boardBottomPaddingDp,
        daikienFontSp = 21f,
        normalKeyFontSp = 18.5f,
        largeKeyFontSp = 23f,
        utilityFontSp = 11.5f,
        showKeyPreviewPopup = showKeyPreviewPopup,
        totalEstimatedHeightDp = totalEstimatedHeightDp,
        boardWidthDp = screenWidthDp,
      )
    }

    val boardSidePaddingDp = (screenWidthDp * 0.05f).toInt().coerceIn(14, 52)
    val boardTopPaddingDp = 2
    val boardBottomPaddingDp = 3
    val rowVerticalGapDp = 2
    val keyHorizontalGapWideDp = 3
    val keyHorizontalGapNormalDp = 4
    val showKeyPreviewPopup = false

    val maxBudgetDp = (screenHeightDp * 0.46f).toInt().coerceIn(132, 210)
    val utilityRowHeightDp = if (maxBudgetDp >= 180) 24 else 22
    val fixedChrome =
      utilityRowHeightDp + numMainRows * rowVerticalGapDp + boardTopPaddingDp + boardBottomPaddingDp
    val rawMain = (maxBudgetDp - fixedChrome) / numMainRows
    val scaleOffset =
      when (heightScale) {
        "compact" -> -2
        "tall" -> 2
        else -> 0
      }
    var mainRowHeightDp = (rawMain + scaleOffset).coerceIn(24, if (isFourAlphaRows) 36 else 44)
    if (fixedChrome + numMainRows * mainRowHeightDp > maxBudgetDp) {
      mainRowHeightDp = ((maxBudgetDp - fixedChrome) / numMainRows).coerceAtLeast(24)
    }

    val totalEstimatedHeightDp =
      boardTopPaddingDp +
        utilityRowHeightDp +
        numMainRows * rowVerticalGapDp +
        numMainRows * mainRowHeightDp +
        boardBottomPaddingDp

    return SoftKeyboardMetrics(
      isCompactLandscape = true,
      utilityRowHeightDp = utilityRowHeightDp,
      mainRowHeightDp = mainRowHeightDp,
      rowVerticalGapDp = rowVerticalGapDp,
      keyHorizontalGapWideDp = keyHorizontalGapWideDp,
      keyHorizontalGapNormalDp = keyHorizontalGapNormalDp,
      boardSidePaddingDp = boardSidePaddingDp,
      boardTopPaddingDp = boardTopPaddingDp,
      boardBottomPaddingDp = boardBottomPaddingDp,
      daikienFontSp = 15f,
      normalKeyFontSp = 14.5f,
      largeKeyFontSp = 17f,
      utilityFontSp = 10.5f,
      showKeyPreviewPopup = showKeyPreviewPopup,
      totalEstimatedHeightDp = totalEstimatedHeightDp,
      boardWidthDp = screenWidthDp,
    )
  }

  fun computeForcedRotated(
    rotatedWidthDp: Int,
    rotatedAvailHeightDp: Int,
    heightScale: String,
    isFourAlphaRows: Boolean,
  ): SoftKeyboardMetrics {
    val numMainRows = if (isFourAlphaRows) 5 else 4
    val boardSidePaddingDp = 2
    val boardTopPaddingDp = 2
    val boardBottomPaddingDp = 4
    val rowVerticalGapDp = 3
    val keyHorizontalGapWideDp = 2
    val keyHorizontalGapNormalDp = 2
    val showKeyPreviewPopup = false

    val maxBudgetDp = (rotatedAvailHeightDp * 0.72f).toInt().coerceIn(210, 310)
    val utilityRowHeightDp =
      when (heightScale) {
        "compact" -> 26
        "tall" -> 32
        else -> 28
      }
    val fixedChrome =
      utilityRowHeightDp + numMainRows * rowVerticalGapDp + boardTopPaddingDp + boardBottomPaddingDp
    val rawMain = (maxBudgetDp - fixedChrome) / numMainRows
    val scaleOffset =
      when (heightScale) {
        "compact" -> -3
        "tall" -> 4
        else -> 0
      }
    var mainRowHeightDp = (rawMain + scaleOffset).coerceIn(30, if (isFourAlphaRows) 52 else 62)
    if (fixedChrome + numMainRows * mainRowHeightDp > maxBudgetDp) {
      mainRowHeightDp = ((maxBudgetDp - fixedChrome) / numMainRows).coerceAtLeast(30)
    }

    val totalEstimatedHeightDp =
      boardTopPaddingDp +
        utilityRowHeightDp +
        numMainRows * rowVerticalGapDp +
        numMainRows * mainRowHeightDp +
        boardBottomPaddingDp

    return SoftKeyboardMetrics(
      isCompactLandscape = true,
      utilityRowHeightDp = utilityRowHeightDp,
      mainRowHeightDp = mainRowHeightDp,
      rowVerticalGapDp = rowVerticalGapDp,
      keyHorizontalGapWideDp = keyHorizontalGapWideDp,
      keyHorizontalGapNormalDp = keyHorizontalGapNormalDp,
      boardSidePaddingDp = boardSidePaddingDp,
      boardTopPaddingDp = boardTopPaddingDp,
      boardBottomPaddingDp = boardBottomPaddingDp,
      daikienFontSp = 22f,
      normalKeyFontSp = 19.5f,
      largeKeyFontSp = 23f,
      utilityFontSp = 12f,
      showKeyPreviewPopup = showKeyPreviewPopup,
      totalEstimatedHeightDp = totalEstimatedHeightDp,
      boardWidthDp = rotatedWidthDp,
    )
  }

  fun computeLandscapeSplit(
    panelWidthDp: Int,
    availHeightDp: Int,
    heightScale: String,
    isFourAlphaRows: Boolean,
  ): SoftKeyboardMetrics {
    val numMainRows = if (isFourAlphaRows) 5 else 4
    val boardSidePaddingDp = 4
    val boardTopPaddingDp = 4
    val boardBottomPaddingDp = 4
    val rowVerticalGapDp = 3
    val keyHorizontalGapWideDp = 2
    val keyHorizontalGapNormalDp = 3
    val showKeyPreviewPopup = false

    val safeAvailH = availHeightDp.coerceAtLeast(180)
    val maxBudgetDp =
      (safeAvailH * 0.90f)
        .toInt()
        .coerceAtMost(safeAvailH - 2)
        .coerceAtLeast(160)
    val utilityRowHeightDp =
      when (heightScale) {
        "compact" -> 24
        "tall" -> 30
        else -> 27
      }
    val fixedChrome =
      utilityRowHeightDp + numMainRows * rowVerticalGapDp + boardTopPaddingDp + boardBottomPaddingDp
    val rawMain = (maxBudgetDp - fixedChrome) / numMainRows
    val scaleOffset =
      when (heightScale) {
        "compact" -> -3
        "tall" -> 3
        else -> 0
      }
    var mainRowHeightDp = (rawMain + scaleOffset).coerceIn(24, if (isFourAlphaRows) 50 else 58)
    if (fixedChrome + numMainRows * mainRowHeightDp > maxBudgetDp) {
      mainRowHeightDp = ((maxBudgetDp - fixedChrome) / numMainRows).coerceAtLeast(22)
    }

    val totalEstimatedHeightDp =
      boardTopPaddingDp +
        utilityRowHeightDp +
        numMainRows * rowVerticalGapDp +
        numMainRows * mainRowHeightDp +
        boardBottomPaddingDp

    return SoftKeyboardMetrics(
      isCompactLandscape = true,
      utilityRowHeightDp = utilityRowHeightDp,
      mainRowHeightDp = mainRowHeightDp,
      rowVerticalGapDp = rowVerticalGapDp,
      keyHorizontalGapWideDp = keyHorizontalGapWideDp,
      keyHorizontalGapNormalDp = keyHorizontalGapNormalDp,
      boardSidePaddingDp = boardSidePaddingDp,
      boardTopPaddingDp = boardTopPaddingDp,
      boardBottomPaddingDp = boardBottomPaddingDp,
      daikienFontSp = if (mainRowHeightDp >= 42) 19f else 17f,
      normalKeyFontSp = if (mainRowHeightDp >= 42) 17f else 15.5f,
      largeKeyFontSp = if (mainRowHeightDp >= 42) 21f else 19f,
      utilityFontSp = 11f,
      showKeyPreviewPopup = showKeyPreviewPopup,
      totalEstimatedHeightDp = totalEstimatedHeightDp,
      boardWidthDp = panelWidthDp,
    )
  }

  fun resolveBottomInsetPx(
    visibleNavBottomPx: Int,
    stableNavBottomPx: Int,
    displayCutoutBottomPx: Int,
  ): Int =
    maxOf(
      visibleNavBottomPx.coerceAtLeast(0),
      stableNavBottomPx.coerceAtLeast(0),
      displayCutoutBottomPx.coerceAtLeast(0),
    )
}

object SoftKeyboardLayouts {

  fun computeAutoDiagonalKeycapFonts(
    mainRowHeightDp: Int,
    enTopLeft: Boolean,
    enScalePercent: Int = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
    bopoScalePercent: Int = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
  ): AutoKeycapFontSpec {
    val rowH = mainRowHeightDp.toFloat().coerceAtLeast(24f)
    val enMul =
      enScalePercent.coerceIn(
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      ) / 100f
    val bopoMul =
      bopoScalePercent.coerceIn(
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      ) / 100f
    val baseEn = (rowH * (if (enTopLeft) 0.30f else 0.27f)).coerceIn(9.5f, 16f)
    val baseBopo = (rowH * (if (enTopLeft) 0.39f else 0.36f)).coerceIn(12f, 20f)
    val baseTone = (rowH * 0.48f).coerceIn(15f, 26f)
    val baseNeutralTone = (rowH * 0.54f).coerceIn(16f, 28f)
    return AutoKeycapFontSpec(
      enSp = (baseEn * enMul).coerceIn(6f, 44f),
      bopoSp = (baseBopo * bopoMul).coerceIn(7f, 48f),
      toneSp = (baseTone * bopoMul).coerceIn(9f, 56f),
      neutralToneSp = (baseNeutralTone * bopoMul).coerceIn(10f, 60f),
    )
  }

  fun computeQuadCornerKeycapFonts(
    mainRowHeightDp: Int,
    @Suppress("UNUSED_PARAMETER") bopoCount: Int,
    enScalePercent: Int = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
    bopoScalePercent: Int = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
    boardWidthDp: Int = 360,
  ): AutoKeycapFontSpec {
    val rowH = mainRowHeightDp.toFloat().coerceAtLeast(28f)
    val safeBoardW = boardWidthDp.toFloat().coerceAtLeast(280f)
    val row9InnerW = ((safeBoardW - 4f) / 9f - 7f).coerceAtLeast(22f)
    val row10InnerW = ((safeBoardW - 4f) / 10f - 7f).coerceAtLeast(20f)
    val enMul =
      enScalePercent.coerceIn(
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      ) / 100f
    val bopoMul =
      bopoScalePercent.coerceIn(
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      ) / 100f
    val baseEn = minOf(rowH * 0.25f, row10InnerW * 0.44f).coerceIn(10f, 15.5f)
    val baseBopo = minOf(rowH * 0.24f, (row9InnerW * 0.88f) / 2.12f).coerceIn(9.5f, 14.5f)
    val baseTone = (baseBopo * 1.28f).coerceIn(12f, 22f)
    val baseNeutralTone = (baseBopo * 1.45f).coerceIn(13f, 24f)
    return AutoKeycapFontSpec(
      enSp = (baseEn * enMul).coerceIn(7f, 44f),
      bopoSp = (baseBopo * bopoMul).coerceIn(6.5f, 44f),
      toneSp = (baseTone * bopoMul).coerceIn(9f, 48f),
      neutralToneSp = (baseNeutralTone * bopoMul).coerceIn(10f, 52f),
    )
  }

  fun isIconActionLabel(label: String): Boolean =
    label in setOf("▲", "▼", "◀", "▶", "⌫", "↵", "⇧", "⇪")

  fun resolveSemanticKeyFontDp(
    spec: SoftKeySpec,
    metrics: SoftKeyboardMetrics,
    isUtilityRow: Boolean,
    isAutoDaikienSubKey: Boolean,
    isDaikienChar: Boolean,
    funcScalePercent: Int = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
  ): Float {
    val funcMul =
      funcScalePercent.coerceIn(
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      ) / 100f
    return when {
      isUtilityRow -> (metrics.utilityFontSp * funcMul).coerceIn(7.5f, 26f)
      spec.isLarge -> metrics.largeKeyFontSp
      spec.label == "↵" -> ((if (metrics.isCompactLandscape) 18.5f else 23.5f) * funcMul).coerceIn(11f, 42f)
      isIconActionLabel(spec.label) -> ((if (metrics.isCompactLandscape) 15.5f else 19.5f) * funcMul).coerceIn(10f, 38f)
      spec.action == SoftKeyActionKind.SWITCH_TO_EMOJI -> ((if (metrics.isCompactLandscape) 15.5f else 18.5f) * funcMul).coerceIn(10f, 36f)
      spec.isFunction || spec.payload == " " -> ((if (metrics.isCompactLandscape) 13.5f else 16.5f) * funcMul).coerceIn(8.5f, 36f)
      isAutoDaikienSubKey -> if (metrics.isCompactLandscape) 11.5f else 14.5f
      isDaikienChar -> metrics.daikienFontSp
      spec.subLabel.isNotEmpty() -> if (metrics.isCompactLandscape) 13f else 15.5f
      else -> metrics.normalKeyFontSp
    }
  }

  fun utilityRow(activePanel: SoftPanelMode = SoftPanelMode.ALPHA): List<SoftKeySpec> =
    listOf(
      SoftKeySpec(
        label = "九宮",
        action = SoftKeyActionKind.SWITCH_TO_NUMPAD,
        weight = 0.94f,
        isAccent = activePanel == SoftPanelMode.NUMPAD,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "編輯",
        action = SoftKeyActionKind.SWITCH_TO_EDIT,
        weight = 0.94f,
        isAccent = activePanel == SoftPanelMode.EDIT,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "剪貼",
        action = SoftKeyActionKind.SWITCH_TO_CLIPBOARD,
        weight = 0.94f,
        isAccent = activePanel == SoftPanelMode.CLIPBOARD,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "↑頭碼",
        action = SoftKeyActionKind.UP,
        weight = 1.18f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "↓選字",
        action = SoftKeyActionKind.DOWN,
        weight = 1.18f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "Tab",
        action = SoftKeyActionKind.TAB,
        weight = 0.94f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "換行",
        payload = "",
        action = SoftKeyActionKind.NEWLINE,
        weight = 0.94f,
        isFunction = true,
      ),
    )

  private fun chineseBadgeLabel(activeChineseMode: String): String =
    when (activeChineseMode) {
      "auto" -> "通"
      "standard" -> "注"
      "et26" -> "倚"
      "pinyin" -> "拼"
      else -> "許"
    }

  private fun chineseBottomActionRow(): List<SoftKeySpec> =
    listOf(
      SoftKeySpec(
        label = "123",
        action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
        weight = 1.2f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "😊",
        action = SoftKeyActionKind.SWITCH_TO_EMOJI,
        weight = 1.0f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "歐",
        action = SoftKeyActionKind.TOGGLE_MODE,
        weight = 1.1f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "，",
        payload = "，",
        action = SoftKeyActionKind.DIRECT_TEXT,
        weight = 0.95f,
      ),
      SoftKeySpec(
        label = "空白 / 一聲",
        payload = " ",
        action = SoftKeyActionKind.ENGINE_KEY,
        weight = 2.6f,
      ),
      SoftKeySpec(
        label = "。",
        payload = "。",
        action = SoftKeyActionKind.DIRECT_TEXT,
        weight = 0.95f,
      ),
      SoftKeySpec(
        label = "↵",
        action = SoftKeyActionKind.ENTER,
        weight = 1.5f,
        isAccent = true,
        isFunction = true,
      ),
    )

  private fun daikienKey(symbol: String, key: String, isAccent: Boolean = false): SoftKeySpec =
    SoftKeySpec(
      label = symbol,
      subLabel = "",
      payload = key,
      action = SoftKeyActionKind.ENGINE_KEY,
      isAccent = isAccent,
    )

  private fun buildStandardGrid(activePanel: SoftPanelMode = SoftPanelMode.ALPHA): SoftKeyboardGrid {
    val row1 =
      listOf(
        daikienKey("ㄅ", "1"),
        daikienKey("ㄉ", "2"),
        daikienKey("ˇ", "3", isAccent = true),
        daikienKey("ˋ", "4", isAccent = true),
        daikienKey("ㄓ", "5"),
        daikienKey("ˊ", "6", isAccent = true),
        daikienKey("˙", "7", isAccent = true),
        daikienKey("ㄚ", "8"),
        daikienKey("ㄞ", "9"),
        daikienKey("ㄢ", "0"),
        daikienKey("ㄦ", "-"),
      )
    val row2 =
      listOf(
        daikienKey("ㄆ", "q"),
        daikienKey("ㄊ", "w"),
        daikienKey("ㄍ", "e"),
        daikienKey("ㄐ", "r"),
        daikienKey("ㄔ", "t"),
        daikienKey("ㄗ", "y"),
        daikienKey("ㄧ", "u"),
        daikienKey("ㄛ", "i"),
        daikienKey("ㄟ", "o"),
        daikienKey("ㄣ", "p"),
      )
    val row3 =
      listOf(
        daikienKey("ㄇ", "a"),
        daikienKey("ㄋ", "s"),
        daikienKey("ㄎ", "d"),
        daikienKey("ㄑ", "f"),
        daikienKey("ㄕ", "g"),
        daikienKey("ㄘ", "h"),
        daikienKey("ㄨ", "j"),
        daikienKey("ㄜ", "k"),
        daikienKey("ㄠ", "l"),
        daikienKey("ㄤ", ";"),
      )
    val row4 =
      listOf(
        daikienKey("ㄈ", "z"),
        daikienKey("ㄌ", "x"),
        daikienKey("ㄏ", "c"),
        daikienKey("ㄒ", "v"),
        daikienKey("ㄖ", "b"),
        daikienKey("ㄙ", "n"),
        daikienKey("ㄩ", "m"),
        daikienKey("ㄝ", ","),
        daikienKey("ㄡ", "."),
        daikienKey("ㄥ", "/"),
      )
    val row5 =
      listOf(
        SoftKeySpec(
          label = "123",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.30f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "😊",
          action = SoftKeyActionKind.SWITCH_TO_EMOJI,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "歐",
          action = SoftKeyActionKind.TOGGLE_MODE,
          weight = 1.1f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "，",
          payload = "，",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 0.95f,
        ),
        SoftKeySpec(
          label = "空白 / 一聲",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.35f,
        ),
        SoftKeySpec(
          label = "。",
          payload = "。",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 0.95f,
        ),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.25f,
          isFunction = true,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.4f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, row4, row5),
      isFourAlphaRows = true,
    )
  }

  private fun daikienAutoKey(
    symbol: String,
    qwertySub: String,
    key: String,
    isAccent: Boolean = false,
    shifted: Boolean = false,
    weight: Float = 1f,
    opticalPadStartWeight: Float = 0f,
    opticalPadEndWeight: Float = 0f,
  ): SoftKeySpec {
    val isAsciiLetter = key.length == 1 && key[0] in 'a'..'z'
    val effPayload = if (shifted && isAsciiLetter) key.uppercase() else key
    return SoftKeySpec(
      label = symbol,
      subLabel = qwertySub,
      payload = effPayload,
      action = SoftKeyActionKind.ENGINE_KEY,
      weight = weight,
      isAccent = isAccent,
      useDiagonalCorners = true,
      highlightSubLabel = shifted && isAsciiLetter,
      opticalPadStartWeight = opticalPadStartWeight,
      opticalPadEndWeight = opticalPadEndWeight,
    )
  }

  private fun buildAutoStandardGrid(
    shiftState: SoftShiftState,
    activePanel: SoftPanelMode = SoftPanelMode.ALPHA,
  ): SoftKeyboardGrid {
    val shifted = shiftState != SoftShiftState.OFF
    val row1 =
      listOf(
        daikienAutoKey("ㄅ", "1", "1", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄉ", "2", "2", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ˇ", "3", "3", isAccent = true, shifted = shifted, weight = 1.00f),
        daikienAutoKey("ˋ", "4", "4", isAccent = true, shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄓ", "5", "5", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ˊ", "6", "6", isAccent = true, shifted = shifted, weight = 1.00f),
        daikienAutoKey("˙", "7", "7", isAccent = true, shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄚ", "8", "8", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄞ", "9", "9", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄢ", "0", "0", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄦ", "-", "-", shifted = shifted, weight = 1.00f),
      )
    val row2 =
      listOf(
        daikienAutoKey("ㄆ", "Q", "q", shifted = shifted, weight = 1.30f, opticalPadStartWeight = 0.25f),
        daikienAutoKey("ㄊ", "W", "w", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄍ", "E", "e", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄐ", "R", "r", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄔ", "T", "t", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄗ", "Y", "y", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄧ", "U", "u", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄛ", "I", "i", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄟ", "O", "o", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄣ", "P", "p", shifted = shifted, weight = 1.30f, opticalPadEndWeight = 0.25f),
      )
    val row3 =
      listOf(
        daikienAutoKey("ㄇ", "A", "a", shifted = shifted, weight = 1.50f, opticalPadStartWeight = 0.45f),
        daikienAutoKey("ㄋ", "S", "s", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄎ", "D", "d", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄑ", "F", "f", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄕ", "G", "g", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄘ", "H", "h", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄨ", "J", "j", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄜ", "K", "k", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄠ", "L", "l", shifted = shifted, weight = 1.05f),
        daikienAutoKey("ㄤ", ";", ";", shifted = shifted, weight = 1.10f, opticalPadEndWeight = 0.05f),
      )
    val row4 =
      listOf(
        SoftKeySpec(
          label = "⇧",
          action = SoftKeyActionKind.SHIFT,
          weight = 1.00f,
          isAccent = shifted,
          isFunction = true,
        ),
        daikienAutoKey("ㄈ", "Z", "z", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄌ", "X", "x", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄏ", "C", "c", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄒ", "V", "v", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄖ", "B", "b", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄙ", "N", "n", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄩ", "M", "m", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄝ", ",", ",", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄡ", ".", ".", shifted = shifted, weight = 1.00f),
        daikienAutoKey("ㄥ", "/", "/", shifted = shifted, weight = 1.00f),
      )
    val row5 = buildStandardGrid(activePanel).mainRows[4]
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, row4, row5),
      isFourAlphaRows = true,
    )
  }

  private fun bopoHintKey(letter: String, hint: String): SoftKeySpec =
    SoftKeySpec(
      label = letter.uppercase(),
      subLabel = hint,
      payload = letter.lowercase(),
      action = SoftKeyActionKind.ENGINE_KEY,
      useQuadCorners = true,
    )

  private fun buildHsuGrid(activePanel: SoftPanelMode = SoftPanelMode.ALPHA): SoftKeyboardGrid {
    val row1 =
      listOf(
        bopoHintKey("q", ""),
        bopoHintKey("w", "ㄠ"),
        bopoHintKey("e", "ㄧㄝ"),
        bopoHintKey("r", "ㄖㄚ"),
        bopoHintKey("t", "ㄊ"),
        bopoHintKey("y", "ㄚ"),
        bopoHintKey("u", "ㄩ"),
        bopoHintKey("i", "ㄞ"),
        bopoHintKey("o", "ㄡ"),
        bopoHintKey("p", "ㄆ"),
      )
    val row2 =
      listOf(
        bopoHintKey("a", "ㄘㄟ"),
        bopoHintKey("s", "ㄙ˙"),
        bopoHintKey("d", "ㄉˊ"),
        bopoHintKey("f", "ㄈˇ"),
        bopoHintKey("g", "ㄍㄐㄜ"),
        bopoHintKey("h", "ㄏㄛ"),
        bopoHintKey("j", "ㄐˋㄓ"),
        bopoHintKey("k", "ㄎㄤ"),
        bopoHintKey("l", "ㄌㄦㄥ"),
      )
    val row3 =
      listOf(
        bopoHintKey("z", "ㄗ"),
        bopoHintKey("x", "ㄨ"),
        bopoHintKey("c", "ㄒㄕ"),
        bopoHintKey("v", "ㄑㄔ"),
        bopoHintKey("b", "ㄅ"),
        bopoHintKey("n", "ㄋㄣ"),
        bopoHintKey("m", "ㄇㄢ"),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.5f,
          isFunction = true,
          isRepeatable = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, chineseBottomActionRow()),
      isFourAlphaRows = false,
    )
  }

  private fun buildEt26Grid(activePanel: SoftPanelMode = SoftPanelMode.ALPHA): SoftKeyboardGrid {
    val row1 =
      listOf(
        bopoHintKey("q", "ㄔㄟ"),
        bopoHintKey("w", "ㄕㄝ"),
        bopoHintKey("e", "ㄧ"),
        bopoHintKey("r", "ㄖㄜ"),
        bopoHintKey("t", "ㄊㄤ"),
        bopoHintKey("y", ""),
        bopoHintKey("u", "ㄨ"),
        bopoHintKey("i", "ㄩㄞ"),
        bopoHintKey("o", "ㄛ"),
        bopoHintKey("p", "ㄆ"),
      )
    val row2 =
      listOf(
        bopoHintKey("a", "ㄘㄚ"),
        bopoHintKey("s", "ㄙ"),
        bopoHintKey("d", "ㄉˇ"),
        bopoHintKey("f", "ㄈˊ"),
        bopoHintKey("g", "ㄐ"),
        bopoHintKey("h", "ㄏㄦ"),
        bopoHintKey("j", "ㄓˋ"),
        bopoHintKey("k", "ㄎ˙"),
        bopoHintKey("l", "ㄌㄥ"),
      )
    val row3 =
      listOf(
        bopoHintKey("z", "ㄗㄠ"),
        bopoHintKey("x", "ㄒㄡ"),
        bopoHintKey("c", "ㄑ"),
        bopoHintKey("v", "ㄍ"),
        bopoHintKey("b", "ㄅ"),
        bopoHintKey("n", "ㄋㄣ"),
        bopoHintKey("m", "ㄇㄢ"),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.5f,
          isFunction = true,
          isRepeatable = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, chineseBottomActionRow()),
      isFourAlphaRows = false,
    )
  }

  private fun englishLetterKey(letter: String, shifted: Boolean): SoftKeySpec {
    val ch = if (shifted) letter.uppercase() else letter.lowercase()
    return SoftKeySpec(
      label = ch,
      payload = ch,
      action = SoftKeyActionKind.ENGINE_KEY,
    )
  }

  private fun buildPinyinGrid(activePanel: SoftPanelMode = SoftPanelMode.ALPHA): SoftKeyboardGrid {
    val row1 = listOf("q", "w", "e", "r", "t", "y", "u", "i", "o", "p").map {
      englishLetterKey(it, false)
    }
    val row2 = listOf("a", "s", "d", "f", "g", "h", "j", "k", "l").map {
      englishLetterKey(it, false)
    }
    val row3 =
      buildList {
        listOf("z", "x", "c", "v", "b", "n", "m").forEach { add(englishLetterKey(it, false)) }
        add(englishLetterKey("'", false))
        add(
          SoftKeySpec(
            label = "⌫",
            action = SoftKeyActionKind.BACKSPACE,
            weight = 1.5f,
            isFunction = true,
            isRepeatable = true,
          )
        )
      }
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, chineseBottomActionRow()),
      isFourAlphaRows = false,
    )
  }

  private fun buildEnglishGrid(
    activeChineseMode: String,
    shiftState: SoftShiftState,
    activePanel: SoftPanelMode = SoftPanelMode.ALPHA,
  ): SoftKeyboardGrid {
    val shifted = shiftState != SoftShiftState.OFF
    val row1 = listOf("q", "w", "e", "r", "t", "y", "u", "i", "o", "p").map {
      englishLetterKey(it, shifted)
    }
    val row2 = listOf("a", "s", "d", "f", "g", "h", "j", "k", "l").map {
      englishLetterKey(it, shifted)
    }
    val row3 =
      buildList {
        add(
          SoftKeySpec(
            label = "⇧",
            action = SoftKeyActionKind.SHIFT,
            weight = 1.4f,
            isAccent = shifted,
            isFunction = true,
          )
        )
        listOf("z", "x", "c", "v", "b", "n", "m").forEach { add(englishLetterKey(it, shifted)) }
        add(
          SoftKeySpec(
            label = "⌫",
            action = SoftKeyActionKind.BACKSPACE,
            weight = 1.4f,
            isFunction = true,
            isRepeatable = true,
          )
        )
      }
    val row4 =
      listOf(
        SoftKeySpec(
          label = "123",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = chineseBadgeLabel(activeChineseMode),
          action = SoftKeyActionKind.TOGGLE_MODE,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "Tab",
          action = SoftKeyActionKind.TAB,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "Space",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.8f,
        ),
        SoftKeySpec(
          label = ".",
          payload = ".",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 0.9f,
        ),
        SoftKeySpec(
          label = "😊",
          action = SoftKeyActionKind.SWITCH_TO_EMOJI,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.5f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  private fun directKey(ch: String): SoftKeySpec =
    SoftKeySpec(label = ch, payload = ch, action = SoftKeyActionKind.DIRECT_TEXT)

  private fun buildSymbolsGrid(
    symbolPage: Int,
    activePanel: SoftPanelMode = SoftPanelMode.SYMBOLS,
  ): SoftKeyboardGrid {
    val page2 = symbolPage == 2
    val row1 =
      (if (page2) listOf("!", "@", "#", "$", "%", "^", "&", "*", "(", ")")
      else listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0"))
        .map(::directKey)
    val row2 =
      (if (page2) listOf("-", "_", "=", "+", "[", "]", "{", "}", "\\", "|")
      else listOf("，", "。", "、", "；", "：", "？", "！", "「", "」", "『"))
        .map(::directKey)
    val row3Items =
      if (page2) listOf("<", ">", "'", "\"", "~", "`", "·", "、", "；")
      else listOf("』", "（", "）", "—", "…", "～", "@", "#", "/")
    val row3 =
      buildList {
        row3Items.forEach { add(directKey(it)) }
        add(
          SoftKeySpec(
            label = "⌫",
            action = SoftKeyActionKind.BACKSPACE,
            weight = 1.4f,
            isFunction = true,
            isRepeatable = true,
          )
        )
      }
    val row4 =
      listOf(
        SoftKeySpec(
          label = if (page2) "123" else "更多",
          payload = if (page2) "1" else "2",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.25f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "返回",
          action = SoftKeyActionKind.SWITCH_TO_ALPHA,
          weight = 1.25f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "😊",
          action = SoftKeyActionKind.SWITCH_TO_EMOJI,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = ",",
          payload = ",",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 0.95f,
        ),
        SoftKeySpec(
          label = "空白",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.2f,
        ),
        SoftKeySpec(
          label = ".",
          payload = ".",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 0.95f,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.5f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(activePanel),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  private fun numpadDigitKey(digit: String, weight: Float = 1.35f): SoftKeySpec =
    SoftKeySpec(
      label = digit,
      payload = digit,
      action = SoftKeyActionKind.DIRECT_TEXT,
      weight = weight,
      isLarge = true,
    )

  private fun numpadOpKey(op: String, weight: Float = 0.9f): SoftKeySpec =
    SoftKeySpec(
      label = op,
      payload = op,
      action = SoftKeyActionKind.DIRECT_TEXT,
      weight = weight,
      isFunction = true,
    )

  fun buildNumpadGrid(): SoftKeyboardGrid {
    val row1 =
      listOf(
        numpadOpKey("-", 0.9f),
        numpadDigitKey("1"),
        numpadDigitKey("2"),
        numpadDigitKey("3"),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.15f,
          isFunction = true,
          isRepeatable = true,
        ),
      )
    val row2 =
      listOf(
        numpadOpKey("+", 0.9f),
        numpadDigitKey("4"),
        numpadDigitKey("5"),
        numpadDigitKey("6"),
        SoftKeySpec(
          label = "空白",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 1.15f,
          isFunction = true,
        ),
      )
    val row3 =
      listOf(
        numpadOpKey("*", 0.9f),
        numpadDigitKey("7"),
        numpadDigitKey("8"),
        numpadDigitKey("9"),
        numpadOpKey("/", 1.15f),
      )
    val row4 =
      listOf(
        SoftKeySpec(
          label = "返回",
          action = SoftKeyActionKind.SWITCH_TO_ALPHA,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = ",",
          payload = ",",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 0.9f,
        ),
        numpadDigitKey("0", 1.6f),
        SoftKeySpec(
          label = ".",
          payload = ".",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 1.1f,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.45f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(SoftPanelMode.NUMPAD),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  fun buildEditGrid(selectionActive: Boolean = false): SoftKeyboardGrid {
    val row1 =
      listOf(
        SoftKeySpec(
          label = "⇤開頭",
          action = SoftKeyActionKind.HOME,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "▲",
          action = SoftKeyActionKind.UP,
          weight = 1.15f,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = "⇥結尾",
          action = SoftKeyActionKind.END,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "全選",
          action = SoftKeyActionKind.SELECT_ALL,
          weight = 1.05f,
          isFunction = true,
        ),
      )
    val row2 =
      listOf(
        SoftKeySpec(
          label = "◀",
          action = SoftKeyActionKind.LEFT,
          weight = 1.1f,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = if (selectionActive) "選取中" else "選取",
          action = SoftKeyActionKind.TOGGLE_SELECT,
          weight = 1.15f,
          isAccent = selectionActive,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "▶",
          action = SoftKeyActionKind.RIGHT,
          weight = 1.1f,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = "複製",
          action = SoftKeyActionKind.COPY,
          weight = 1.05f,
          isFunction = true,
        ),
      )
    val row3 =
      listOf(
        SoftKeySpec(
          label = "剪下",
          action = SoftKeyActionKind.CUT,
          weight = 1.05f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "▼",
          action = SoftKeyActionKind.DOWN,
          weight = 1.15f,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = "貼上",
          action = SoftKeyActionKind.PASTE,
          weight = 1.05f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.05f,
          isFunction = true,
          isRepeatable = true,
        ),
      )
    val row4 =
      listOf(
        SoftKeySpec(
          label = "返回鍵盤",
          action = SoftKeyActionKind.SWITCH_TO_ALPHA,
          weight = 1.6f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "空白",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 1.6f,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.2f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(SoftPanelMode.EDIT),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  fun buildGrid(
    layoutId: String,
    activeChineseMode: String,
    hasBuffer: Boolean,
    shiftState: SoftShiftState,
    symbolPage: Int = 1,
    panelMode: SoftPanelMode = SoftPanelMode.ALPHA,
    selectionActive: Boolean = false,
    autoKeyLayout: String = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
  ): SoftKeyboardGrid {
    @Suppress("UNUSED_VARIABLE")
    val unusedBufferFlag = hasBuffer
    val effectivePanel =
      when (layoutId) {
        "numpad" -> SoftPanelMode.NUMPAD
        "edit" -> SoftPanelMode.EDIT
        "symbols" -> SoftPanelMode.SYMBOLS
        else -> panelMode
      }
    return when (effectivePanel) {
      SoftPanelMode.NUMPAD -> buildNumpadGrid()
      SoftPanelMode.EDIT -> buildEditGrid(selectionActive)
      SoftPanelMode.SYMBOLS -> buildSymbolsGrid(symbolPage, SoftPanelMode.SYMBOLS)
      SoftPanelMode.EMOJI,
      SoftPanelMode.CLIPBOARD,
      SoftPanelMode.ALPHA ->
        when (layoutId) {
          "auto" ->
            if (autoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU) {
              buildHsuGrid(effectivePanel)
            } else {
              buildAutoStandardGrid(shiftState, effectivePanel)
            }
          "standard" -> buildStandardGrid(effectivePanel)
          "et26" -> buildEt26Grid(effectivePanel)
          "pinyin" -> buildPinyinGrid(effectivePanel)
          "english" -> buildEnglishGrid(activeChineseMode, shiftState, effectivePanel)
          else -> buildHsuGrid(effectivePanel)
        }
    }
  }
}
