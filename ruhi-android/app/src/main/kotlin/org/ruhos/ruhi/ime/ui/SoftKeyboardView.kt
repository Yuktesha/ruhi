package org.ruhos.ruhi.ime.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.ruhos.ruhi.ime.config.RuhiImeSettings

class SoftKeyboardView(
  context: Context,
  private val onKeyAction: (SoftKeyActionKind, String) -> Unit,
) : LinearLayout(context) {

  private data class ThemePalette(
    val boardBg: Int,
    val keyBg: Int,
    val keyPressedBg: Int,
    val fnKeyBg: Int,
    val accentBg: Int,
    val accentPressedBg: Int,
    val keyBorder: Int,
    val textPrimary: Int,
    val textMuted: Int,
    val textOnAccent: Int,
  )

  private val palette: ThemePalette
  private val mainHandler = Handler(Looper.getMainLooper())

  private var inSymbolsLayer: Boolean = false
  private var symbolPage: Int = 1
  private var shiftState: SoftShiftState = SoftShiftState.OFF
  private var lastShiftTapTimeMs: Long = 0L

  private var lastKeyboardMode: String = "hsu"
  private var lastActiveChineseMode: String = "hsu"
  private var lastHasBuffer: Boolean = false
  private var lastSettings: RuhiImeSettings = RuhiImeSettings()
  private var hapticEnabled: Boolean = true
  private var lastNavBottomInset: Int = 0

  private var renderedSignature: String? = null

  private val backspaceRepeatRunnable =
    object : Runnable {
      override fun run() {
        onKeyAction(SoftKeyActionKind.BACKSPACE, "")
        mainHandler.postDelayed(this, BACKSPACE_REPEAT_MS)
      }
    }

  init {
    val isDark =
      (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    palette =
      if (isDark) {
        ThemePalette(
          boardBg = Color.parseColor("#121418"),
          keyBg = Color.parseColor("#262A33"),
          keyPressedBg = Color.parseColor("#3B4252"),
          fnKeyBg = Color.parseColor("#1E222A"),
          accentBg = Color.parseColor("#2563EB"),
          accentPressedBg = Color.parseColor("#1D4ED8"),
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
          keyBorder = Color.parseColor("#94A3B8"),
          textPrimary = Color.parseColor("#0F172A"),
          textMuted = Color.parseColor("#475569"),
          textOnAccent = Color.WHITE,
        )
      }

    orientation = VERTICAL
    setBackgroundColor(palette.boardBg)
    applyBoardPadding()

    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      val nav = insets.getInsets(WindowInsetsCompat.Type.navigationBars())
      if (lastNavBottomInset != nav.bottom) {
        lastNavBottomInset = nav.bottom
        applyBoardPadding()
      }
      insets
    }
  }

  override fun onDetachedFromWindow() {
    super.onDetachedFromWindow()
    mainHandler.removeCallbacks(backspaceRepeatRunnable)
  }

  fun renderState(
    keyboardMode: String,
    activeChineseMode: String,
    hasBuffer: Boolean,
    settings: RuhiImeSettings,
  ) {
    if (keyboardMode != lastKeyboardMode && keyboardMode != "english") {
      shiftState = SoftShiftState.OFF
    }
    lastKeyboardMode = keyboardMode
    lastActiveChineseMode = activeChineseMode
    lastHasBuffer = hasBuffer
    lastSettings = settings
    hapticEnabled = settings.softKeyboardHapticEnabled

    rebuildGridIfNeeded()
  }

  private fun rebuildGridIfNeeded() {
    val layoutId = if (inSymbolsLayer) "symbols" else lastKeyboardMode
    val scale = lastSettings.softKeyboardHeightScale
    val sig = "$layoutId|$lastActiveChineseMode|$shiftState|$symbolPage|$scale"
    if (sig == renderedSignature && childCount > 0) {
      return
    }
    renderedSignature = sig
    mainHandler.removeCallbacks(backspaceRepeatRunnable)

    val grid =
      SoftKeyboardLayouts.buildGrid(
        layoutId = layoutId,
        activeChineseMode = lastActiveChineseMode,
        hasBuffer = lastHasBuffer,
        shiftState = shiftState,
        symbolPage = symbolPage,
      )

    removeAllViews()

    val utilHeightPx = dp(utilityRowHeightDp(scale))
    val keyHeightPx = dp(mainRowHeightDp(scale, grid.isFourAlphaRows))

    addView(
      buildRowView(grid.utilityRow, utilHeightPx, isUtilityRow = true),
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = dp(4)
      },
    )

    grid.mainRows.forEachIndexed { idx, rowKeys ->
      addView(
        buildRowView(rowKeys, keyHeightPx, isUtilityRow = false),
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          if (idx < grid.mainRows.lastIndex) {
            bottomMargin = dp(5)
          }
        },
      )
    }
  }

  private fun buildRowView(
    keys: List<SoftKeySpec>,
    rowHeightPx: Int,
    isUtilityRow: Boolean,
  ): LinearLayout {
    val row =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
      }
    val gapPx = dp(if (keys.size >= 11) 3 else 4)
    keys.forEachIndexed { idx, spec ->
      val keyView = buildKeyView(spec, isUtilityRow)
      val lp =
        LayoutParams(0, rowHeightPx, spec.weight).apply {
          if (idx < keys.lastIndex) {
            rightMargin = gapPx
          }
        }
      row.addView(keyView, lp)
    }
    return row
  }

  @SuppressLint("ClickableViewAccessibility")
  private fun buildKeyView(spec: SoftKeySpec, isUtilityRow: Boolean): View {
    val container =
      LinearLayout(context).apply {
        orientation = VERTICAL
        gravity = Gravity.CENTER
        isClickable = true
        isFocusable = false
        val padH = dp(2)
        val padV = dp(2)
        setPadding(padH, padV, padH, padV)
      }

    val normalBg =
      when {
        spec.isAccent -> palette.accentBg
        spec.isFunction -> palette.fnKeyBg
        else -> palette.keyBg
      }
    val pressedBg =
      if (spec.isAccent) palette.accentPressedBg else palette.keyPressedBg
    val fgPrimary = if (spec.isAccent) palette.textOnAccent else palette.textPrimary
    val fgSub = if (spec.isAccent) palette.textOnAccent else palette.textMuted
    val radiusPx = dp(if (isUtilityRow) 6 else 7).toFloat()

    container.background = keyBackground(normalBg, radiusPx)

    if (spec.subLabel.isNotEmpty()) {
      val subView =
        TextView(context).apply {
          text = spec.subLabel
          setTextSize(TypedValue.COMPLEX_UNIT_SP, 9.5f)
          setTextColor(fgSub)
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

    val labelSizeSp =
      when {
        isUtilityRow -> 12f
        spec.label.length >= 4 -> 13f
        spec.subLabel.isNotEmpty() -> 15.5f
        else -> 17.5f
      }
    val mainView =
      TextView(context).apply {
        text = spec.label
        setTextSize(TypedValue.COMPLEX_UNIT_SP, labelSizeSp)
        setTextColor(fgPrimary)
        typeface =
          if (spec.isAccent || spec.isFunction) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        gravity = Gravity.CENTER
        maxLines = 1
        setSingleLine(true)
        includeFontPadding = false
      }
    container.addView(
      mainView,
      LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT),
    )

    container.setOnTouchListener { v, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          v.background = keyBackground(pressedBg, radiusPx)
          if (hapticEnabled) {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          }
          if (spec.action == SoftKeyActionKind.BACKSPACE) {
            onKeyAction(SoftKeyActionKind.BACKSPACE, "")
            mainHandler.removeCallbacks(backspaceRepeatRunnable)
            mainHandler.postDelayed(backspaceRepeatRunnable, BACKSPACE_INITIAL_DELAY_MS)
          }
          true
        }
        MotionEvent.ACTION_UP -> {
          v.background = keyBackground(normalBg, radiusPx)
          if (spec.action == SoftKeyActionKind.BACKSPACE) {
            mainHandler.removeCallbacks(backspaceRepeatRunnable)
          } else {
            dispatchKeySpec(spec)
          }
          true
        }
        MotionEvent.ACTION_CANCEL -> {
          v.background = keyBackground(normalBg, radiusPx)
          if (spec.action == SoftKeyActionKind.BACKSPACE) {
            mainHandler.removeCallbacks(backspaceRepeatRunnable)
          }
          true
        }
        else -> false
      }
    }

    return container
  }

  private fun dispatchKeySpec(spec: SoftKeySpec) {
    when (spec.action) {
      SoftKeyActionKind.SWITCH_TO_SYMBOLS -> {
        inSymbolsLayer = true
        symbolPage = spec.payload.toIntOrNull()?.coerceIn(1, 2) ?: 1
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_ALPHA -> {
        inSymbolsLayer = false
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
        inSymbolsLayer = false
        onKeyAction(SoftKeyActionKind.TOGGLE_MODE, spec.payload)
        rebuildGridIfNeeded()
      }
      else -> {
        onKeyAction(spec.action, spec.payload)
        if (
          spec.action == SoftKeyActionKind.ENGINE_KEY &&
            !inSymbolsLayer &&
            lastKeyboardMode == "english" &&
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

  private fun keyBackground(fillColor: Int, radiusPx: Float): GradientDrawable =
    GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = radiusPx
      setColor(fillColor)
      setStroke(dp(1), palette.keyBorder)
    }

  private fun applyBoardPadding() {
    setPadding(dp(5), dp(5), dp(5), dp(6) + lastNavBottomInset)
  }

  private fun utilityRowHeightDp(scale: String): Int =
    when (scale) {
      RuhiImeSettings.SOFT_KB_HEIGHT_COMPACT -> 30
      RuhiImeSettings.SOFT_KB_HEIGHT_TALL -> 38
      else -> 34
    }

  private fun mainRowHeightDp(scale: String, isFourAlphaRows: Boolean): Int =
    when (scale) {
      RuhiImeSettings.SOFT_KB_HEIGHT_COMPACT -> if (isFourAlphaRows) 42 else 48
      RuhiImeSettings.SOFT_KB_HEIGHT_TALL -> if (isFourAlphaRows) 54 else 60
      else -> if (isFourAlphaRows) 48 else 54
    }

  private fun dp(value: Int): Int =
    TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value.toFloat(),
        resources.displayMetrics,
      )
      .toInt()

  companion object {
    private const val BACKSPACE_INITIAL_DELAY_MS = 400L
    private const val BACKSPACE_REPEAT_MS = 55L
    private const val DOUBLE_SHIFT_WINDOW_MS = 350L
  }
}
