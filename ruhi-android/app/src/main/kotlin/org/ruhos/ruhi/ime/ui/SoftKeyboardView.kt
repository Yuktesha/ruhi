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
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.data.ClipboardEntry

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

  private var activePanel: SoftPanelMode = SoftPanelMode.ALPHA
  private var symbolPage: Int = 1
  private var shiftState: SoftShiftState = SoftShiftState.OFF
  private var selectionActive: Boolean = false
  private var lastShiftTapTimeMs: Long = 0L

  private var clipboardEntries: List<ClipboardEntry> = emptyList()
  private var clipboardEnabled: Boolean = true
  private var clipboardDataRevision: Long = 0L

  private var lastKeyboardMode: String = "hsu"
  private var lastActiveChineseMode: String = "hsu"
  private var lastHasBuffer: Boolean = false
  private var lastSettings: RuhiImeSettings = RuhiImeSettings()
  private var hapticEnabled: Boolean = true
  private var lastNavBottomInset: Int = 0

  private var renderedSignature: String? = null

  private var repeatAction: SoftKeyActionKind? = null
  private var repeatPayload: String = ""

  private val keyRepeatRunnable =
    object : Runnable {
      override fun run() {
        val action = repeatAction ?: return
        onKeyAction(action, repeatPayload)
        mainHandler.postDelayed(this, KEY_REPEAT_MS)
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
    stopKeyRepeat()
  }

  fun setPanelMode(mode: SoftPanelMode) {
    activePanel = mode
    selectionActive = false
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

  private fun stopKeyRepeat() {
    repeatAction = null
    repeatPayload = ""
    mainHandler.removeCallbacks(keyRepeatRunnable)
  }

  private fun rebuildGridIfNeeded() {
    val scale = lastSettings.softKeyboardHeightScale
    val sig =
      if (activePanel == SoftPanelMode.CLIPBOARD) {
        "CLIPBOARD|$scale|$clipboardEnabled|$clipboardDataRevision"
      } else {
        "$activePanel|$lastKeyboardMode|$lastActiveChineseMode|$shiftState|$symbolPage|$selectionActive|$scale"
      }
    if (sig == renderedSignature && childCount > 0) {
      return
    }
    renderedSignature = sig
    stopKeyRepeat()

    removeAllViews()

    val utilHeightPx = dp(utilityRowHeightDp(scale))
    if (activePanel == SoftPanelMode.CLIPBOARD) {
      val utilSpec = SoftKeyboardLayouts.utilityRow(SoftPanelMode.CLIPBOARD)
      addView(
        buildRowView(utilSpec, utilHeightPx, isUtilityRow = true),
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
          bottomMargin = dp(4)
        },
      )
      val bodyHeightPx = 4 * dp(mainRowHeightDp(scale, isFourAlphaRows = false)) + 3 * dp(5)
      addView(
        buildClipboardPanelView(),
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
      )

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
        isUtilityRow -> 11.5f
        spec.isLarge -> 22f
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

    container.setOnTouchListener { v, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          v.background = keyBackground(pressedBg, radiusPx)
          triggerTapHaptic(v)
          if (spec.isRepeatable) {
            val payload = effectivePayload(spec)
            repeatAction = spec.action
            repeatPayload = payload
            onKeyAction(spec.action, payload)
            mainHandler.removeCallbacks(keyRepeatRunnable)
            mainHandler.postDelayed(keyRepeatRunnable, KEY_REPEAT_INITIAL_DELAY_MS)
          }
          true
        }
        MotionEvent.ACTION_UP -> {
          v.background = keyBackground(normalBg, radiusPx)
          if (spec.isRepeatable) {
            stopKeyRepeat()
          } else {
            dispatchKeySpec(spec)
          }
          true
        }
        MotionEvent.ACTION_CANCEL -> {
          v.background = keyBackground(normalBg, radiusPx)
          if (spec.isRepeatable) {
            stopKeyRepeat()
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
      SoftKeyActionKind.SWITCH_TO_NUMPAD -> {
        activePanel =
          if (activePanel == SoftPanelMode.NUMPAD) SoftPanelMode.ALPHA else SoftPanelMode.NUMPAD
        selectionActive = false
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_EDIT -> {
        activePanel =
          if (activePanel == SoftPanelMode.EDIT) SoftPanelMode.ALPHA else SoftPanelMode.EDIT
        selectionActive = false
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_CLIPBOARD -> {
        if (activePanel == SoftPanelMode.CLIPBOARD) {
          activePanel = SoftPanelMode.ALPHA
          selectionActive = false
          rebuildGridIfNeeded()
        } else {
          activePanel = SoftPanelMode.CLIPBOARD
          selectionActive = false
          onClipboardPanelOpened()
          rebuildGridIfNeeded()
        }
      }
      SoftKeyActionKind.SWITCH_TO_SYMBOLS -> {
        activePanel = SoftPanelMode.SYMBOLS
        selectionActive = false
        symbolPage = spec.payload.toIntOrNull()?.coerceIn(1, 2) ?: 1
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.SWITCH_TO_ALPHA -> {
        activePanel = SoftPanelMode.ALPHA
        selectionActive = false
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.TOGGLE_SELECT -> {
        selectionActive = !selectionActive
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
        selectionActive = false
        onKeyAction(SoftKeyActionKind.TOGGLE_MODE, spec.payload)
        rebuildGridIfNeeded()
      }
      SoftKeyActionKind.COPY,
      SoftKeyActionKind.CUT,
      SoftKeyActionKind.PASTE -> {
        onKeyAction(spec.action, spec.payload)
        if (selectionActive) {
          selectionActive = false
          rebuildGridIfNeeded()
        }
      }
      else -> {
        onKeyAction(spec.action, effectivePayload(spec))
        if (
          spec.action == SoftKeyActionKind.ENGINE_KEY &&
            activePanel == SoftPanelMode.ALPHA &&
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
    private const val KEY_REPEAT_INITIAL_DELAY_MS = 400L
    private const val KEY_REPEAT_MS = 55L
    private const val DOUBLE_SHIFT_WINDOW_MS = 350L
  }
}
