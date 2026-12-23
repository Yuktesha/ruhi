package org.ruhos.ruhi.ime.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot

class TouchErrorCorrectorTest {

  private fun buildGridBoxes(
    layoutId: String,
    gridW: Float = 1080f,
    rowH: Float = 160f,
    gap: Float = 8f,
  ): Pair<List<KeyHitBox>, Float> {
    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = layoutId,
        activeChineseMode = if (layoutId == "english") "standard" else layoutId,
        hasBuffer = false,
        shiftState = SoftShiftState.OFF,
      )
    val boxes = ArrayList<KeyHitBox>()
    var idx = 0
    var top = 0f
    grid.mainRows.forEachIndexed { r, row ->
      val totalWeight = row.sumOf { it.weight.toDouble() }.toFloat()
      val availW = gridW - gap * (row.size - 1)
      var left = 0f
      row.forEachIndexed { c, spec ->
        val w = availW * (spec.weight / totalWeight)
        boxes.add(
          KeyHitBox(
            index = idx++,
            spec = spec,
            left = left,
            top = top,
            right = left + w,
            bottom = top + rowH,
            row = r,
            col = c,
          )
        )
        left += w + gap
      }
      top += rowH + gap
    }
    val totalH = top - gap
    return boxes to totalH
  }

  private fun findBox(boxes: List<KeyHitBox>, labelOrPayload: String): KeyHitBox =
    boxes.first { it.spec.label == labelOrPayload || it.spec.payload == labelOrPayload }

  @Test
  fun standardDaikienRescuesHorizontalAndVerticalBorders() {
    val (boxes, totalH) = buildGridBoxes("standard")

    // Case 1: pending 'ㄐ', touch on 'ㄛ' inner-left border adjacent to 'ㄧ' -> rescues to 'ㄧ'
    val yiBox = findBox(boxes, "ㄧ")
    val oBox = findBox(boxes, "ㄛ")
    val borderX1 = oBox.left + 4f // inside 'ㄛ', near left edge bordering 'ㄧ'
    val ctxJi =
      TypingTouchContext(
        keyboardMode = "standard",
        panelMode = SoftPanelMode.ALPHA,
        pendingBopomofo = "ㄐ",
        hasBuffer = true,
      )
    val res1 =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = borderX1,
        touchY = oBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxJi,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(res1.corrected)
    assertEquals(yiBox.index, res1.keyIndex)

    // Case 2: pending 'ㄐ', touch on 'ㄨ' upper border vertically adjacent to 'ㄧ' -> rescues to 'ㄧ'
    val wuBox = findBox(boxes, "ㄨ")
    val res2 =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = yiBox.centerX,
        touchY = wuBox.top + 6f,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxJi,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(res2.corrected)
    assertEquals(yiBox.index, res2.keyIndex)

    // Case 3: pending 'ㄍㄨ', touch on 'ㄠ' inner-right border adjacent to 'ㄤ' -> rescues to 'ㄤ'
    val aoBox = findBox(boxes, "ㄠ")
    val angBox = findBox(boxes, "ㄤ")
    val ctxGu = ctxJi.copy(pendingBopomofo = "ㄍㄨ")
    val res3 =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = aoBox.right - 4f,
        touchY = aoBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxGu,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(res3.corrected)
    assertEquals(angBox.index, res3.keyIndex)

    // Case 4: pending 'ㄅㄧ', touch on 'ㄦ' inner-left border adjacent to 'ㄢ' -> rescues to 'ㄢ'
    val anBox = findBox(boxes, "ㄢ")
    val erBox = findBox(boxes, "ㄦ")
    val ctxBi = ctxJi.copy(pendingBopomofo = "ㄅㄧ")
    val res4 =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = erBox.left + 4f,
        touchY = erBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxBi,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(res4.corrected)
    assertEquals(anBox.index, res4.keyIndex)

    // Case 5: pending 'ㄅㄚ', touch on 'ㄉ' inner-right border adjacent to 'ˇ' -> rescues to 'ˇ'
    val daBox = findBox(boxes, "ㄉ")
    val tone3Box = findBox(boxes, "ˇ")
    val ctxBa = ctxJi.copy(pendingBopomofo = "ㄅㄚ")
    val res5 =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = daBox.right - 4f,
        touchY = daBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxBa,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(res5.corrected)
    assertEquals(tone3Box.index, res5.keyIndex)
  }

  @Test
  fun hsuAndEt26UnusedKeysRescueToAdjacentValidNeighbors() {
    val (hsuBoxes, hsuH) = buildGridBoxes("hsu")
    val qBox = findBox(hsuBoxes, "q")
    val wBox = findBox(hsuBoxes, "w")
    val resHsu =
      TouchErrorCorrector.resolveKey(
        boxes = hsuBoxes,
        touchX = qBox.right - 6f,
        touchY = qBox.centerY,
        gridWidth = 1080f,
        gridHeight = hsuH,
        ctx = TypingTouchContext("hsu", SoftPanelMode.ALPHA, pendingBopomofo = "ㄅ", hasBuffer = true),
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(resHsu.corrected)
    assertEquals(wBox.index, resHsu.keyIndex)

    val (etBoxes, etH) = buildGridBoxes("et26")
    val yBox = findBox(etBoxes, "y")
    val uBox = findBox(etBoxes, "u")
    val resEt =
      TouchErrorCorrector.resolveKey(
        boxes = etBoxes,
        touchX = yBox.right - 6f,
        touchY = yBox.centerY,
        gridWidth = 1080f,
        gridHeight = etH,
        ctx = TypingTouchContext("et26", SoftPanelMode.ALPHA, pendingBopomofo = "ㄍ", hasBuffer = true),
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(resEt.corrected)
    assertEquals(uBox.index, resEt.keyIndex)
  }

  @Test
  fun pinyinAndEnglishBigramRescueAtKeyBorders() {
    val (pyBoxes, pyH) = buildGridBoxes("pinyin")
    val iBox = findBox(pyBoxes, "i")
    val oBox = findBox(pyBoxes, "o")
    val resPy =
      TouchErrorCorrector.resolveKey(
        boxes = pyBoxes,
        touchX = oBox.left + 4f,
        touchY = oBox.centerY,
        gridWidth = 1080f,
        gridHeight = pyH,
        ctx = TypingTouchContext("pinyin", SoftPanelMode.ALPHA, pendingWordPrefix = "j", hasBuffer = true),
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(resPy.corrected)
    assertEquals(iBox.index, resPy.keyIndex)

    val (enBoxes, enH) = buildGridBoxes("english")
    val hBox = findBox(enBoxes, "h")
    val gBox = findBox(enBoxes, "g")
    val resEn =
      TouchErrorCorrector.resolveKey(
        boxes = enBoxes,
        touchX = gBox.right - 4f,
        touchY = gBox.centerY,
        gridWidth = 1080f,
        gridHeight = enH,
        ctx = TypingTouchContext("english", SoftPanelMode.ALPHA, pendingWordPrefix = "t", hasBuffer = true),
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(resEn.corrected)
    assertEquals(hBox.index, resEn.keyIndex)
  }

  @Test
  fun coreCenterTapIsPreservedAndOffModeReturnsExactHit() {
    val (boxes, totalH) = buildGridBoxes("standard")
    val oBox = findBox(boxes, "ㄛ")
    val ctxJi =
      TypingTouchContext(
        keyboardMode = "standard",
        panelMode = SoftPanelMode.ALPHA,
        pendingBopomofo = "ㄐ",
        hasBuffer = true,
      )

    // Off mode never corrects even at border
    val offRes =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = oBox.left + 4f,
        touchY = oBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxJi,
        level = ErrorCorrectionLevel.OFF,
      )
    assertFalse(offRes.corrected)
    assertEquals(oBox.index, offRes.keyIndex)

    // Valid center tap on 'ㄧ' stays 'ㄧ'
    val yiBox = findBox(boxes, "ㄧ")
    val centerRes =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = yiBox.centerX,
        touchY = yiBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctxJi,
        level = ErrorCorrectionLevel.STRONG,
      )
    assertFalse(centerRes.corrected)
    assertEquals(yiBox.index, centerRes.keyIndex)
  }

  @Test
  fun functionKeyInnerBorderAndOuterPalmGuardsWork() {
    val (boxes, totalH) = buildGridBoxes("standard")
    val enterBox = boxes.first { it.spec.action == SoftKeyActionKind.ENTER }
    val backspaceBox = boxes.first { it.spec.action == SoftKeyActionKind.BACKSPACE }
    val periodBox = boxes.first { it.spec.payload == "。" }
    val ctx = TypingTouchContext("standard", SoftPanelMode.ALPHA, hasBuffer = false)

    // In standard layout, Backspace sits directly right of '。': inner-left clip routes to '。'
    val innerRes =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = backspaceBox.left + 4f,
        touchY = backspaceBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctx,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(innerRes.corrected)
    assertEquals(periodBox.index, innerRes.keyIndex)

    // In Hsu layout, Enter sits directly right of '。': inner-left clip routes to '。'
    val (hsuBoxes, hsuH) = buildGridBoxes("hsu")
    val hsuEnter = hsuBoxes.first { it.spec.action == SoftKeyActionKind.ENTER }
    val hsuPeriod = hsuBoxes.first { it.spec.payload == "。" }
    val hsuInnerEnter =
      TouchErrorCorrector.resolveKey(
        boxes = hsuBoxes,
        touchX = hsuEnter.left + 4f,
        touchY = hsuEnter.centerY,
        gridWidth = 1080f,
        gridHeight = hsuH,
        ctx = ctx.copy(keyboardMode = "hsu"),
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(hsuInnerEnter.corrected)
    assertEquals(hsuPeriod.index, hsuInnerEnter.keyIndex)

    // Bottom-right outer bezel graze on Enter is rejected
    val outerRes =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = enterBox.right - 2f,
        touchY = enterBox.bottom - 2f,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctx,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertTrue(outerRes.rejectedEdge)
    assertEquals(-1, outerRes.keyIndex)

    // Center tap on Enter fires Enter normally
    val centerEnter =
      TouchErrorCorrector.resolveKey(
        boxes = boxes,
        touchX = enterBox.centerX,
        touchY = enterBox.centerY,
        gridWidth = 1080f,
        gridHeight = totalH,
        ctx = ctx,
        level = ErrorCorrectionLevel.STANDARD,
      )
    assertFalse(centerEnter.rejectedEdge)
    assertEquals(enterBox.index, centerEnter.keyIndex)
  }

  @Test
  fun backspaceGuardPausesAtBufferBoundaryAndOffBypasses() {
    val guard = BackspaceRepeatGuard()
    guard.onDown(hasBuffer = true, nowMs = 1000L, level = ErrorCorrectionLevel.STANDARD)
    assertEquals(BackspaceTickDecision.FIRE_IN_BUFFER, guard.onRepeatTick(true, 1400L))
    assertEquals(BackspaceTickDecision.PAUSE_AFTER_BUFFER_CLEARED, guard.onRepeatTick(false, 1455L))
    assertEquals(BackspaceTickDecision.WAIT_PAUSE, guard.onRepeatTick(false, 1700L))
    assertEquals(BackspaceTickDecision.FIRE_COMMITTED, guard.onRepeatTick(false, 1950L))

    val offGuard = BackspaceRepeatGuard()
    offGuard.onDown(hasBuffer = true, nowMs = 1000L, level = ErrorCorrectionLevel.OFF)
    assertEquals(BackspaceTickDecision.FIRE_COMMITTED, offGuard.onRepeatTick(false, 1455L))
  }

  @Test
  fun enterCommitGuardSuppressesOnlyWithinCooldownWindow() {
    val guard = EnterCommitGuard()
    guard.onEnterCommittedBuffer(1000L)
    assertTrue(guard.shouldSuppressEmptyEnter(1200L, ErrorCorrectionLevel.STANDARD))
    assertFalse(guard.shouldSuppressEmptyEnter(1500L, ErrorCorrectionLevel.STANDARD))
    assertTrue(guard.shouldSuppressEmptyEnter(1600L, ErrorCorrectionLevel.STRONG))
    assertFalse(guard.shouldSuppressEmptyEnter(1750L, ErrorCorrectionLevel.STRONG))
    assertFalse(guard.shouldSuppressEmptyEnter(1100L, ErrorCorrectionLevel.OFF))
  }

  @Test
  fun extractTypingContextReadsBopomofoPinyinAndEnglish() {
    val bopoSnap =
      EngineSnapshot(
        action = "key",
        uiMode = "normal",
        keyboardMode = "standard",
        modeBadge = "注",
        fullwidthMode = false,
        hasBuffer = true,
        showCandidates = false,
        quickSelectActive = false,
        quickKeyMode = "asdf",
        preedit = "ㄐ",
        composed = "測試ㄐ",
        cursorPos = 3,
        selectionStart = -1,
        selectionEnd = -1,
        candidates = emptyList(),
        candidateIdx = 0,
        pageSize = 9,
        committedChunk = "",
      )
    assertEquals(
      "ㄐ",
      TouchErrorCorrector.extractTypingContext(bopoSnap, "standard", SoftPanelMode.ALPHA)
        .pendingBopomofo,
    )

    val pySnap = bopoSnap.copy(keyboardMode = "pinyin", preedit = "ni zh", composed = "你zh", cursorPos = 3)
    assertEquals(
      "zh",
      TouchErrorCorrector.extractTypingContext(pySnap, "pinyin", SoftPanelMode.ALPHA)
        .pendingWordPrefix,
    )

    val enSnap = bopoSnap.copy(keyboardMode = "english", preedit = "th", composed = "hello th", cursorPos = 8)
    assertEquals(
      "th",
      TouchErrorCorrector.extractTypingContext(enSnap, "english", SoftPanelMode.ALPHA)
        .pendingWordPrefix,
    )
  }

  @Test
  fun editSelectionMathHandlesForwardReverseMultilineAndBounds() {
    val text = "hello\nworld"

    // Start new forward selection from cursor 2 -> 3, then extend to first line end (5)
    val step1 = EditSelectionMath.computeNextSelection(text, 2, 2, -1, SoftKeyActionKind.RIGHT)
    assertEquals(Triple(2, 2, 3), step1)
    val step2 = EditSelectionMath.computeNextSelection(text, step1.second, step1.third, step1.first, SoftKeyActionKind.END)
    assertEquals(Triple(2, 2, 5), step2)
    val shrink = EditSelectionMath.computeNextSelection(text, step2.second, step2.third, step2.first, SoftKeyActionKind.LEFT)
    assertEquals(Triple(2, 2, 4), shrink)

    // Reverse selection from second line cursor 8 -> 7, then HOME to start of second line (6)
    val rev1 = EditSelectionMath.computeNextSelection(text, 8, 8, 8, SoftKeyActionKind.LEFT)
    assertEquals(Triple(8, 7, 8), rev1)
    val rev2 = EditSelectionMath.computeNextSelection(text, rev1.second, rev1.third, rev1.first, SoftKeyActionKind.HOME)
    assertEquals(Triple(8, 6, 8), rev2)

    // Bounds clamping at 0 and text.length
    assertEquals(Triple(0, 0, 0), EditSelectionMath.computeNextSelection(text, 0, 0, 0, SoftKeyActionKind.LEFT))
    assertEquals(
      Triple(text.length, text.length, text.length),
      EditSelectionMath.computeNextSelection(text, text.length, text.length, text.length, SoftKeyActionKind.RIGHT),
    )
  }

  @Test
  fun autoUniversalModePreservesQAndEnglishLetters() {
    val (hsuAutoBoxes, hsuAutoH) = buildGridBoxes("hsu")
    val qBox = findBox(hsuAutoBoxes, "Q")
    val resQ =
      TouchErrorCorrector.resolveKey(
        boxes = hsuAutoBoxes,
        touchX = qBox.centerX,
        touchY = qBox.centerY,
        gridWidth = 1080f,
        gridHeight = hsuAutoH,
        ctx =
          TypingTouchContext(
            keyboardMode = "auto",
            panelMode = SoftPanelMode.ALPHA,
            pendingWordPrefix = "q",
            hasBuffer = true,
            autoKeyLayout = RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU,
          ),
        level = ErrorCorrectionLevel.STRONG,
      )
    assertFalse(resQ.corrected)
    assertEquals(qBox.index, resQ.keyIndex)

    val (stdAutoBoxes, stdAutoH) = buildGridBoxes("standard")
    val oBox = findBox(stdAutoBoxes, "ㄛ")
    val resEnO =
      TouchErrorCorrector.resolveKey(
        boxes = stdAutoBoxes,
        touchX = oBox.centerX,
        touchY = oBox.centerY,
        gridWidth = 1080f,
        gridHeight = stdAutoH,
        ctx =
          TypingTouchContext(
            keyboardMode = "auto",
            panelMode = SoftPanelMode.ALPHA,
            pendingBopomofo = "ㄐ",
            pendingWordPrefix = "r",
            hasBuffer = true,
            autoKeyLayout = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
          ),
        level = ErrorCorrectionLevel.STRONG,
      )
    assertFalse(resEnO.corrected)
    assertEquals(oBox.index, resEnO.keyIndex)

    val autoSnap =
      EngineSnapshot(
        action = "key",
        uiMode = "normal",
        keyboardMode = "auto",
        modeBadge = "通",
        fullwidthMode = false,
        hasBuffer = true,
        showCandidates = false,
        quickSelectActive = false,
        quickKeyMode = "asdf",
        preedit = "hell",
        composed = "hell",
        cursorPos = 4,
        selectionStart = -1,
        selectionEnd = -1,
        candidates = emptyList(),
        candidateIdx = 0,
        pageSize = 9,
        committedChunk = "",
      )
    val extracted =
      TouchErrorCorrector.extractTypingContext(
        autoSnap,
        "auto",
        SoftPanelMode.ALPHA,
        RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
      )
    assertEquals("hell", extracted.pendingWordPrefix)
    assertEquals(RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD, extracted.autoKeyLayout)
  }
}
