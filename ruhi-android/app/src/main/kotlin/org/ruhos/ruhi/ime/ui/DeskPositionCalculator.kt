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

data class LandscapeSplitDeskPlacement(
  val x: Int,
  val y: Int,
  val width: Int,
  val maxCardHeight: Int,
  val placedBelowCursor: Boolean,
  val needsScroll: Boolean,
)

object LandscapeSplitDeskPositioner {
  fun compute(
    areaLeft: Int,
    areaTop: Int,
    areaRight: Int,
    areaBottom: Int,
    cardWidthPx: Int,
    desiredCardHeightPx: Int,
    cursor: CursorAnchor?,
    cursorGapPx: Int,
    minUsableHeightPx: Int,
  ): LandscapeSplitDeskPlacement {
    val areaW = (areaRight - areaLeft).coerceAtLeast(1)
    val areaH = (areaBottom - areaTop).coerceAtLeast(1)
    val safeW = cardWidthPx.coerceIn(1, areaW)
    val safeDesiredH = desiredCardHeightPx.coerceAtLeast(1)
    val safeGap = cursorGapPx.coerceAtLeast(0)
    val minUsable = minUsableHeightPx.coerceIn(1, areaH)

    val targetX =
      if (safeW < areaW && cursor != null && cursor.valid && cursor.x.isFinite()) {
        (cursor.x - safeW * 0.25f).roundToInt().coerceIn(areaLeft, areaRight - safeW)
      } else {
        areaLeft
      }

    if (
      cursor != null &&
        cursor.valid &&
        cursor.top.isFinite() &&
        cursor.bottom.isFinite()
    ) {
      val cTop = cursor.top.roundToInt().coerceIn(areaTop, areaBottom)
      val cBottom = cursor.bottom.roundToInt().coerceIn(cTop, areaBottom)
      val spaceBelow = (areaBottom - (cBottom + safeGap)).coerceAtLeast(0)
      val spaceAbove = ((cTop - safeGap) - areaTop).coerceAtLeast(0)

      if (safeDesiredH <= spaceBelow) {
        return LandscapeSplitDeskPlacement(
          x = targetX,
          y = (cBottom + safeGap).coerceIn(areaTop, (areaBottom - safeDesiredH).coerceAtLeast(areaTop)),
          width = safeW,
          maxCardHeight = spaceBelow.coerceAtLeast(1),
          placedBelowCursor = true,
          needsScroll = false,
        )
      }

      if (spaceAbove >= minUsable || spaceAbove >= spaceBelow) {
        val maxH = spaceAbove.coerceAtLeast(minUsable).coerceAtMost(areaH)
        val actualH = safeDesiredH.coerceAtMost(maxH)
        val y = (cTop - safeGap - actualH).coerceIn(areaTop, (areaBottom - actualH).coerceAtLeast(areaTop))
        return LandscapeSplitDeskPlacement(
          x = targetX,
          y = y,
          width = safeW,
          maxCardHeight = maxH,
          placedBelowCursor = false,
          needsScroll = safeDesiredH > maxH,
        )
      }

      val maxH = spaceBelow.coerceAtLeast(minUsable).coerceAtMost(areaH)
      val actualH = safeDesiredH.coerceAtMost(maxH)
      val y = (cBottom + safeGap).coerceIn(areaTop, (areaBottom - actualH).coerceAtLeast(areaTop))
      return LandscapeSplitDeskPlacement(
        x = targetX,
        y = y,
        width = safeW,
        maxCardHeight = maxH,
        placedBelowCursor = true,
        needsScroll = safeDesiredH > maxH,
      )
    }

    val maxH = areaH
    val actualH = safeDesiredH.coerceAtMost(maxH)
    val y = (areaBottom - actualH).coerceAtLeast(areaTop)
    return LandscapeSplitDeskPlacement(
      x = targetX,
      y = y,
      width = safeW,
      maxCardHeight = maxH,
      placedBelowCursor = false,
      needsScroll = safeDesiredH > maxH,
    )
  }
}

object DeskDisplayModeResolver {
  const val TABLET_SMALLEST_WIDTH_DP = 600

  fun isTabletOrLargeScreen(smallestScreenWidthDp: Int, isSecondaryDisplay: Boolean): Boolean =
    isSecondaryDisplay || smallestScreenWidthDp >= TABLET_SMALLEST_WIDTH_DP

  fun resolve(
    configuredMode: String,
    isTabletOrLargeScreen: Boolean,
    appAwareAutoSwitch: Boolean = false,
    packageName: String = "",
    perAppDeskModes: Map<String, String> = emptyMap(),
  ): String =
    org.ruhos.ruhi.ime.service.HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
      configuredMode = configuredMode,
      appAwareAutoSwitch = appAwareAutoSwitch,
      isTabletOrLargeScreen = isTabletOrLargeScreen,
      packageName = packageName,
      perAppDeskModes = perAppDeskModes,
    )

  fun isFloatingEffective(
    configuredMode: String,
    isTabletOrLargeScreen: Boolean,
    appAwareAutoSwitch: Boolean = false,
    packageName: String = "",
    perAppDeskModes: Map<String, String> = emptyMap(),
  ): Boolean =
    when (
      resolve(
        configuredMode = configuredMode,
        isTabletOrLargeScreen = isTabletOrLargeScreen,
        appAwareAutoSwitch = appAwareAutoSwitch,
        packageName = packageName,
        perAppDeskModes = perAppDeskModes,
      )
    ) {
      "cursor_follow",
      "floating" -> true
      else -> false
    }
}

data class DockedHardwareDeskBudget(
  val maxTotalHeightPx: Int,
  val deskMaxHeightPx: Int,
  val candidateMaxHeightPx: Int,
)

object DockedHardwareDeskBudgetCalculator {
  const val MAX_SCREEN_HEIGHT_FRACTION = 0.35f

  fun compute(
    screenHeightPx: Int,
    fixedChromePx: Int,
    minTotalHeightPx: Int,
    minDeskHeightPx: Int,
    minCandidateHeightPx: Int,
    showDesk: Boolean,
    showCandidates: Boolean,
    naturalCandidateHeightPx: Int,
  ): DockedHardwareDeskBudget {
    val safeScreenH = screenHeightPx.coerceAtLeast(1)
    val maxTotal = maxOf((safeScreenH * MAX_SCREEN_HEIGHT_FRACTION).roundToInt(), minTotalHeightPx)
    val usable = (maxTotal - fixedChromePx.coerceAtLeast(0)).coerceAtLeast(minDeskHeightPx)

    if (showDesk && showCandidates) {
      val maxCandAllowance = (usable - minDeskHeightPx).coerceAtLeast(minCandidateHeightPx)
      val maxCandShare =
        (usable * 0.45f).roundToInt().coerceIn(minCandidateHeightPx, maxCandAllowance)
      val candTarget =
        if (naturalCandidateHeightPx > 0) {
          naturalCandidateHeightPx.coerceAtMost(maxCandShare)
        } else {
          maxCandShare
        }
      val deskMax = (usable - candTarget).coerceAtLeast(minDeskHeightPx)
      val candMax =
        (usable - deskMax).coerceAtLeast(minCandidateHeightPx).coerceAtMost(maxCandShare)
      return DockedHardwareDeskBudget(
        maxTotalHeightPx = maxTotal,
        deskMaxHeightPx = deskMax,
        candidateMaxHeightPx = candMax,
      )
    }

    if (showDesk) {
      return DockedHardwareDeskBudget(
        maxTotalHeightPx = maxTotal,
        deskMaxHeightPx = usable,
        candidateMaxHeightPx = minCandidateHeightPx,
      )
    }

    if (showCandidates) {
      return DockedHardwareDeskBudget(
        maxTotalHeightPx = maxTotal,
        deskMaxHeightPx = minDeskHeightPx,
        candidateMaxHeightPx = usable,
      )
    }

    return DockedHardwareDeskBudget(
      maxTotalHeightPx = maxTotal,
      deskMaxHeightPx = minDeskHeightPx,
      candidateMaxHeightPx = minCandidateHeightPx,
    )
  }
}
