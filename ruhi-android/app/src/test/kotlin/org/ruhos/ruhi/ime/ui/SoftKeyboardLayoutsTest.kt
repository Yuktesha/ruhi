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
    val hsuMap = hsuGrid.mainRows.take(3).flatten().associateBy { it.payload }
    assertEquals("ㄠ", hsuMap["w"]?.subLabel)
    assertEquals("ㄧㄝ", hsuMap["e"]?.subLabel)
    assertEquals("ㄓˋ", hsuMap["j"]?.subLabel)

    val et26Grid = SoftKeyboardLayouts.buildGrid("et26", "et26", false, SoftShiftState.OFF)
    val et26Map = et26Grid.mainRows.take(3).flatten().associateBy { it.payload }
    assertEquals("ㄔㄟ", et26Map["q"]?.subLabel)
    assertEquals("ㄐ", et26Map["g"]?.subLabel)
    assertEquals("ㄏㄦ", et26Map["h"]?.subLabel)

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
}
