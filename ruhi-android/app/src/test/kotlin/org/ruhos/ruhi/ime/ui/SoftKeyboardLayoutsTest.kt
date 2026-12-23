package org.ruhos.ruhi.ime.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.ruhos.ruhi.ime.config.RuhiImeSettings

class SoftKeyboardLayoutsTest {

  @Test
  fun standardDaikienCoversAll41BopomofoAndToneKeys() {
    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "standard",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )

    assertTrue(grid.isFourAlphaRows)
    assertEquals(7, grid.utilityRow.size)
    assertEquals(5, grid.mainRows.size)
    assertEquals(11, grid.mainRows[0].size)
    assertEquals(10, grid.mainRows[1].size)
    assertEquals(10, grid.mainRows[2].size)
    assertEquals(10, grid.mainRows[3].size)

    val bopoKeys = grid.mainRows.take(4).flatten()
    assertEquals(41, bopoKeys.size)

    val expectedSymbols =
      setOf(
        "ㄅ", "ㄆ", "ㄇ", "ㄈ",
        "ㄉ", "ㄊ", "ㄋ", "ㄌ",
        "ㄍ", "ㄎ", "ㄏ",
        "ㄐ", "ㄑ", "ㄒ",
        "ㄓ", "ㄔ", "ㄕ", "ㄖ",
        "ㄗ", "ㄘ", "ㄙ",
        "ㄧ", "ㄨ", "ㄩ",
        "ㄚ", "ㄛ", "ㄜ", "ㄝ",
        "ㄞ", "ㄟ", "ㄠ", "ㄡ",
        "ㄢ", "ㄣ", "ㄤ", "ㄥ", "ㄦ",
        "ˇ", "ˋ", "ˊ", "˙",
      )
    assertEquals(expectedSymbols, bopoKeys.map { it.label }.toSet())

    val toneKeys = bopoKeys.filter { it.label in setOf("ˇ", "ˋ", "ˊ", "˙") }
    assertTrue(toneKeys.all { it.isAccent })
    assertEquals("3", toneKeys.first { it.label == "ˇ" }.payload)
    assertEquals("4", toneKeys.first { it.label == "ˋ" }.payload)
    assertEquals("6", toneKeys.first { it.label == "ˊ" }.payload)
    assertEquals("7", toneKeys.first { it.label == "˙" }.payload)

    val bottomRow = grid.mainRows[4]
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.SWITCH_TO_SYMBOLS && it.label == "123" })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "歐" })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.DIRECT_TEXT && it.payload == "，" })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.DIRECT_TEXT && it.payload == "。" })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.ENGINE_KEY && it.payload == " " })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.BACKSPACE })
    assertTrue(bottomRow.any { it.action == SoftKeyActionKind.ENTER && it.isAccent })
  }

  @Test
  fun hsuAndEt26CoverAll26LettersWithProperHints() {
    for (layout in listOf("hsu", "et26")) {
      val grid =
        SoftKeyboardLayouts.buildGrid(
          layoutId = layout,
          activeChineseMode = layout,
          hasBuffer = true,
          shiftState = SoftShiftState.OFF,
        )
      assertFalse(grid.isFourAlphaRows)
      assertEquals(4, grid.mainRows.size)
      assertEquals(10, grid.mainRows[0].size)
      assertEquals(9, grid.mainRows[1].size)
      assertEquals(8, grid.mainRows[2].size) // 7 letters + backspace

      val letterKeys =
        grid.mainRows.take(3).flatten().filter { it.action == SoftKeyActionKind.ENGINE_KEY }
      assertEquals(26, letterKeys.size)
      assertEquals(('a'..'z').map { it.toString() }.toSet(), letterKeys.map { it.payload }.toSet())
      assertEquals(SoftKeyActionKind.BACKSPACE, grid.mainRows[2].last().action)
      assertTrue(grid.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "歐" })
    }

    val hsuGrid = SoftKeyboardLayouts.buildGrid("hsu", "hsu", false, SoftShiftState.OFF)
    val hsuKeys = hsuGrid.mainRows.take(3).flatten().filter { it.payload.length == 1 && it.payload[0] in 'a'..'z' }
    val hsuMap = hsuKeys.associateBy { it.payload }
    assertEquals("ㄠ", hsuMap["w"]?.subLabel)
    assertEquals("ㄧㄝ", hsuMap["e"]?.subLabel)
    assertEquals("ㄍㄐㄜ", hsuMap["g"]?.subLabel)
    assertEquals("ㄐˋㄓ", hsuMap["j"]?.subLabel)
    assertEquals("ㄌㄦㄥ", hsuMap["l"]?.subLabel)
    assertEquals("ㄒㄕ", hsuMap["c"]?.subLabel)
    assertEquals("ㄑㄔ", hsuMap["v"]?.subLabel)
    assertTrue("許氏所有字母鍵應啟用四角排版", hsuKeys.all { it.useQuadCorners })

    // 驗證許氏鍵盤 41 個注音與聲調符號（37 注音＋4 聲調）零遺漏
    val hsuSymbols = hsuKeys.flatMap { it.subLabel.toList() }.toSet()
    val all41 = (('ㄅ'..'ㄦ').toSet() + setOf('ˊ', 'ˇ', 'ˋ', '˙'))
    val missingSymbols = all41 - hsuSymbols
    assertTrue("許氏鍵盤遺漏符號: $missingSymbols", missingSymbols.isEmpty())

    // 驗證四角排版注音字級於 1/2/3 符統一一致並正確夾取上下限
    val q1 = SoftKeyboardLayouts.computeQuadCornerKeycapFonts(48, bopoCount = 1)
    val q2 = SoftKeyboardLayouts.computeQuadCornerKeycapFonts(48, bopoCount = 2)
    val q3 = SoftKeyboardLayouts.computeQuadCornerKeycapFonts(48, bopoCount = 3)
    assertEquals(q1.bopoSp, q2.bopoSp, 0.001f)
    assertEquals(q2.bopoSp, q3.bopoSp, 0.001f)
    val qLow = SoftKeyboardLayouts.computeQuadCornerKeycapFonts(48, bopoCount = 3, 10, 10)
    val qMin =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        48,
        bopoCount = 3,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
      )
    assertEquals(qMin, qLow)
    val qHigh = SoftKeyboardLayouts.computeQuadCornerKeycapFonts(48, bopoCount = 3, 500, 500)
    val qMax =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        48,
        bopoCount = 3,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      )
    assertEquals(qMax, qHigh)

    val et26Grid = SoftKeyboardLayouts.buildGrid("et26", "et26", false, SoftShiftState.OFF)
    val et26Keys = et26Grid.mainRows.take(3).flatten().filter { it.payload.length == 1 && it.payload[0] in 'a'..'z' }
    val et26Map = et26Keys.associateBy { it.payload }
    assertEquals("ㄔㄟ", et26Map["q"]?.subLabel)
    assertEquals("ㄐ", et26Map["g"]?.subLabel)
    assertEquals("ㄏㄦ", et26Map["h"]?.subLabel)
    assertTrue("倚天 26 鍵所有字母鍵應啟用四角排版", et26Keys.all { it.useQuadCorners })

    val pinyinGrid = SoftKeyboardLayouts.buildGrid("pinyin", "pinyin", false, SoftShiftState.OFF)
    val pinyinMap = pinyinGrid.mainRows.take(3).flatten().associateBy { it.payload }
    assertEquals("q", pinyinMap["q"]?.label)
    assertEquals("'", pinyinMap["'"]?.payload)

    val pinyinEnGrid =
      SoftKeyboardLayouts.buildGrid("english", "pinyin", false, SoftShiftState.OFF)
    assertTrue(pinyinEnGrid.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "拼" })
  }

  @Test
  fun englishLayoutSupportsShiftStatesAndActiveChineseBadge() {
    val offGrid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "english",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )
    assertFalse(offGrid.isFourAlphaRows)
    assertEquals("q", offGrid.mainRows[0][0].label)
    assertEquals("q", offGrid.mainRows[0][0].payload)
    assertFalse(offGrid.mainRows[2][0].isAccent)
    assertEquals(SoftKeyActionKind.SHIFT, offGrid.mainRows[2][0].action)
    assertTrue(offGrid.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "注" })

    val onceGrid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "english",
        activeChineseMode = "et26",
        hasBuffer = false,
        shiftState = SoftShiftState.ONCE,
      )
    assertEquals("Q", onceGrid.mainRows[0][0].label)
    assertEquals("Q", onceGrid.mainRows[0][0].payload)
    assertTrue(onceGrid.mainRows[2][0].isAccent)
    assertTrue(onceGrid.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "倚" })

    val lockedGrid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "english",
        activeChineseMode = "hsu",
        hasBuffer = true,
        shiftState = SoftShiftState.LOCKED,
      )
    assertEquals("M", lockedGrid.mainRows[2][7].label)
    assertEquals("M", lockedGrid.mainRows[2][7].payload)
    assertTrue(lockedGrid.mainRows[2][0].isAccent)
    assertTrue(lockedGrid.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "許" })
  }

  @Test
  fun symbolsLayoutSupportsBothPagesAndAlphaReturn() {
    val page1 =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "symbols",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        symbolPage = 1,
      )
    assertEquals(listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0"), page1.mainRows[0].map { it.payload })
    assertTrue(page1.mainRows[0].all { it.action == SoftKeyActionKind.DIRECT_TEXT })
    assertTrue(page1.mainRows[1].any { it.payload == "「" && it.action == SoftKeyActionKind.DIRECT_TEXT })
    assertEquals("更多", page1.mainRows[3][0].label)
    assertEquals("2", page1.mainRows[3][0].payload)
    assertEquals(SoftKeyActionKind.SWITCH_TO_ALPHA, page1.mainRows[3][1].action)

    val page2 =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "symbols",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        symbolPage = 2,
      )
    assertEquals(listOf("!", "@", "#", "$", "%", "^", "&", "*", "(", ")"), page2.mainRows[0].map { it.payload })
    assertTrue(page2.mainRows[1].any { it.payload == "{" && it.action == SoftKeyActionKind.DIRECT_TEXT })
    assertEquals("123", page2.mainRows[3][0].label)
    assertEquals("1", page2.mainRows[3][0].payload)
    assertEquals(SoftKeyActionKind.SWITCH_TO_ALPHA, page2.mainRows[3][1].action)
  }

  @Test
  fun settingsDualProfileSwitchingAndJsonSerialization() {
    val defaults = RuhiImeSettings()
    assertEquals("hsu", defaults.hardwareChineseMode)
    assertEquals("standard", defaults.softChineseMode)
    assertEquals(RuhiImeSettings.SOFT_KB_AUTO, defaults.softKeyboardVisibilityMode)
    assertEquals(RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL, defaults.softKeyboardHeightScale)
    assertTrue(defaults.softKeyboardHapticEnabled)
    assertEquals(
      RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STANDARD,
      defaults.softKeyboardErrorCorrectionMode,
    )
    assertTrue(defaults.softKeyboardForceRotateLandscape)

    // Auto visibility reacts to physical keyboard presence
    assertTrue(defaults.shouldShowSoftKeyboard(hasHardKeyboard = false))
    assertFalse(defaults.shouldShowSoftKeyboard(hasHardKeyboard = true))

    val alwaysShow = defaults.copy(softKeyboardVisibilityMode = RuhiImeSettings.SOFT_KB_ALWAYS_SHOW)
    assertTrue(alwaysShow.shouldShowSoftKeyboard(hasHardKeyboard = true))
    assertTrue(alwaysShow.shouldShowSoftKeyboard(hasHardKeyboard = false))

    val alwaysHide = defaults.copy(softKeyboardVisibilityMode = RuhiImeSettings.SOFT_KB_ALWAYS_HIDE)
    assertFalse(alwaysHide.shouldShowSoftKeyboard(hasHardKeyboard = true))
    assertFalse(alwaysHide.shouldShowSoftKeyboard(hasHardKeyboard = false))

    // Effective Chinese layout splits between soft and hardware profiles
    assertEquals("standard", defaults.effectiveChineseMode(softKeyboardVisible = true))
    assertEquals("hsu", defaults.effectiveChineseMode(softKeyboardVisible = false))

    val custom = defaults.copy(hardwareChineseMode = "et26", softChineseMode = "hsu")
    assertEquals("hsu", custom.effectiveChineseMode(softKeyboardVisible = true))
    assertEquals("et26", custom.effectiveChineseMode(softKeyboardVisible = false))

    val defaultJson = custom.toEngineConfigJson()
    assertTrue(defaultJson.contains("\"chinese_keyboard_mode\":\"et26\""))

    val overrideJson = custom.toEngineConfigJson(initialModeOverride = "english", chineseModeOverride = "standard")
    assertTrue(overrideJson.contains("\"initial_keyboard_mode\":\"english\""))
    assertTrue(overrideJson.contains("\"chinese_keyboard_mode\":\"standard\""))
    assertTrue(defaults.clipboardHistoryEnabled)
  }

  @Test
  fun utilityRowHasSevenCompactButtonsAndReflectsActivePanelAccent() {
    val alphaUtil = SoftKeyboardLayouts.utilityRow(SoftPanelMode.ALPHA)
    assertEquals(7, alphaUtil.size)
    assertEquals(listOf("九宮", "編輯", "剪貼", "↑頭碼", "↓選字", "Tab", "換行"), alphaUtil.map { it.label })
    assertEquals(
      listOf(
        SoftKeyActionKind.SWITCH_TO_NUMPAD,
        SoftKeyActionKind.SWITCH_TO_EDIT,
        SoftKeyActionKind.SWITCH_TO_CLIPBOARD,
        SoftKeyActionKind.UP,
        SoftKeyActionKind.DOWN,
        SoftKeyActionKind.TAB,
        SoftKeyActionKind.NEWLINE,
      ),
      alphaUtil.map { it.action },
    )
    assertTrue(alphaUtil.none { it.isAccent })

    val numpadUtil = SoftKeyboardLayouts.utilityRow(SoftPanelMode.NUMPAD)
    assertTrue(numpadUtil[0].isAccent)
    assertFalse(numpadUtil[1].isAccent)
    assertFalse(numpadUtil[2].isAccent)

    val editUtil = SoftKeyboardLayouts.utilityRow(SoftPanelMode.EDIT)
    assertFalse(editUtil[0].isAccent)
    assertTrue(editUtil[1].isAccent)
    assertFalse(editUtil[2].isAccent)

    val clipUtil = SoftKeyboardLayouts.utilityRow(SoftPanelMode.CLIPBOARD)
    assertFalse(clipUtil[0].isAccent)
    assertFalse(clipUtil[1].isAccent)
    assertTrue(clipUtil[2].isAccent)
  }

  @Test
  fun numpadGridCoversDigitsOperatorsAndRepeatableBackspace() {
    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "standard",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        panelMode = SoftPanelMode.NUMPAD,
      )
    assertFalse(grid.isFourAlphaRows)
    assertEquals(4, grid.mainRows.size)
    assertTrue(grid.mainRows.all { it.size == 5 })
    assertTrue(grid.utilityRow[0].isAccent)

    val allKeys = grid.mainRows.flatten()
    val digitLabels = ('0'..'9').map { it.toString() }.toSet()
    val digits = allKeys.filter { it.label in digitLabels }
    assertEquals(digitLabels, digits.map { it.label }.toSet())
    assertTrue(digits.all { it.isLarge && it.action == SoftKeyActionKind.DIRECT_TEXT })

    val ops = allKeys.filter { it.label in setOf("-", "+", "*", "/") }
    assertEquals(setOf("-", "+", "*", "/"), ops.map { it.payload }.toSet())
    assertTrue(ops.all { it.action == SoftKeyActionKind.DIRECT_TEXT && it.isFunction })

    val backspace = allKeys.first { it.action == SoftKeyActionKind.BACKSPACE }
    assertTrue(backspace.isRepeatable)
    assertTrue(allKeys.any { it.action == SoftKeyActionKind.SWITCH_TO_ALPHA })
    assertTrue(allKeys.any { it.action == SoftKeyActionKind.ENTER && it.isAccent })
  }

  @Test
  fun editGridSupportsNavigationSelectionActionsAndRepeatableKeys() {
    val idleGrid = SoftKeyboardLayouts.buildEditGrid(selectionActive = false)
    assertFalse(idleGrid.isFourAlphaRows)
    assertEquals(4, idleGrid.mainRows.size)
    assertTrue(idleGrid.utilityRow[1].isAccent)

    val idleKeys = idleGrid.mainRows.flatten()
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.HOME })
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.END })
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.SELECT_ALL })
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.COPY })
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.CUT })
    assertTrue(idleKeys.any { it.action == SoftKeyActionKind.PASTE })

    val selectIdle = idleKeys.first { it.action == SoftKeyActionKind.TOGGLE_SELECT }
    assertEquals("選取", selectIdle.label)
    assertFalse(selectIdle.isAccent)

    val repeatableActions = idleKeys.filter { it.isRepeatable }.map { it.action }.toSet()
    assertEquals(
      setOf(
        SoftKeyActionKind.UP,
        SoftKeyActionKind.DOWN,
        SoftKeyActionKind.LEFT,
        SoftKeyActionKind.RIGHT,
        SoftKeyActionKind.BACKSPACE,
      ),
      repeatableActions,
    )

    val selectingGrid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "hsu",
        activeChineseMode = "hsu",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        panelMode = SoftPanelMode.EDIT,
        selectionActive = true,
      )
    val selectActive =
      selectingGrid.mainRows.flatten().first { it.action == SoftKeyActionKind.TOGGLE_SELECT }
    assertEquals("選取中", selectActive.label)
    assertTrue(selectActive.isAccent)
  }

  @Test
  fun backspaceIsRepeatableAcrossAllStandardAndSymbolLayouts() {
    val layouts = listOf("standard", "hsu", "et26", "english", "symbols")
    for (id in layouts) {
      val grid =
        SoftKeyboardLayouts.buildGrid(
          layoutId = id,
          activeChineseMode = "hsu",
          hasBuffer = false,
          shiftState = SoftShiftState.OFF,
        )
      val backspaces = grid.mainRows.flatten().filter { it.action == SoftKeyActionKind.BACKSPACE }
      assertTrue("Expected BACKSPACE in $id", backspaces.isNotEmpty())
      assertTrue("Expected repeatable BACKSPACE in $id", backspaces.all { it.isRepeatable })
    }
  }

  @Test
  fun standardDaikienKeysOmitRedundantAsciiSubLabels() {
    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "standard",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )
    val bopoKeys = grid.mainRows.take(4).flatten()
    assertEquals(41, bopoKeys.size)
    assertTrue(bopoKeys.all { it.subLabel.isEmpty() })
  }

  @Test
  fun metricsAdaptToZFlip5PortraitAndLandscape() {
    val portrait =
      SoftKeyboardMetricsCalculator.compute(
        screenWidthDp = 360,
        screenHeightDp = 820,
        isLandscape = false,
        heightScale = RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
        isFourAlphaRows = true,
      )
    assertFalse(portrait.isCompactLandscape)
    assertEquals(2, portrait.boardSidePaddingDp)
    assertTrue(portrait.showKeyPreviewPopup)
    assertTrue(portrait.totalEstimatedHeightDp <= (820 * 0.48f).toInt())

    val landscape =
      SoftKeyboardMetricsCalculator.compute(
        screenWidthDp = 820,
        screenHeightDp = 360,
        isLandscape = true,
        heightScale = RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
        isFourAlphaRows = true,
      )
    assertTrue(landscape.isCompactLandscape)
    assertEquals(41, landscape.boardSidePaddingDp)
    assertFalse(landscape.showKeyPreviewPopup)
    assertTrue(landscape.totalEstimatedHeightDp <= (360 * 0.46f).toInt().coerceIn(132, 210))
    assertTrue(landscape.mainRowHeightDp in 24..36)
  }

  @Test
  fun allPrimaryAndSymbolLayoutsIncludeEmojiKeyInBottomRow() {
    val layouts = listOf("standard", "hsu", "et26", "english", "symbols")
    for (id in layouts) {
      val grid =
        SoftKeyboardLayouts.buildGrid(
          layoutId = id,
          activeChineseMode = "hsu",
          hasBuffer = false,
          shiftState = SoftShiftState.OFF,
        )
      val bottomRow = grid.mainRows.last()
      assertTrue(
        "Expected SWITCH_TO_EMOJI key in $id bottom row",
        bottomRow.any { it.action == SoftKeyActionKind.SWITCH_TO_EMOJI && it.label == "😊" },
      )
    }

    val symbolsPage2 =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "symbols",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        symbolPage = 2,
      )
    assertTrue(
      symbolsPage2.mainRows.last().any {
        it.action == SoftKeyActionKind.SWITCH_TO_EMOJI && it.label == "😊"
      }
    )

    val emojiModeGrid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "hsu",
        activeChineseMode = "hsu",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        panelMode = SoftPanelMode.EMOJI,
      )
    assertEquals(7, emojiModeGrid.utilityRow.size)
  }

  @Test
  fun cursorPipeOffsetAdjustmentHandlesBeforeAtAndAfterPipe() {
    assertEquals(0, InputDeskView.adjustRawOffsetForCursorPipe(0, 3))
    assertEquals(2, InputDeskView.adjustRawOffsetForCursorPipe(2, 3))
    assertEquals(3, InputDeskView.adjustRawOffsetForCursorPipe(3, 3))
    assertEquals(3, InputDeskView.adjustRawOffsetForCursorPipe(4, 3))
    assertEquals(5, InputDeskView.adjustRawOffsetForCursorPipe(6, 3))
    assertEquals(4, InputDeskView.adjustRawOffsetForCursorPipe(4, -1))
  }

  @Test
  fun resolveBottomInsetUsesStableNavInsetWhenVisibleInsetIsTransientlyZero() {
    assertEquals(144, SoftKeyboardMetricsCalculator.resolveBottomInsetPx(0, 144, 0))
    assertEquals(144, SoftKeyboardMetricsCalculator.resolveBottomInsetPx(144, 144, 0))
    assertEquals(0, SoftKeyboardMetricsCalculator.resolveBottomInsetPx(0, 0, 0))
    assertEquals(84, SoftKeyboardMetricsCalculator.resolveBottomInsetPx(60, 60, 84))
    assertEquals(0, SoftKeyboardMetricsCalculator.resolveBottomInsetPx(-10, 0, 0))
  }

  @Test
  fun forcedRotatedMetricsDisablePreviewPopupAndMinimizeSidePadding() {
    val forcedMetrics =
      SoftKeyboardMetricsCalculator.computeForcedRotated(
        rotatedWidthDp = 440,
        rotatedAvailHeightDp = 360,
        heightScale = RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
        isFourAlphaRows = true,
      )
    assertTrue(forcedMetrics.isCompactLandscape)
    assertFalse(forcedMetrics.showKeyPreviewPopup)
    assertEquals(2, forcedMetrics.boardSidePaddingDp)
    assertTrue(forcedMetrics.mainRowHeightDp in 30..52)
    assertTrue(forcedMetrics.mainRowHeightDp >= 40)
  }

  @Test
  fun settingsDefaultsAndLiveHeadcodeJsonOverrideWorkAsExpected() {
    val defaults = RuhiImeSettings()
    assertEquals(RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_RIGHT, defaults.softKeyboardLandscapeSplitMode)
    assertTrue(defaults.softKeyboardAutoHeadcodeCandidates)
    assertEquals(RuhiImeSettings.HARDWARE_SEND_CTRL_OR_FN_ENTER, defaults.hardwareSendShortcut)
    assertEquals(RuhiImeSettings.HARDWARE_SEND_STRATEGY_AUTO, defaults.hardwareSendStrategy)

    val defaultJson = defaults.toEngineConfigJson()
    assertTrue(defaultJson.contains("\"auto_live_headcode_candidates\":false"))

    val softEnabledJson = defaults.toEngineConfigJson(autoLiveHeadcodeOverride = true)
    assertTrue(softEnabledJson.contains("\"auto_live_headcode_candidates\":true"))
  }

  @Test
  fun landscapeSplitMetricsNeverOverflowAvailableHeightAcrossAllConfigurations() {
    val heights = listOf(260, 336, 360)
    val rowFlags = listOf(true, false)
    val scales =
      listOf(
        RuhiImeSettings.SOFT_KB_HEIGHT_COMPACT,
        RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
        RuhiImeSettings.SOFT_KB_HEIGHT_TALL,
      )

    for (availH in heights) {
      for (fourRows in rowFlags) {
        for (scale in scales) {
          val metrics =
            SoftKeyboardMetricsCalculator.computeLandscapeSplit(
              panelWidthDp = 420,
              availHeightDp = availH,
              heightScale = scale,
              isFourAlphaRows = fourRows,
            )
          assertTrue(
            "Overflow for availH=$availH fourRows=$fourRows scale=$scale: ${metrics.totalEstimatedHeightDp}",
            metrics.totalEstimatedHeightDp <= availH - 2,
          )
          assertFalse(metrics.showKeyPreviewPopup)
          assertTrue(metrics.mainRowHeightDp >= 22)
        }
      }
    }
  }

  @Test
  fun autoUniversalModeSupportsDaikienAndHsuDualKeyLayouts() {
    val stdAuto =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "auto",
        activeChineseMode = "auto",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        autoKeyLayout = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
      )
    assertTrue(stdAuto.isFourAlphaRows)
    assertEquals(5, stdAuto.mainRows.size)
    assertTrue(stdAuto.rowStartSpacerWeights.isEmpty())
    assertTrue(stdAuto.rowEndSpacerWeights.isEmpty())
    for (r in 0..3) {
      val rowWeightSum = stdAuto.mainRows[r].sumOf { it.weight.toDouble() }.toFloat()
      assertEquals("Row $r total weight must be 11.0f", 11.0f, rowWeightSum, 0.01f)
    }
    val qKey = stdAuto.mainRows[1].first { it.label == "ㄆ" }
    val pKey = stdAuto.mainRows[1].first { it.label == "ㄣ" }
    val aKey = stdAuto.mainRows[2].first { it.label == "ㄇ" }
    val semiKey = stdAuto.mainRows[2].first { it.label == "ㄤ" }
    assertEquals(1.30f, qKey.weight, 0.001f)
    assertEquals(0.25f, qKey.opticalPadStartWeight, 0.001f)
    assertEquals(1.30f, pKey.weight, 0.001f)
    assertEquals(0.25f, pKey.opticalPadEndWeight, 0.001f)
    assertEquals(1.50f, aKey.weight, 0.001f)
    assertEquals(0.45f, aKey.opticalPadStartWeight, 0.001f)
    assertEquals(1.10f, semiKey.weight, 0.001f)
    assertEquals(0.05f, semiKey.opticalPadEndWeight, 0.001f)
    for (spec in stdAuto.mainRows[1] + stdAuto.mainRows[2]) {
      val innerCell = spec.weight - spec.opticalPadStartWeight - spec.opticalPadEndWeight
      assertEquals("Inner glyph cell for ${spec.label} must be 1.05f", 1.05f, innerCell, 0.001f)
    }
    assertEquals(11, stdAuto.mainRows[3].size)
    val shiftKey = stdAuto.mainRows[3][0]
    assertEquals(SoftKeyActionKind.SHIFT, shiftKey.action)
    assertEquals("⇧", shiftKey.label)
    assertEquals(1.0f, shiftKey.weight, 0.001f)
    assertFalse(shiftKey.isAccent)

    val bopoKeys = stdAuto.mainRows.take(4).flatten().filter { it.action == SoftKeyActionKind.ENGINE_KEY }
    assertEquals(41, bopoKeys.size)
    assertTrue(
      "Every Daikien-auto key must carry a non-empty QWERTY subLabel and diagonal layout flag",
      bopoKeys.all { it.subLabel.isNotEmpty() && it.useDiagonalCorners },
    )
    assertEquals("Q", bopoKeys.first { it.label == "ㄆ" }.subLabel)
    assertEquals("1", bopoKeys.first { it.label == "ㄅ" }.subLabel)
    assertEquals("3", bopoKeys.first { it.label == "ˇ" }.subLabel)

    val stdAutoShifted =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "auto",
        activeChineseMode = "auto",
        hasBuffer = false,
        shiftState = SoftShiftState.ONCE,
        autoKeyLayout = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
      )
    assertTrue(stdAutoShifted.mainRows[3][0].isAccent)
    val shiftedQ = stdAutoShifted.mainRows[1].first { it.label == "ㄆ" }
    val shiftedA = stdAutoShifted.mainRows[2].first { it.label == "ㄇ" }
    val shiftedZ = stdAutoShifted.mainRows[3].first { it.label == "ㄈ" }
    assertEquals("Q", shiftedQ.payload)
    assertEquals("A", shiftedA.payload)
    assertEquals("Z", shiftedZ.payload)
    assertTrue(shiftedQ.highlightSubLabel && shiftedA.highlightSubLabel && shiftedZ.highlightSubLabel)
    val shifted1 = stdAutoShifted.mainRows[0].first { it.label == "ㄅ" }
    val shiftedSemi = stdAutoShifted.mainRows[2].first { it.label == "ㄤ" }
    val shiftedSlash = stdAutoShifted.mainRows[3].first { it.label == "ㄥ" }
    assertEquals("1", shifted1.payload)
    assertEquals(";", shiftedSemi.payload)
    assertEquals("/", shiftedSlash.payload)
    assertFalse(shifted1.highlightSubLabel || shiftedSemi.highlightSubLabel || shiftedSlash.highlightSubLabel)

    val plainStd =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "standard",
        activeChineseMode = "standard",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )
    assertTrue(plainStd.rowStartSpacerWeights.isEmpty())
    assertTrue(plainStd.rowEndSpacerWeights.isEmpty())
    assertEquals(10, plainStd.mainRows[3].size)
    assertTrue(plainStd.mainRows.take(4).flatten().none { it.action == SoftKeyActionKind.SHIFT })
    assertTrue(plainStd.mainRows.take(4).flatten().none { it.useDiagonalCorners })

    val hsuAuto =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "auto",
        activeChineseMode = "auto",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
        autoKeyLayout = RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU,
      )
    assertFalse(hsuAuto.isFourAlphaRows)
    assertEquals(4, hsuAuto.mainRows.size)

    val enFromAuto =
      SoftKeyboardLayouts.buildGrid(
        layoutId = "english",
        activeChineseMode = "auto",
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )
    assertTrue(
      enFromAuto.mainRows[3].any { it.action == SoftKeyActionKind.TOGGLE_MODE && it.label == "通" }
    )

    val autoSettings = RuhiImeSettings(hardwareChineseMode = "auto", softChineseMode = "auto")
    assertEquals(RuhiImeSettings.SOFT_AUTO_CORNER_EN_TOP_LEFT, autoSettings.softAutoKeyCornerOrder)
    assertEquals(100, autoSettings.softAutoEnScalePercent)
    assertEquals(100, autoSettings.softAutoBopoScalePercent)
    assertEquals("", autoSettings.softKeycapBgHex)
    assertEquals("", autoSettings.softKeycapToneBgHex)
    assertEquals("", autoSettings.softKeycapEnColorHex)
    assertEquals("", autoSettings.softKeycapBopoColorHex)
    assertEquals("#F58634", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor("#f58634"))
    assertEquals("#23262E", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor("23262e"))
    assertEquals("#ABC123", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor("  #abc123 "))
    assertEquals("", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor("xyz"))
    assertEquals("", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor("#12345"))
    assertEquals("", org.ruhos.ruhi.ime.config.RuhiPrefs.normalizeHexColor(null))

    val baseFonts = SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(46, enTopLeft = true)
    assertEquals(13.8f, baseFonts.enSp, 0.05f)
    assertEquals(17.94f, baseFonts.bopoSp, 0.05f)
    assertEquals(22.08f, baseFonts.toneSp, 0.05f)

    val biggerEn =
      SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(
        46,
        enTopLeft = true,
        enScalePercent = 130,
        bopoScalePercent = 100,
      )
    assertTrue(biggerEn.enSp > baseFonts.enSp)
    assertEquals(baseFonts.bopoSp, biggerEn.bopoSp, 0.001f)
    assertEquals(baseFonts.toneSp, biggerEn.toneSp, 0.001f)

    val biggerBopo =
      SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(
        46,
        enTopLeft = true,
        enScalePercent = 100,
        bopoScalePercent = 130,
      )
    assertEquals(baseFonts.enSp, biggerBopo.enSp, 0.001f)
    assertTrue(biggerBopo.bopoSp > baseFonts.bopoSp)
    assertTrue(biggerBopo.toneSp > baseFonts.toneSp)

    val shrunk =
      SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(
        46,
        enTopLeft = true,
        enScalePercent = 60,
        bopoScalePercent = 60,
      )
    assertTrue(shrunk.enSp < baseFonts.enSp && shrunk.bopoSp < baseFonts.bopoSp)

    val clampedLow = SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(46, true, 10, 10)
    assertEquals(shrunk, clampedLow)
    val clampedMax = SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(46, true, 500, 500)
    val at140 = SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(46, true, 140, 140)
    val atMax =
      SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(
        46,
        true,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
        RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
      )
    assertEquals(atMax, clampedMax)
    assertTrue(atMax.enSp > at140.enSp && atMax.bopoSp > at140.bopoSp)

    val autoJson = autoSettings.toEngineConfigJson()
    assertTrue(autoJson.contains("\"enable_mixed_english\":true"))
    assertTrue(autoJson.contains("\"auto_prefer_standard\":false"))

    val autoStdJson =
      autoSettings.toEngineConfigJson(
        chineseModeOverride = "auto",
        autoPreferStandardOverride = true,
      )
    assertTrue(autoStdJson.contains("\"enable_mixed_english\":true"))
    assertTrue(autoStdJson.contains("\"auto_prefer_standard\":true"))

    val nonAutoJson = RuhiImeSettings(hardwareChineseMode = "hsu").toEngineConfigJson()
    assertTrue(nonAutoJson.contains("\"enable_mixed_english\":false"))
  }

  @Test
  fun quadCornerKeycapFontsAdaptToNarrowAndWideBoardWidths() {
    val spec360 =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        mainRowHeightDp = 58,
        bopoCount = 3,
        boardWidthDp = 360,
      )
    assertTrue(
      "Expected 3-symbol L-unit width to fit inside 9-key 360dp inner width, got ${2f * spec360.bopoSp * 1.06f}",
      2f * (spec360.bopoSp * 1.06f) <= 30.5f,
    )
    assertTrue("Expected EN baseline <= 13.5dp on 360dp, got ${spec360.enSp}", spec360.enSp <= 13.5f)

    val spec420 =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        mainRowHeightDp = 58,
        bopoCount = 3,
        boardWidthDp = 420,
      )
    assertTrue(spec420.enSp > spec360.enSp)
    assertTrue(spec420.bopoSp >= spec360.bopoSp)

    val spec60 =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        mainRowHeightDp = 58,
        bopoCount = 3,
        enScalePercent = 60,
        bopoScalePercent = 60,
        boardWidthDp = 360,
      )
    val spec220 =
      SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
        mainRowHeightDp = 58,
        bopoCount = 3,
        enScalePercent = 220,
        bopoScalePercent = 220,
        boardWidthDp = 360,
      )
    assertTrue(spec60.enSp < spec360.enSp && spec360.enSp < spec220.enSp)
    assertTrue(spec60.bopoSp < spec360.bopoSp && spec360.bopoSp < spec220.bopoSp)
  }

  @Test
  fun candidatePriorityDefaultAndJsonSerialization() {
    val defaults = RuhiImeSettings()
    assertEquals(RuhiImeSettings.CANDIDATE_PRIORITY_FREQUENCY, defaults.candidatePriority)
    assertTrue(defaults.toEngineConfigJson().contains("\"candidate_priority\":\"frequency\""))

    val wordFirst = defaults.copy(candidatePriority = RuhiImeSettings.CANDIDATE_PRIORITY_WORD_FIRST)
    assertTrue(wordFirst.toEngineConfigJson().contains("\"candidate_priority\":\"word_first\""))

    val charFirst = defaults.copy(candidatePriority = RuhiImeSettings.CANDIDATE_PRIORITY_CHAR_FIRST)
    assertTrue(charFirst.toEngineConfigJson().contains("\"candidate_priority\":\"char_first\""))
  }

  @Test
  fun rudSemanticTypographyUnifiesEditAndBottomRowFontSizes() {
    val metrics =
      SoftKeyboardMetricsCalculator.compute(
        screenWidthDp = 360,
        screenHeightDp = 780,
        isLandscape = false,
        heightScale = RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL,
        isFourAlphaRows = false,
      )
    val fontOf = { spec: SoftKeySpec, scale: Int ->
      SoftKeyboardLayouts.resolveSemanticKeyFontDp(
        spec = spec,
        metrics = metrics,
        isUtilityRow = false,
        isAutoDaikienSubKey = false,
        isDaikienChar = false,
        funcScalePercent = scale,
      )
    }

    val editKeys =
      (SoftKeyboardLayouts.buildEditGrid(selectionActive = false).mainRows +
          SoftKeyboardLayouts.buildEditGrid(selectionActive = true).mainRows)
        .flatten()
    val textLabels = setOf("⇤開頭", "⇥結尾", "全選", "選取", "選取中", "複製", "剪下", "貼上", "返回鍵盤", "空白")
    editKeys.filter { it.label in textLabels }.forEach { spec ->
      assertEquals("Edit text key ${spec.label} should be 16.5dp", 16.5f, fontOf(spec, 100), 0.001f)
      assertTrue(fontOf(spec, 60) < fontOf(spec, 100) && fontOf(spec, 100) < fontOf(spec, 150))
    }
    val iconLabels = setOf("▲", "▼", "◀", "▶", "⌫")
    editKeys.filter { it.label in iconLabels }.forEach { spec ->
      assertEquals("Edit icon key ${spec.label} should be 19.5dp", 19.5f, fontOf(spec, 100), 0.001f)
      assertTrue(fontOf(spec, 60) < fontOf(spec, 100) && fontOf(spec, 100) < fontOf(spec, 150))
    }
    val enterSpec = editKeys.first { it.label == "↵" }
    assertEquals("Enter icon should be optically balanced at 23.5dp", 23.5f, fontOf(enterSpec, 100), 0.001f)

    val hsuBottom = SoftKeyboardLayouts.buildGrid("hsu", "hsu", false, SoftShiftState.OFF).mainRows.last()
    hsuBottom.filter { it.label in setOf("123", "歐", "空白 / 一聲") }.forEach { spec ->
      assertEquals("Bottom action key ${spec.label} should be 16.5dp", 16.5f, fontOf(spec, 100), 0.001f)
    }

    val util = SoftKeyboardLayouts.utilityRow()
    val upBtn = util.first { it.label == "↑頭碼" }
    val downBtn = util.first { it.label == "↓選字" }
    val twoCharBtn = util.first { it.label == "九宮" }
    assertTrue(upBtn.weight > 1.0f && downBtn.weight > 1.0f)
    assertTrue(upBtn.weight > twoCharBtn.weight && downBtn.weight > twoCharBtn.weight)
    val util60 = SoftKeyboardLayouts.resolveSemanticKeyFontDp(upBtn, metrics, true, false, false, 60)
    val util100 = SoftKeyboardLayouts.resolveSemanticKeyFontDp(upBtn, metrics, true, false, false, 100)
    val util150 = SoftKeyboardLayouts.resolveSemanticKeyFontDp(upBtn, metrics, true, false, false, 150)
    assertTrue(util60 < util100 && util100 < util150)
  }
}
