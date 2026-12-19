package org.ruhos.ruhi.ime.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CandidateSwipeGestureEvaluatorTest {

  @Test
  fun testHorizontalInterceptRequiresDominantHorizontalDelta() {
    val slop = 16f
    assertTrue(CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(-40f, 8f, slop))
    assertTrue(CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(40f, -10f, slop))
    // Small tap jitter should not intercept click
    assertFalse(CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(10f, 2f, slop))
    // Vertical scroll should not be intercepted as horizontal swipe
    assertFalse(CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(28f, 45f, slop))
    assertFalse(CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(25f, 25f, slop))
  }

  @Test
  fun testSwipeReleaseMapsLeftToNextAndRightToPrev() {
    val threshold = 80f
    assertEquals(
      SwipePagingDirection.NEXT_PAGE,
      CandidateSwipeGestureEvaluator.evaluateSwipeRelease(-120f, 15f, threshold),
    )
    assertEquals(
      SwipePagingDirection.PREV_PAGE,
      CandidateSwipeGestureEvaluator.evaluateSwipeRelease(120f, -10f, threshold),
    )
    // Short swipe ignored
    assertEquals(
      SwipePagingDirection.NONE,
      CandidateSwipeGestureEvaluator.evaluateSwipeRelease(-50f, 0f, threshold),
    )
    assertEquals(
      SwipePagingDirection.NONE,
      CandidateSwipeGestureEvaluator.evaluateSwipeRelease(50f, 0f, threshold),
    )
    // Diagonal/vertical swipe ignored
    assertEquals(
      SwipePagingDirection.NONE,
      CandidateSwipeGestureEvaluator.evaluateSwipeRelease(-95f, 90f, threshold),
    )
  }
}
