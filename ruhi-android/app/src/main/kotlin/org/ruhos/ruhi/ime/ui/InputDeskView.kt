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
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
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

  private class BoundedHorizontalScrollView(context: Context) : HorizontalScrollView(context) {
    var maxWidthPx: Int = Int.MAX_VALUE

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
      val cappedSpec =
        if (maxWidthPx < Int.MAX_VALUE) {
          val mode = MeasureSpec.getMode(widthMeasureSpec)
          val size = MeasureSpec.getSize(widthMeasureSpec)
          val capped = if (mode == MeasureSpec.UNSPECIFIED) maxWidthPx else minOf(size, maxWidthPx)
          MeasureSpec.makeMeasureSpec(capped, MeasureSpec.AT_MOST)
        } else {
          widthMeasureSpec
        }
      super.onMeasure(cappedSpec, heightMeasureSpec)
    }
  }

  private val topDivider: View
  private val contentWrap: LinearLayout
  private val row1: LinearLayout
  private val dragHandleView: TextView
  private val modeBadgeView: TextView
  private val widthBadgeView: TextView
  private val deskScrollView: BoundedHorizontalScrollView
  private val deskTextView: TextView
  private val commitBtn: TextView
  private val resetBtn: TextView
  private val settingsBtn: TextView

  private val candidateRow: LinearLayout
  private val candidateScrollView: BoundedHorizontalScrollView
  private val candidateContainer: LinearLayout
  private val pagePrevBtn: TextView
  private val pageLabelView: TextView
  private val pageNextBtn: TextView

  private val palette: ThemePalette

  private var deskFontSizeSp: Int = 22
  private var candidateFontSizeSp: Int = 20
  private var badgeFontSizeSp: Int = 18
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
        setPadding(dp(8), dp(4), dp(8), dp(4))
      }

    // 底部避讓系統手勢導覽列（Galaxy Z Flip 5）
    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      val nav = insets.getInsets(WindowInsetsCompat.Type.navigationBars())
      lastNavBottomInset = nav.bottom
      applyContentPadding()
      insets
    }

    // Row 1: [⋮⋮] [許/歐] [半/全] | 輸入座組字句 (水平捲動) | [送] [✕] / [⚙]
    row1 =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(34)
      }

    dragHandleView =
      TextView(context).apply {
        text = "⋮⋮"
        setTextSize(TypedValue.COMPLEX_UNIT_SP, badgeFontSizeSp.toFloat())
        setTextColor(palette.textMuted)
        typeface = Typeface.DEFAULT_BOLD
        gravity = Gravity.CENTER
        maxLines = 1
        setSingleLine(true)
        setPadding(dp(6), dp(4), dp(6), dp(4))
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

    row1.addView(dragHandleView, rowMarginRight(4))
    row1.addView(modeBadgeView, rowMarginRight(4))
    row1.addView(widthBadgeView, rowMarginRight(6))

    deskTextView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, deskFontSizeSp.toFloat())
        setTextColor(palette.textMuted)
        maxLines = 1
        setSingleLine(true)
        text = "如喜詞庫載入中…"
      }
    deskScrollView =
      BoundedHorizontalScrollView(context).apply {
        isHorizontalScrollBarEnabled = false
        isFillViewport = false
        addView(
          deskTextView,
          LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
            gravity = Gravity.CENTER_VERTICAL
          },
        )
      }
    row1.addView(
      deskScrollView,
      LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { rightMargin = dp(6) },
    )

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

    row1.addView(commitBtn, rowMarginRight(4))
    row1.addView(resetBtn)
    row1.addView(settingsBtn)
    contentWrap.addView(row1, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

    // Row 2: 候選字列（有候選字或選單時展開）
    candidateRow =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        visibility = GONE
        minimumHeight = dp(34)
      }
    candidateContainer =
      LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
      }
    candidateScrollView =
      BoundedHorizontalScrollView(context).apply {
        isHorizontalScrollBarEnabled = false
        addView(candidateContainer)
      }
    candidateRow.addView(
      candidateScrollView,
      LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { rightMargin = dp(4) },
    )

    pagePrevBtn =
      makePill("◀", palette.pillBg, palette.textPrimary, bold = false).apply {
        setOnClickListener { onPagePrev() }
      }
    pageLabelView =
      TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, (badgeFontSizeSp - 2).coerceIn(11, 16).toFloat())
        setTextColor(palette.textMuted)
        maxLines = 1
        setPadding(dp(4), 0, dp(4), 0)
      }
    pageNextBtn =
      makePill("▶", palette.pillBg, palette.textPrimary, bold = false).apply {
        setOnClickListener { onPageNext() }
      }
    candidateRow.addView(pagePrevBtn, rowMarginRight(3))
    candidateRow.addView(pageLabelView)
    candidateRow.addView(pageNextBtn)

    contentWrap.addView(
      candidateRow,
      LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
        topMargin = dp(4)
      },
    )

    addView(contentWrap, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
    applyAppearance(RuhiImeSettings(), floatingCard = true)
  }

  fun setOnDragTouchListener(listener: OnTouchListener?) {
    dragHandleView.setOnTouchListener(listener)
  }

  fun applyAppearance(settings: RuhiImeSettings, floatingCard: Boolean) {
    deskFontSizeSp = settings.deskFontSizeSp.coerceIn(15, 34)
    candidateFontSizeSp = settings.candidateFontSizeSp.coerceIn(13, 30)
    badgeFontSizeSp = (candidateFontSizeSp - 2).coerceIn(13, 24)
    deskOpacityPercent = settings.deskOpacityPercent.coerceIn(60, 100)
    isFloatingCard = floatingCard

    deskTextView.setTextSize(TypedValue.COMPLEX_UNIT_SP, deskFontSizeSp.toFloat())
    dragHandleView.setTextSize(TypedValue.COMPLEX_UNIT_SP, badgeFontSizeSp.toFloat())
    dragHandleView.visibility = if (floatingCard) VISIBLE else GONE

    val pillPadH = dp(10)
    val pillPadV = dp(4)
    listOf(modeBadgeView, widthBadgeView, commitBtn, resetBtn, settingsBtn, pagePrevBtn, pageNextBtn)
      .forEach { pill ->
        pill.setTextSize(TypedValue.COMPLEX_UNIT_SP, badgeFontSizeSp.toFloat())
        pill.setPadding(pillPadH, pillPadV, pillPadH, pillPadV)
      }
    pageLabelView.setTextSize(
      TypedValue.COMPLEX_UNIT_SP,
      (badgeFontSizeSp - 2).coerceIn(11, 16).toFloat(),
    )

    for (i in 0 until candidateContainer.childCount) {
      val child = candidateContainer.getChildAt(i)
      if (child is TextView) {
        child.setTextSize(TypedValue.COMPLEX_UNIT_SP, candidateFontSizeSp.toFloat())
        child.setPadding(pillPadH, pillPadV, pillPadH, pillPadV)
        child.maxWidth = dp(340)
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
      updateRowLayoutForFloating(floating = true)
    } else {
      topDivider.visibility = VISIBLE
      setBackgroundColor(bgWithAlpha)
      elevation = 0f
      updateRowLayoutForFloating(floating = false)
    }

    applyContentPadding()
    updateDeskScrollVisibility()
    requestLayout()
  }

  private fun applyContentPadding() {
    if (isFloatingCard) {
      contentWrap.setPadding(dp(10), dp(6), dp(10), dp(6))
    } else {
      contentWrap.setPadding(dp(8), dp(4), dp(8), dp(4) + lastNavBottomInset)
    }
  }

  private fun updateRowLayoutForFloating(floating: Boolean) {
    val wrapWidth = if (floating) LayoutParams.WRAP_CONTENT else LayoutParams.MATCH_PARENT
    contentWrap.layoutParams =
      (contentWrap.layoutParams as? LayoutParams ?: LayoutParams(wrapWidth, LayoutParams.WRAP_CONTENT))
        .apply { width = wrapWidth }
    row1.layoutParams =
      (row1.layoutParams as? LayoutParams ?: LayoutParams(wrapWidth, LayoutParams.WRAP_CONTENT))
        .apply { width = wrapWidth }
    candidateRow.layoutParams =
      (candidateRow.layoutParams as? LayoutParams
          ?: LayoutParams(wrapWidth, LayoutParams.WRAP_CONTENT))
        .apply {
          width = wrapWidth
          topMargin = dp(4)
        }

    deskScrollView.layoutParams =
      (deskScrollView.layoutParams as? LayoutParams
          ?: LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        .apply {
          if (floating) {
            width = LayoutParams.WRAP_CONTENT
            weight = 0f
          } else {
            width = 0
            weight = 1f
          }
          rightMargin = dp(6)
        }
    deskScrollView.isFillViewport = !floating

    candidateScrollView.layoutParams =
      (candidateScrollView.layoutParams as? LayoutParams
          ?: LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        .apply {
          if (floating) {
            width = LayoutParams.WRAP_CONTENT
            weight = 0f
          } else {
            width = 0
            weight = 1f
          }
          rightMargin = dp(4)
        }

    if (!floating) {
      deskScrollView.maxWidthPx = Int.MAX_VALUE
      candidateScrollView.maxWidthPx = Int.MAX_VALUE
    }
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    if (!isFloatingCard) {
      deskScrollView.maxWidthPx = Int.MAX_VALUE
      candidateScrollView.maxWidthPx = Int.MAX_VALUE
      super.onMeasure(widthMeasureSpec, heightMeasureSpec)
      return
    }

    val screenMaxW = (resources.displayMetrics.widthPixels - dp(24)).coerceAtLeast(dp(160))
    val specMode = MeasureSpec.getMode(widthMeasureSpec)
    val specSize = MeasureSpec.getSize(widthMeasureSpec)
    val maxCardW = if (specMode == MeasureSpec.UNSPECIFIED) screenMaxW else minOf(specSize, screenMaxW)
    val outerPadW =
      paddingLeft + paddingRight + contentWrap.paddingLeft + contentWrap.paddingRight

    var fixedRow1W = 0
    for (i in 0 until row1.childCount) {
      val child = row1.getChildAt(i)
      val lp = child.layoutParams as? MarginLayoutParams
      val margins = (lp?.leftMargin ?: 0) + (lp?.rightMargin ?: 0)
      if (child === deskScrollView) {
        if (child.visibility != GONE) {
          fixedRow1W += margins
        }
      } else if (child.visibility != GONE) {
        child.measure(
          MeasureSpec.makeMeasureSpec(maxCardW, MeasureSpec.AT_MOST),
          MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
        )
        fixedRow1W += child.measuredWidth + margins
      }
    }
    deskScrollView.maxWidthPx = (maxCardW - outerPadW - fixedRow1W).coerceAtLeast(dp(72))

    var fixedRow2W = 0
    for (i in 0 until candidateRow.childCount) {
      val child = candidateRow.getChildAt(i)
      val lp = child.layoutParams as? MarginLayoutParams
      val margins = (lp?.leftMargin ?: 0) + (lp?.rightMargin ?: 0)
      if (child === candidateScrollView) {
        if (child.visibility != GONE) {
          fixedRow2W += margins
        }
      } else if (child.visibility != GONE) {
        child.measure(
          MeasureSpec.makeMeasureSpec(maxCardW, MeasureSpec.AT_MOST),
          MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
        )
        fixedRow2W += child.measuredWidth + margins
      }
    }
    candidateScrollView.maxWidthPx = (maxCardW - outerPadW - fixedRow2W).coerceAtLeast(dp(80))

    super.onMeasure(
      MeasureSpec.makeMeasureSpec(maxCardW, MeasureSpec.AT_MOST),
      heightMeasureSpec,
    )
  }

  private fun updateDeskScrollVisibility() {
    val snap = lastSnapshot
    val compactIdle =
      isFloatingCard &&
        lastIsReady &&
        snap != null &&
        !snap.hasBuffer &&
        !snap.showCandidates
    deskScrollView.visibility = if (compactIdle) GONE else VISIBLE
  }

  fun renderLoading(loading: Boolean) {
    if (loading) {
      lastIsReady = false
      deskScrollView.visibility = VISIBLE
      deskTextView.setTextColor(palette.textMuted)
      deskTextView.text = "如喜詞庫載入中…"
      candidateRow.visibility = GONE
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
        val x = layout.getPrimaryHorizontal(targetChar).toInt()
        val targetScroll = (x - deskScrollView.width / 2).coerceAtLeast(0)
        deskScrollView.smoothScrollTo(targetScroll, 0)
      }
    } else {
      commitBtn.visibility = GONE
      resetBtn.visibility = GONE
      settingsBtn.visibility = VISIBLE
      deskTextView.setTextColor(palette.textMuted)
      deskTextView.text =
        when {
          isPasswordField -> "密碼欄位安全直通中"
          snap.keyboardMode == "english" -> "歐文就緒 · Caps Lock 切換許氏"
          else -> "許氏就緒 · Caps Lock 切換歐文"
        }
    }

    if (snap.showCandidates && snap.candidates.isNotEmpty()) {
      candidateRow.visibility = VISIBLE
      renderCandidates(snap)
    } else {
      candidateRow.visibility = GONE
      candidateContainer.removeAllViews()
    }

    updateDeskScrollVisibility()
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
    var activeView: View? = null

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
          )
          .apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
            maxWidth = dp(340)
            setOnClickListener { onCandidateClick(i) }
          }
      if (isActive) {
        activeView = pill
      }
      candidateContainer.addView(pill, rowMarginRight(4))
    }

    if (totalPages > 1) {
      pagePrevBtn.visibility = VISIBLE
      pageLabelView.visibility = VISIBLE
      pageNextBtn.visibility = VISIBLE
      pageLabelView.text = "${curPage + 1}/$totalPages"
    } else {
      pagePrevBtn.visibility = GONE
      pageLabelView.visibility = GONE
      pageNextBtn.visibility = GONE
    }

    activeView?.let { target ->
      candidateScrollView.post {
        val x = (target.left - candidateScrollView.width / 3).coerceAtLeast(0)
        candidateScrollView.smoothScrollTo(x, 0)
      }
    }
  }

  private fun makePill(
    label: String,
    bgColor: Int,
    fgColor: Int,
    bold: Boolean,
    textSizeSp: Float = badgeFontSizeSp.toFloat(),
  ): TextView {
    return TextView(context).apply {
      text = label
      setTextSize(TypedValue.COMPLEX_UNIT_SP, textSizeSp)
      setTextColor(fgColor)
      typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
      maxLines = 1
      setSingleLine(true)
      gravity = Gravity.CENTER
      setPadding(dp(10), dp(4), dp(10), dp(4))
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
}
