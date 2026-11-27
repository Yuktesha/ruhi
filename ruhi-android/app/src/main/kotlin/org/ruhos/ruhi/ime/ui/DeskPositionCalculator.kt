package org.ruhos.ruhi.ime.ui

import kotlin.math.abs
import kotlin.math.roundToInt

data class DeskLayoutSpec(
  val viewportW: Int,
  val viewportH: Int,
  val topInset: Int,
  val bottomInset: Int,
  val sideMarginPx: Int,
  val cursorGapPx: Int,
  val lineHysteresisPx: Int,
  val anchorPadPx: Int,
)

data class CursorAnchor(
  val valid: Boolean,
  val x: Float,
  val top: Float,
  val bottom: Float,
)

data class ComputedDeskPos(
  val x: Int,
  val y: Int,
  val usedCursor: Boolean,
)

object DeskPositionCalculator {
  fun compute(
    mode: String,
    cardW: Int,
    cardH: Int,
    spec: DeskLayoutSpec,
    cursor: CursorAnchor?,
    fallbackXFraction: Float,
    fallbackYFraction: Float,
    prevPos: ComputedDeskPos? = null,
  ): ComputedDeskPos {
    val safeCardW = cardW.coerceAtLeast(0)
    val safeCardH = cardH.coerceAtLeast(0)
    val minX = spec.sideMarginPx
    val maxX = (spec.viewportW - safeCardW - spec.sideMarginPx).coerceAtLeast(minX)
    val minY = spec.topInset + spec.sideMarginPx
    val maxY = (spec.viewportH - spec.bottomInset - safeCardH - spec.sideMarginPx).coerceAtLeast(minY)

    if (
      mode == "cursor_follow" &&
        cursor != null &&
        cursor.valid &&
        cursor.x.isFinite() &&
        cursor.top.isFinite() &&
        cursor.bottom.isFinite()
    ) {
      val belowY = (cursor.bottom + spec.cursorGapPx).roundToInt()
      val aboveY = (cursor.top - spec.cursorGapPx - safeCardH).roundToInt()
      val targetY =
        if (belowY <= maxY) {
          belowY.coerceIn(minY, maxY)
        } else {
          aboveY.coerceIn(minY, maxY)
        }

      val rawX = (cursor.x - spec.anchorPadPx).roundToInt().coerceIn(minX, maxX)
      val targetX =
        if (
          prevPos != null &&
            prevPos.usedCursor &&
            abs(targetY - prevPos.y) <= spec.lineHysteresisPx &&
            cursor.x >= prevPos.x + spec.anchorPadPx &&
            cursor.x <= prevPos.x + safeCardW - spec.anchorPadPx
        ) {
          prevPos.x.coerceIn(minX, maxX)
        } else {
          rawX
        }
      return ComputedDeskPos(x = targetX, y = targetY, usedCursor = true)
    }

    val fx = if (fallbackXFraction.isFinite()) fallbackXFraction.coerceIn(0f, 1f) else 0.5f
    val fy = if (fallbackYFraction.isFinite()) fallbackYFraction.coerceIn(0f, 1f) else 0.78f
    val targetX = (fx * spec.viewportW - safeCardW / 2f).roundToInt().coerceIn(minX, maxX)
    val targetY = (fy * spec.viewportH - safeCardH / 2f).roundToInt().coerceIn(minY, maxY)
    return ComputedDeskPos(x = targetX, y = targetY, usedCursor = false)
  }
}
