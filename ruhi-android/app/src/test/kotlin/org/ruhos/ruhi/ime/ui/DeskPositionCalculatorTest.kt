package org.ruhos.ruhi.ime.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeskPositionCalculatorTest {
  private val defaultSpec =
    DeskLayoutSpec(
      viewportW = 1080,
      viewportH = 2400,
      topInset = 80,
      bottomInset = 120,
      sideMarginPx = 16,
      cursorGapPx = 12,
      lineHysteresisPx = 18,
      anchorPadPx = 24,
    )

  @Test
  fun placesCardBelowCursorWhenSpaceSufficient() {
    val cursor = CursorAnchor(valid = true, x = 240f, top = 600f, bottom = 640f)
    val pos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = cursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )

    assertTrue(pos.usedCursor)
    assertEquals(216, pos.x)
    assertEquals(652, pos.y)
  }

  @Test
  fun flipsAboveCursorWhenNearBottom() {
    // maxY = 2400 - 120 - 140 - 16 = 2124; belowY = 2140 + 12 = 2152 > 2124 -> flip above
    val cursor = CursorAnchor(valid = true, x = 300f, top = 2100f, bottom = 2140f)
    val pos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 140,
        spec = defaultSpec,
        cursor = cursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )

    assertTrue(pos.usedCursor)
    assertEquals(276, pos.x)
    assertEquals(2100 - 12 - 140, pos.y)
  }

  @Test
  fun clampsHorizontalBoundariesAtLeftAndRightEdges() {
    val nearLeft = CursorAnchor(valid = true, x = 5f, top = 500f, bottom = 540f)
    val leftPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = nearLeft,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )
    assertEquals(16, leftPos.x)

    val nearRight = CursorAnchor(valid = true, x = 1050f, top = 500f, bottom = 540f)
    val rightPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = nearRight,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )
    assertEquals(1080 - 360 - 16, rightPos.x)
  }

  @Test
  fun appliesSameLineAntiJitterHysteresisUntilCursorLeavesAnchorWindow() {
    val firstCursor = CursorAnchor(valid = true, x = 200f, top = 600f, bottom = 640f)
    val firstPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = firstCursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )
    assertEquals(176, firstPos.x)
    assertEquals(652, firstPos.y)

    // Cursor advances slightly on same line (with tiny baseline jitter <= 18px) inside [176+24, 176+360-24]
    val sameLineCursor = CursorAnchor(valid = true, x = 350f, top = 606f, bottom = 646f)
    val heldPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = sameLineCursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
        prevPos = firstPos,
      )
    assertEquals(176, heldPos.x)
    assertEquals(658, heldPos.y)

    // Cursor moves beyond right inner pad (176 + 360 - 24 = 512) -> card re-anchors
    val beyondRightPad = CursorAnchor(valid = true, x = 530f, top = 600f, bottom = 640f)
    val shiftedPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 360,
        cardH = 120,
        spec = defaultSpec,
        cursor = beyondRightPad,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
        prevPos = heldPos,
      )
    assertEquals(506, shiftedPos.x)
  }

  @Test
  fun fallsBackToFractionalPositionOnInvalidNanOrFloatingMode() {
    val nanCursor = CursorAnchor(valid = true, x = Float.NaN, top = 500f, bottom = 540f)
    val nanPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 300,
        cardH = 100,
        spec = defaultSpec,
        cursor = nanCursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )
    assertFalse(nanPos.usedCursor)
    assertEquals(390, nanPos.x)
    assertEquals(1822, nanPos.y)

    val invalidCursor = CursorAnchor(valid = false, x = 100f, top = 200f, bottom = 240f)
    val invalidPos =
      DeskPositionCalculator.compute(
        mode = "cursor_follow",
        cardW = 300,
        cardH = 100,
        spec = defaultSpec,
        cursor = invalidCursor,
        fallbackXFraction = 0.5f,
        fallbackYFraction = 0.78f,
      )
    assertFalse(invalidPos.usedCursor)
    assertEquals(390, invalidPos.x)

    val validCursorButFloatingMode = CursorAnchor(valid = true, x = 100f, top = 200f, bottom = 240f)
    val floatingPos =
      DeskPositionCalculator.compute(
        mode = "floating",
        cardW = 300,
        cardH = 100,
        spec = defaultSpec,
        cursor = validCursorButFloatingMode,
        fallbackXFraction = 0.25f,
        fallbackYFraction = 0.5f,
      )
    assertFalse(floatingPos.usedCursor)
    assertEquals((0.25f * 1080 - 150f).toInt(), floatingPos.x)
    assertEquals((0.5f * 2400 - 50f).toInt(), floatingPos.y)
  }

  @Test
  fun landscapeSplitDeskGrowsBelowCursorThenFlipsAboveAndEnablesScrollAtBoundary() {
    val areaLeft = 90
    val areaTop = 20
    val areaRight = 1200
    val areaBottom = 1000
    val cardW = areaRight - areaLeft
    val gap = 12
    val minUsable = 120

    // 1. Cursor near top with plenty of room below: grows downward right below cursor, no scroll
    val topCursor = CursorAnchor(valid = true, x = 220f, top = 80f, bottom = 120f)
    val below =
      LandscapeSplitDeskPositioner.compute(
        areaLeft = areaLeft,
        areaTop = areaTop,
        areaRight = areaRight,
        areaBottom = areaBottom,
        cardWidthPx = cardW,
        desiredCardHeightPx = 180,
        cursor = topCursor,
        cursorGapPx = gap,
        minUsableHeightPx = minUsable,
      )
    assertTrue(below.placedBelowCursor)
    assertFalse(below.needsScroll)
    assertEquals(120 + gap, below.y)

    // 2. Cursor near bottom (e.g., LINE input bar): below space too small, flips ABOVE cursor without scroll
    val bottomCursor = CursorAnchor(valid = true, x = 220f, top = 860f, bottom = 920f)
    val aboveNoScroll =
      LandscapeSplitDeskPositioner.compute(
        areaLeft = areaLeft,
        areaTop = areaTop,
        areaRight = areaRight,
        areaBottom = areaBottom,
        cardWidthPx = cardW,
        desiredCardHeightPx = 220,
        cursor = bottomCursor,
        cursorGapPx = gap,
        minUsableHeightPx = minUsable,
      )
    assertFalse(aboveNoScroll.placedBelowCursor)
    assertFalse(aboveNoScroll.needsScroll)
    assertEquals(860 - gap - 220, aboveNoScroll.y)

    // 3. Long composition grows above cursor up to areaTop and turns on scroll
    val spaceAbove = (860 - gap) - areaTop
    val aboveScroll =
      LandscapeSplitDeskPositioner.compute(
        areaLeft = areaLeft,
        areaTop = areaTop,
        areaRight = areaRight,
        areaBottom = areaBottom,
        cardWidthPx = cardW,
        desiredCardHeightPx = 1200,
        cursor = bottomCursor,
        cursorGapPx = gap,
        minUsableHeightPx = minUsable,
      )
    assertFalse(aboveScroll.placedBelowCursor)
    assertTrue(aboveScroll.needsScroll)
    assertEquals(areaTop, aboveScroll.y)
    assertEquals(spaceAbove, aboveScroll.maxCardHeight)

    // 4. Null cursor fallback: bottom-aligned in desk area, scrollable once exceeding areaH
    val areaH = areaBottom - areaTop
    val noCursor =
      LandscapeSplitDeskPositioner.compute(
        areaLeft = areaLeft,
        areaTop = areaTop,
        areaRight = areaRight,
        areaBottom = areaBottom,
        cardWidthPx = cardW,
        desiredCardHeightPx = areaH + 160,
        cursor = null,
        cursorGapPx = gap,
        minUsableHeightPx = minUsable,
      )
    assertFalse(noCursor.placedBelowCursor)
    assertTrue(noCursor.needsScroll)
    assertEquals(areaTop, noCursor.y)
    assertEquals(areaH, noCursor.maxCardHeight)
  }

  @Test
  fun autoDeskDisplayModeResolvesPhoneToDockAndTabletOrSecondaryToFloating() {
    assertFalse(DeskDisplayModeResolver.isTabletOrLargeScreen(411, isSecondaryDisplay = false))
    assertTrue(DeskDisplayModeResolver.isTabletOrLargeScreen(600, isSecondaryDisplay = false))
    assertTrue(DeskDisplayModeResolver.isTabletOrLargeScreen(411, isSecondaryDisplay = true))

    assertEquals("dock_bottom", DeskDisplayModeResolver.resolve("auto", isTabletOrLargeScreen = false))
    assertFalse(DeskDisplayModeResolver.isFloatingEffective("auto", isTabletOrLargeScreen = false))

    assertEquals("cursor_follow", DeskDisplayModeResolver.resolve("auto", isTabletOrLargeScreen = true))
    assertTrue(DeskDisplayModeResolver.isFloatingEffective("auto", isTabletOrLargeScreen = true))

    // Explicit manual overrides always win regardless of screen size
    assertEquals(
      "cursor_follow",
      DeskDisplayModeResolver.resolve("cursor_follow", isTabletOrLargeScreen = false),
    )
    assertEquals(
      "floating",
      DeskDisplayModeResolver.resolve("floating", isTabletOrLargeScreen = false),
    )
    assertEquals(
      "dock_bottom",
      DeskDisplayModeResolver.resolve("dock_bottom", isTabletOrLargeScreen = true),
    )
  }

  @Test
  fun dockedHardwareDeskBudgetCapsAt35PercentAndBalancesCandidates() {
    // 1. Portrait phone (height = 2400px -> 35% cap = 840px) with composition + large candidate flow
    val budgetWithCand =
      DockedHardwareDeskBudgetCalculator.compute(
        screenHeightPx = 2400,
        fixedChromePx = 140,
        minTotalHeightPx = 300,
        minDeskHeightPx = 100,
        minCandidateHeightPx = 80,
        showDesk = true,
        showCandidates = true,
        naturalCandidateHeightPx = 500,
      )
    assertEquals(840, budgetWithCand.maxTotalHeightPx)
    assertTrue(
      budgetWithCand.deskMaxHeightPx + budgetWithCand.candidateMaxHeightPx + 140 <=
        budgetWithCand.maxTotalHeightPx
    )
    assertTrue(budgetWithCand.deskMaxHeightPx >= 100)
    assertTrue(budgetWithCand.candidateMaxHeightPx >= 80)

    // 2. Composing only (no candidates): composition gets full usable area inside 35% cap
    val budgetDeskOnly =
      DockedHardwareDeskBudgetCalculator.compute(
        screenHeightPx = 2400,
        fixedChromePx = 120,
        minTotalHeightPx = 300,
        minDeskHeightPx = 100,
        minCandidateHeightPx = 80,
        showDesk = true,
        showCandidates = false,
        naturalCandidateHeightPx = 0,
      )
    assertEquals(840, budgetDeskOnly.maxTotalHeightPx)
    assertEquals(720, budgetDeskOnly.deskMaxHeightPx)

    // 3. Landscape phone (height = 1080px -> 35% cap = 378px) with compact candidates
    val landscapeBudget =
      DockedHardwareDeskBudgetCalculator.compute(
        screenHeightPx = 1080,
        fixedChromePx = 110,
        minTotalHeightPx = 300,
        minDeskHeightPx = 90,
        minCandidateHeightPx = 70,
        showDesk = true,
        showCandidates = true,
        naturalCandidateHeightPx = 90,
      )
    assertEquals(378, landscapeBudget.maxTotalHeightPx)
    assertEquals(90, landscapeBudget.candidateMaxHeightPx)
    assertEquals(178, landscapeBudget.deskMaxHeightPx)
  }

  @Test
  fun lineHeightComputationClampsAndScalesProportionally() {
    assertEquals(54, InputDeskView.computeLineHeightPx(60f, 90))
    assertEquals(54, InputDeskView.computeLineHeightPx(60f, 50))
    assertEquals(69, InputDeskView.computeLineHeightPx(60f, 115))
    assertEquals(96, InputDeskView.computeLineHeightPx(60f, 160))
    assertEquals(96, InputDeskView.computeLineHeightPx(60f, 220))
  }
}
