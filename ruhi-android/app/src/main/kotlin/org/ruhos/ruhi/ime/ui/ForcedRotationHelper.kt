package org.ruhos.ruhi.ime.ui

class ForcedOrientationTracker(private val debounceMs: Long = 220L) {
  var currentRotationDeg: Int = 0
    private set

  var pendingTargetDeg: Int? = null
    private set

  private var pendingSinceMs: Long = 0L

  fun onSensorAngle(
    sensorDegrees: Int,
    nowMs: Long,
    isSystemPortrait: Boolean,
    enabled: Boolean,
  ): Int? {
    if (!enabled || !isSystemPortrait) {
      pendingTargetDeg = null
      pendingSinceMs = 0L
      if (currentRotationDeg != 0) {
        currentRotationDeg = 0
        return 0
      }
      return null
    }
    if (sensorDegrees < 0) {
      return null
    }
    val deg = ((sensorDegrees % 360) + 360) % 360
    val candidate =
      when {
        deg in 245..295 -> 90
        deg in 65..115 -> -90
        deg <= 35 || deg >= 325 || deg in 145..215 -> 0
        currentRotationDeg == 90 && deg in 225..315 -> 90
        currentRotationDeg == -90 && deg in 45..135 -> -90
        else -> currentRotationDeg
      }
    if (candidate == currentRotationDeg) {
      pendingTargetDeg = null
      pendingSinceMs = 0L
      return null
    }
    if (pendingTargetDeg != candidate) {
      pendingTargetDeg = candidate
      pendingSinceMs = nowMs
      return null
    }
    if (nowMs - pendingSinceMs >= debounceMs) {
      currentRotationDeg = candidate
      pendingTargetDeg = null
      pendingSinceMs = 0L
      return candidate
    }
    return null
  }

  fun pollDebounce(
    nowMs: Long,
    isSystemPortrait: Boolean,
    enabled: Boolean,
  ): Int? {
    if (!enabled || !isSystemPortrait) {
      pendingTargetDeg = null
      pendingSinceMs = 0L
      if (currentRotationDeg != 0) {
        currentRotationDeg = 0
        return 0
      }
      return null
    }
    val pending = pendingTargetDeg ?: return null
    if (pending == currentRotationDeg) {
      pendingTargetDeg = null
      pendingSinceMs = 0L
      return null
    }
    if (nowMs - pendingSinceMs >= debounceMs) {
      currentRotationDeg = pending
      pendingTargetDeg = null
      pendingSinceMs = 0L
      return pending
    }
    return null
  }

  fun reset() {
    currentRotationDeg = 0
    pendingTargetDeg = null
    pendingSinceMs = 0L
  }
}

data class ForcedRotationLayout(
  val rotationDeg: Float,
  val slotWidthPx: Int,
  val slotHeightPx: Int,
  val dockWidthPx: Int,
  val maxDockHeightPx: Int,
  val effectiveWidthDp: Int,
  val effectiveHeightDp: Int,
  val pivotX: Float,
  val pivotY: Float,
  val translationX: Float,
  val translationY: Float,
)

object ForcedRotationGeometry {
  fun compute(
    rotationDeg: Int,
    viewportW: Int,
    viewportH: Int,
    measuredDockH: Int,
    navBottomInset: Int,
    leftInset: Int,
    rightInset: Int,
    density: Float,
  ): ForcedRotationLayout {
    val safeW = viewportW.coerceAtLeast(1)
    val safeH = viewportH.coerceAtLeast(1)
    val safeDensity = density.coerceAtLeast(0.5f)
    val safeNavBottom = navBottomInset.coerceAtLeast(0)
    val safeLeft = leftInset.coerceAtLeast(0)
    val safeRight = rightInset.coerceAtLeast(0)

    val capH = (safeH * 0.63f).toInt().coerceAtLeast(1)
    val minBandH = (500f * safeDensity).toInt().coerceAtMost(capH)
    val maxBandH = (620f * safeDensity).toInt().coerceAtMost(capH)
    val lowH = minOf(minBandH, maxBandH)
    val highH = maxOf(minBandH, maxBandH)
    val bandH =
      (safeH * 0.60f)
        .toInt()
        .coerceIn(lowH, highH)
        .coerceAtLeast(safeNavBottom + 1)
        .coerceAtMost(safeH)

    val dockW = (bandH - safeNavBottom).coerceAtLeast(1)
    val maxDockH = (safeW - safeLeft - safeRight).coerceAtLeast(1)
    val dockH = if (measuredDockH > 0) measuredDockH.coerceAtMost(maxDockH) else maxDockH

    val effectiveWidthDp = (dockW / safeDensity).toInt().coerceAtLeast(240)
    val effectiveHeightDp = (maxDockH / safeDensity).toInt().coerceAtLeast(240)

    val normalizedRot = if (rotationDeg < 0) -90f else 90f
    val tx: Float
    val ty: Float
    if (normalizedRot > 0f) {
      tx = (safeLeft + dockH).toFloat()
      ty = 0f
    } else {
      tx = (safeW - safeRight - dockH).toFloat()
      ty = dockW.toFloat()
    }

    return ForcedRotationLayout(
      rotationDeg = normalizedRot,
      slotWidthPx = safeW,
      slotHeightPx = bandH,
      dockWidthPx = dockW,
      maxDockHeightPx = maxDockH,
      effectiveWidthDp = effectiveWidthDp,
      effectiveHeightDp = effectiveHeightDp,
      pivotX = 0f,
      pivotY = 0f,
      translationX = tx,
      translationY = ty,
    )
  }
}

data class ResolvedOverlayViewport(
  val widthPx: Int,
  val heightPx: Int,
  val topInsetPx: Int,
  val bottomInsetPx: Int,
  val leftInsetPx: Int,
  val rightInsetPx: Int,
  val usedContainerBounds: Boolean,
)

object OverlayViewportResolver {
  fun resolve(
    dmW: Int,
    dmH: Int,
    realWindowW: Int,
    realWindowH: Int,
    containerW: Int,
    containerH: Int,
    rootTopOnScreen: Int,
    rawTopInset: Int,
    rawBottomInset: Int,
    rawLeftInset: Int,
    rawRightInset: Int,
  ): ResolvedOverlayViewport {
    val safeDmW = dmW.coerceAtLeast(1)
    val safeDmH = dmH.coerceAtLeast(1)
    val dmIsLandscape = safeDmW >= safeDmH
    val orientationMatches =
      containerW > 0 && containerH > 0 && ((containerW >= containerH) == dmIsLandscape)
    val viewportW = if (orientationMatches) containerW else safeDmW
    val viewportH = if (orientationMatches) containerH else safeDmH

    val effTop: Int
    val effBottom: Int
    if (orientationMatches && realWindowH > 0) {
      val topSkipped = rootTopOnScreen.coerceAtLeast(0)
      effTop = (rawTopInset - topSkipped).coerceAtLeast(0)
      val bottomSkipped = (realWindowH - (topSkipped + viewportH)).coerceAtLeast(0)
      effBottom = (rawBottomInset - bottomSkipped).coerceAtLeast(0)
    } else {
      effTop = rawTopInset.coerceAtLeast(0)
      effBottom = rawBottomInset.coerceAtLeast(0)
    }

    return ResolvedOverlayViewport(
      widthPx = viewportW,
      heightPx = viewportH,
      topInsetPx = effTop,
      bottomInsetPx = effBottom,
      leftInsetPx = rawLeftInset.coerceAtLeast(0),
      rightInsetPx = rawRightInset.coerceAtLeast(0),
      usedContainerBounds = orientationMatches,
    )
  }
}

data class LandscapeSplitLayout(
  val side: String,
  val panelWidthPx: Int,
  val maxPanelHeightPx: Int,
  val effectiveWidthDp: Int,
  val effectiveHeightDp: Int,
  val leftPx: Int,
  val topPx: Int,
  val rightPx: Int,
  val bottomPx: Int,
  val deskAreaLeftPx: Int,
  val deskAreaTopPx: Int,
  val deskAreaRightPx: Int,
  val deskAreaBottomPx: Int,
  val deskAreaWidthPx: Int,
  val deskAreaHeightPx: Int,
)

object LandscapeSplitGeometry {
  fun compute(
    side: String,
    viewportW: Int,
    viewportH: Int,
    measuredDockH: Int,
    topInset: Int,
    bottomInset: Int,
    leftInset: Int,
    rightInset: Int,
    density: Float,
  ): LandscapeSplitLayout {
    val safeW = viewportW.coerceAtLeast(1)
    val safeH = viewportH.coerceAtLeast(1)
    val safeDensity = density.coerceAtLeast(0.5f)
    val safeTop = topInset.coerceAtLeast(0)
    val safeBottom = bottomInset.coerceAtLeast(0)
    val safeLeft = leftInset.coerceAtLeast(0)
    val safeRight = rightInset.coerceAtLeast(0)

    val availW = (safeW - safeLeft - safeRight).coerceAtLeast(1)
    val availH = (safeH - safeTop - safeBottom).coerceAtLeast(1)

    val minPanelW = (360f * safeDensity).toInt().coerceAtMost(availW)
    val maxPanelW = (520f * safeDensity).toInt().coerceAtMost(availW)
    val panelW =
      (availW * 0.52f)
        .toInt()
        .coerceIn(minOf(minPanelW, maxPanelW), maxOf(minPanelW, maxPanelW))
        .coerceAtLeast(1)

    val dockH = if (measuredDockH > 0) measuredDockH.coerceAtMost(availH) else availH
    val normSide = if (side == "left") "left" else "right"
    val leftPx: Int
    val rightPx: Int
    if (normSide == "left") {
      leftPx = safeLeft
      rightPx = (safeLeft + panelW).coerceAtMost(safeW - safeRight)
    } else {
      rightPx = (safeW - safeRight).coerceAtLeast(safeLeft)
      leftPx = (rightPx - panelW).coerceAtLeast(safeLeft)
    }
    val bottomPx = (safeH - safeBottom).coerceAtLeast(safeTop)
    val topPx = (bottomPx - dockH).coerceAtLeast(safeTop)

    val sideMarginPx = (8f * safeDensity).toInt()
    val splitGapPx = (8f * safeDensity).toInt()
    val vertMarginPx = (6f * safeDensity).toInt()

    val deskAreaLeftPx: Int
    val deskAreaRightPx: Int
    if (normSide == "right") {
      deskAreaLeftPx = (safeLeft + sideMarginPx).coerceAtMost(leftPx)
      deskAreaRightPx = (leftPx - splitGapPx).coerceAtLeast(deskAreaLeftPx + 1)
    } else {
      val maxRightBound = (safeW - safeRight - sideMarginPx).coerceAtLeast(rightPx)
      deskAreaLeftPx = (rightPx + splitGapPx).coerceAtMost(maxRightBound)
      deskAreaRightPx = maxRightBound.coerceAtLeast(deskAreaLeftPx + 1)
    }
    val deskAreaTopPx = (safeTop + vertMarginPx).coerceAtMost(bottomPx)
    val deskAreaBottomPx = (bottomPx - vertMarginPx).coerceAtLeast(deskAreaTopPx + 1)
    val deskAreaWidthPx = (deskAreaRightPx - deskAreaLeftPx).coerceAtLeast(1)
    val deskAreaHeightPx = (deskAreaBottomPx - deskAreaTopPx).coerceAtLeast(1)

    val effectiveWidthDp = (panelW / safeDensity).toInt().coerceAtLeast(240)
    val effectiveHeightDp = (availH / safeDensity).toInt().coerceAtLeast(240)

    return LandscapeSplitLayout(
      side = normSide,
      panelWidthPx = panelW,
      maxPanelHeightPx = availH,
      effectiveWidthDp = effectiveWidthDp,
      effectiveHeightDp = effectiveHeightDp,
      leftPx = leftPx,
      topPx = topPx,
      rightPx = rightPx,
      bottomPx = bottomPx,
      deskAreaLeftPx = deskAreaLeftPx,
      deskAreaTopPx = deskAreaTopPx,
      deskAreaRightPx = deskAreaRightPx,
      deskAreaBottomPx = deskAreaBottomPx,
      deskAreaWidthPx = deskAreaWidthPx,
      deskAreaHeightPx = deskAreaHeightPx,
    )
  }
}

data class EditorFieldKey(
  val packageName: String,
  val fieldId: Int,
  val isNullOrEmpty: Boolean,
) {
  fun isCompatibleWith(other: EditorFieldKey?): Boolean {
    if (other == null || other.isNullOrEmpty || isNullOrEmpty) return false
    if (packageName.isEmpty() || other.packageName.isEmpty()) return false
    if (packageName != other.packageName) return false
    return fieldId == other.fieldId || fieldId == 0 || other.fieldId == 0
  }
}

class RotationBufferPreserver(
  private val graceWindowMs: Long = 2500L,
  private val postRebindSettleMs: Long = 400L,
) {
  private var lastConfigOrientation: Int = 0
  private var activeInputOrientation: Int = 0
  private var activeFieldKey: EditorFieldKey? = null
  private var preservedFieldKey: EditorFieldKey? = null
  private var preserveUntilMs: Long = 0L

  fun syncInitialOrientation(orientation: Int) {
    if (orientation == 0) return
    if (lastConfigOrientation == 0) lastConfigOrientation = orientation
    if (activeInputOrientation == 0) activeInputOrientation = orientation
  }

  fun onOrientationConfigChanged(newOrientation: Int, nowMs: Long): Boolean {
    if (newOrientation == 0) return false
    val changed = lastConfigOrientation != 0 && newOrientation != lastConfigOrientation
    lastConfigOrientation = newOrientation
    if (changed) {
      preserveUntilMs = maxOf(preserveUntilMs, nowMs + graceWindowMs)
      if (preservedFieldKey == null && activeFieldKey?.isNullOrEmpty == false) {
        preservedFieldKey = activeFieldKey
      }
      return true
    }
    return false
  }

  fun shouldPreserveOnFinishInput(
    nowMs: Long,
    currentOrientation: Int,
    isPhysicallyRotating: Boolean,
  ): Boolean {
    val orientationChanged =
      activeInputOrientation != 0 &&
        currentOrientation != 0 &&
        currentOrientation != activeInputOrientation
    val inWindow = nowMs <= preserveUntilMs
    if (inWindow || orientationChanged || isPhysicallyRotating) {
      preserveUntilMs = maxOf(preserveUntilMs, nowMs + graceWindowMs)
      if (preservedFieldKey == null && activeFieldKey?.isNullOrEmpty == false) {
        preservedFieldKey = activeFieldKey
      }
      return true
    }
    return false
  }

  fun onStartInputDecision(
    nowMs: Long,
    currentOrientation: Int,
    restarting: Boolean,
    nextField: EditorFieldKey,
    isPasswordOrRestricted: Boolean,
  ): Boolean {
    if (restarting) {
      if (currentOrientation != 0) activeInputOrientation = currentOrientation
      if (!nextField.isNullOrEmpty) activeFieldKey = nextField
      return true
    }

    val inWindow = nowMs <= preserveUntilMs
    if (inWindow && nextField.isNullOrEmpty) {
      return true
    }

    if (inWindow && !isPasswordOrRestricted && nextField.isCompatibleWith(preservedFieldKey)) {
      if (currentOrientation != 0) activeInputOrientation = currentOrientation
      activeFieldKey = nextField
      preserveUntilMs = minOf(preserveUntilMs, nowMs + postRebindSettleMs)
      return true
    }

    preserveUntilMs = 0L
    preservedFieldKey = null
    if (currentOrientation != 0) activeInputOrientation = currentOrientation
    activeFieldKey = if (nextField.isNullOrEmpty) null else nextField
    return false
  }
}
