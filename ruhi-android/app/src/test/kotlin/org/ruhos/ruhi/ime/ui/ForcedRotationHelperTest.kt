package org.ruhos.ruhi.ime.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ForcedRotationHelperTest {

  @Test
  fun orientationTrackerAppliesHysteresisDebounceAndSystemResets() {
    val tracker = ForcedOrientationTracker(debounceMs = 220L)

    // Unknown angle (-1) ignored
    assertNull(tracker.onSensorAngle(-1, 100L, isSystemPortrait = true, enabled = true))
    assertEquals(0, tracker.currentRotationDeg)

    // Earpiece left (270 deg) -> needs >= 220ms debounce before switching to +90
    assertNull(tracker.onSensorAngle(270, 1000L, isSystemPortrait = true, enabled = true))
    assertNull(tracker.onSensorAngle(272, 1150L, isSystemPortrait = true, enabled = true))
    assertEquals(90, tracker.onSensorAngle(271, 1230L, isSystemPortrait = true, enabled = true))
    assertEquals(90, tracker.currentRotationDeg)

    // Hysteresis deadband (e.g. 230 deg) keeps +90 steady
    assertNull(tracker.onSensorAngle(230, 1400L, isSystemPortrait = true, enabled = true))
    assertEquals(90, tracker.currentRotationDeg)

    // Rotate upright (0 deg) -> debounced switch back to 0
    assertNull(tracker.onSensorAngle(5, 2000L, isSystemPortrait = true, enabled = true))
    assertEquals(0, tracker.pollDebounce(2230L, isSystemPortrait = true, enabled = true))
    assertEquals(0, tracker.currentRotationDeg)

    // Earpiece right (90 deg) -> -90
    assertNull(tracker.onSensorAngle(90, 3000L, isSystemPortrait = true, enabled = true))
    assertEquals(-90, tracker.onSensorAngle(88, 3250L, isSystemPortrait = true, enabled = true))
    assertEquals(-90, tracker.currentRotationDeg)

    // System rotates to landscape -> immediate reset to 0 (no double rotation!)
    assertEquals(0, tracker.onSensorAngle(90, 3400L, isSystemPortrait = false, enabled = true))
    assertEquals(0, tracker.currentRotationDeg)

    // Re-enter -90 then disable feature -> immediate reset to 0
    assertNull(tracker.onSensorAngle(90, 4000L, isSystemPortrait = true, enabled = true))
    assertEquals(-90, tracker.onSensorAngle(90, 4250L, isSystemPortrait = true, enabled = true))
    assertEquals(0, tracker.onSensorAngle(90, 4300L, isSystemPortrait = true, enabled = false))
  }

  @Test
  fun geometryMapsAllFourCornersInsidePortraitBottomSlotWithoutOverflow() {
    val viewportW = 1080
    val viewportH = 2400
    val density = 3.0f
    val navBottom = 144
    val leftInset = 0
    val rightInset = 0
    val measuredDockH = 820

    // +90 deg (earpiece left, physical bottom = x' -> 0)
    val pos90 =
      ForcedRotationGeometry.compute(
        rotationDeg = 90,
        viewportW = viewportW,
        viewportH = viewportH,
        measuredDockH = measuredDockH,
        navBottomInset = navBottom,
        leftInset = leftInset,
        rightInset = rightInset,
        density = density,
      )
    assertTrue(pos90.dockWidthPx > viewportW)
    assertTrue(pos90.slotHeightPx <= (viewportH * 0.63f).toInt())

    // Transform dock corners [0..dockWidthPx, 0..measuredDockH] with rotation +90 around (0,0):
    // x' = tx - y, y' = ty + x
    val corners90 =
      listOf(0f to 0f, pos90.dockWidthPx.toFloat() to 0f, 0f to measuredDockH.toFloat(), pos90.dockWidthPx.toFloat() to measuredDockH.toFloat())
        .map { (x, y) -> (pos90.translationX - y) to (pos90.translationY + x) }
    for ((xp, yp) in corners90) {
      assertTrue("x'=$xp out of [0, $viewportW]", xp in 0f..viewportW.toFloat())
      assertTrue("y'=$yp out of [0, ${pos90.slotHeightPx}]", yp in 0f..(pos90.slotHeightPx - navBottom).toFloat())
    }

    // -90 deg (earpiece right, physical bottom = x' -> viewportW)
    val neg90 =
      ForcedRotationGeometry.compute(
        rotationDeg = -90,
        viewportW = viewportW,
        viewportH = viewportH,
        measuredDockH = measuredDockH,
        navBottomInset = navBottom,
        leftInset = leftInset,
        rightInset = rightInset,
        density = density,
      )
    // Transform dock corners [0..dockWidthPx, 0..measuredDockH] with rotation -90 around (0,0):
    // x' = tx + y, y' = ty - x
    val cornersNeg90 =
      listOf(0f to 0f, neg90.dockWidthPx.toFloat() to 0f, 0f to measuredDockH.toFloat(), neg90.dockWidthPx.toFloat() to measuredDockH.toFloat())
        .map { (x, y) -> (neg90.translationX + y) to (neg90.translationY - x) }
    for ((xp, yp) in cornersNeg90) {
      assertTrue("x'=$xp out of [0, $viewportW]", xp in 0f..viewportW.toFloat())
      assertTrue("y'=$yp out of [0, ${neg90.slotHeightPx}]", yp in 0f..(neg90.slotHeightPx - navBottom).toFloat())
    }
  }

  @Test
  fun landscapeSplitGeometryDocksPanelAndPreservesPassthroughSide() {
    val density = 3.0f
    val viewportW = 2640
    val viewportH = 1080
    val leftInset = 90
    val rightInset = 120
    val availW = viewportW - leftInset - rightInset

    val rightDocked =
      LandscapeSplitGeometry.compute(
        side = "right",
        viewportW = viewportW,
        viewportH = viewportH,
        measuredDockH = 720,
        topInset = 0,
        bottomInset = 0,
        leftInset = leftInset,
        rightInset = rightInset,
        density = density,
      )
    assertEquals("right", rightDocked.side)
    assertTrue(rightDocked.effectiveWidthDp in 360..540)
    assertEquals(viewportW - rightInset, rightDocked.rightPx)
    assertEquals(rightDocked.rightPx - rightDocked.panelWidthPx, rightDocked.leftPx)
    assertTrue(availW - rightDocked.panelWidthPx >= (availW * 0.40f).toInt())
    assertTrue(rightDocked.deskAreaLeftPx >= leftInset)
    assertTrue(rightDocked.deskAreaRightPx < rightDocked.leftPx)
    assertTrue(rightDocked.deskAreaWidthPx > 0)
    assertTrue(rightDocked.deskAreaHeightPx > 0)

    val leftDocked =
      LandscapeSplitGeometry.compute(
        side = "left",
        viewportW = viewportW,
        viewportH = viewportH,
        measuredDockH = 720,
        topInset = 0,
        bottomInset = 0,
        leftInset = leftInset,
        rightInset = rightInset,
        density = density,
      )
    assertEquals("left", leftDocked.side)
    assertEquals(leftInset, leftDocked.leftPx)
    assertEquals(leftInset + leftDocked.panelWidthPx, leftDocked.rightPx)
    assertTrue(availW - leftDocked.panelWidthPx >= (availW * 0.40f).toInt())
    assertTrue(leftDocked.deskAreaLeftPx > leftDocked.rightPx)
    assertTrue(leftDocked.deskAreaRightPx <= viewportW - rightInset)
    assertTrue(leftDocked.deskAreaWidthPx > 0)
  }

  @Test
  fun overlayViewportResolverHandlesStalePortraitAndShiftedOneUiContainer() {
    // 1. Stale portrait container (1080x2640) right after rotating to landscape (dm=2640x1080)
    val stalePortrait =
      OverlayViewportResolver.resolve(
        dmW = 2640,
        dmH = 1080,
        realWindowW = 2640,
        realWindowH = 1080,
        containerW = 1080,
        containerH = 2640,
        rootTopOnScreen = 0,
        rawTopInset = 72,
        rawBottomInset = 0,
        rawLeftInset = 90,
        rawRightInset = 120,
      )
    assertFalse(stalePortrait.usedContainerBounds)
    assertEquals(2640, stalePortrait.widthPx)
    assertEquals(1080, stalePortrait.heightPx)
    assertEquals(72, stalePortrait.topInsetPx)

    // 2. Samsung One UI landscape window shifted below 72px status bar (containerH = 1008)
    val shiftedOneUi =
      OverlayViewportResolver.resolve(
        dmW = 2640,
        dmH = 1080,
        realWindowW = 2640,
        realWindowH = 1080,
        containerW = 2640,
        containerH = 1008,
        rootTopOnScreen = 72,
        rawTopInset = 72,
        rawBottomInset = 0,
        rawLeftInset = 90,
        rawRightInset = 120,
      )
    assertTrue(shiftedOneUi.usedContainerBounds)
    assertEquals(2640, shiftedOneUi.widthPx)
    assertEquals(1008, shiftedOneUi.heightPx)
    assertEquals(0, shiftedOneUi.topInsetPx)
    assertEquals(0, shiftedOneUi.bottomInsetPx)

    // 3. Edge-to-edge full landscape container keeps full rawTopInset
    val edgeToEdge =
      OverlayViewportResolver.resolve(
        dmW = 2640,
        dmH = 1080,
        realWindowW = 2640,
        realWindowH = 1080,
        containerW = 2640,
        containerH = 1080,
        rootTopOnScreen = 0,
        rawTopInset = 72,
        rawBottomInset = 48,
        rawLeftInset = 90,
        rawRightInset = 120,
      )
    assertTrue(edgeToEdge.usedContainerBounds)
    assertEquals(1080, edgeToEdge.heightPx)
    assertEquals(72, edgeToEdge.topInsetPx)
    assertEquals(48, edgeToEdge.bottomInsetPx)
  }

  @Test
  fun rotationBufferPreserverKeepsBufferAcrossRotationAndResetsOnNewField() {
    val lineField = EditorFieldKey("jp.naver.line.android", 101, isNullOrEmpty = false)
    val otherAppField = EditorFieldKey("com.android.chrome", 202, isNullOrEmpty = false)
    val nullField = EditorFieldKey("", 0, isNullOrEmpty = true)

    val preserver = RotationBufferPreserver(graceWindowMs = 2500L, postRebindSettleMs = 400L)
    preserver.syncInitialOrientation(1)

    // Initial focus in portrait
    assertFalse(preserver.onStartInputDecision(1000L, 1, false, lineField, false))

    // 1. Portrait -> Landscape: config changed, Activity recreates -> preserved
    assertTrue(preserver.onOrientationConfigChanged(2, 2000L))
    assertTrue(preserver.shouldPreserveOnFinishInput(2020L, 2, false))
    assertTrue(preserver.onStartInputDecision(2050L, 2, false, nullField, false))
    assertTrue(preserver.onStartInputDecision(2120L, 2, false, lineField, false))
    // Duplicate relaunch within settle window still preserved
    assertTrue(preserver.onStartInputDecision(2250L, 2, false, lineField, false))

    // 2. Normal blur without rotation resets buffer
    assertFalse(preserver.shouldPreserveOnFinishInput(6000L, 2, false))
    assertFalse(preserver.onStartInputDecision(6050L, 2, false, otherAppField, false))

    // 3. Race: finishInput + rebind fire while physically rotating BEFORE config change -> preserved
    assertTrue(preserver.shouldPreserveOnFinishInput(7000L, 2, isPhysicallyRotating = true))
    assertTrue(preserver.onStartInputDecision(7180L, 1, false, otherAppField, false))
    assertTrue(preserver.onOrientationConfigChanged(1, 7200L))

    // 4. Switching to a DIFFERENT app or password field after rotation resets cleanly
    assertTrue(preserver.onOrientationConfigChanged(2, 8000L))
    assertFalse(preserver.onStartInputDecision(8100L, 2, false, lineField, false))
    assertTrue(preserver.onOrientationConfigChanged(1, 9000L))
    assertFalse(preserver.onStartInputDecision(9100L, 1, false, lineField, isPasswordOrRestricted = true))
  }
}
