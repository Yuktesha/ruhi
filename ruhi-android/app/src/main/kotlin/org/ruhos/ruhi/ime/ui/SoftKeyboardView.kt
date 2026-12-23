package org.ruhos.ruhi.ime.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.data.ClipboardEntry
import org.ruhos.ruhi.ime.data.EmojiCatalog

class SoftKeyboardView(
  context: Context,
  private val onKeyAction: (SoftKeyActionKind, String) -> Unit,
) : LinearLayout(context) {

  var onClipboardPaste: (String) -> Unit = {}
  var onClipboardTogglePin: (String) -> Unit = {}
  var onClipboardDelete: (String) -> Unit = {}
  var onClipboardClearUnpinned: () -> Unit = {}
  var onClipboardToggleEnabled: () -> Unit = {}
  var onClipboardPanelOpened: () -> Unit = {}
  var onEmojiPick: (String) -> Unit = {}
  var onBottomInsetChanged: () -> Unit = {}

  private data class ThemePalette(
    val boardBg: Int,
    val keyBg: Int,
    val keyPressedBg: Int,
    val fnKeyBg: Int,
    val accentBg: Int,
    val accentPressedBg: Int,
    val toneBg: Int,
    val tonePressedBg: Int,
    val toneText: Int,
    val keyBorder: Int,
    val textPrimary: Int,
    val textMuted: Int,
    val textOnAccent: Int,
  )

  private data class KeySlot(
    val view: View,
    val spec: SoftKeySpec,
    val normalBg: Int,
    val pressedBg: Int,
    val radiusPx: Float,
    val row: Int = 0,
    val col: Int = 0,
  )

  private data class PointerTouchState(
    var slotIdx: Int,
    val downX: Float,
    val downY: Float,
    val downTimeMs: Long,
  )

  private val palette: ThemePalette
  private val isDarkTheme: Boolean
  private val mainHandler = Handler(Looper.getMainLooper())

  private var activePanel: SoftPanelMode = SoftPanelMode.ALPHA
  private var symbolPage: Int = 1
  private var shiftState: SoftShiftState = SoftShiftState.OFF
  private var selectionActive: Boolean = false
  private var lastShiftTapTimeMs: Long = 0L

  private var clipboardEntries: List<ClipboardEntry> = emptyList()
  private var clipboardEnabled: Boolean = true
  private var clipboardDataRevision: Long = 0L

  private var recentEmojis: List<String> = emptyList()
  private var selectedEmojiCategoryId: String? = null
  private var emojiDataRevision: Long = 0L

  private var lastKeyboardMode: String = "hsu"
  private var lastActiveChineseMode: String = "hsu"
  private var lastHasBuffer: Boolean = false
  private var lastSettings: RuhiImeSettings = RuhiImeSettings()
  private var hapticEnabled: Boolean = true
  private var lastNavBottomInset: Int = 0

  private var forcedLandscapeOverride: Boolean = false
  private var landscapeSplitOverride: Boolean = false
  private var boardOpacityPercent: Int = 100
  private var forcedWidthDp: Int = 0
  private var forcedHeightDp: Int = 0
  private var previewMode: Boolean = false

  private var currentTypingContext: TypingTouchContext =
    TypingTouchContext("hsu", SoftPanelMode.ALPHA)
  private val backspaceGuard = BackspaceRepeatGuard()
  private var lastNonLetterGuardActionMs: Long = 0L
  private var lastNonLetterGuardAction: SoftKeyActionKind? = null

  private var activeGridContainer: LinearLayout? = null
  private var activeGridSlots: List<KeySlot> = emptyList()
  private var activeGridRowViews: List<LinearLayout> = emptyList()
  private val activeGridPointers: MutableMap<Int, PointerTouchState> = mutableMapOf()

  private var renderedSignature: String? = null

  private var repeatAction: SoftKeyActionKind? = null
  private var repeatPayload: String = ""

  private var keyPreviewPopup: PopupWindow? = null
  private var keyPreviewTextView: TextView? = null
  private var currentShowKeyPreviewPopup: Boolean = true

  private val keyRepeatRunnable =
    object : Runnable {
      override fun run() {
        val action = repeatAction ?: return
        val level = ErrorCorrectionLevel.fromPref(lastSettings.softKeyboardErrorCorrectionMode)
        if (action == SoftKeyActionKind.BACKSPACE) {
          when (backspaceGuard.onRepeatTick(lastHasBuffer, SystemClock.uptimeMillis())) {
            BackspaceTickDecision.FIRE_IN_BUFFER -> {
              onKeyAction(action, repeatPayload)
              mainHandler.postDelayed(this, backspaceGuard.repeatIntervalMs(true, level))
            }
            BackspaceTickDecision.PAUSE_AFTER_BUFFER_CLEARED -> {
              if (hapticEnabled) {
                performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
              }
              mainHandler.postDelayed(this, 50L)
            }
            BackspaceTickDecision.WAIT_PAUSE -> {
              mainHandler.postDelayed(this, 50L)
            }
            BackspaceTickDecision.FIRE_COMMITTED -> {
              onKeyAction(action, repeatPayload)
              mainHandler.postDelayed(this, backspaceGuard.repeatIntervalMs(false, level))
            }
          }
          return
        }
        onKeyAction(action, repeatPayload)
        mainHandler.postDelayed(this, KEY_REPEAT_MS)
      }
    }

  init {
    isDarkTheme =
      (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    palette =
      if (isDarkTheme) {
        ThemePalette(
          boardBg = Color.parseColor("#121418"),
          keyBg = Color.parseColor("#262A33"),
          keyPressedBg = Color.parseColor("#3B4252"),
          fnKeyBg = Color.parseColor("#1E222A"),
          accentBg = Color.parseColor("#2563EB"),
          accentPressedBg = Color.parseColor("#1D4ED8"),
          toneBg = Color.parseColor("#2B3B55"),
          tonePressedBg = Color.parseColor("#3B5175"),
          toneText = Color.parseColor("#93C5FD"),
          keyBorder = Color.parseColor("#2E3440"),
          textPrimary = Color.parseColor("#F1F5F9"),
          textMuted = Color.parseColor("#94A3B8"),
          textOnAccent = Color.WHITE,
        )
      } else {
        ThemePalette(
          boardBg = Color.parseColor("#E2E8F0"),
          keyBg = Color.parseColor("#FFFFFF"),
          keyPressedBg = Color.parseColor("#CBD5E1"),
          fnKeyBg = Color.parseColor("#CBD5E1"),
          accentBg = Color.parseColor("#1D4ED8"),
          accentPressedBg = Color.parseColor("#1E40AF"),
          toneBg = Color.parseColor("#DBEAFE"),
          tonePressedBg = Color.parseColor("#BFDBFE"),
          toneText = Color.parseColor("#1D4ED8"),
          keyBorder = Color.parseColor("#94A3B8"),
          textPrimary = Color.parseColor("#0F172A"),
          textMuted = Color.parseColor("#475569"),
          textOnAccent = Color.WHITE,
        )
      }

    orientation = VERTICAL
    setBackgroundColor(palette.boardBg)
    applyBoardPadding(computeCurrentMetrics())

    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      applyWindowInsetsCompat(insets)
      insets
    }
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    syncWindowInsetsNow()
  }

  fun syncWindowInsetsNow() {
    applyWindowInsetsCompat(ViewCompat.getRootWindowInsets(this))
    if (isAttachedToWindow) {
      ViewCompat.requestApplyInsets(this)
    }
  }

  fun setPreviewMode(enabled: Boolean) {
    if (previewMode == enabled) return
    previewMode = enabled
    if (enabled) {
      lastNavBottomInset = 0
      hapticEnabled = false
      currentShowKeyPreviewPopup = false
      stopKeyRepeat()
      dismissKeyPreview()
    }
    applyBoardPadding(computeCurrentMetrics())
    requestLayout()
  }

  override fun dispatchTouchEvent(ev: MotionEvent): Boolean =
    if (previewMode) false else super.dispatchTouchEvent(ev)

  private fun applyWindowInsetsCompat(insets: WindowInsetsCompat?) {
    if (previewMode || insets == null) return
    val visibleNav = insets.getInsets(WindowInsetsCompat.Type.navigationBars()).bottom
    val stableNav = insets.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.navigationBars()).bottom
    val cutoutBottom = insets.getInsets(WindowInsetsCompat.Type.displayCutout()).bottom
    val targetBottom = SoftKeyboardMetricsCalculator.resolveBottomInsetPx(visibleNav, stableNav, cutoutBottom)
    if (lastNavBottomInset != targetBottom) {
      lastNavBottomInset = targetBottom
      applyBoardPadding(computeCurrentMetrics())
      requestLayout()
      onBottomInsetChanged()
    }
  }

  override fun onDetachedFromWindow() {
    super.onDetachedFromWindow()
    stopKeyRepeat()
    dismissKeyPreview()
  }

  fun setPanelMode(mode: SoftPanelMode) {
    val wasSelecting = selectionActive
    activePanel = mode
    selectionActive = false
    if (wasSelecting) {
      onKeyAction(SoftKeyActionKind.TOGGLE_SELECT, "off")
    }
    if (mode == SoftPanelMode.CLIPBOARD) {
      onClipboardPanelOpened()
    }
    rebuildGridIfNeeded()
  }

  fun setClipboardData(entries: List<ClipboardEntry>, enabled: Boolean) {
    clipboardEntries = entries
    clipboardEnabled = enabled
    clipboardDataRevision += 1L
    if (activePanel == SoftPanelMode.CLIPBOARD) {
      rebuildGridIfNeeded()
    }
  }

  fun setRecentEmojis(items: List<String>) {
    recentEmojis = items
    emojiDataRevision += 1L
    if (activePanel == SoftPanelMode.EMOJI && effectiveEmojiCategoryId() == EmojiCatalog.CATEGORY_RECENT) {
      rebuildGridIfNeeded()
    }
  }

  private fun effectiveEmojiCategoryId(): String =
    selectedEmojiCategoryId
      ?: if (recentEmojis.isNotEmpty()) EmojiCatalog.CATEGORY_RECENT else EmojiCatalog.CATEGORY_SMILEYS

  fun boardBackgroundColor(): Int = palette.boardBg

  fun translucentBoardBgColor(opacityPercent: Int): Int {
    val alpha = (opacityPercent.coerceIn(60, 100) * 0.82f * 2.55f).roundToInt().coerceIn(0, 255)
    return Color.argb(
      alpha,
      Color.red(palette.boardBg),
      Color.green(palette.boardBg),
      Color.blue(palette.boardBg),
    )
  }

  fun translucentBoardBorderColor(): Int =
    if (isDarkTheme) Color.parseColor("#8CD2AE6D") else Color.parseColor("#8CB0863E")

  fun setLandscapeSplitViewport(
    active: Boolean,
    widthDp: Int = 0,
    heightDp: Int = 0,
    opacityPercent: Int = 100,
  ) {
    val normW = if (active) widthDp.coerceAtLeast(240) else 0
    val normH = if (active) heightDp.coerceAtLeast(180) else 0
    val normOpacity = if (active) opacityPercent.coerceIn(60, 100) else 100
    if (
      landscapeSplitOverride == active &&
        (!active || forcedLandscapeOverride) &&
        forcedWidthDp == normW &&
        forcedHeightDp == normH &&
        boardOpacityPercent == normOpacity
    ) {
      return
    }
    landscapeSplitOverride = active
    forcedLandscapeOverride = active
    forcedWidthDp = normW
    forcedHeightDp = normH
    boardOpacityPercent = normOpacity
    if (active) {
      setBackgroundColor(Color.TRANSPARENT)
    } else {
      setBackgroundColor(palette.boardBg)
    }
    rebuildGridIfNeeded()
  }

  fun setForcedLandscapeViewport(active: Boolean, widthDp: Int = 0, heightDp: Int = 0) {
    val normW = if (active) widthDp.coerceAtLeast(240) else 0
    val normH = if (active) heightDp.coerceAtLeast(240) else 0
    if (
      !landscapeSplitOverride &&
        boardOpacityPercent == 100 &&
        forcedLandscapeOverride == active &&
        forcedWidthDp == normW &&
        forcedHeightDp == normH
    ) {
      return
    }
    landscapeSplitOverride = false
    boardOpacityPercent = 100
    setBackgroundColor(palette.boardBg)
    forcedLandscapeOverride = active
    forcedWidthDp = normW
    forcedHeightDp = normH
    rebuildGridIfNeeded()
  }

  fun renderState(
    keyboardMode: String,
    activeChineseMode: String,
    hasBuffer: Boolean,
    settings: RuhiImeSettings,
    typingContext: TypingTouchContext? = null,
  ) {
    if (keyboardMode != lastKeyboardMode && keyboardMode != "english") {
      shiftState = SoftShiftState.OFF
    }
    lastKeyboardMode = keyboardMode
    lastActiveChineseMode = activeChineseMode
    lastHasBuffer = hasBuffer
    lastSettings = settings
    hapticEnabled = !previewMode && settings.softKeyboardHapticEnabled
    currentTypingContext =
      typingContext?.copy(panelMode = activePanel)
        ?: TypingTouchContext(
          keyboardMode = keyboardMode,
          panelMode = activePanel,
          hasBuffer = hasBuffer,
        )

    rebuildGridIfNeeded()
  }

  private fun stopKeyRepeat() {
    repeatAction = null
    repeatPayload = ""
    mainHandler.removeCallbacks(keyRepeatRunnable)
    backspaceGuard.onUpOrCancel()
  }

  private fun isCurrentGridFourAlphaRows(): Boolean =
    activePanel == SoftPanelMode.ALPHA &&
      (lastKeyboardMode == "standard" ||
        (lastKeyboardMode == "auto" &&
          lastSettings.softAutoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD))

  private fun computeCurrentMetrics(isFourAlphaRows: Boolean = isCurrentGridFourAlphaRows()): SoftKeyboardMetrics {
    if (landscapeSplitOverride && forcedWidthDp > 0 && forcedHeightDp > 0) {
      return SoftKeyboardMetricsCalculator.computeLandscapeSplit(
        panelWidthDp = forcedWidthDp,
        availHeightDp = forcedHeightDp,
        heightScale = lastSettings.softKeyboardHeightScale,
        isFourAlphaRows = isFourAlphaRows,
      )
    }
    if (forcedLandscapeOverride && forcedWidthDp > 0 && forcedHeightDp > 0) {
      return SoftKeyboardMetricsCalculator.computeForcedRotated(
        rotatedWidthDp = forcedWidthDp,
        rotatedAvailHeightDp = forcedHeightDp,
        heightScale = lastSettings.softKeyboardHeightScale,
        isFourAlphaRows = isFourAlphaRows,
      )
    }
    val cfg = resources.configuration
    val sw = cfg.screenWidthDp.takeIf { it > 0 } ?: 360
    val sh = cfg.screenHeightDp.takeIf { it > 0 } ?: 640
    val isLandscape = cfg.orientation == Configuration.ORIENTATION_LANDSCAPE
    return SoftKeyboardMetricsCalculator.compute(
      screenWidthDp = sw,
      screenHeightDp = sh,
      isLandscape = isLandscape,
      heightScale = lastSettings.softKeyboardHeightScale,
      isFourAlphaRows = isFourAlphaRows,
    )
  }

  private fun rebuildGridIfNeeded() {
    val cfg = resources.configuration
    val scale = lastSettings.softKeyboardHeightScale
    val isFourAlpha =
      if (activePanel == SoftPanelMode.CLIPBOARD || activePanel == SoftPanelMode.EMOJI) false
      else isCurrentGridFourAlphaRows()
    val metrics = computeCurrentMetrics(isFourAlphaRows = isFourAlpha)
    currentShowKeyPreviewPopup = !previewMode && metrics.showKeyPreviewPopup && !forcedLandscapeOverride
    applyBoardPadding(metrics)

    val sizeTag =
      if (landscapeSplitOverride) {
        "SPLIT:${forcedWidthDp}x${forcedHeightDp}:$boardOpacityPercent"
      } else if (forcedLandscapeOverride) {
        "FORCED:${forcedWidthDp}x${forcedHeightDp}"
      } else {
        "${cfg.screenWidthDp}x${cfg.screenHeightDp}"
      }
    val clipFlag = !lastSettings.clipboardHistoryEnabled
    val sig =
      when (activePanel) {
        SoftPanelMode.CLIPBOARD ->
          "CLIPBOARD|$scale|${metrics.isCompactLandscape}|$sizeTag|$clipFlag|$clipboardEnabled|$clipboardDataRevision"
        SoftPanelMode.EMOJI -> {
          val catId = effectiveEmojiCategoryId()
          val rev = if (catId == EmojiCatalog.CATEGORY_RECENT) emojiDataRevision else 0L
          "EMOJI|$scale|${metrics.isCompactLandscape}|$sizeTag|$catId|$rev"
        }
        else ->
          "$activePanel|$lastKeyboardMode|$lastActiveChineseMode|${lastSettings.softAutoKeyLayout}|${lastSettings.softAutoKeyCornerOrder}|${lastSettings.softAutoEnScalePercent}|${lastSettings.softAutoBopoScalePercent}|${lastSettings.softKeycapBgHex}|${lastSettings.softKeycapToneBgHex}|${lastSettings.softKeycapEnColorHex}|${lastSettings.softKeycapBopoColorHex}|$shiftState|$symbolPage|$selectionActive|$scale|${metrics.isCompactLandscape}|$sizeTag|$clipFlag"
      }
    if (sig == renderedSignature && childCount > 0) {
      return
    }
    renderedSignature = sig
    stopKeyRepeat()
    dismissKeyPreview()
    activeGridPointers.clear()
    activeGridContainer = null
    activeGridSlots = emptyList()
    activeGridRowViews = emptyList()

    removeAllViews()

    val utilHeightPx = dp(metrics.utilityRowHeightDp)
    val rowGapPx = dp(metrics.rowVerticalGapDp)
    if (activePanel == SoftPanelMode.CLIPBOARD) {
      val utilSpec = SoftKeyboardLayouts.utilityRow(SoftPanelMode.CLIPBOARD)
      addView(
        buildRowView(utilSpec, utilHeightPx, isUtilityRow = true, metrics = metrics),
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          bottomMargin = rowGapPx
        },
      )
      val bodyHeightPx = dp(4 * metrics.mainRowHeightDp + 3 * metrics.rowVerticalGapDp)
      addView(
        buildClipboardPanelView(),
        LayoutParams(LayoutParams.MATCH_PARENT, bodyHeightPx),
      )
      return
    }
    if (activePanel == SoftPanelMode.EMOJI) {
      val utilSpec = SoftKeyboardLayouts.utilityRow(SoftPanelMode.EMOJI)
      addView(
        buildRowView(utilSpec, utilHeightPx, isUtilityRow = true, metrics = metrics),
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          bottomMargin = rowGapPx
        },
      )
      val bodyHeightPx = dp(4 * metrics.mainRowHeightDp + 3 * metrics.rowVerticalGapDp)
      addView(
        buildEmojiPanelView(metrics),
        LayoutParams(LayoutParams.MATCH_PARENT, bodyHeightPx),
      )
      return
    }

    val layoutId = if (activePanel == SoftPanelMode.SYMBOLS) "symbols" else lastKeyboardMode
    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = layoutId,
        activeChineseMode = lastActiveChineseMode,
        hasBuffer = lastHasBuffer,
        shiftState = shiftState,
        symbolPage = symbolPage,
        panelMode = activePanel,
        selectionActive = selectionActive,
        autoKeyLayout = lastSettings.softAutoKeyLayout,
      )

    val keyHeightPx = dp(metrics.mainRowHeightDp)

    addView(
      buildRowView(grid.utilityRow, utilHeightPx, isUtilityRow = true, metrics = metrics),
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = rowGapPx
      },
    )

    addView(
      buildMainGridView(
        grid.mainRows,
        keyHeightPx,
        rowGapPx,
        metrics,
        grid.rowStartSpacerWeights,
        grid.rowEndSpacerWeights,
      ),
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )
  }

  private fun buildClipboardPanelView(): View {
    val panel =
      LinearLayout(context).apply {
        orientation = VERTICAL
      }

    val header =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(32)
      }

    val statusText = if (clipboardEnabled) "記錄中（點此暫停）" else "已暫停（點此啟用）"
    val statusPill =
      buildSmallPill(
        label = statusText,
        bgColor = if (clipboardEnabled) palette.accentBg else palette.fnKeyBg,
        textColor = if (clipboardEnabled) palette.textOnAccent else palette.textPrimary,
      ) {
        triggerTapHaptic(it)
        onClipboardToggleEnabled()
      }
    header.addView(statusPill, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))

    header.addView(View(context), LayoutParams(0, 1, 1f))

    val clearPill =
      buildSmallPill(
        label = "清除未釘選",
        bgColor = palette.fnKeyBg,
        textColor = palette.textPrimary,
      ) {
        triggerTapHaptic(it)
        onClipboardClearUnpinned()
      }
    header.addView(
      clearPill,
      LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
        rightMargin = dp(6)
      },
    )

    val backPill =
      buildSmallPill(
        label = "返回",
        bgColor = palette.fnKeyBg,
        textColor = palette.textPrimary,
      ) {
        triggerTapHaptic(it)
        setPanelMode(SoftPanelMode.ALPHA)
      }
    header.addView(backPill, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))

    panel.addView(
      header,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = dp(6)
      },
    )

    val scroll =
      ScrollView(context).apply {
        isFillViewport = true
      }

    if (clipboardEntries.isEmpty()) {
      val emptyView =
        TextView(context).apply {
          text = "尚未記錄剪貼簿內容\n（系統密碼等敏感複製不會留存）"
          setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
          setTextColor(palette.textMuted)
          gravity = Gravity.CENTER
          setPadding(dp(12), dp(16), dp(12), dp(16))
        }
      scroll.addView(emptyView, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
    } else {
      val listContainer =
        LinearLayout(context).apply {
          orientation = VERTICAL
        }
      val rows = clipboardEntries.chunked(2)
      rows.forEachIndexed { rowIdx, pair ->
        val row =
          LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
          }
        pair.forEachIndexed { colIdx, entry ->
          val card = buildClipCard(entry)
          row.addView(
            card,
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply {
              if (colIdx == 0) rightMargin = dp(6)
            },
          )
        }
        if (pair.size == 1) {
          row.addView(View(context), LayoutParams(0, 1, 1f))
        }
        listContainer.addView(
          row,
          LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            if (rowIdx < rows.lastIndex) bottomMargin = dp(6)
          },
        )
      }
      scroll.addView(
        listContainer,
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
      )
    }

    panel.addView(scroll, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    return panel
  }

  private fun buildEmojiPanelView(metrics: SoftKeyboardMetrics): View {
    val panel =
      LinearLayout(context).apply {
        orientation = VERTICAL
      }

    val categories = EmojiCatalog.categories(recentEmojis)
    val activeCatId = effectiveEmojiCategoryId()
    val activeCategory = categories.firstOrNull { it.id == activeCatId } ?: categories.first()

    val tabBarHeightPx = dp(if (metrics.isCompactLandscape) 26 else 32)
    val tabBar =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
      }
    categories.forEachIndexed { idx, cat ->
      val isSelected = cat.id == activeCategory.id
      val tabView =
        TextView(context).apply {
          text = cat.tabLabel
          setTextSize(TypedValue.COMPLEX_UNIT_SP, if (metrics.isCompactLandscape) 12f else 14f)
          setTextColor(if (isSelected) palette.textOnAccent else palette.textPrimary)
          typeface = if (cat.isKaomoji || isSelected) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
          gravity = Gravity.CENTER
          maxLines = 1
          setSingleLine(true)
          includeFontPadding = false
          background =
            keyBackground(
              if (isSelected) palette.accentBg else palette.fnKeyBg,
              dp(6).toFloat(),
            )
          isClickable = true
          setOnClickListener {
            triggerTapHaptic(it)
            selectedEmojiCategoryId = cat.id
            rebuildGridIfNeeded()
          }
        }
      tabBar.addView(
        tabView,
        LayoutParams(0, LayoutParams.MATCH_PARENT, 1f).apply {
          if (idx < categories.lastIndex) rightMargin = dp(3)
        },
      )
    }
    panel.addView(
      tabBar,
      LayoutParams(LayoutParams.MATCH_PARENT, tabBarHeightPx).apply {
        bottomMargin = dp(4)
      },
    )

    val scroll =
      ScrollView(context).apply {
        isFillViewport = true
      }
    val gridContainer =
      LinearLayout(context).apply {
        orientation = VERTICAL
      }

    val isKaomoji = activeCategory.isKaomoji
    val cols =
      if (isKaomoji) {
        if (metrics.isCompactLandscape) 4 else 3
      } else {
        if (metrics.isCompactLandscape) 10 else 8
      }
    val cellHeightPx =
      if (isKaomoji) {
        dp(if (metrics.isCompactLandscape) 32 else 38)
      } else {
        dp(if (metrics.isCompactLandscape) 34 else 40)
      }
    val textSizeSp =
      if (isKaomoji) {
        if (metrics.isCompactLandscape) 12f else 13.5f
      } else {
        if (metrics.isCompactLandscape) 20f else 24f
      }

    val rows = activeCategory.items.chunked(cols)
    rows.forEachIndexed { rowIdx, rowItems ->
      val row =
        LinearLayout(context).apply {
          orientation = HORIZONTAL
          gravity = Gravity.CENTER_VERTICAL
        }
      rowItems.forEachIndexed { colIdx, item ->
        val cell =
          TextView(context).apply {
            text = item
            setTextSize(TypedValue.COMPLEX_UNIT_SP, textSizeSp)
            setTextColor(palette.textPrimary)
            gravity = Gravity.CENTER
            maxLines = 1
            setSingleLine(true)
            includeFontPadding = false
            if (isKaomoji) {
              background = keyBackground(palette.keyBg, dp(6).toFloat())
              ellipsize = TextUtils.TruncateAt.END
              setPadding(dp(4), 0, dp(4), 0)
            }
            isClickable = true
            setOnClickListener {
              triggerTapHaptic(it)
              onEmojiPick(item)
            }
          }
        row.addView(
          cell,
          LayoutParams(0, cellHeightPx, 1f).apply {
            if (isKaomoji && colIdx < cols - 1) rightMargin = dp(4)
          },
        )
      }
      for (padIdx in rowItems.size until cols) {
        row.addView(
          View(context),
          LayoutParams(0, cellHeightPx, 1f).apply {
            if (isKaomoji && padIdx < cols - 1) rightMargin = dp(4)
          },
        )
      }
      gridContainer.addView(
        row,
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          if (rowIdx < rows.lastIndex) {
            bottomMargin = if (isKaomoji) dp(4) else dp(2)
          }
        },
      )
    }

    scroll.addView(
      gridContainer,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )
    panel.addView(scroll, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

    val bottomRowHeightPx =
      dp(if (metrics.isCompactLandscape) 28 else metrics.mainRowHeightDp.coerceAtMost(42))
    val bottomActionKeys =
      listOf(
        SoftKeySpec(
          label = "返回鍵盤",
          action = SoftKeyActionKind.SWITCH_TO_ALPHA,
          weight = 1.5f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "123",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.0f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "空白",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.2f,
        ),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.2f,
          isFunction = true,
          isRepeatable = true,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.4f,
          isAccent = true,
          isFunction = true,
        ),
      )
    panel.addView(
      buildRowView(bottomActionKeys, bottomRowHeightPx, isUtilityRow = false, metrics = metrics),
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        topMargin = dp(4)
      },
    )

    return panel
  }

  private fun buildClipCard(entry: ClipboardEntry): View {
    val card =
      LinearLayout(context).apply {
        orientation = VERTICAL
        background = keyBackground(palette.keyBg, dp(8).toFloat())
        setPadding(dp(8), dp(6), dp(8), dp(6))
        isClickable = true
        setOnClickListener {
          triggerTapHaptic(it)
          onClipboardPaste(entry.text)
        }
      }

    val preview =
      TextView(context).apply {
        text = entry.text
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
        setTextColor(palette.textPrimary)
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
        minLines = 2
      }
    card.addView(preview, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

    val actionRow =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.END or Gravity.CENTER_VERTICAL
      }

    val pinPill =
      buildSmallPill(
        label = if (entry.pinned) "📌" else "☆",
        bgColor = if (entry.pinned) palette.accentBg else palette.fnKeyBg,
        textColor = if (entry.pinned) palette.textOnAccent else palette.textMuted,
      ) {
        triggerTapHaptic(it)
        onClipboardTogglePin(entry.id)
      }
    actionRow.addView(
      pinPill,
      LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
        rightMargin = dp(4)
      },
    )

    val deletePill =
      buildSmallPill(
        label = "✕",
        bgColor = palette.fnKeyBg,
        textColor = palette.textMuted,
      ) {
        triggerTapHaptic(it)
        onClipboardDelete(entry.id)
      }
    actionRow.addView(deletePill, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))

    card.addView(
      actionRow,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        topMargin = dp(4)
      },
    )

    return card
  }

  private fun buildSmallPill(
    label: String,
    bgColor: Int,
    textColor: Int,
    onClick: (View) -> Unit,
  ): TextView =
    TextView(context).apply {
      text = label
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
      setTextColor(textColor)
      typeface = Typeface.DEFAULT_BOLD
      gravity = Gravity.CENTER
      background = keyBackground(bgColor, dp(6).toFloat())
      setPadding(dp(8), dp(4), dp(8), dp(4))
      isClickable = true
      setOnClickListener(onClick)
    }

  private fun triggerTapHaptic(view: View) {
    if (hapticEnabled) {
      view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
    }
  }

  private fun findNearestKeyIndex(slots: List<KeySlot>, touchX: Float): Int {
    if (slots.isEmpty()) return -1
    var bestIdx = -1
    var bestDist = Float.MAX_VALUE
    for (i in slots.indices) {
      val v = slots[i].view
      if (v.width <= 0) continue
      val left = v.left.toFloat()
      val right = v.right.toFloat()
      if (touchX in left..right) {
        return i
      }
      val center = (left + right) * 0.5f
      val dist = abs(touchX - center)
      if (dist < bestDist) {
        bestDist = dist
        bestIdx = i
      }
    }
    return bestIdx
  }

  private fun shouldShowPreviewForKey(spec: SoftKeySpec, isUtilityRow: Boolean): Boolean =
    !isUtilityRow &&
      !spec.isFunction &&
      (spec.action == SoftKeyActionKind.ENGINE_KEY || spec.action == SoftKeyActionKind.DIRECT_TEXT) &&
      spec.payload != " "

  private fun ensureKeyPreviewPopup(): Pair<PopupWindow, TextView> {
    val existingPopup = keyPreviewPopup
    val existingTv = keyPreviewTextView
    if (existingPopup != null && existingTv != null) {
      return existingPopup to existingTv
    }
    val tv =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 30f)
        typeface = Typeface.DEFAULT_BOLD
        setTextColor(palette.textPrimary)
        gravity = Gravity.CENTER
        includeFontPadding = false
        background =
          GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(10).toFloat()
            setColor(palette.keyBg)
            setStroke(dp(1), palette.keyBorder)
          }
      }
    val popup =
      PopupWindow(tv, dp(52), dp(58), false).apply {
        isTouchable = false
        isClippingEnabled = false
        elevation = dp(8).toFloat()
      }
    keyPreviewPopup = popup
    keyPreviewTextView = tv
    return popup to tv
  }

  private fun showKeyPreview(keyView: View, label: String) {
    if (
      forcedLandscapeOverride ||
        !isAttachedToWindow ||
        windowToken == null ||
        !currentShowKeyPreviewPopup
    ) {
      return
    }
    val (popup, tv) = ensureKeyPreviewPopup()
    tv.text = label
    val previewW = dp(52)
    val previewH = dp(58)
    val loc = IntArray(2)
    keyView.getLocationInWindow(loc)
    val x = (loc[0] + (keyView.width - previewW) / 2).coerceAtLeast(0)
    val y = (loc[1] - previewH - dp(4)).coerceAtLeast(0)
    try {
      if (popup.isShowing) {
        popup.update(x, y, previewW, previewH)
      } else {
        popup.width = previewW
        popup.height = previewH
        popup.showAtLocation(this, Gravity.NO_GRAVITY, x, y)
      }
    } catch (_: WindowManager.BadTokenException) {
    } catch (_: IllegalArgumentException) {
    }
  }

  private fun dismissKeyPreview() {
    val popup = keyPreviewPopup ?: return
    if (popup.isShowing) {
      try {
        popup.dismiss()
      } catch (_: WindowManager.BadTokenException) {
      } catch (_: IllegalArgumentException) {
      }
    }
  }

  private fun setSlotPressed(slot: KeySlot, pressed: Boolean) {
    slot.view.background =
      keyBackground(if (pressed) slot.pressedBg else slot.normalBg, slot.radiusPx)
  }

  private fun buildMainGridHitBoxes(
    slots: List<KeySlot>,
    rowViews: List<LinearLayout>,
  ): List<KeyHitBox> {
    if (slots.isEmpty() || rowViews.isEmpty()) return emptyList()
    val boxes = ArrayList<KeyHitBox>(slots.size)
    slots.forEachIndexed { idx, slot ->
      val rowView = rowViews.getOrNull(slot.row) ?: return@forEachIndexed
      val v = slot.view
      if (v.width <= 0 || rowView.height <= 0) return@forEachIndexed
      boxes.add(
        KeyHitBox(
          index = idx,
          spec = slot.spec,
          left = (rowView.left + v.left).toFloat(),
          top = (rowView.top + v.top).toFloat(),
          right = (rowView.left + v.right).toFloat(),
          bottom = (rowView.top + v.bottom).toFloat(),
          row = slot.row,
          col = slot.col,
        )
      )
    }
    return boxes
  }

  private fun findNearest2DGeometricSlotIndex(
    boxes: List<KeyHitBox>,
    touchX: Float,
    touchY: Float,
  ): Int {
    if (boxes.isEmpty()) return -1
    for (box in boxes) {
      if (touchX in box.left..box.right && touchY in box.top..box.bottom) {
        return box.index
      }
    }
    var bestIdx = -1
    var bestDist = Float.MAX_VALUE
    for (box in boxes) {
      val d = hypot(touchX - box.centerX, touchY - box.centerY)
      if (d < bestDist) {
        bestDist = d
        bestIdx = box.index
      }
    }
    return bestIdx
  }

  private fun shouldGuardRapidRepeatAction(action: SoftKeyActionKind): Boolean =
    action == SoftKeyActionKind.TOGGLE_MODE ||
      action == SoftKeyActionKind.SWITCH_TO_SYMBOLS ||
      action == SoftKeyActionKind.SWITCH_TO_ALPHA ||
      action == SoftKeyActionKind.SWITCH_TO_EMOJI ||
      action == SoftKeyActionKind.SWITCH_TO_NUMPAD ||
      action == SoftKeyActionKind.SWITCH_TO_EDIT ||
      action == SoftKeyActionKind.SWITCH_TO_CLIPBOARD ||
      action == SoftKeyActionKind.ENTER

  private fun dispatchMainGridKeySpec(spec: SoftKeySpec, level: ErrorCorrectionLevel) {
    if (level != ErrorCorrectionLevel.OFF && shouldGuardRapidRepeatAction(spec.action)) {
      val now = SystemClock.uptimeMillis()
      if (
        lastNonLetterGuardAction == spec.action &&
          now - lastNonLetterGuardActionMs in 0L until RAPID_NON_LETTER_DEBOUNCE_MS
      ) {
        return
      }
      lastNonLetterGuardAction = spec.action
      lastNonLetterGuardActionMs = now
    }
    dispatchKeySpec(spec)
  }

  private fun startRepeatableSlot(slot: KeySlot, level: ErrorCorrectionLevel) {
    val payload = effectivePayload(slot.spec)
    repeatAction = slot.spec.action
    repeatPayload = payload
    if (slot.spec.action == SoftKeyActionKind.BACKSPACE) {
      backspaceGuard.onDown(lastHasBuffer, SystemClock.uptimeMillis(), level)
    }
    onKeyAction(slot.spec.action, payload)
    mainHandler.removeCallbacks(keyRepeatRunnable)
    mainHandler.postDelayed(keyRepeatRunnable, KEY_REPEAT_INITIAL_DELAY_MS)
  }

  @SuppressLint("ClickableViewAccessibility")
  private fun buildMainGridView(
    mainRows: List<List<SoftKeySpec>>,
    rowHeightPx: Int,
    rowGapPx: Int,
    metrics: SoftKeyboardMetrics,
    rowStartSpacerWeights: List<Float> = emptyList(),
    rowEndSpacerWeights: List<Float> = emptyList(),
  ): LinearLayout {
    val gridContainer =
      LinearLayout(context).apply {
        orientation = VERTICAL
      }
    val allSlots = ArrayList<KeySlot>(48)
    val rowViews = ArrayList<LinearLayout>(mainRows.size)

    mainRows.forEachIndexed { rowIdx, keys ->
      val row =
        LinearLayout(context).apply {
          orientation = HORIZONTAL
          gravity = Gravity.CENTER_VERTICAL
        }
      val startSpacer = rowStartSpacerWeights.getOrElse(rowIdx) { 0f }
      val endSpacer = rowEndSpacerWeights.getOrElse(rowIdx) { 0f }
      val gapPx =
        dp(
          if (keys.size >= 11 || startSpacer > 0f || endSpacer > 0f || isCurrentGridFourAlphaRows()) {
            metrics.keyHorizontalGapWideDp
          } else {
            metrics.keyHorizontalGapNormalDp
          }
        )
      if (startSpacer > 0f) {
        row.addView(
          View(context),
          LayoutParams(0, rowHeightPx, startSpacer).apply {
            rightMargin = gapPx / 2
          },
        )
      }
      keys.forEachIndexed { colIdx, spec ->
        val slot = buildKeyView(spec, isUtilityRow = false, metrics = metrics, row = rowIdx, col = colIdx)
        allSlots.add(slot)
        val lp =
          LayoutParams(0, rowHeightPx, spec.weight).apply {
            if (colIdx < keys.lastIndex) {
              rightMargin = gapPx
            }
          }
        row.addView(slot.view, lp)
      }
      if (endSpacer > 0f) {
        row.addView(
          View(context),
          LayoutParams(0, rowHeightPx, endSpacer).apply {
            leftMargin = gapPx - gapPx / 2
          },
        )
      }
      rowViews.add(row)
      gridContainer.addView(
        row,
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          if (rowIdx < mainRows.lastIndex) {
            bottomMargin = rowGapPx
          }
        },
      )
    }

    activeGridContainer = gridContainer
    activeGridSlots = allSlots
    activeGridRowViews = rowViews

    gridContainer.setOnTouchListener { v, event ->
      if (activeGridContainer !== v) return@setOnTouchListener false
      val level = ErrorCorrectionLevel.fromPref(lastSettings.softKeyboardErrorCorrectionMode)
      val ctx = currentTypingContext.copy(panelMode = activePanel, hasBuffer = lastHasBuffer)

      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN,
        MotionEvent.ACTION_POINTER_DOWN -> {
          val pIdx = event.actionIndex
          val pId = event.getPointerId(pIdx)
          val tx = event.getX(pIdx)
          val ty = event.getY(pIdx)
          val now = SystemClock.uptimeMillis()

          var preRebuildBoxes: List<KeyHitBox>? = null

          // Two-thumb rollover: commit earlier active non-repeatable pointer immediately
          if (activeGridPointers.isNotEmpty()) {
            val existingIds = activeGridPointers.keys.toList()
            for (oldId in existingIds) {
              val oldState = activeGridPointers[oldId] ?: continue
              if (oldState.slotIdx in allSlots.indices) {
                val oldSlot = allSlots[oldState.slotIdx]
                if (!oldSlot.spec.isRepeatable) {
                  if (preRebuildBoxes == null) {
                    preRebuildBoxes = buildMainGridHitBoxes(allSlots, rowViews)
                  }
                  activeGridPointers.remove(oldId)
                  setSlotPressed(oldSlot, false)
                  dispatchMainGridKeySpec(oldSlot.spec, level)
                }
              } else {
                activeGridPointers.remove(oldId)
              }
            }
          }

          // If committing the previous key rebuilt the grid (e.g. Shift ONCE -> lower),
          // map using preRebuildBoxes geometry onto the newly built slots of the same (row, col).
          if (activeGridContainer !== v) {
            val oldBoxes = preRebuildBoxes ?: return@setOnTouchListener true
            val res =
              TouchErrorCorrector.resolveKey(
                boxes = oldBoxes,
                touchX = tx,
                touchY = ty,
                gridWidth = v.width.toFloat(),
                gridHeight = v.height.toFloat(),
                ctx = currentTypingContext.copy(panelMode = activePanel, hasBuffer = lastHasBuffer),
                level = level,
              )
            if (res.rejectedEdge || res.keyIndex !in oldBoxes.indices) return@setOnTouchListener true
            val hitBox = oldBoxes[res.keyIndex]
            val newSlot =
              activeGridSlots.firstOrNull { it.row == hitBox.row && it.col == hitBox.col }
                ?: return@setOnTouchListener true
            if (newSlot.spec.isRepeatable) {
              startRepeatableSlot(newSlot, level)
            } else {
              setSlotPressed(newSlot, true)
              triggerTapHaptic(newSlot.view)
              dispatchMainGridKeySpec(newSlot.spec, level)
            }
            return@setOnTouchListener true
          }

          val boxes = buildMainGridHitBoxes(allSlots, rowViews)
          val res =
            TouchErrorCorrector.resolveKey(
              boxes = boxes,
              touchX = tx,
              touchY = ty,
              gridWidth = v.width.toFloat(),
              gridHeight = v.height.toFloat(),
              ctx = ctx,
              level = level,
            )
          if (res.rejectedEdge || res.keyIndex !in allSlots.indices) {
            return@setOnTouchListener true
          }

          val slot = allSlots[res.keyIndex]
          activeGridPointers[pId] = PointerTouchState(res.keyIndex, tx, ty, now)
          setSlotPressed(slot, true)
          triggerTapHaptic(slot.view)
          if (
            metrics.showKeyPreviewPopup &&
              !forcedLandscapeOverride &&
              shouldShowPreviewForKey(slot.spec, isUtilityRow = false)
          ) {
            val previewLabel =
              if (
                slot.spec.useDiagonalCorners &&
                  slot.spec.highlightSubLabel &&
                  slot.spec.payload.length == 1
              ) {
                slot.spec.payload
              } else {
                slot.spec.label
              }
            showKeyPreview(slot.view, previewLabel)
          } else {
            dismissKeyPreview()
          }
          if (slot.spec.isRepeatable) {
            startRepeatableSlot(slot, level)
          }
          true
        }

        MotionEvent.ACTION_MOVE -> {
          val vTol = dp(28)
          val hystPx =
            when (level) {
              ErrorCorrectionLevel.OFF -> 0f
              ErrorCorrectionLevel.STANDARD -> dp(6).toFloat()
              ErrorCorrectionLevel.STRONG -> dp(9).toFloat()
            }
          val boxes = buildMainGridHitBoxes(allSlots, rowViews)

          for (pIdx in 0 until event.pointerCount) {
            val pId = event.getPointerId(pIdx)
            val state = activeGridPointers[pId] ?: continue
            val tx = event.getX(pIdx)
            val ty = event.getY(pIdx)

            if (ty < -vTol || ty > v.height + vTol) {
              if (state.slotIdx in allSlots.indices) {
                val oldSlot = allSlots[state.slotIdx]
                setSlotPressed(oldSlot, false)
                if (oldSlot.spec.isRepeatable) stopKeyRepeat()
                state.slotIdx = -1
              }
              if (activeGridPointers.values.none { it.slotIdx >= 0 }) {
                dismissKeyPreview()
              }
              continue
            }

            if (state.slotIdx in boxes.indices && hystPx > 0f) {
              val curBox = boxes[state.slotIdx]
              if (
                tx >= curBox.left - hystPx &&
                  tx <= curBox.right + hystPx &&
                  ty >= curBox.top - hystPx &&
                  ty <= curBox.bottom + hystPx
              ) {
                continue
              }
            }

            val nextIdx = findNearest2DGeometricSlotIndex(boxes, tx, ty)
            if (nextIdx != state.slotIdx) {
              if (state.slotIdx in allSlots.indices) {
                val oldSlot = allSlots[state.slotIdx]
                setSlotPressed(oldSlot, false)
                if (oldSlot.spec.isRepeatable) stopKeyRepeat()
              }
              state.slotIdx = nextIdx
              if (nextIdx in allSlots.indices) {
                val nextSlot = allSlots[nextIdx]
                setSlotPressed(nextSlot, true)
                if (
                  metrics.showKeyPreviewPopup &&
                    !forcedLandscapeOverride &&
                    shouldShowPreviewForKey(nextSlot.spec, isUtilityRow = false)
                ) {
                  val previewLabel =
                    if (
                      nextSlot.spec.useDiagonalCorners &&
                        nextSlot.spec.highlightSubLabel &&
                        nextSlot.spec.payload.length == 1
                    ) {
                      nextSlot.spec.payload
                    } else {
                      nextSlot.spec.label
                    }
                  showKeyPreview(nextSlot.view, previewLabel)
                } else {
                  dismissKeyPreview()
                }
                if (nextSlot.spec.isRepeatable) {
                  startRepeatableSlot(nextSlot, level)
                }
              } else {
                dismissKeyPreview()
              }
            }
          }
          true
        }

        MotionEvent.ACTION_UP,
        MotionEvent.ACTION_POINTER_UP -> {
          val pIdx = event.actionIndex
          val pId = event.getPointerId(pIdx)
          val tx = event.getX(pIdx)
          val ty = event.getY(pIdx)
          val state = activeGridPointers.remove(pId)
          if (activeGridPointers.isEmpty()) {
            dismissKeyPreview()
          }

          if (state != null && state.slotIdx in allSlots.indices) {
            val slot = allSlots[state.slotIdx]
            setSlotPressed(slot, false)
            if (slot.spec.isRepeatable) {
              stopKeyRepeat()
            } else {
              val releaseTol = dp(36)
              if (ty >= -releaseTol && ty <= v.height + releaseTol) {
                val keyW = slot.view.width.toFloat().coerceAtLeast(1f)
                val dist = hypot(tx - state.downX, ty - state.downY)
                var finalSlot = slot
                if (level != ErrorCorrectionLevel.OFF && dist <= keyW * 0.48f) {
                  val (bx, by) =
                    TouchErrorCorrector.blendTapPoint(state.downX, state.downY, tx, ty, keyW, level)
                  val boxes = buildMainGridHitBoxes(allSlots, rowViews)
                  val res =
                    TouchErrorCorrector.resolveKey(
                      boxes = boxes,
                      touchX = bx,
                      touchY = by,
                      gridWidth = v.width.toFloat(),
                      gridHeight = v.height.toFloat(),
                      ctx = ctx,
                      level = level,
                    )
                  if (res.rejectedEdge) {
                    return@setOnTouchListener true
                  }
                  if (res.keyIndex in allSlots.indices) {
                    finalSlot = allSlots[res.keyIndex]
                  }
                }
                dispatchMainGridKeySpec(finalSlot.spec, level)
              }
            }
          } else if (activeGridPointers.isEmpty()) {
            stopKeyRepeat()
          }
          true
        }

        MotionEvent.ACTION_CANCEL -> {
          dismissKeyPreview()
          for (state in activeGridPointers.values) {
            if (state.slotIdx in allSlots.indices) {
              setSlotPressed(allSlots[state.slotIdx], false)
            }
          }
          activeGridPointers.clear()
          stopKeyRepeat()
          true
        }

        else -> false
      }
    }

    return gridContainer
  }

  @SuppressLint("ClickableViewAccessibility")
  private fun buildRowView(
    keys: List<SoftKeySpec>,
    rowHeightPx: Int,
    isUtilityRow: Boolean,
    metrics: SoftKeyboardMetrics,
  ): LinearLayout {
    val row =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
      }
    val gapPx =
      dp(if (keys.size >= 11) metrics.keyHorizontalGapWideDp else metrics.keyHorizontalGapNormalDp)
    val rowKeys = ArrayList<KeySlot>(keys.size)
    keys.forEachIndexed { idx, spec ->
      val slot = buildKeyView(spec, isUtilityRow, metrics)
      rowKeys.add(slot)
      val lp =
        LayoutParams(0, rowHeightPx, spec.weight).apply {
          if (idx < keys.lastIndex) {
            rightMargin = gapPx
          }
        }
      row.addView(slot.view, lp)
    }

    var activeIdx = -1

    row.setOnTouchListener { v, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          val idx = findNearestKeyIndex(rowKeys, event.x)
          if (idx !in rowKeys.indices) return@setOnTouchListener false
          activeIdx = idx
          val slot = rowKeys[idx]
          setSlotPressed(slot, true)
          triggerTapHaptic(slot.view)
          if (metrics.showKeyPreviewPopup && shouldShowPreviewForKey(slot.spec, isUtilityRow)) {
            showKeyPreview(slot.view, slot.spec.label)
          } else {
            dismissKeyPreview()
          }
          if (slot.spec.isRepeatable) {
            val payload = effectivePayload(slot.spec)
            repeatAction = slot.spec.action
            repeatPayload = payload
            onKeyAction(slot.spec.action, payload)
            mainHandler.removeCallbacks(keyRepeatRunnable)
            mainHandler.postDelayed(keyRepeatRunnable, KEY_REPEAT_INITIAL_DELAY_MS)
          }
          true
        }
        MotionEvent.ACTION_MOVE -> {
          val vTol = dp(24)
          if (event.y < -vTol || event.y > v.height + vTol) {
            if (activeIdx in rowKeys.indices) {
              val oldSlot = rowKeys[activeIdx]
              setSlotPressed(oldSlot, false)
              if (oldSlot.spec.isRepeatable) stopKeyRepeat()
              activeIdx = -1
            }
            dismissKeyPreview()
            return@setOnTouchListener true
          }
          val nextIdx = findNearestKeyIndex(rowKeys, event.x)
          if (nextIdx != activeIdx) {
            if (activeIdx in rowKeys.indices) {
              val oldSlot = rowKeys[activeIdx]
              setSlotPressed(oldSlot, false)
              if (oldSlot.spec.isRepeatable) stopKeyRepeat()
            }
            activeIdx = nextIdx
            if (nextIdx in rowKeys.indices) {
              val nextSlot = rowKeys[nextIdx]
              setSlotPressed(nextSlot, true)
              if (
                metrics.showKeyPreviewPopup && shouldShowPreviewForKey(nextSlot.spec, isUtilityRow)
              ) {
                showKeyPreview(nextSlot.view, nextSlot.spec.label)
              } else {
                dismissKeyPreview()
              }
              if (nextSlot.spec.isRepeatable) {
                val payload = effectivePayload(nextSlot.spec)
                repeatAction = nextSlot.spec.action
                repeatPayload = payload
                onKeyAction(nextSlot.spec.action, payload)
                mainHandler.removeCallbacks(keyRepeatRunnable)
                mainHandler.postDelayed(keyRepeatRunnable, KEY_REPEAT_INITIAL_DELAY_MS)
              }
            } else {
              dismissKeyPreview()
            }
          }
          true
        }
        MotionEvent.ACTION_UP -> {
          dismissKeyPreview()
          val firedIdx = activeIdx
          activeIdx = -1
          if (firedIdx in rowKeys.indices) {
            val slot = rowKeys[firedIdx]
            setSlotPressed(slot, false)
            if (slot.spec.isRepeatable) {
              stopKeyRepeat()
            } else {
              val releaseTol = dp(36)
              if (event.y >= -releaseTol && event.y <= v.height + releaseTol) {
                dispatchKeySpec(slot.spec)
              }
            }
          } else {
            stopKeyRepeat()
          }
          true
        }
        MotionEvent.ACTION_CANCEL -> {
          dismissKeyPreview()
          if (activeIdx in rowKeys.indices) {
            setSlotPressed(rowKeys[activeIdx], false)
          }
          activeIdx = -1
          stopKeyRepeat()
          true
        }
        else -> false
      }
    }
    return row
  }

  private fun effectivePayload(spec: SoftKeySpec): String {
    val isNavKey =
      spec.action == SoftKeyActionKind.LEFT ||
        spec.action == SoftKeyActionKind.RIGHT ||
        spec.action == SoftKeyActionKind.UP ||
        spec.action == SoftKeyActionKind.DOWN ||
        spec.action == SoftKeyActionKind.HOME ||
        spec.action == SoftKeyActionKind.END
    return if (selectionActive && activePanel == SoftPanelMode.EDIT && isNavKey) {
      "select"
    } else {
      spec.payload
    }
  }

  private fun buildKeyView(
    spec: SoftKeySpec,
    isUtilityRow: Boolean,
    metrics: SoftKeyboardMetrics,
    row: Int = 0,
    col: Int = 0,
  ): KeySlot {
    val container =
      LinearLayout(context).apply {
        orientation = VERTICAL
        gravity = Gravity.CENTER
        isClickable = false
        isFocusable = false
        val padH = dp(2)
        val padV = dp(if (metrics.isCompactLandscape) 1 else 2)
        setPadding(padH, padV, padH, padV)
      }

    val customKeyBg = parseOptionalColorOrNull(lastSettings.softKeycapBgHex)
    val customToneBg = parseOptionalColorOrNull(lastSettings.softKeycapToneBgHex)
    val customEnFg = parseOptionalColorOrNull(lastSettings.softKeycapEnColorHex)
    val customBopoFg = parseOptionalColorOrNull(lastSettings.softKeycapBopoColorHex)
    val isDaikienTone =
      spec.action == SoftKeyActionKind.ENGINE_KEY && spec.isAccent && !isUtilityRow
    val normalBg =
      when {
        isDaikienTone -> customToneBg ?: palette.toneBg
        spec.isAccent -> palette.accentBg
        spec.isFunction -> palette.fnKeyBg
        !isUtilityRow -> customKeyBg ?: palette.keyBg
        else -> palette.keyBg
      }
    val pressedBg =
      when {
        isDaikienTone -> customToneBg?.let(::derivePressedColor) ?: palette.tonePressedBg
        spec.isAccent -> palette.accentPressedBg
        !spec.isFunction && !isUtilityRow -> customKeyBg?.let(::derivePressedColor) ?: palette.keyPressedBg
        else -> palette.keyPressedBg
      }
    val fgPrimary =
      when {
        isDaikienTone -> palette.toneText
        spec.isAccent -> palette.textOnAccent
        else -> palette.textPrimary
      }
    val fgSub =
      when {
        isDaikienTone -> palette.toneText
        spec.isAccent -> palette.textOnAccent
        else -> palette.textMuted
      }
    val radiusPx = dp(if (isUtilityRow) 6 else 7).toFloat()

    if (spec.useDiagonalCorners && spec.subLabel.isNotEmpty() && !isUtilityRow) {
      val isToneMark = isDaikienTone && spec.label in setOf("ˇ", "ˋ", "ˊ", "˙")
      val enTopLeft =
        lastSettings.softAutoKeyCornerOrder != RuhiImeSettings.SOFT_AUTO_CORNER_BOPO_TOP_LEFT
      val fontSpec =
        SoftKeyboardLayouts.computeAutoDiagonalKeycapFonts(
          mainRowHeightDp = metrics.mainRowHeightDp,
          enTopLeft = enTopLeft,
          enScalePercent = lastSettings.softAutoEnScalePercent,
          bopoScalePercent = lastSettings.softAutoBopoScalePercent,
        )
      val enSp = fontSpec.enSp
      val bopoSp =
        if (isToneMark) {
          if (spec.label == "˙") fontSpec.neutralToneSp else fontSpec.toneSp
        } else {
          fontSpec.bopoSp
        }
      val hasVirtualPad =
        spec.opticalPadStartWeight > 0f || spec.opticalPadEndWeight > 0f
      val frame =
        android.widget.FrameLayout(context).apply {
          isClickable = false
          isFocusable = false
          clipToPadding = false
          val padH = dp(if (metrics.isCompactLandscape) 2 else 3)
          val padV = dp(1)
          setPadding(padH, padV, padH, padV)
          if (!hasVirtualPad) {
            background = keyBackground(normalBg, radiusPx)
          }
        }
      val bopoView =
        TextView(context).apply {
          text = spec.label
          setTextSize(TypedValue.COMPLEX_UNIT_DIP, bopoSp)
          setTextColor(customBopoFg ?: fgPrimary)
          typeface = if (isToneMark || spec.isAccent) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
          maxLines = 1
          setSingleLine(true)
          includeFontPadding = false
          if (isToneMark && enTopLeft) {
            val shiftDp = (bopoSp * if (spec.label == "˙") 0.28f else 0.22f).roundToInt()
            translationY = dp(shiftDp).toFloat()
          }
        }
      val enView =
        TextView(context).apply {
          text = spec.subLabel
          setTextSize(TypedValue.COMPLEX_UNIT_DIP, enSp)
          setTextColor(
            when {
              spec.highlightSubLabel -> palette.accentBg
              customEnFg != null -> customEnFg
              enTopLeft -> fgPrimary
              else -> fgSub
            }
          )
          typeface =
            if (spec.highlightSubLabel || enTopLeft) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
          maxLines = 1
          setSingleLine(true)
          includeFontPadding = false
        }
      val topLeftGravity = Gravity.TOP or Gravity.START
      val bottomRightGravity = Gravity.BOTTOM or Gravity.END
      frame.addView(
        if (enTopLeft) enView else bopoView,
        android.widget.FrameLayout.LayoutParams(
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          topLeftGravity,
        ),
      )
      frame.addView(
        if (enTopLeft) bopoView else enView,
        android.widget.FrameLayout.LayoutParams(
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          bottomRightGravity,
        ),
      )
      val slotView: View =
        if (hasVirtualPad) {
          LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            isClickable = false
            isFocusable = false
            background = keyBackground(normalBg, radiusPx)
            if (spec.opticalPadStartWeight > 0f) {
              addView(View(context), LayoutParams(0, LayoutParams.MATCH_PARENT, spec.opticalPadStartWeight))
            }
            val innerWeight =
              (spec.weight - spec.opticalPadStartWeight - spec.opticalPadEndWeight).coerceAtLeast(0.5f)
            addView(frame, LayoutParams(0, LayoutParams.MATCH_PARENT, innerWeight))
            if (spec.opticalPadEndWeight > 0f) {
              addView(View(context), LayoutParams(0, LayoutParams.MATCH_PARENT, spec.opticalPadEndWeight))
            }
          }
        } else {
          frame
        }
      return KeySlot(
        view = slotView,
        spec = spec,
        normalBg = normalBg,
        pressedBg = pressedBg,
        radiusPx = radiusPx,
        row = row,
        col = col,
      )
    }

    if (spec.useQuadCorners && !isUtilityRow) {
      val bopoChars = spec.subLabel.map { it.toString() }
      val fontSpec =
        SoftKeyboardLayouts.computeQuadCornerKeycapFonts(
          mainRowHeightDp = metrics.mainRowHeightDp,
          bopoCount = bopoChars.size,
          enScalePercent = lastSettings.softAutoEnScalePercent,
          bopoScalePercent = lastSettings.softAutoBopoScalePercent,
          boardWidthDp = metrics.boardWidthDp,
        )
      val frame =
        android.widget.FrameLayout(context).apply {
          isClickable = false
          isFocusable = false
          clipToPadding = false
          val padH = dp(2)
          val padV = dp(2)
          setPadding(padH, padV, padH, padV)
          background = keyBackground(normalBg, radiusPx)
        }
      if (bopoChars.isNotEmpty()) {
        val bopoUnit =
          BopoUnitView(
            context = context,
            symbols = bopoChars,
            bopoSp = fontSpec.bopoSp,
            toneSp = fontSpec.toneSp,
            neutralToneSp = fontSpec.neutralToneSp,
            normalColor = customBopoFg ?: fgSub,
            toneColor = customBopoFg ?: palette.toneText,
          )
        frame.addView(
          bopoUnit,
          android.widget.FrameLayout.LayoutParams(
            android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
            android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM or Gravity.END,
          ),
        )
      }
      val enView =
        TextView(context).apply {
          text = spec.label
          setTextSize(TypedValue.COMPLEX_UNIT_DIP, fontSpec.enSp)
          setTextColor(customEnFg ?: fgPrimary)
          typeface = Typeface.DEFAULT_BOLD
          maxLines = 1
          setSingleLine(true)
          includeFontPadding = false
        }
      frame.addView(
        enView,
        android.widget.FrameLayout.LayoutParams(
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          android.widget.FrameLayout.LayoutParams.WRAP_CONTENT,
          Gravity.TOP or Gravity.START,
        ),
      )
      return KeySlot(
        view = frame,
        spec = spec,
        normalBg = normalBg,
        pressedBg = pressedBg,
        radiusPx = radiusPx,
        row = row,
        col = col,
      )
    }

    container.background = keyBackground(normalBg, radiusPx)

    val isAutoHsuKey =
      lastKeyboardMode == "auto" &&
        lastSettings.softAutoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU &&
        activePanel == SoftPanelMode.ALPHA &&
        !isUtilityRow &&
        !spec.isFunction &&
        spec.action == SoftKeyActionKind.ENGINE_KEY &&
        spec.payload.length == 1 &&
        spec.payload[0] in 'a'..'z'
    val isAutoDaikienSubKey =
      isCurrentGridFourAlphaRows() && !isUtilityRow && spec.subLabel.isNotEmpty()
    if (spec.subLabel.isNotEmpty()) {
      val baseSubSp =
        when {
          isAutoDaikienSubKey -> if (metrics.isCompactLandscape) 8f else 9f
          metrics.isCompactLandscape -> 8.5f
          else -> 9.5f
        }
      val effSubSp =
        when {
          !isUtilityRow && !spec.isFunction && containsBopomofoOrTone(spec.subLabel) ->
            (baseSubSp * (lastSettings.softAutoBopoScalePercent / 100f)).coerceIn(6f, 32f)
          !isUtilityRow && !spec.isFunction && spec.subLabel.any { it.isLetter() } ->
            (baseSubSp * (lastSettings.softAutoEnScalePercent / 100f)).coerceIn(6f, 32f)
          else -> baseSubSp
        }
      val subView =
        TextView(context).apply {
          text = spec.subLabel
          setTextSize(TypedValue.COMPLEX_UNIT_DIP, effSubSp)
          setTextColor(if (!isUtilityRow && !spec.isFunction) customBopoFg ?: fgSub else fgSub)
          gravity = Gravity.CENTER
          maxLines = 1
          setSingleLine(true)
          includeFontPadding = false
        }
      container.addView(
        subView,
        LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT),
      )
    }

    val isDaikienChar =
      lastKeyboardMode == "standard" &&
        activePanel == SoftPanelMode.ALPHA &&
        !isUtilityRow &&
        spec.subLabel.isEmpty() &&
        !spec.isFunction &&
        spec.payload != " "
    val baseLabelSizeSp =
      when {
        isUtilityRow -> metrics.utilityFontSp
        spec.isLarge -> metrics.largeKeyFontSp
        isAutoDaikienSubKey -> if (metrics.isCompactLandscape) 11.5f else 14.5f
        isDaikienChar -> metrics.daikienFontSp
        spec.label.length >= 4 -> if (metrics.isCompactLandscape) 11.5f else 13f
        spec.isFunction && spec.label.length >= 3 -> if (metrics.isCompactLandscape) 11f else 13.5f
        spec.subLabel.isNotEmpty() -> if (metrics.isCompactLandscape) 13f else 15.5f
        else -> metrics.normalKeyFontSp
      }
    val labelSizeSp =
      when {
        !isUtilityRow &&
          !spec.isFunction &&
          spec.payload != " " &&
          (isDaikienChar || isDaikienTone || containsBopomofoOrTone(spec.label)) ->
          (baseLabelSizeSp * (lastSettings.softAutoBopoScalePercent / 100f)).coerceIn(8f, 48f)
        !isUtilityRow &&
          !spec.isFunction &&
          spec.action == SoftKeyActionKind.ENGINE_KEY &&
          spec.payload.length == 1 &&
          spec.payload[0].isLetter() ->
          (baseLabelSizeSp * (lastSettings.softAutoEnScalePercent / 100f)).coerceIn(8f, 44f)
        else -> baseLabelSizeSp
      }
    val mainFgColor =
      when {
        (isDaikienChar || isDaikienTone) && customBopoFg != null -> customBopoFg
        !isUtilityRow &&
          !spec.isFunction &&
          spec.action == SoftKeyActionKind.ENGINE_KEY &&
          spec.payload.length == 1 &&
          spec.payload[0].isLetter() &&
          customEnFg != null -> customEnFg
        else -> fgPrimary
      }
    val mainView =
      TextView(context).apply {
        text = spec.label
        setTextSize(TypedValue.COMPLEX_UNIT_DIP, labelSizeSp)
        setTextColor(mainFgColor)
        typeface =
          if (spec.isAccent || spec.isFunction || spec.isLarge) Typeface.DEFAULT_BOLD
          else Typeface.DEFAULT
        gravity = Gravity.CENTER
        maxLines = 1
        setSingleLine(true)
        includeFontPadding = false
      }
    container.addView(
      mainView,
      LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT),
    )
    if (spec.label.length >= 2) {
      attachRudNoClipAutoFit(mainView, maxSp = labelSizeSp)
    }

    return KeySlot(
      view = container,
      spec = spec,
      normalBg = normalBg,
      pressedBg = pressedBg,
      radiusPx = radiusPx,
      row = row,
      col = col,
    )
  }

  private fun clearSelectionActiveIfNeeded() {
    if (selectionActive) {
      selectionActive = false
      onKeyAction(SoftKeyActionKind.TOGGLE_SELECT, "off")
    }
  }

  private fun dispatchKeySpec(spec: SoftKeySpec) {
    when (spec.action) {
      SoftKeyActionKind.SWITCH_TO_NUMPAD -> {
        activePanel =
          if (activePanel == SoftPanelMode.NUMPAD) SoftPanelMode.ALPHA else SoftPanelMode.NUMPAD
        clearSelectionActiveIfNeeded()
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_EDIT -> {
        activePanel =
          if (activePanel == SoftPanelMode.EDIT) SoftPanelMode.ALPHA else SoftPanelMode.EDIT
        clearSelectionActiveIfNeeded()
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_CLIPBOARD -> {
        if (activePanel == SoftPanelMode.CLIPBOARD) {
          activePanel = SoftPanelMode.ALPHA
          clearSelectionActiveIfNeeded()
          rebuildGridIfNeeded()
        } else {
          activePanel = SoftPanelMode.CLIPBOARD
          clearSelectionActiveIfNeeded()
          onClipboardPanelOpened()
          rebuildGridIfNeeded()
        }
      }
      SoftKeyActionKind.SWITCH_TO_SYMBOLS -> {
        activePanel = SoftPanelMode.SYMBOLS
        clearSelectionActiveIfNeeded()
        symbolPage = spec.payload.toIntOrNull()?.coerceIn(1, 2) ?: 1
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_EMOJI -> {
        activePanel =
          if (activePanel == SoftPanelMode.EMOJI) SoftPanelMode.ALPHA else SoftPanelMode.EMOJI
        clearSelectionActiveIfNeeded()
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_ALPHA -> {
        activePanel = SoftPanelMode.ALPHA
        clearSelectionActiveIfNeeded()
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.TOGGLE_SELECT -> {
        selectionActive = !selectionActive
        onKeyAction(SoftKeyActionKind.TOGGLE_SELECT, if (selectionActive) "on" else "off")
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SHIFT -> {
        val now = SystemClock.uptimeMillis()
        shiftState =
          when (shiftState) {
            SoftShiftState.OFF -> SoftShiftState.ONCE
            SoftShiftState.ONCE ->
              if (now - lastShiftTapTimeMs <= DOUBLE_SHIFT_WINDOW_MS) {
                SoftShiftState.LOCKED
              } else {
                SoftShiftState.OFF
              }
            SoftShiftState.LOCKED -> SoftShiftState.OFF
          }
        lastShiftTapTimeMs = now
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.TOGGLE_MODE -> {
        activePanel = SoftPanelMode.ALPHA
        clearSelectionActiveIfNeeded()
        onKeyAction(SoftKeyActionKind.TOGGLE_MODE, spec.payload)
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.COPY,
      SoftKeyActionKind.CUT,
      SoftKeyActionKind.PASTE -> {
        onKeyAction(spec.action, spec.payload)
        if (selectionActive) {
          selectionActive = false
          onKeyAction(SoftKeyActionKind.TOGGLE_SELECT, "off")
          rebuildGridIfNeeded()
        }
      }
      else -> {
        onKeyAction(spec.action, effectivePayload(spec))
        if (
          spec.action == SoftKeyActionKind.ENGINE_KEY &&
            activePanel == SoftPanelMode.ALPHA &&
            (lastKeyboardMode == "english" || lastKeyboardMode == "auto") &&
            shiftState == SoftShiftState.ONCE &&
            spec.payload.length == 1 &&
            spec.payload[0].isLetter()
        ) {
          shiftState = SoftShiftState.OFF
          rebuildGridIfNeeded()
        }
      }
    }
  }

  private fun keyBackground(fillColor: Int, radiusPx: Float): GradientDrawable {
    val effectiveFill =
      if (landscapeSplitOverride && boardOpacityPercent < 100) {
        val alpha = ((boardOpacityPercent * 255f) / 100f).roundToInt().coerceIn(120, 255)
        Color.argb(alpha, Color.red(fillColor), Color.green(fillColor), Color.blue(fillColor))
      } else {
        fillColor
      }
    return GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = radiusPx
      setColor(effectiveFill)
      setStroke(dp(1), palette.keyBorder)
    }
  }

  private fun applyBoardPadding(metrics: SoftKeyboardMetrics) {
    val bottomInset = if (forcedLandscapeOverride || previewMode) 0 else lastNavBottomInset
    setPadding(
      dp(metrics.boardSidePaddingDp),
      dp(metrics.boardTopPaddingDp),
      dp(metrics.boardSidePaddingDp),
      dp(metrics.boardBottomPaddingDp) + bottomInset,
    )
  }

  private fun containsBopomofoOrTone(text: String): Boolean =
    text.any { ch -> ch in '\u3105'..'\u3129' || ch == 'ˊ' || ch == 'ˇ' || ch == 'ˋ' || ch == '˙' }

  private fun parseOptionalColorOrNull(hex: String): Int? {
    if (hex.isBlank()) return null
    return try {
      Color.parseColor(hex)
    } catch (_: IllegalArgumentException) {
      null
    }
  }

  private fun derivePressedColor(baseColor: Int): Int {
    val r = Color.red(baseColor)
    val g = Color.green(baseColor)
    val b = Color.blue(baseColor)
    val luma = 0.299f * r + 0.587f * g + 0.114f * b
    return if (luma < 128f) {
      Color.rgb((r + 26).coerceAtMost(255), (g + 26).coerceAtMost(255), (b + 26).coerceAtMost(255))
    } else {
      Color.rgb((r - 24).coerceAtLeast(0), (g - 24).coerceAtLeast(0), (b - 24).coerceAtLeast(0))
    }
  }

  private fun attachRudNoClipAutoFit(
    tv: TextView,
    maxSp: Float,
    minSp: Float = 8.5f,
  ) {
    val label = tv.text?.toString() ?: return
    if (label.length < 2) return
    val refContainer = tv.parent as? View ?: tv
    val density = resources.displayMetrics.density.coerceAtLeast(1f)
    val listener =
      View.OnLayoutChangeListener { v, left, _, right, _, _, _, _, _ ->
        val rawW = right - left - v.paddingLeft - v.paddingRight
        if (rawW <= 0) return@OnLayoutChangeListener
        val probePaint = android.text.TextPaint(tv.paint)
        probePaint.textSize = maxSp * density
        val neededW = probePaint.measureText(label)
        val targetSp =
          if (neededW > rawW * 0.94f && neededW > 0f) {
            (maxSp * (rawW * 0.94f / neededW)).coerceIn(minSp, maxSp)
          } else {
            maxSp
          }
        val curSp = tv.textSize / density
        if (abs(targetSp - curSp) >= 0.3f) {
          tv.setTextSize(TypedValue.COMPLEX_UNIT_DIP, targetSp)
        }
      }
    refContainer.addOnLayoutChangeListener(listener)
  }

  private class BopoUnitView(
    context: Context,
    private val symbols: List<String>,
    bopoSp: Float,
    toneSp: Float,
    neutralToneSp: Float,
    private val normalColor: Int,
    private val toneColor: Int,
  ) : View(context) {
    private val bopoPx =
      TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, bopoSp, resources.displayMetrics)
    private val tonePx =
      TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, toneSp, resources.displayMetrics)
    private val neutralTonePx =
      TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        neutralToneSp,
        resources.displayMetrics,
      )
    private val cellPx = (bopoPx * 1.06f).roundToInt().coerceAtLeast(1)
    private val cols = if (symbols.size >= 3) 2 else if (symbols.isNotEmpty()) 1 else 0
    private val rows = if (symbols.size >= 2) 2 else if (symbols.isNotEmpty()) 1 else 0
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bounds = Rect()

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
      setMeasuredDimension(cols * cellPx, rows * cellPx)
    }

    override fun onDraw(canvas: Canvas) {
      super.onDraw(canvas)
      val positions =
        when (symbols.size) {
          1 -> listOf(0 to 0)
          2 -> listOf(0 to 0, 0 to 1)
          else -> listOf(1 to 0, 0 to 1, 1 to 1)
        }
      symbols.zip(positions).forEach { (ch, pos) ->
        val (c, r) = pos
        val isTone = ch == "ˊ" || ch == "ˇ" || ch == "ˋ" || ch == "˙"
        paint.textSize =
          when {
            ch == "˙" -> neutralTonePx
            isTone -> tonePx
            else -> bopoPx
          }
        paint.color = if (isTone) toneColor else normalColor
        paint.typeface = if (isTone) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        paint.getTextBounds(ch, 0, ch.length, bounds)
        val cx = c * cellPx + cellPx * 0.5f
        val cy = r * cellPx + cellPx * 0.5f
        canvas.drawText(ch, cx - bounds.exactCenterX(), cy - bounds.exactCenterY(), paint)
      }
    }
  }

  private fun dp(value: Int): Int =
    TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value.toFloat(),
        resources.displayMetrics,
      )
      .toInt()

  companion object {
    private const val KEY_REPEAT_INITIAL_DELAY_MS = 400L
    private const val KEY_REPEAT_MS = 55L
    private const val DOUBLE_SHIFT_WINDOW_MS = 350L
    private const val RAPID_NON_LETTER_DEBOUNCE_MS = 90L
  }
}
