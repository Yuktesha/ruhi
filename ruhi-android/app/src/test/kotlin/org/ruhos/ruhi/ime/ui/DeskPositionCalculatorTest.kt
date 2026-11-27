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
}
