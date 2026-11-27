package org.ruhos.ruhi.ime.ui

import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.UnderlineSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot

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
) : LinearLayout(context) {

  private class BoundedVerticalScrollView(context: Context) : ScrollView(context) {
    var maxHeightPx: Int = Int.MAX_VALUE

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

  // Band 1: Top Status Row
  private val statusRow: LinearLayout
  private val dragHandleView: TextView
  private val modeBadgeView: TextView
  private val widthBadgeView: TextView
  private val statusHintView: TextView
  private val statusSpacer: View
  private val commitBtn: TextView
  private val resetBtn: TextView
  private val settingsBtn: TextView

  // Band 2: Multi-Line Composition Band
  private val deskDivider: View
  private val deskScrollView: BoundedVerticalScrollView
  private val deskTextView: TextView

  // Band 3: Flow-Wrapped Candidate Area
  private val candidateDivider: View
  private val candidateSection: LinearLayout
  private val candidateContainer: CandidateFlowLayout
  private val pageControlRow: LinearLayout
  private val pagePrevBtn: TextView
  private val pageLabelView: TextView
  private val pageNextBtn: TextView

  private val palette: ThemePalette

  private var deskFontSizeSp: Int = 22
  private var candidateFontSizeSp: Int = 20
  private var statusBadgeFontSp: Int = 15
  private var deskOpacityPercent: Int = 95
  private var isFloatingCard: Boolean = true
  private var lastNavBottomInset: Int = 0
  private var lastSnapshot: EngineSnapshot? = null
  private var lastIsReady: Boolean = false
  private var lastIsPasswordField: Boolean = false

  private data class ThemePalette(
    val barBg: Int,
    val barBorder: Int,
    val hsuAccent: Int,
    val englishAccent: Int,
    val pillBg: Int,
    val pillActiveBg: Int,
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
          barBg = Color.parseColor("#181A1F"),
          barBorder = Color.parseColor("#2E3440"),
          hsuAccent = Color.parseColor("#3B82F6"),
          englishAccent = Color.parseColor("#0D9488"),
          pillBg = Color.parseColor("#262A33"),
          pillActiveBg = Color.parseColor("#2563EB"),
          textPrimary = Color.parseColor("#F1F5F9"),
          textMuted = Color.parseColor("#94A3B8"),
          textOnAccent = Color.WHITE,
          selectionBg = Color.parseColor("#334155"),
        )
      } else {
        ThemePalette(
          barBg = Color.parseColor("#F8FAFC"),
          barBorder = Color.parseColor("#CBD5E1"),
          hsuAccent = Color.parseColor("#1D4ED8"),
          englishAccent = Color.parseColor("#0F766E"),
          pillBg = Color.parseColor("#E2E8F0"),
          pillActiveBg = Color.parseColor("#1D4ED8"),
          textPrimary = Color.parseColor("#0F172A"),
          textMuted = Color.parseColor("#64748B"),
          textOnAccent = Color.WHITE,
          selectionBg = Color.parseColor("#BFDBFE"),
        )
      }

    orientation = VERTICAL
    setBackgroundColor(palette.barBg)

    topDivider =
      View(context).apply {
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, dp(1))
        setBackgroundColor(palette.barBorder)
      }
    addView(topDivider)

    contentWrap =
      LinearLayout(context).apply {
        orientation = VERTICAL
        setPadding(dp(10), dp(6), dp(10), dp(6))
      }

    // 底部避讓系統手勢導覽列（Galaxy Z Flip 5）
    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      val nav = insets.getInsets(WindowInsetsCompat.Type.navigationBars())
      lastNavBottomInset = nav.bottom
      applyContentPadding()
      insets
    }

    // Band 1: [⋮⋮] [許/歐] [半/全] (狀態提示) [拖曳空白區] [送] [✕] / [⚙]
    statusRow =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(30)
      }

    dragHandleView =
      TextView(context).apply {
        text = "⋮⋮"
        setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp.toFloat())
        setTextColor(palette.textMuted)
        typeface = Typeface.DEFAULT_BOLD
        gravity = Gravity.CENTER
        maxLines = 1
        setSingleLine(true)
        setPadding(dp(5), dp(3), dp(5), dp(3))
        contentDescription = "拖曳輸入座"
      }
    modeBadgeView =
      makePill("許", palette.hsuAccent, palette.textOnAccent, bold = true).apply {
        setOnClickListener { onToggleMode() }
      }
    widthBadgeView =
      makePill("半", palette.pillBg, palette.textPrimary, bold = false).apply {
        setOnClickListener { onToggleFullwidth() }
      }
    statusHintView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, (statusBadgeFontSp - 1).coerceIn(11, 14).toFloat())
        setTextColor(palette.textMuted)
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

    commitBtn =
      makePill("送", palette.pillBg, palette.textPrimary, bold = true).apply {
        visibility = GONE
        setOnClickListener { onCommit() }
      }
    resetBtn =
      makePill("✕", palette.pillBg, palette.textMuted, bold = false).apply {
        visibility = GONE
        setOnClickListener { onReset() }
      }
    settingsBtn =
      makePill("⚙", palette.pillBg, palette.textMuted, bold = false).apply {
        setOnClickListener { onOpenSettings() }
      }

    statusRow.addView(dragHandleView, rowMarginRight(4))
    statusRow.addView(modeBadgeView, rowMarginRight(4))
    statusRow.addView(widthBadgeView, rowMarginRight(6))
    statusRow.addView(statusHintView, rowMarginRight(6))
    statusRow.addView(statusSpacer, LayoutParams(0, dp(20), 1f))
    statusRow.addView(commitBtn, rowMarginRight(4))
    statusRow.addView(resetBtn)
    statusRow.addView(settingsBtn)
    contentWrap.addView(statusRow, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

    // Band 2: 水平分隔線 + 多行可垂直捲動組字區
    deskDivider =
      View(context).apply {
        setBackgroundColor(palette.barBorder)
      }
    contentWrap.addView(
      deskDivider,
      LayoutParams(LayoutParams.MATCH_PARENT, dp(1)).apply {
        topMargin = dp(5)
        bottomMargin = dp(5)
      },
    )

    deskTextView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, deskFontSizeSp.toFloat())
        setTextColor(palette.textMuted)
        setSingleLine(false)
        maxLines = Int.MAX_VALUE
        setLineSpacing(dp(3).toFloat(), 1.15f)
        setPadding(dp(2), dp(2), dp(2), dp(2))
        text = "如喜詞庫載入中…"
      }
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

    // Band 3: 水平分隔線 + 流式折行候選字區 + 右對齊翻頁控制列
    candidateDivider =
      View(context).apply {
        setBackgroundColor(palette.barBorder)
        visibility = GONE
      }
    contentWrap.addView(
      candidateDivider,
      LayoutParams(LayoutParams.MATCH_PARENT, dp(1)).apply {
        topMargin = dp(6)
        bottomMargin = dp(6)
      },
    )

    candidateSection =
      LinearLayout(context).apply {
        orientation = VERTICAL
        visibility = GONE
      }
    candidateContainer = CandidateFlowLayout(context, hGapPx = dp(6), vGapPx = dp(5))
    candidateSection.addView(
      candidateContainer,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT),
    )

    pageControlRow =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.END or Gravity.CENTER_VERTICAL
        visibility = GONE
      }
    pagePrevBtn =
      makePill("◀", palette.pillBg, palette.textPrimary, bold = false).apply {
        setOnClickListener { onPagePrev() }
      }
    pageLabelView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, (statusBadgeFontSp - 1).coerceIn(11, 15).toFloat())
        setTextColor(palette.textMuted)
        maxLines = 1
        setSingleLine(true)
        setPadding(dp(4), 0, dp(4), 0)
      }
    pageNextBtn =
      makePill("▶", palette.pillBg, palette.textPrimary, bold = false).apply {
        setOnClickListener { onPageNext() }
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

    addView(contentWrap, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
    applyAppearance(RuhiImeSettings(), floatingCard = true)
  }

  fun setOnDragTouchListener(listener: OnTouchListener?) {
    dragHandleView.setOnTouchListener(listener)
    statusSpacer.setOnTouchListener(listener)
  }

  fun applyAppearance(settings: RuhiImeSettings, floatingCard: Boolean) {
    deskFontSizeSp = settings.deskFontSizeSp.coerceIn(15, 34)
    candidateFontSizeSp = settings.candidateFontSizeSp.coerceIn(13, 30)
    statusBadgeFontSp = (candidateFontSizeSp - 5).coerceIn(12, 16)
    deskOpacityPercent = settings.deskOpacityPercent.coerceIn(60, 100)
    isFloatingCard = floatingCard

    deskTextView.setTextSize(TypedValue.COMPLEX_UNIT_SP, deskFontSizeSp.toFloat())
    deskTextView.setLineSpacing(dp(3).toFloat(), 1.15f)
    deskScrollView.maxHeightPx =
      (spToPx(deskFontSizeSp) * 5.2f).roundToInt().coerceIn(dp(120), dp(250))

    dragHandleView.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp.toFloat())
    dragHandleView.visibility = if (floatingCard) VISIBLE else GONE
    statusHintView.setTextSize(
      TypedValue.COMPLEX_UNIT_SP,
      (statusBadgeFontSp - 1).coerceIn(11, 14).toFloat(),
    )

    val statusPadH = dp(8)
    val statusPadV = dp(3)
    listOf(modeBadgeView, widthBadgeView, commitBtn, resetBtn, settingsBtn, pagePrevBtn, pageNextBtn)
      .forEach { pill ->
        pill.setTextSize(TypedValue.COMPLEX_UNIT_SP, statusBadgeFontSp.toFloat())
        pill.setPadding(statusPadH, statusPadV, statusPadH, statusPadV)
      }
    pageLabelView.setTextSize(
      TypedValue.COMPLEX_UNIT_SP,
      (statusBadgeFontSp - 1).coerceIn(11, 15).toFloat(),
    )

    val candPadH = dp(10)
    val candPadV = dp(5)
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
          strokeWidthPx = dp(1),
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

  private fun applyContentPadding() {
    if (isFloatingCard) {
      contentWrap.setPadding(dp(10), dp(6), dp(10), dp(6))
    } else {
      contentWrap.setPadding(dp(10), dp(6), dp(10), dp(6) + lastNavBottomInset)
    }
  }

  private fun expandedCardWidth(): Int =
    (resources.displayMetrics.widthPixels - dp(20)).coerceAtLeast(dp(220))

  private fun candidatePillMaxWidth(): Int =
    (expandedCardWidth() - dp(40)).coerceAtLeast(dp(140))

  private fun isCompactIdleState(): Boolean {
    val snap = lastSnapshot
    return lastIsReady && snap != null && !snap.hasBuffer && !snap.showCandidates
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
          snap?.keyboardMode == "english" -> "歐文就緒 · Caps Lock 切換許氏"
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

    // Band 2: shown when !isReady || snap.hasBuffer; hidden in idle (isReady && !hasBuffer)
    val showDesk = !lastIsReady || hasBuffer
    val deskVis = if (showDesk) VISIBLE else GONE
    deskDivider.visibility = deskVis
    deskScrollView.visibility = deskVis

    // Band 3: shown ONLY when isReady && snap.showCandidates && snap.candidates.isNotEmpty()
    val showCand =
      lastIsReady && snap != null && snap.showCandidates && snap.candidates.isNotEmpty()
    val candVis = if (showCand) VISIBLE else GONE
    candidateDivider.visibility = candVis
    candidateSection.visibility = candVis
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
    val accentColor =
      if (snap.keyboardMode == "english") palette.englishAccent else palette.hsuAccent
    modeBadgeView.background = roundedBg(accentColor, dp(8).toFloat())
    modeBadgeView.setTextColor(palette.textOnAccent)

    // 全半形徽章 [半] / [全]
    widthBadgeView.text = if (snap.fullwidthMode) "全" else "半"
    if (snap.fullwidthMode) {
      widthBadgeView.background = roundedBg(palette.pillActiveBg, dp(8).toFloat())
      widthBadgeView.setTextColor(palette.textOnAccent)
    } else {
      widthBadgeView.background = roundedBg(palette.pillBg, dp(8).toFloat())
      widthBadgeView.setTextColor(palette.textPrimary)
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

  private fun formatCompositionSpannable(snap: EngineSnapshot, accentColor: Int): CharSequence {
    val composed = snap.composed
    val preedit = snap.preedit
    val sb = SpannableStringBuilder()
    val safeCursor = codePointOffsetToCharIndex(composed, snap.cursorPos)

    if (composed.isNotEmpty()) {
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
    }

    if (preedit.isNotEmpty()) {
      val matchesAtCursor =
        safeCursor + preedit.length <= sb.length &&
          composed.regionMatches(safeCursor, preedit, 0, preedit.length)
      if (matchesAtCursor) {
        sb.setSpan(
          UnderlineSpan(),
          safeCursor,
          safeCursor + preedit.length,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
        sb.setSpan(
          ForegroundColorSpan(accentColor),
          safeCursor,
          safeCursor + preedit.length,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
      } else if (!composed.contains(preedit)) {
        sb.insert(safeCursor, preedit)
        sb.setSpan(
          UnderlineSpan(),
          safeCursor,
          safeCursor + preedit.length,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
        sb.setSpan(
          ForegroundColorSpan(accentColor),
          safeCursor,
          safeCursor + preedit.length,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
      }
    } else {
      val markerPos = safeCursor.coerceIn(0, sb.length)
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
      val bg = if (isActive) palette.pillActiveBg else palette.pillBg
      val fg = if (isActive) palette.textOnAccent else palette.textPrimary

      val pill =
        makePill(
            label = label,
            bgColor = bg,
            fgColor = fg,
            bold = isActive,
            textSizeSp = candidateFontSizeSp.toFloat(),
            padHDp = 10,
            padVDp = 5,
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

    if (totalPages > 1) {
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
    textSizeSp: Float = statusBadgeFontSp.toFloat(),
    padHDp: Int = 8,
    padVDp: Int = 3,
  ): TextView {
    return TextView(context).apply {
      text = label
      setTextSize(TypedValue.COMPLEX_UNIT_SP, textSizeSp)
      setTextColor(fgColor)
      typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
      maxLines = 1
      setSingleLine(true)
      gravity = Gravity.CENTER
      setPadding(dp(padHDp), dp(padVDp), dp(padHDp), dp(padVDp))
      background = roundedBg(bgColor, dp(8).toFloat())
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
}
