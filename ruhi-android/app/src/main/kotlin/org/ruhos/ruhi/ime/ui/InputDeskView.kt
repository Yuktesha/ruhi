package org.ruhos.ruhi.ime.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.UnderlineSpan
import android.util.TypedValue
import android.view.Display
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot

enum class SwipePagingDirection {
  NONE,
  NEXT_PAGE,
  PREV_PAGE,
}

object CandidateSwipeGestureEvaluator {
  fun shouldInterceptHorizontalDrag(dx: Float, dy: Float, touchSlopPx: Float): Boolean =
    abs(dx) > touchSlopPx && abs(dx) > abs(dy) * 1.35f

  fun evaluateSwipeRelease(dx: Float, dy: Float, thresholdPx: Float): SwipePagingDirection {
    val safeThreshold = thresholdPx.coerceAtLeast(1f)
    return when {
      dx <= -safeThreshold && abs(dx) > abs(dy) * 1.15f -> SwipePagingDirection.NEXT_PAGE
      dx >= safeThreshold && abs(dx) > abs(dy) * 1.15f -> SwipePagingDirection.PREV_PAGE
      else -> SwipePagingDirection.NONE
    }
  }
}

class InputDeskView(
  context: Context,
  private val onToggleMode: () -> Unit,
  private val onToggleFullwidth: () -> Unit,
  private val onCandidateClick: (Int) -> Unit,
  private val onPagePrev: () -> Unit,
  private val onPageNext: () -> Unit,
  private val onCommit: () -> Unit,
  private val onReset: () -> Unit,
  private val onOpenSettings: () -> Unit,
  private val onToggleDeskMode: (() -> Unit)? = null,
  private val onCycleSendStrategy: (() -> Unit)? = null,
) : LinearLayout(context) {

  private class BoundedVerticalScrollView(context: Context) : ScrollView(context) {
    var maxHeightPx: Int = Int.MAX_VALUE
    var horizontalSwipeEnabled: Boolean = false
    var swipeThresholdPx: Float = 96f
    var onHorizontalDragOffset: ((Float) -> Unit)? = null
    var onHorizontalSwipe: ((SwipePagingDirection) -> Unit)? = null

    private val touchSlopPx = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
    private var downX = 0f
    private var downY = 0f
    private var draggingHorizontal = false

    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean {
      if (horizontalSwipeEnabled) {
        when (ev.actionMasked) {
          MotionEvent.ACTION_DOWN -> {
            downX = ev.x
            downY = ev.y
            draggingHorizontal = false
          }
          MotionEvent.ACTION_MOVE -> {
            if (!draggingHorizontal &&
              CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(
                ev.x - downX,
                ev.y - downY,
                touchSlopPx,
              )
            ) {
              draggingHorizontal = true
              parent?.requestDisallowInterceptTouchEvent(true)
              return true
            }
          }
          MotionEvent.ACTION_UP,
          MotionEvent.ACTION_CANCEL -> {
            draggingHorizontal = false
          }
        }
      }
      return super.onInterceptTouchEvent(ev)
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(ev: MotionEvent): Boolean {
      if (horizontalSwipeEnabled && draggingHorizontal) {
        when (ev.actionMasked) {
          MotionEvent.ACTION_MOVE -> {
            onHorizontalDragOffset?.invoke((ev.x - downX) * 0.25f)
            return true
          }
          MotionEvent.ACTION_UP -> {
            val dir =
              CandidateSwipeGestureEvaluator.evaluateSwipeRelease(
                ev.x - downX,
                ev.y - downY,
                swipeThresholdPx,
              )
            draggingHorizontal = false
            onHorizontalDragOffset?.invoke(0f)
            if (dir != SwipePagingDirection.NONE) {
              performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
              onHorizontalSwipe?.invoke(dir)
            }
            return true
          }
          MotionEvent.ACTION_CANCEL -> {
            draggingHorizontal = false
            onHorizontalDragOffset?.invoke(0f)
            return true
          }
        }
      }
      return super.onTouchEvent(ev)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
      val cappedSpec =
        if (maxHeightPx < Int.MAX_VALUE) {
          val mode = MeasureSpec.getMode(heightMeasureSpec)
          val size = MeasureSpec.getSize(heightMeasureSpec)
          val capped = if (mode == MeasureSpec.UNSPECIFIED) maxHeightPx else minOf(size, maxHeightPx)
          MeasureSpec.makeMeasureSpec(capped, MeasureSpec.AT_MOST)
        } else {
          heightMeasureSpec
        }
      super.onMeasure(widthMeasureSpec, cappedSpec)
    }
  }

  private class HorizontalSwipeLinearLayout(context: Context) : LinearLayout(context) {
    var horizontalSwipeEnabled: Boolean = false
    var swipeThresholdPx: Float = 96f
    var onHorizontalDragOffset: ((Float) -> Unit)? = null
    var onHorizontalSwipe: ((SwipePagingDirection) -> Unit)? = null

    private val touchSlopPx = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
    private var downX = 0f
    private var downY = 0f
    private var draggingHorizontal = false

    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean {
      if (horizontalSwipeEnabled) {
        when (ev.actionMasked) {
          MotionEvent.ACTION_DOWN -> {
            downX = ev.x
            downY = ev.y
            draggingHorizontal = false
          }
          MotionEvent.ACTION_MOVE -> {
            if (!draggingHorizontal &&
              CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(
                ev.x - downX,
                ev.y - downY,
                touchSlopPx,
              )
            ) {
              draggingHorizontal = true
              parent?.requestDisallowInterceptTouchEvent(true)
              return true
            }
          }
          MotionEvent.ACTION_UP,
          MotionEvent.ACTION_CANCEL -> {
            draggingHorizontal = false
          }
        }
      }
      return super.onInterceptTouchEvent(ev)
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(ev: MotionEvent): Boolean {
      if (horizontalSwipeEnabled) {
        when (ev.actionMasked) {
          MotionEvent.ACTION_DOWN -> {
            downX = ev.x
            downY = ev.y
            draggingHorizontal = false
            return true
          }
          MotionEvent.ACTION_MOVE -> {
            if (!draggingHorizontal &&
              CandidateSwipeGestureEvaluator.shouldInterceptHorizontalDrag(
                ev.x - downX,
                ev.y - downY,
                touchSlopPx,
              )
            ) {
              draggingHorizontal = true
              parent?.requestDisallowInterceptTouchEvent(true)
            }
            if (draggingHorizontal) {
              onHorizontalDragOffset?.invoke((ev.x - downX) * 0.25f)
            }
            return true
          }
          MotionEvent.ACTION_UP -> {
            val dir =
              CandidateSwipeGestureEvaluator.evaluateSwipeRelease(
                ev.x - downX,
                ev.y - downY,
                swipeThresholdPx,
              )
            draggingHorizontal = false
            onHorizontalDragOffset?.invoke(0f)
            if (dir != SwipePagingDirection.NONE) {
              performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
              onHorizontalSwipe?.invoke(dir)
            }
            return true
          }
          MotionEvent.ACTION_CANCEL -> {
            draggingHorizontal = false
            onHorizontalDragOffset?.invoke(0f)
            return true
          }
        }
      }
      return super.onTouchEvent(ev)
    }
  }

  private class CandidateFlowLayout(
    context: Context,
    private val hGapPx: Int,
    private val vGapPx: Int,
  ) : ViewGroup(context) {

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
      val widthMode = MeasureSpec.getMode(widthMeasureSpec)
      val availWidth = MeasureSpec.getSize(widthMeasureSpec)
      val hasBoundedWidth = widthMode != MeasureSpec.UNSPECIFIED
      val contentMaxW =
        if (hasBoundedWidth) (availWidth - paddingLeft - paddingRight).coerceAtLeast(1)
        else Int.MAX_VALUE

      val childWidthSpec =
        if (hasBoundedWidth) MeasureSpec.makeMeasureSpec(contentMaxW, MeasureSpec.AT_MOST)
        else MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
      val childHeightSpec = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)

      var lineW = 0
      var lineH = 0
      var totalH = 0
      var maxLineW = 0

      for (i in 0 until childCount) {
        val child = getChildAt(i)
        if (child.visibility == GONE) continue
        child.measure(childWidthSpec, childHeightSpec)
        val cw = child.measuredWidth
        val ch = child.measuredHeight

        if (lineW > 0 && hasBoundedWidth && lineW + hGapPx + cw > contentMaxW) {
          maxLineW = maxOf(maxLineW, lineW)
          totalH += lineH + vGapPx
          lineW = cw
          lineH = ch
        } else {
          lineW = if (lineW == 0) cw else lineW + hGapPx + cw
          lineH = maxOf(lineH, ch)
        }
      }

      if (lineW > 0) {
        maxLineW = maxOf(maxLineW, lineW)
        totalH += lineH
      }

      val desiredW =
        if (widthMode == MeasureSpec.EXACTLY) availWidth
        else maxLineW + paddingLeft + paddingRight
      val desiredH = totalH + paddingTop + paddingBottom

      setMeasuredDimension(
        resolveSize(desiredW, widthMeasureSpec),
        resolveSize(desiredH, heightMeasureSpec),
      )
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
      val contentLeft = paddingLeft
      val contentRight = (r - l) - paddingRight
      var x = contentLeft
      var y = paddingTop
      var lineH = 0

      for (i in 0 until childCount) {
        val child = getChildAt(i)
        if (child.visibility == GONE) continue
        val cw = child.measuredWidth
        val ch = child.measuredHeight

        if (x > contentLeft && x + cw > contentRight) {
          x = contentLeft
          y += lineH + vGapPx
          lineH = 0
        }

        child.layout(x, y, x + cw, y + ch)
        x += cw + hGapPx
        lineH = maxOf(lineH, ch)
      }
    }
  }

  private val topDivider: View
  private val contentWrap: LinearLayout

  // Band 1: Top Multi-Line Composition Band
  private val deskScrollView: BoundedVerticalScrollView
  private val deskTextView: TextView

  // Band 2: Middle Flow-Wrapped Candidate Area
  private val candidateDivider: View
  private val candidateSection: LinearLayout
  private val candidateScrollView: BoundedVerticalScrollView
  private val candidateContainer: CandidateFlowLayout
  private val pageControlRow: HorizontalSwipeLinearLayout
  private val pagePrevBtn: TextView
  private val pageLabelView: TextView
  private val pageNextBtn: TextView

  // Band 3: Bottom Ultra-Slim Status Micro-Bar
  private val statusDivider: View
  private val statusRow: LinearLayout
  private val dragHandleView: TextView
  private val modeBadgeView: TextView
  private val widthBadgeView: TextView
  private val statusHintView: TextView
  private val statusSpacer: View
  private val deskModeQuickBtn: TextView
  private val sendStrategyQuickBtn: TextView
  private val commitBtn: TextView
  private val resetBtn: TextView
  private val settingsBtn: TextView

  private val palette: ThemePalette

  private var deskFontSizeSp: Int = 22
  private var candidateFontSizeSp: Int = 20
  private var deskLineSpacingPercent: Int = RuhiImeSettings.DESK_LINE_SPACING_DEFAULT_PERCENT
  private val statusBadgeFontSp: Float = 11.5f
  private var deskOpacityPercent: Int = 95
  private var isFloatingCard: Boolean = true
  private var compactDockedWithSoftKb: Boolean = false
  private var forcedLandscapeMode: Boolean = false
  private var forcedWidthPx: Int = 0
  private var splitSideFloating: Boolean = false
  private var splitAreaWidthPx: Int = 0
  private var splitMaxCardHeightPx: Int = Int.MAX_VALUE
  private var lastNavBottomInset: Int = 0
  private var lastSnapshot: EngineSnapshot? = null
  private var lastIsReady: Boolean = false
  private var lastIsPasswordField: Boolean = false
  private var insertedCursorPipeIndex: Int = -1

  var onCursorTap: (Int) -> Unit = {}

  private data class ThemePalette(
    val barBg: Int,
    val barBorder: Int,
    val dividerStrong: Int,
    val dividerSubtle: Int,
    val statusBarBg: Int,
    val statusBarBorder: Int,
    val goldAccent: Int,
    val hsuAccent: Int,
    val hsuAccentFg: Int,
    val englishAccent: Int,
    val pillBg: Int,
    val pillBorder: Int,
    val pillFg: Int,
    val pillActiveBg: Int,
    val pillActiveFg: Int,
    val candNeutralBg: Int,
    val textPrimary: Int,
    val textMuted: Int,
    val textOnAccent: Int,
    val selectionBg: Int,
  )

  init {
    val isDark =
      (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    palette =
      if (isDark) {
        ThemePalette(
          barBg = Color.parseColor("#12141A"),
          barBorder = Color.parseColor("#D9D2AE6D"),
          dividerStrong = Color.parseColor("#8CD2AE6D"),
          dividerSubtle = Color.parseColor("#47D2AE6D"),
          statusBarBg = Color.parseColor("#2BD2AE6D"),
          statusBarBorder = Color.parseColor("#78D2AE6D"),
          goldAccent = Color.parseColor("#D2AE6D"),
          hsuAccent = Color.parseColor("#4FD2AE6D"),
          hsuAccentFg = Color.parseColor("#F3DCAB"),
          englishAccent = Color.parseColor("#0D9488"),
          pillBg = Color.parseColor("#26D2AE6D"),
          pillBorder = Color.parseColor("#6BD2AE6D"),
          pillFg = Color.parseColor("#E6C98F"),
          pillActiveBg = Color.parseColor("#59D2AE6D"),
          pillActiveFg = Color.WHITE,
          candNeutralBg = Color.parseColor("#242730"),
          textPrimary = Color.parseColor("#F6F3EC"),
          textMuted = Color.parseColor("#C7BFA9"),
          textOnAccent = Color.WHITE,
          selectionBg = Color.parseColor("#66D2AE6D"),
        )
      } else {
        ThemePalette(
          barBg = Color.parseColor("#FAF8F3"),
          barBorder = Color.parseColor("#D9B0863E"),
          dividerStrong = Color.parseColor("#8CB0863E"),
          dividerSubtle = Color.parseColor("#47B0863E"),
          statusBarBg = Color.parseColor("#2ED2AE6D"),
          statusBarBorder = Color.parseColor("#80B0863E"),
          goldAccent = Color.parseColor("#946B26"),
          hsuAccent = Color.parseColor("#59D2AE6D"),
          hsuAccentFg = Color.parseColor("#5C400E"),
          englishAccent = Color.parseColor("#0F766E"),
          pillBg = Color.parseColor("#30D2AE6D"),
          pillBorder = Color.parseColor("#73B0863E"),
          pillFg = Color.parseColor("#6D4F16"),
          pillActiveBg = Color.parseColor("#6BD2AE6D"),
          pillActiveFg = Color.parseColor("#111111"),
          candNeutralBg = Color.parseColor("#EFECE4"),
          textPrimary = Color.parseColor("#1D1B18"),
          textMuted = Color.parseColor("#5E5442"),
          textOnAccent = Color.WHITE,
          selectionBg = Color.parseColor("#73D2AE6D"),
        )
      }

    orientation = VERTICAL
    setBackgroundColor(palette.barBg)

    topDivider =
      View(context).apply {
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(2))
        setBackgroundColor(palette.barBorder)
      }
    addView(topDivider)

    contentWrap =
      LinearLayout(context).apply {
        orientation = VERTICAL
        setPadding(dp(10), dp(6), dp(10), dp(4))
      }

    // 底部避讓系統手勢導覽列（Galaxy Z Flip 5）
    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      applyWindowInsetsCompat(insets)
      insets
    }

    // Band 1 (TOP): 多行可垂直捲動組字區
    deskTextView =
      TextView(context).apply {
        setTextColor(palette.textMuted)
        setSingleLine(false)
        maxLines = Int.MAX_VALUE
        setPadding(dp(2), dp(1), dp(2), dp(1))
        applyDeskTextTypography(this, deskFontSizeSp, deskLineSpacingPercent)
        text = "如喜詞庫載入中…"
      }
    attachDeskCursorTouchListener()
    deskScrollView =
      BoundedVerticalScrollView(context).apply {
        isVerticalScrollBarEnabled = true
        isFillViewport = false
        addView(
          deskTextView,
          LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
        )
      }
    contentWrap.addView(
      deskScrollView,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )

    // Band 2 (MIDDLE): 水平分隔線 + 流式折行候選字區 + 右對齊翻頁控制列
    candidateDivider =
      View(context).apply {
        setBackgroundColor(palette.dividerStrong)
        visibility = GONE
      }
    contentWrap.addView(
      candidateDivider,
      LayoutParams(LayoutParams.MATCH_PARENT, dp(1)).apply {
        topMargin = dp(3)
        bottomMargin = dp(3)
      },
    )

    candidateSection =
      LinearLayout(context).apply {
        orientation = VERTICAL
        visibility = GONE
      }
    candidateContainer = CandidateFlowLayout(context, hGapPx = dp(6), vGapPx = dp(3))
    candidateScrollView =
      BoundedVerticalScrollView(context).apply {
        isVerticalScrollBarEnabled = true
        isFillViewport = false
        swipeThresholdPx = dp(42).toFloat()
        onHorizontalDragOffset = { offset ->
          candidateContainer.translationX = offset.coerceIn(-dp(36).toFloat(), dp(36).toFloat())
        }
        onHorizontalSwipe = { dir ->
          when (dir) {
            SwipePagingDirection.NEXT_PAGE -> onPageNext()
            SwipePagingDirection.PREV_PAGE -> onPagePrev()
            SwipePagingDirection.NONE -> Unit
          }
        }
        addView(
          candidateContainer,
          LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
        )
      }
    candidateSection.addView(
      candidateScrollView,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )

    pageControlRow =
      HorizontalSwipeLinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.END or Gravity.CENTER_VERTICAL
        visibility = GONE
        swipeThresholdPx = dp(36).toFloat()
        onHorizontalDragOffset = { offset ->
          candidateContainer.translationX = offset.coerceIn(-dp(36).toFloat(), dp(36).toFloat())
        }
        onHorizontalSwipe = { dir ->
          when (dir) {
            SwipePagingDirection.NEXT_PAGE -> onPageNext()
            SwipePagingDirection.PREV_PAGE -> onPagePrev()
            SwipePagingDirection.NONE -> Unit
          }
        }
      }
    pagePrevBtn =
      makePill(
          "◀",
          palette.pillBg,
          palette.pillFg,
          bold = false,
          padHDp = 12,
          padVDp = 4,
          strokeColor = palette.pillBorder,
        )
        .apply {
          minWidth = dp(40)
          minimumWidth = dp(40)
          minHeight = dp(28)
          minimumHeight = dp(28)
          contentDescription = "上一頁候選詞"
          setOnClickListener {
            it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            onPagePrev()
          }
        }
    pageLabelView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)
        setTextColor(palette.textMuted)
        maxLines = 1
        setSingleLine(true)
        setPadding(dp(6), dp(2), dp(6), dp(2))
      }
    pageNextBtn =
      makePill(
          "▶",
          palette.pillBg,
          palette.pillFg,
          bold = false,
          padHDp = 12,
          padVDp = 4,
          strokeColor = palette.pillBorder,
        )
        .apply {
          minWidth = dp(40)
          minimumWidth = dp(40)
          minHeight = dp(28)
          minimumHeight = dp(28)
          contentDescription = "下一頁候選詞"
          setOnClickListener {
            it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            onPageNext()
          }
        }
    pageControlRow.addView(pagePrevBtn, rowMarginRight(4))
    pageControlRow.addView(pageLabelView, rowMarginRight(4))
    pageControlRow.addView(pageNextBtn)
    candidateSection.addView(
      pageControlRow,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        topMargin = dp(4)
      },
    )

    contentWrap.addView(
      candidateSection,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )

    // Band 3 (BOTTOM): 水平分隔線 + 金黃色微控制狀態列 [⋮⋮] [許/歐] [半/全] (狀態提示) [拖曳空白區] [送] [✕] / [⚙]
    statusDivider =
      View(context).apply {
        setBackgroundColor(palette.dividerSubtle)
      }
    contentWrap.addView(
      statusDivider,
      LayoutParams(LayoutParams.MATCH_PARENT, dp(1)).apply {
        topMargin = dp(3)
        bottomMargin = dp(3)
      },
    )

    statusRow =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(22)
        setPadding(dp(6), dp(3), dp(6), dp(3))
        background =
          roundedBgWithStroke(
            fillColor = palette.statusBarBg,
            radiusPx = dp(8).toFloat(),
            strokeColor = palette.statusBarBorder,
            strokeWidthPx = dp(1),
          )
      }

    dragHandleView =
      TextView(context).apply {
        text = "⋮⋮"
        setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)
        setTextColor(palette.goldAccent)
        typeface = Typeface.DEFAULT_BOLD
        gravity = Gravity.CENTER
        maxLines = 1
        setSingleLine(true)
        setPadding(dp(4), dp(1), dp(4), dp(1))
        contentDescription = "拖曳輸入座"
      }
    modeBadgeView =
      makePill("許", palette.hsuAccent, palette.hsuAccentFg, bold = true, strokeColor = palette.goldAccent)
        .apply { setOnClickListener { onToggleMode() } }
    widthBadgeView =
      makePill("半", palette.pillBg, palette.pillFg, bold = false, strokeColor = palette.pillBorder)
        .apply { setOnClickListener { onToggleFullwidth() } }
    statusHintView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
        setTextColor(palette.pillFg)
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
        visibility = GONE
        text = "如喜詞庫載入中…"
      }
    statusSpacer =
      View(context).apply {
        contentDescription = "拖曳輸入座"
      }
    deskModeQuickBtn =
      makePill("底", palette.pillBg, palette.pillFg, bold = false, strokeColor = palette.pillBorder)
        .apply {
          visibility = GONE
          contentDescription = "切換目前 APP 輸入座浮動或底部停駐"
          setOnClickListener { onToggleDeskMode?.invoke() }
        }
    sendStrategyQuickBtn =
      makePill("送:自動", palette.pillBg, palette.pillFg, bold = false, strokeColor = palette.pillBorder)
        .apply {
          visibility = GONE
          contentDescription = "切換目前 APP 送出快捷鍵策略"
          setOnClickListener { onCycleSendStrategy?.invoke() }
        }

    commitBtn =
      makePill("送", palette.hsuAccent, palette.hsuAccentFg, bold = true, strokeColor = palette.goldAccent)
        .apply {
          visibility = GONE
          setOnClickListener { onCommit() }
        }
    resetBtn =
      makePill("✕", palette.pillBg, palette.pillFg, bold = false, strokeColor = palette.pillBorder)
        .apply {
          visibility = GONE
          setOnClickListener { onReset() }
        }
    settingsBtn =
      makePill("⚙", palette.pillBg, palette.pillFg, bold = false, strokeColor = palette.pillBorder)
        .apply { setOnClickListener { onOpenSettings() } }

    statusRow.addView(dragHandleView, rowMarginRight(4))
    statusRow.addView(modeBadgeView, rowMarginRight(4))
    statusRow.addView(widthBadgeView, rowMarginRight(6))
    statusRow.addView(statusHintView, rowMarginRight(6))
    statusRow.addView(statusSpacer, LayoutParams(0, dp(18), 1f))
    statusRow.addView(deskModeQuickBtn, rowMarginRight(4))
    statusRow.addView(sendStrategyQuickBtn, rowMarginRight(4))
    statusRow.addView(commitBtn, rowMarginRight(4))
    statusRow.addView(resetBtn)
    statusRow.addView(settingsBtn)
    contentWrap.addView(statusRow, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

    addView(contentWrap, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
    applyAppearance(RuhiImeSettings(), floatingCard = true)
  }

  @SuppressLint("ClickableViewAccessibility")
  private fun attachDeskCursorTouchListener() {
    var downX = 0f
    var downY = 0f
    deskTextView.setOnTouchListener { v, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          if (lastSnapshot?.hasBuffer != true) return@setOnTouchListener false
          downX = event.x
          downY = event.y
          true
        }
        MotionEvent.ACTION_UP -> {
          if (lastSnapshot?.hasBuffer != true) return@setOnTouchListener false
          val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
          if (hypot(event.x - downX, event.y - downY) <= touchSlop) {
            val layout = deskTextView.layout ?: return@setOnTouchListener true
            val layoutX =
              (event.x - deskTextView.totalPaddingLeft + deskTextView.scrollX).coerceAtLeast(0f)
            val layoutY =
              (event.y - deskTextView.totalPaddingTop + deskTextView.scrollY)
                .coerceIn(0f, layout.height.toFloat().coerceAtLeast(1f))
            val line = layout.getLineForVertical(layoutY.toInt())
            val rawCharOff = layout.getOffsetForHorizontal(line, layoutX)
            val adjustedOff = adjustRawOffsetForCursorPipe(rawCharOff, insertedCursorPipeIndex)
            val composed = lastSnapshot?.composed.orEmpty()
            val safeEnd = adjustedOff.coerceIn(0, composed.length)
            val cpPos = composed.codePointCount(0, safeEnd)
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            onCursorTap(cpPos)
          }
          true
        }
        else -> false
      }
    }
  }

  private fun isDesktopMonitorMode(): Boolean {
    if (compactDockedWithSoftKb) return false
    val cfg = resources.configuration
    val onSecondaryDisplay =
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
        (display?.displayId ?: Display.DEFAULT_DISPLAY) != Display.DEFAULT_DISPLAY
    return DeskDisplayModeResolver.isTabletOrLargeScreen(
      smallestScreenWidthDp = cfg.smallestScreenWidthDp,
      isSecondaryDisplay = onSecondaryDisplay,
    )
  }

  private fun isCompactLandscapeMode(): Boolean =
    compactDockedWithSoftKb &&
      (forcedLandscapeMode ||
        resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE ||
        resources.configuration.screenHeightDp < 480)

  fun setOnDragTouchListener(listener: OnTouchListener?) {
    dragHandleView.setOnTouchListener(listener)
    statusSpacer.setOnTouchListener(listener)
  }

  fun applyAppearance(
    settings: RuhiImeSettings,
    floatingCard: Boolean,
    compactDockedWithSoftKb: Boolean = false,
    forcedLandscape: Boolean = false,
    forcedWidthPx: Int = 0,
    splitSideFloating: Boolean = false,
    splitAreaWidthPx: Int = 0,
  ) {
    deskFontSizeSp = settings.deskFontSizeSp.coerceIn(15, 34)
    candidateFontSizeSp = settings.candidateFontSizeSp.coerceIn(13, 30)
    deskLineSpacingPercent =
      settings.deskLineSpacingPercent.coerceIn(
        RuhiImeSettings.DESK_LINE_SPACING_MIN_PERCENT,
        RuhiImeSettings.DESK_LINE_SPACING_MAX_PERCENT,
      )
    deskOpacityPercent = settings.deskOpacityPercent.coerceIn(60, 100)
    isFloatingCard = floatingCard
    this.compactDockedWithSoftKb = compactDockedWithSoftKb
    this.forcedLandscapeMode = forcedLandscape
    this.forcedWidthPx = if (forcedLandscape) forcedWidthPx.coerceAtLeast(0) else 0
    this.splitSideFloating = splitSideFloating
    this.splitAreaWidthPx = if (splitSideFloating) splitAreaWidthPx.coerceAtLeast(0) else 0
    if (!splitSideFloating) {
      splitMaxCardHeightPx = Int.MAX_VALUE
      deskScrollView.isScrollbarFadingEnabled = true
    }

    val isCompactLandscape = isCompactLandscapeMode()
    val effFontSp =
      when {
        splitSideFloating -> (deskFontSizeSp - 1).coerceAtLeast(16)
        isCompactLandscape -> (deskFontSizeSp - 3).coerceAtLeast(15)
        else -> deskFontSizeSp
      }

    applyDeskTextTypography(deskTextView, effFontSp, deskLineSpacingPercent)
    if (!splitSideFloating) {
      candidateScrollView.maxHeightPx =
        if (isCompactLandscape && compactDockedWithSoftKb) dp(56) else Int.MAX_VALUE
    }
    deskScrollView.maxHeightPx =
      when {
        splitSideFloating ->
          if (splitMaxCardHeightPx < Int.MAX_VALUE) {
            deskScrollView.maxHeightPx
          } else {
            minOf((resources.displayMetrics.heightPixels * 0.65f).roundToInt(), dp(360))
              .coerceAtLeast(dp(80))
          }
        isCompactLandscape && forcedLandscapeMode ->
          (spToPx(effFontSp) * 1.65f).roundToInt().coerceIn(dp(38), dp(64))
        isCompactLandscape -> (spToPx(effFontSp) * 1.45f).roundToInt().coerceIn(dp(34), dp(50))
        compactDockedWithSoftKb ->
          (spToPx(effFontSp) * 2.9f).roundToInt().coerceIn(dp(72), dp(130))
        isDesktopMonitorMode() ->
          minOf((resources.displayMetrics.heightPixels * 0.42f).roundToInt(), dp(420))
            .coerceAtLeast(dp(180))
        else ->
          (resources.displayMetrics.heightPixels *
              DockedHardwareDeskBudgetCalculator.MAX_SCREEN_HEIGHT_FRACTION)
            .roundToInt()
            .coerceAtLeast(dp(120))
      }

    dragHandleView.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)
    dragHandleView.visibility = if (floatingCard) VISIBLE else GONE
    statusHintView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)

    val statusPadH = dp(6)
    val statusPadV = dp(2)
    listOf(
        modeBadgeView,
        widthBadgeView,
        deskModeQuickBtn,
        sendStrategyQuickBtn,
        commitBtn,
        resetBtn,
        settingsBtn,
      )
      .forEach { pill ->
        pill.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)
        pill.setPadding(statusPadH, statusPadV, statusPadH, statusPadV)
      }
    listOf(pagePrevBtn, pageNextBtn).forEach { btn ->
      btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)
      btn.setPadding(dp(12), dp(4), dp(12), dp(4))
      btn.minWidth = dp(40)
      btn.minimumWidth = dp(40)
      btn.minHeight = dp(28)
      btn.minimumHeight = dp(28)
    }
    pageLabelView.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp)

    val candPadH = dp(10)
    val candPadV = dp(3)
    val candMaxW = candidatePillMaxWidth()
    for (i in 0 until candidateContainer.childCount) {
      val child = candidateContainer.getChildAt(i)
      if (child is TextView) {
        child.setTextSize(TypedValue.COMPLEX_UNIT_SP, candidateFontSizeSp.toFloat())
        child.setPadding(candPadH, candPadV, candPadH, candPadV)
        child.maxWidth = candMaxW
      }
    }

    val alpha = ((deskOpacityPercent * 255f) / 100f).roundToInt().coerceIn(0, 255)
    val bgWithAlpha =
      Color.argb(
        alpha,
        Color.red(palette.barBg),
        Color.green(palette.barBg),
        Color.blue(palette.barBg),
      )

    if (floatingCard) {
      topDivider.visibility = GONE
      background =
        roundedBgWithStroke(
          fillColor = bgWithAlpha,
          radiusPx = dp(14).toFloat(),
          strokeColor = palette.barBorder,
          strokeWidthPx = dp(2),
        )
      elevation = dp(8).toFloat()
    } else {
      topDivider.visibility = VISIBLE
      setBackgroundColor(bgWithAlpha)
      elevation = 0f
    }

    applyContentPadding()
    updateBandVisibility()
    requestLayout()
  }

  private fun applyDockedHardwareHeightBudget() {
    if (isFloatingCard || compactDockedWithSoftKb || splitSideFloating) return
    val screenH = resources.displayMetrics.heightPixels.coerceAtLeast(1)
    val innerW =
      ((width.takeIf { it > 0 } ?: resources.displayMetrics.widthPixels) -
          contentWrap.paddingLeft -
          contentWrap.paddingRight)
        .coerceAtLeast(dp(180))
    val innerWSpec = MeasureSpec.makeMeasureSpec(innerW, MeasureSpec.EXACTLY)
    val unspecH = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)

    val statusRowH =
      statusRow.measuredHeight.takeIf { it > 0 }
        ?: run {
          statusRow.measure(innerWSpec, unspecH)
          statusRow.measuredHeight
        }
    val topDivH = if (topDivider.visibility == VISIBLE) dp(2) else 0
    val statusDivH = if (statusDivider.visibility == VISIBLE) dp(7) else 0
    val candDivH = if (candidateDivider.visibility == VISIBLE) dp(7) else 0
    val pageRowH =
      if (pageControlRow.visibility == VISIBLE) {
        pageControlRow.measuredHeight.takeIf { it > 0 } ?: dp(28)
      } else {
        0
      }

    val showDesk = deskScrollView.visibility == VISIBLE
    val showCand = candidateSection.visibility == VISIBLE
    val naturalCandH =
      if (showCand) {
        candidateContainer.measure(innerWSpec, unspecH)
        candidateContainer.measuredHeight
      } else {
        0
      }

    val fixedChromePx =
      paddingTop +
        paddingBottom +
        topDivH +
        contentWrap.paddingTop +
        contentWrap.paddingBottom +
        statusDivH +
        statusRowH +
        candDivH +
        pageRowH

    val budget =
      DockedHardwareDeskBudgetCalculator.compute(
        screenHeightPx = screenH,
        fixedChromePx = fixedChromePx,
        minTotalHeightPx = dp(120),
        minDeskHeightPx = dp(40),
        minCandidateHeightPx = dp(34),
        showDesk = showDesk,
        showCandidates = showCand,
        naturalCandidateHeightPx = naturalCandH,
      )
    deskScrollView.maxHeightPx = budget.deskMaxHeightPx
    candidateScrollView.maxHeightPx = budget.candidateMaxHeightPx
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

  private fun applyWindowInsetsCompat(insets: WindowInsetsCompat?) {
    if (insets == null) return
    val visibleNav = insets.getInsets(WindowInsetsCompat.Type.navigationBars()).bottom
    val stableNav = insets.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.navigationBars()).bottom
    val cutoutBottom = insets.getInsets(WindowInsetsCompat.Type.displayCutout()).bottom
    val targetBottom = SoftKeyboardMetricsCalculator.resolveBottomInsetPx(visibleNav, stableNav, cutoutBottom)
    if (lastNavBottomInset != targetBottom) {
      lastNavBottomInset = targetBottom
      applyContentPadding()
      applyDockedHardwareHeightBudget()
      requestLayout()
    }
  }

  private fun applyContentPadding() {
    val compactLand = isCompactLandscapeMode()
    val topPad =
      when {
        compactLand -> dp(2)
        isCompactIdleState() -> dp(4)
        else -> dp(6)
      }
    val bottomPad = if (compactLand) dp(2) else dp(4)
    if (isFloatingCard || compactDockedWithSoftKb) {
      contentWrap.setPadding(dp(10), topPad, dp(10), bottomPad)
    } else {
      contentWrap.setPadding(dp(10), topPad, dp(10), bottomPad + lastNavBottomInset)
    }
  }

  private fun expandedCardWidth(): Int {
    if (splitSideFloating && splitAreaWidthPx > 0) {
      return splitAreaWidthPx.coerceAtLeast(dp(200))
    }
    if (forcedLandscapeMode && forcedWidthPx > 0) {
      return (forcedWidthPx - dp(20)).coerceAtLeast(dp(220))
    }
    val screenW = resources.displayMetrics.widthPixels
    if (isFloatingCard && isDesktopMonitorMode()) {
      return minOf(screenW - dp(40), dp(680)).coerceAtLeast(dp(360))
    }
    return (screenW - dp(20)).coerceAtLeast(dp(220))
  }

  private fun candidatePillMaxWidth(): Int =
    (expandedCardWidth() - dp(40)).coerceAtLeast(dp(140))

  private fun isCompactIdleState(): Boolean {
    val snap = lastSnapshot
    return lastIsReady && snap != null && !snap.hasBuffer && !snap.showCandidates
  }

  fun isCompactIdle(): Boolean = isCompactIdleState()

  fun measureNaturalHeightPx(widthPx: Int): Int {
    val prevDeskMax = deskScrollView.maxHeightPx
    val prevCandMax = candidateScrollView.maxHeightPx
    deskScrollView.maxHeightPx = Int.MAX_VALUE
    candidateScrollView.maxHeightPx = Int.MAX_VALUE
    val contentWSpec = MeasureSpec.makeMeasureSpec(widthPx.coerceAtLeast(1), MeasureSpec.EXACTLY)
    val unspecH = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
    contentWrap.measure(contentWSpec, unspecH)
    val dividerH = if (topDivider.visibility == VISIBLE) dp(1) else 0
    val totalH = contentWrap.measuredHeight + paddingTop + paddingBottom + dividerH
    deskScrollView.maxHeightPx = prevDeskMax
    candidateScrollView.maxHeightPx = prevCandMax
    return totalH.coerceAtLeast(1)
  }

  fun applySplitVerticalLimit(maxCardHeightPx: Int, showPersistentScrollbar: Boolean) {
    val safeMaxCardH = maxCardHeightPx.coerceAtLeast(dp(64))
    val measureCardW =
      (splitAreaWidthPx.takeIf { it > 0 } ?: width.takeIf { it > 0 } ?: expandedCardWidth())
        .coerceAtLeast(dp(180))
    val innerW = (measureCardW - contentWrap.paddingLeft - contentWrap.paddingRight).coerceAtLeast(1)
    val innerWSpec = MeasureSpec.makeMeasureSpec(innerW, MeasureSpec.EXACTLY)
    val unspecH = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)

    statusRow.measure(innerWSpec, unspecH)
    val topDivH = if (topDivider.visibility == VISIBLE) dp(1) else 0
    val statusDivH = if (statusDivider.visibility == VISIBLE) dp(9) else 0
    val candDivH = if (candidateDivider.visibility == VISIBLE) dp(11) else 0
    val fixedH =
      paddingTop +
        paddingBottom +
        topDivH +
        contentWrap.paddingTop +
        contentWrap.paddingBottom +
        statusDivH +
        statusRow.measuredHeight +
        candDivH

    val prevCandMax = candidateScrollView.maxHeightPx
    val prevDeskMax = deskScrollView.maxHeightPx
    val prevFading = deskScrollView.isScrollbarFadingEnabled
    val prevSplitMax = splitMaxCardHeightPx

    val targetCandMax: Int
    val candH: Int
    if (candidateSection.visibility == VISIBLE) {
      targetCandMax =
        minOf(dp(110), ((safeMaxCardH - fixedH) * 0.42f).roundToInt().coerceAtLeast(dp(36)))
      candidateScrollView.maxHeightPx = targetCandMax
      candidateSection.measure(innerWSpec, unspecH)
      candH = candidateSection.measuredHeight
    } else {
      targetCandMax = Int.MAX_VALUE
      candH = 0
    }

    val availDeskH = (safeMaxCardH - fixedH - candH - dp(2)).coerceAtLeast(dp(36))
    val targetFading = !showPersistentScrollbar
    val changed =
      prevSplitMax != safeMaxCardH ||
        prevDeskMax != availDeskH ||
        prevCandMax != targetCandMax ||
        prevFading != targetFading

    splitMaxCardHeightPx = safeMaxCardH
    candidateScrollView.maxHeightPx = targetCandMax
    deskScrollView.maxHeightPx = availDeskH
    deskScrollView.isScrollbarFadingEnabled = targetFading

    if (changed) {
      requestLayout()
    }
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    if (!isFloatingCard) {
      super.onMeasure(widthMeasureSpec, heightMeasureSpec)
      return
    }

    val expandedW = expandedCardWidth()
    val specMode = MeasureSpec.getMode(widthMeasureSpec)
    val specSize = MeasureSpec.getSize(widthMeasureSpec)
    val maxCardW = if (specMode == MeasureSpec.UNSPECIFIED) expandedW else minOf(specSize, expandedW)

    val targetWidthSpec =
      if (isCompactIdleState()) {
        MeasureSpec.makeMeasureSpec(maxCardW, MeasureSpec.AT_MOST)
      } else {
        MeasureSpec.makeMeasureSpec(maxCardW, MeasureSpec.EXACTLY)
      }

    super.onMeasure(targetWidthSpec, heightMeasureSpec)
  }

  private fun updateBandVisibility() {
    val snap = lastSnapshot
    val hasBuffer = lastIsReady && (snap?.hasBuffer == true)
    val compactFloatingIdle = isFloatingCard && isCompactIdleState()

    // Status hint: shown ONLY when (!isFloatingCard && !hasBuffer) || isPasswordField || !lastIsReady
    val showHint = (!isFloatingCard && !hasBuffer) || lastIsPasswordField || !lastIsReady
    statusHintView.visibility = if (showHint) VISIBLE else GONE
    statusHintView.maxWidth = (expandedCardWidth() - dp(160)).coerceAtLeast(dp(96))
    if (showHint) {
      statusHintView.text =
        when {
          !lastIsReady -> "如喜詞庫載入中…"
          lastIsPasswordField -> "密碼欄位安全直通中"
          snap?.keyboardMode == "english" -> "歐文就緒 · Caps Lock 切換中文"
          snap?.keyboardMode == "auto" -> "通用自動就緒 · 中／歐免切"
          snap?.keyboardMode == "standard" -> "大千注音就緒 · Caps Lock 切換歐文"
          snap?.keyboardMode == "et26" -> "倚天26就緒 · Caps Lock 切換歐文"
          snap?.keyboardMode == "pinyin" -> "漢語／通用拼音就緒 · Caps Lock 切換歐文"
          else -> "許氏就緒 · Caps Lock 切換歐文"
        }
    }

    // Flexible drag spacer: GONE when compact floating idle, VISIBLE otherwise
    statusSpacer.visibility = if (compactFloatingIdle) GONE else VISIBLE

    // Width mode for contentWrap and statusRow so compact floating idle wraps tightly
    val rowWidth =
      if (compactFloatingIdle) LayoutParams.WRAP_CONTENT else LayoutParams.MATCH_PARENT
    (contentWrap.layoutParams as? LayoutParams)?.let { lp ->
      if (lp.width != rowWidth) {
        lp.width = rowWidth
        contentWrap.layoutParams = lp
      }
    }
    (statusRow.layoutParams as? LayoutParams)?.let { lp ->
      if (lp.width != rowWidth) {
        lp.width = rowWidth
        statusRow.layoutParams = lp
      }
    }

    // Band 1 (TOP): shown when !isReady || snap.hasBuffer; hidden in idle (isReady && !hasBuffer)
    val showDesk = !lastIsReady || hasBuffer
    deskScrollView.visibility = if (showDesk) VISIBLE else GONE

    // Band 2 (MIDDLE): shown ONLY when isReady && snap.showCandidates && snap.candidates.isNotEmpty()
    val showCand =
      lastIsReady && snap != null && snap.showCandidates && snap.candidates.isNotEmpty()
    candidateDivider.visibility = if (showDesk && showCand) VISIBLE else GONE
    candidateSection.visibility = if (showCand) VISIBLE else GONE

    // Band 3 (BOTTOM): divider shown ONLY when Band 1 or Band 2 is visible above statusRow
    statusDivider.visibility = if (showDesk || showCand) VISIBLE else GONE
    applyContentPadding()
    applyDockedHardwareHeightBudget()
  }

  fun setHardwareQuickControls(
    visible: Boolean,
    isFloating: Boolean,
    sendStrategyLabel: String,
  ) {
    val vis = if (visible) VISIBLE else GONE
    deskModeQuickBtn.visibility = vis
    sendStrategyQuickBtn.visibility = vis
    if (visible) {
      deskModeQuickBtn.text = if (isFloating) "浮" else "底"
      sendStrategyQuickBtn.text = sendStrategyLabel
    }
  }

  fun renderLoading(loading: Boolean) {
    if (loading) {
      lastIsReady = false
      commitBtn.visibility = GONE
      resetBtn.visibility = GONE
      settingsBtn.visibility = VISIBLE
      deskTextView.setTextColor(palette.textMuted)
      deskTextView.text = "如喜詞庫載入中…"
      candidateContainer.removeAllViews()
      candidateContainer.translationX = 0f
      candidateScrollView.horizontalSwipeEnabled = false
      pageControlRow.horizontalSwipeEnabled = false
      pageControlRow.visibility = GONE
      updateBandVisibility()
      requestLayout()
    }
  }

  fun render(snapshot: EngineSnapshot?, isReady: Boolean, isPasswordField: Boolean) {
    lastSnapshot = snapshot
    lastIsReady = isReady
    lastIsPasswordField = isPasswordField

    if (!isReady) {
      renderLoading(true)
      return
    }
    val snap = snapshot ?: return

    // 模式徽章 [許] / [歐]
    modeBadgeView.text = snap.modeBadge
    val isEnglish = snap.keyboardMode == "english"
    val accentColor = if (isEnglish) palette.englishAccent else palette.goldAccent
    if (isEnglish) {
      modeBadgeView.background = roundedBg(palette.englishAccent, dp(5).toFloat())
      modeBadgeView.setTextColor(palette.textOnAccent)
    } else {
      modeBadgeView.background =
        roundedBgWithStroke(
          fillColor = palette.hsuAccent,
          radiusPx = dp(5).toFloat(),
          strokeColor = palette.goldAccent,
          strokeWidthPx = dp(1),
        )
      modeBadgeView.setTextColor(palette.hsuAccentFg)
    }

    // 全半形徽章 [半] / [全]
    widthBadgeView.text = if (snap.fullwidthMode) "全" else "半"
    if (snap.fullwidthMode) {
      widthBadgeView.background =
        roundedBgWithStroke(
          fillColor = palette.pillActiveBg,
          radiusPx = dp(5).toFloat(),
          strokeColor = palette.goldAccent,
          strokeWidthPx = dp(1),
        )
      widthBadgeView.setTextColor(palette.pillActiveFg)
    } else {
      widthBadgeView.background =
        roundedBgWithStroke(
          fillColor = palette.pillBg,
          radiusPx = dp(5).toFloat(),
          strokeColor = palette.pillBorder,
          strokeWidthPx = dp(1),
        )
      widthBadgeView.setTextColor(palette.pillFg)
    }

    if (snap.hasBuffer) {
      commitBtn.visibility = VISIBLE
      resetBtn.visibility = VISIBLE
      settingsBtn.visibility = GONE
      deskTextView.setTextColor(palette.textPrimary)
      deskTextView.text = formatCompositionSpannable(snap, accentColor)
      deskScrollView.post {
        val layout = deskTextView.layout ?: return@post
        val targetChar =
          codePointOffsetToCharIndex(deskTextView.text.toString(), snap.cursorPos)
            .coerceIn(0, deskTextView.text.length)
        val line = layout.getLineForOffset(targetChar)
        val lineTop = layout.getLineTop(line) + deskTextView.paddingTop
        val lineBottom = layout.getLineBottom(line) + deskTextView.paddingTop
        val viewHeight = deskScrollView.height
        if (viewHeight <= 0) return@post
        val curScrollY = deskScrollView.scrollY
        when {
          lineTop < curScrollY -> deskScrollView.smoothScrollTo(0, lineTop)
          lineBottom > curScrollY + viewHeight ->
            deskScrollView.smoothScrollTo(0, (lineBottom - viewHeight).coerceAtLeast(0))
        }
      }
    } else {
      commitBtn.visibility = GONE
      resetBtn.visibility = GONE
      settingsBtn.visibility = VISIBLE
      deskTextView.text = ""
      deskScrollView.scrollTo(0, 0)
    }

    if (snap.showCandidates && snap.candidates.isNotEmpty()) {
      renderCandidates(snap)
    } else {
      candidateContainer.removeAllViews()
      candidateContainer.translationX = 0f
      candidateScrollView.horizontalSwipeEnabled = false
      pageControlRow.horizontalSwipeEnabled = false
      pageControlRow.visibility = GONE
    }

    updateBandVisibility()
    requestLayout()
  }

  private fun codePointOffsetToCharIndex(text: String, cpOffset: Int): Int {
    val count = text.codePointCount(0, text.length)
    val clamped = cpOffset.coerceIn(0, count)
    return text.offsetByCodePoints(0, clamped)
  }

  private fun isBopomofoChar(c: Char): Boolean =
    c in '\u3105'..'\u3129' || c == 'ˇ' || c == 'ˊ' || c == 'ˋ' || c == '˙'

  private fun formatCompositionSpannable(snap: EngineSnapshot, accentColor: Int): CharSequence {
    insertedCursorPipeIndex = -1
    val composed = snap.composed
    val preedit = snap.preedit
    val sb = SpannableStringBuilder()

    if (composed.isEmpty() && preedit.isNotEmpty()) {
      sb.append(preedit)
      sb.setSpan(
        ForegroundColorSpan(accentColor),
        0,
        sb.length,
        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
      )
      return sb
    }

    sb.append(composed)
    if (snap.selectionStart >= 0 && snap.selectionEnd > snap.selectionStart) {
      val s = codePointOffsetToCharIndex(composed, snap.selectionStart)
      val e = codePointOffsetToCharIndex(composed, snap.selectionEnd).coerceAtLeast(s)
      if (e > s) {
        sb.setSpan(
          BackgroundColorSpan(palette.selectionBg),
          s,
          e,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
      }
    }

    val safeCursor = codePointOffsetToCharIndex(composed, snap.cursorPos)
    var i = safeCursor
    while (i > 0 && isBopomofoChar(composed[i - 1])) {
      i--
    }
    var j = safeCursor
    while (j < composed.length && isBopomofoChar(composed[j])) {
      j++
    }

    if (j > i) {
      sb.setSpan(
        UnderlineSpan(),
        i,
        j,
        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
      )
      sb.setSpan(
        ForegroundColorSpan(accentColor),
        i,
        j,
        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
      )
    } else {
      val markerPos = safeCursor.coerceIn(0, sb.length)
      insertedCursorPipeIndex = markerPos
      sb.insert(markerPos, "|")
      sb.setSpan(
        ForegroundColorSpan(accentColor),
        markerPos,
        markerPos + 1,
        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
      )
    }

    return sb
  }

  private fun renderCandidates(snap: EngineSnapshot) {
    candidateContainer.removeAllViews()
    val pageSize = snap.pageSize.coerceAtLeast(1)
    val total = snap.candidates.size
    val totalPages = ((total + pageSize - 1) / pageSize).coerceAtLeast(1)
    val activeIdx = snap.candidateIdx.coerceIn(0, total - 1)
    val curPage = activeIdx / pageSize
    val pageStart = curPage * pageSize
    val pageEnd = (pageStart + pageSize).coerceAtMost(total)

    val asdfLabels = arrayOf("a", "s", "d", "f", "g", "h", "j", "k", "l")
    val pillMaxW = candidatePillMaxWidth()

    for (i in pageStart until pageEnd) {
      val localIdx = i - pageStart
      val candText = snap.candidates[i]
      val label =
        if (snap.quickSelectActive) {
          val keyHint =
            if (snap.quickKeyMode == "asdf" && localIdx < asdfLabels.size) {
              asdfLabels[localIdx]
            } else {
              (localIdx + 1).toString()
            }
          "$keyHint $candText"
        } else {
          candText
        }

      val isActive = (i == activeIdx)
      val bg = if (isActive) palette.pillActiveBg else palette.candNeutralBg
      val fg = if (isActive) palette.pillActiveFg else palette.textPrimary
      val stroke = if (isActive) palette.goldAccent else Color.TRANSPARENT

      val pill =
        makePill(
            label = label,
            bgColor = bg,
            fgColor = fg,
            bold = isActive,
            textSizeSp = candidateFontSizeSp.toFloat(),
            padHDp = 10,
            padVDp = 3,
            cornerRadiusDp = 8,
            strokeColor = stroke,
          )
          .apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
            maxWidth = pillMaxW
            setOnClickListener { onCandidateClick(i) }
          }
      candidateContainer.addView(
        pill,
        ViewGroup.LayoutParams(
          ViewGroup.LayoutParams.WRAP_CONTENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
        ),
      )
    }

    val hasMultiplePages = totalPages > 1
    candidateContainer.translationX = 0f
    candidateScrollView.horizontalSwipeEnabled = hasMultiplePages
    pageControlRow.horizontalSwipeEnabled = hasMultiplePages
    if (hasMultiplePages) {
      pageControlRow.visibility = VISIBLE
      pageLabelView.text = "${curPage + 1}/$totalPages"
    } else {
      pageControlRow.visibility = GONE
    }
  }

  private fun makePill(
    label: String,
    bgColor: Int,
    fgColor: Int,
    bold: Boolean,
    textSizeSp: Float = statusBadgeFontSp,
    padHDp: Int = 6,
    padVDp: Int = 2,
    cornerRadiusDp: Int = 5,
    strokeColor: Int = Color.TRANSPARENT,
  ): TextView {
    return TextView(context).apply {
      text = label
      setTextSize(TypedValue.COMPLEX_UNIT_SP, textSizeSp)
      setTextColor(fgColor)
      typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
      includeFontPadding = false
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        isFallbackLineSpacing = false
      }
      maxLines = 1
      setSingleLine(true)
      gravity = Gravity.CENTER
      setPadding(dp(padHDp), dp(padVDp), dp(padHDp), dp(padVDp))
      background =
        if (strokeColor != Color.TRANSPARENT) {
          roundedBgWithStroke(bgColor, dp(cornerRadiusDp).toFloat(), strokeColor, dp(1))
        } else {
          roundedBg(bgColor, dp(cornerRadiusDp).toFloat())
        }
    }
  }

  private fun roundedBg(color: Int, radiusPx: Float): GradientDrawable {
    return GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = radiusPx
      setColor(color)
    }
  }

  private fun roundedBgWithStroke(
    fillColor: Int,
    radiusPx: Float,
    strokeColor: Int,
    strokeWidthPx: Int,
  ): GradientDrawable {
    return GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = radiusPx
      setColor(fillColor)
      setStroke(strokeWidthPx, strokeColor)
    }
  }

  private fun rowMarginRight(rightDp: Int): LayoutParams {
    return LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
      rightMargin = dp(rightDp)
    }
  }

  private fun dp(value: Int): Int {
    return TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value.toFloat(),
        resources.displayMetrics,
      )
      .toInt()
  }

  private fun spToPx(value: Int): Float {
    return TypedValue.applyDimension(
      TypedValue.COMPLEX_UNIT_SP,
      value.toFloat(),
      resources.displayMetrics,
    )
  }

  companion object {
    @JvmStatic
    fun adjustRawOffsetForCursorPipe(rawCharOffset: Int, insertedPipeCharIndex: Int): Int =
      if (insertedPipeCharIndex >= 0 && rawCharOffset > insertedPipeCharIndex) {
        rawCharOffset - 1
      } else {
        rawCharOffset
      }

    @JvmStatic
    fun computeLineHeightPx(fontSizePx: Float, lineSpacingPercent: Int): Int {
      val clampedPct =
        lineSpacingPercent.coerceIn(
          RuhiImeSettings.DESK_LINE_SPACING_MIN_PERCENT,
          RuhiImeSettings.DESK_LINE_SPACING_MAX_PERCENT,
        )
      return (fontSizePx * (clampedPct / 100f)).roundToInt().coerceAtLeast(1)
    }

    @JvmStatic
    fun applyDeskTextTypography(textView: TextView, fontSizeSp: Int, lineSpacingPercent: Int) {
      val safeSp = fontSizeSp.coerceIn(15, 34)
      textView.setTextSize(TypedValue.COMPLEX_UNIT_SP, safeSp.toFloat())
      textView.includeFontPadding = false
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        textView.isFallbackLineSpacing = false
      }
      val fontPx =
        TypedValue.applyDimension(
          TypedValue.COMPLEX_UNIT_SP,
          safeSp.toFloat(),
          textView.resources.displayMetrics,
        )
      val targetLineH = computeLineHeightPx(fontPx, lineSpacingPercent)
      textView.setLineSpacing(0f, 1.0f)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        textView.lineHeight = targetLineH
      } else {
        val fontH = textView.paint.getFontMetricsInt(null)
        textView.setLineSpacing((targetLineH - fontH).toFloat(), 1.0f)
      }
    }
  }
}
