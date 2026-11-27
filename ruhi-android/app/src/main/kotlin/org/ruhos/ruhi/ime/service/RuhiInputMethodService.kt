package org.ruhos.ruhi.ime.service

import android.annotation.SuppressLint
import android.content.Intent
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.inputmethodservice.InputMethodService
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.CursorAnchorInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.FrameLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.util.Collections
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.MainActivity
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.config.RuhiPrefs
import org.ruhos.ruhi.ime.data.RuhiAssetManager
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot
import org.ruhos.ruhi.ime.nativebridge.RuhiNativeBridge
import org.ruhos.ruhi.ime.ui.ComputedDeskPos
import org.ruhos.ruhi.ime.ui.CursorAnchor
import org.ruhos.ruhi.ime.ui.DeskLayoutSpec
import org.ruhos.ruhi.ime.ui.DeskPositionCalculator
import org.ruhos.ruhi.ime.ui.InputDeskView

class RuhiInputMethodService : InputMethodService() {
  private val mainHandler = Handler(Looper.getMainLooper())
  private val engineExecutor =
    Executors.newSingleThreadExecutor { runnable ->
      Thread(runnable, "ruhi-engine-worker").apply { isDaemon = true }
    }

  @Volatile private var engineHandle: Long = 0L

  @Volatile private var engineReady: Boolean = false

  @Volatile private var latestHasBuffer: Boolean = false

  @Volatile private var latestKeyboardMode: String = "hsu"

  @Volatile private var latestFullwidthMode: Boolean = false

  @Volatile private var isPasswordField: Boolean = false

  @Volatile private var latestSnapshot: EngineSnapshot? = null

  @Volatile private var appliedConfigVersion: Long = 0L

  @Volatile private var currentSettings: RuhiImeSettings = RuhiImeSettings()

  private val consumedKeyCodes: MutableSet<Int> = Collections.synchronizedSet(HashSet())

  private var overlayRoot: FrameLayout? = null
  private var deskView: InputDeskView? = null
  private var latestCursorAnchor: CursorAnchor? = null
  private var lastComputedDeskPos: ComputedDeskPos? = null
  private var manualDragInSession: Boolean = false
  private val lastTouchableRect = Rect()

  private var dragStartRawX = 0f
  private var dragStartRawY = 0f
  private var dragStartTransX = 0f
  private var dragStartTransY = 0f

  override fun onCreate() {
    super.onCreate()
    val settings = RuhiPrefs.load(this)
    currentSettings = settings
    appliedConfigVersion = settings.configVersion
    latestKeyboardMode = settings.preferredInitialMode

    engineExecutor.execute {
      try {
        val dataDir = RuhiAssetManager.ensureExtracted(applicationContext)
        val handle =
          RuhiNativeBridge.nativeCreate(
            dataDir.absolutePath,
            settings.toEngineConfigJson(settings.preferredInitialMode),
          )
        if (handle != 0L) {
          engineHandle = handle
          val snap = EngineSnapshot.fromJson(RuhiNativeBridge.nativeGetState(handle))
          engineReady = true
          if (snap != null) {
            updateMirrors(snap)
          }
          mainHandler.post { refreshDeskView() }
        }
      } catch (_: Throwable) {
        engineReady = false
      }
    }
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onCreateInputView(): View {
    val root =
      FrameLayout(this).apply {
        setBackgroundColor(Color.TRANSPARENT)
        clipChildren = false
        clipToPadding = false
      }
    val card =
      InputDeskView(
        context = this,
        onToggleMode = { dispatchEngineOp { RuhiNativeBridge.nativeToggleMode(it) } },
        onToggleFullwidth = { dispatchEngineOp { RuhiNativeBridge.nativeToggleFullwidth(it) } },
        onCandidateClick = { idx ->
          dispatchEngineOp { RuhiNativeBridge.nativeSelectCandidate(it, idx) }
        },
        onPagePrev = { dispatchEngineOp { RuhiNativeBridge.nativeProcessKeyStr(it, "PageUp") } },
        onPageNext = { dispatchEngineOp { RuhiNativeBridge.nativeProcessKeyStr(it, "PageDown") } },
        onCommit = { dispatchEngineOp { RuhiNativeBridge.nativeCommitAll(it) } },
        onReset = { dispatchEngineOp { RuhiNativeBridge.nativeReset(it) } },
        onOpenSettings = {
          val intent =
            Intent(this, MainActivity::class.java).apply {
              addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
          startActivity(intent)
        },
      )

    card.setOnDragTouchListener { _, event -> handleDragTouch(event) }
    card.addOnLayoutChangeListener { view, l, t, r, b, ol, ot, or_, ob ->
      if (!isFloatingMode()) return@addOnLayoutChangeListener
      val sizeChanged = (r - l) != (or_ - ol) || (b - t) != (ob - ot)
      if (sizeChanged) {
        repositionFloatingDesk()
      }
      syncTouchableRegionIfNeeded(view)
    }

    ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
      if (isFloatingMode()) {
        repositionFloatingDesk()
      }
      insets
    }

    root.addView(card)
    overlayRoot = root
    deskView = card

    applyDisplayModeLayout(currentSettings)
    configureImeWindowForMode()
    refreshDeskView()
    return root
  }

  override fun onEvaluateInputViewShown(): Boolean {
    // 確保 Galaxy Z Flip 5 One UI 外接實體鍵盤時仍可顯示輸入座與候選字列
    return true
  }

  override fun onEvaluateFullscreenMode(): Boolean {
    // 永不進入全螢幕編輯模式，維持 90° Flex Mode 與一般視窗正常輸入體驗
    return false
  }

  override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
    super.onStartInput(attribute, restarting)
    consumedKeyCodes.clear()
    isPasswordField =
      attribute != null && KeyEventTranslator.isPasswordOrRestrictedInputType(attribute.inputType)
    if (!restarting) {
      manualDragInSession = false
      latestCursorAnchor = null
      lastComputedDeskPos = null
    }

    val latestCfg = RuhiPrefs.load(this)
    currentSettings = latestCfg
    if (engineReady && engineHandle != 0L) {
      if (latestHasBuffer && !restarting) {
        runEngineSync { RuhiNativeBridge.nativeReset(it) }
      }
      if (latestCfg.configVersion != appliedConfigVersion) {
        appliedConfigVersion = latestCfg.configVersion
        val cfgJson = latestCfg.toEngineConfigJson(latestKeyboardMode)
        runEngineSync { RuhiNativeBridge.nativeApplyConfig(it, cfgJson) }
      }
    }
    requestCursorTracking()
    mainHandler.post {
      applyDisplayModeLayout(currentSettings)
      configureImeWindowForMode()
      refreshDeskView()
      repositionFloatingDesk()
    }
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    val latestCfg = RuhiPrefs.load(this)
    currentSettings = latestCfg
    if (engineReady && engineHandle != 0L && latestCfg.configVersion != appliedConfigVersion) {
      appliedConfigVersion = latestCfg.configVersion
      val cfgJson = latestCfg.toEngineConfigJson(latestKeyboardMode)
      engineExecutor.execute {
        val h = engineHandle
        if (h != 0L) {
          RuhiNativeBridge.nativeApplyConfig(h, cfgJson)
        }
      }
    }
    applyDisplayModeLayout(latestCfg)
    configureImeWindowForMode()
    requestCursorTracking()
    refreshDeskView()
    repositionFloatingDesk()
  }

  override fun onUpdateCursorAnchorInfo(cursorAnchorInfo: CursorAnchorInfo?) {
    super.onUpdateCursorAnchorInfo(cursorAnchorInfo)
    if (cursorAnchorInfo == null) return
    val root = overlayRoot ?: return
    val h = cursorAnchorInfo.insertionMarkerHorizontal
    val top = cursorAnchorInfo.insertionMarkerTop
    val bottom = cursorAnchorInfo.insertionMarkerBottom
    if (h.isNaN() || top.isNaN() || bottom.isNaN()) {
      latestCursorAnchor = null
      if (!manualDragInSession && isFloatingMode()) {
        repositionFloatingDesk()
      }
      return
    }
    val pts = floatArrayOf(h, top, h, bottom)
    cursorAnchorInfo.matrix.mapPoints(pts)
    val overlayLoc = IntArray(2)
    root.getLocationOnScreen(overlayLoc)
    val localX = pts[0] - overlayLoc[0]
    val localTop = pts[1] - overlayLoc[1]
    val localBottom = pts[3] - overlayLoc[1]
    latestCursorAnchor =
      CursorAnchor(
        valid = localX.isFinite() && localTop.isFinite() && localBottom.isFinite(),
        x = localX,
        top = localTop,
        bottom = localBottom,
      )
    if (!manualDragInSession && isFloatingMode()) {
      repositionFloatingDesk()
    }
  }

  override fun onComputeInsets(outInsets: Insets) {
    super.onComputeInsets(outInsets)
    val root = overlayRoot ?: return
    val card = deskView ?: return
    if (isFloatingMode()) {
      val overlayH = if (root.height > 0) root.height else resources.displayMetrics.heightPixels
      outInsets.contentTopInsets = overlayH
      outInsets.visibleTopInsets = overlayH
      outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_REGION
      if (card.width > 0 && card.height > 0) {
        val l = (card.left + card.translationX.roundToInt()).coerceAtLeast(0)
        val t = (card.top + card.translationY.roundToInt()).coerceAtLeast(0)
        val r = (l + card.width).coerceAtLeast(l)
        val b = (t + card.height).coerceAtLeast(t)
        outInsets.touchableRegion.set(l, t, r, b)
        lastTouchableRect.set(l, t, r, b)
      } else {
        outInsets.touchableRegion.setEmpty()
        lastTouchableRect.setEmpty()
      }
    } else {
      val topOfDesk =
        if (root.height > 0 && card.height > 0) (root.height - card.height).coerceAtLeast(0) else 0
      outInsets.contentTopInsets = topOfDesk
      outInsets.visibleTopInsets = topOfDesk
      outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_VISIBLE
    }
  }

  override fun onFinishInput() {
    super.onFinishInput()
    consumedKeyCodes.clear()
    if (engineReady && engineHandle != 0L && latestHasBuffer) {
      val snap = runEngineSync { RuhiNativeBridge.nativeCommitAll(it) }
      if (snap != null && snap.committedChunk.isNotEmpty()) {
        currentInputConnection?.commitText(snap.committedChunk, 1)
      }
      mainHandler.post { refreshDeskView() }
    }
  }

  override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
    if (!engineReady || engineHandle == 0L) {
      return super.onKeyDown(keyCode, event)
    }

    val latestCfg = RuhiPrefs.load(this)
    currentSettings = latestCfg
    if (latestCfg.configVersion != appliedConfigVersion) {
      appliedConfigVersion = latestCfg.configVersion
      val cfgJson = latestCfg.toEngineConfigJson(latestKeyboardMode)
      engineExecutor.execute {
        val h = engineHandle
        if (h != 0L) {
          RuhiNativeBridge.nativeApplyConfig(h, cfgJson)
        }
      }
      mainHandler.post {
        applyDisplayModeLayout(latestCfg)
        configureImeWindowForMode()
        repositionFloatingDesk()
      }
    }

    val metaForUnicode =
      if (latestCfg.capsLockToggleMode) {
        event.metaState and KeyEvent.META_CAPS_LOCK_ON.inv()
      } else {
        event.metaState
      }
    val keyInput =
      KeyInput(
        keyCode = keyCode,
        unicodeChar = event.getUnicodeChar(metaForUnicode),
        isShiftPressed = event.isShiftPressed,
        isCtrlPressed = event.isCtrlPressed,
        isAltPressed = event.isAltPressed,
        isMetaPressed = event.isMetaPressed,
        isCapsLockOn = event.isCapsLockOn,
      )
    val state =
      TranslatorState(
        isReady = engineReady,
        isPasswordOrRestricted = isPasswordField,
        hasBuffer = latestHasBuffer,
        keyboardMode = latestKeyboardMode,
        fullwidthMode = latestFullwidthMode,
      )
    val prefs =
      TranslatorPrefs(
        capsLockToggleMode = latestCfg.capsLockToggleMode,
        shiftSpaceAction = latestCfg.shiftSpaceAction,
        altSpaceToggleMode = latestCfg.altSpaceToggleMode,
      )

    val action = KeyEventTranslator.translate(keyInput, state, prefs)
    if (action == TranslatedKeyAction.PassThrough) {
      return super.onKeyDown(keyCode, event)
    }

    consumedKeyCodes.add(keyCode)
    val snap =
      when (action) {
        is TranslatedKeyAction.ToggleMode -> {
          val s = runEngineSync { RuhiNativeBridge.nativeToggleMode(it) }
          if (s != null) {
            RuhiPrefs.saveLastKeyboardMode(this, s.keyboardMode)
          }
          s
        }
        is TranslatedKeyAction.ToggleFullwidth ->
          runEngineSync { RuhiNativeBridge.nativeToggleFullwidth(it) }
        is TranslatedKeyAction.SendKeyStr ->
          runEngineSync { RuhiNativeBridge.nativeProcessKeyStr(it, action.key) }
        TranslatedKeyAction.PassThrough -> null
      }

    if (snap != null) {
      applySnapshotToUi(snap)
    }
    return true
  }

  override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
    if (consumedKeyCodes.remove(keyCode)) {
      return true
    }
    return super.onKeyUp(keyCode, event)
  }

  override fun onDestroy() {
    super.onDestroy()
    val handle = engineHandle
    engineHandle = 0L
    engineReady = false
    engineExecutor.execute {
      if (handle != 0L) {
        RuhiNativeBridge.nativeDestroy(handle)
      }
    }
    engineExecutor.shutdown()
  }

  private fun runEngineSync(op: (Long) -> String?): EngineSnapshot? {
    val future =
      engineExecutor.submit<EngineSnapshot?> {
        val h = engineHandle
        if (h == 0L) return@submit null
        val json = op(h)
        val snap = EngineSnapshot.fromJson(json)
        if (snap != null) {
          updateMirrors(snap)
        }
        snap
      }
    return try {
      future.get(150, TimeUnit.MILLISECONDS)
    } catch (_: Exception) {
      null
    }
  }

  private fun dispatchEngineOp(op: (Long) -> String?) {
    if (!engineReady || engineHandle == 0L) return
    engineExecutor.execute {
      val h = engineHandle
      if (h == 0L) return@execute
      val snap = EngineSnapshot.fromJson(op(h)) ?: return@execute
      updateMirrors(snap)
      if (snap.action == "switch_keyboard_mode") {
        RuhiPrefs.saveLastKeyboardMode(applicationContext, snap.keyboardMode)
      }
      mainHandler.post { applySnapshotToUi(snap) }
    }
  }

  private fun updateMirrors(snap: EngineSnapshot) {
    latestSnapshot = snap
    latestHasBuffer = snap.hasBuffer
    latestKeyboardMode = snap.keyboardMode
    latestFullwidthMode = snap.fullwidthMode
  }

  private fun applySnapshotToUi(snap: EngineSnapshot) {
    if (snap.committedChunk.isNotEmpty()) {
      currentInputConnection?.commitText(snap.committedChunk, 1)
    }
    deskView?.render(snap, engineReady, isPasswordField)
  }

  private fun refreshDeskView() {
    deskView?.render(latestSnapshot, engineReady, isPasswordField)
  }

  private fun isFloatingMode(settings: RuhiImeSettings = currentSettings): Boolean =
    settings.isFloatingDesk

  private fun configureImeWindowForMode() {
    val win = window?.window ?: return
    win.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
    win.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
    win.setDimAmount(0f)
    win.findViewById<View>(android.R.id.inputArea)?.setBackgroundColor(Color.TRANSPARENT)
  }

  private fun applyDisplayModeLayout(settings: RuhiImeSettings) {
    val root = overlayRoot ?: return
    val card = deskView ?: return
    val floating = settings.isFloatingDesk
    val screenH = resources.displayMetrics.heightPixels

    if (floating) {
      root.minimumHeight = screenH
      root.layoutParams =
        (root.layoutParams ?: ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, screenH))
          .apply {
            width = ViewGroup.LayoutParams.MATCH_PARENT
            height = screenH
          }
      card.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.WRAP_CONTENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.TOP or Gravity.START,
        )
    } else {
      root.minimumHeight = 0
      root.layoutParams =
        (root.layoutParams
            ?: ViewGroup.LayoutParams(
              ViewGroup.LayoutParams.MATCH_PARENT,
              ViewGroup.LayoutParams.WRAP_CONTENT,
            ))
          .apply {
            width = ViewGroup.LayoutParams.MATCH_PARENT
            height = ViewGroup.LayoutParams.WRAP_CONTENT
          }
      card.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.BOTTOM,
        )
      card.translationX = 0f
      card.translationY = 0f
    }

    card.applyAppearance(settings, floatingCard = floating)
    requestComputeInsets()
  }

  private fun requestCursorTracking() {
    if (currentSettings.deskDisplayMode == RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW) {
      currentInputConnection?.requestCursorUpdates(
        InputConnection.CURSOR_UPDATE_IMMEDIATE or InputConnection.CURSOR_UPDATE_MONITOR
      )
    }
  }

  private fun buildDeskLayoutSpec(root: FrameLayout): DeskLayoutSpec {
    val rootInsets = ViewCompat.getRootWindowInsets(root)
    val bars =
      rootInsets?.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
    val topInset = bars?.top ?: dp(24)
    val bottomInset = bars?.bottom ?: 0
    return DeskLayoutSpec(
      viewportW = root.width.coerceAtLeast(1),
      viewportH = root.height.coerceAtLeast(1),
      topInset = topInset,
      bottomInset = bottomInset,
      sideMarginPx = dp(10),
      cursorGapPx = dp(8),
      lineHysteresisPx = dp(12),
      anchorPadPx = dp(18),
    )
  }

  private fun repositionFloatingDesk() {
    val root = overlayRoot ?: return
    val card = deskView ?: return
    if (!isFloatingMode()) return
    if (root.width <= 0 || root.height <= 0 || card.width <= 0 || card.height <= 0) return

    val spec = buildDeskLayoutSpec(root)
    val effectiveMode =
      if (manualDragInSession) RuhiImeSettings.DESK_MODE_FLOATING else currentSettings.deskDisplayMode
    val computed =
      DeskPositionCalculator.compute(
        mode = effectiveMode,
        cardW = card.width,
        cardH = card.height,
        spec = spec,
        cursor = latestCursorAnchor,
        fallbackXFraction = currentSettings.floatingXFraction,
        fallbackYFraction = currentSettings.floatingYFraction,
        prevPos = lastComputedDeskPos,
      )
    lastComputedDeskPos = computed
    card.translationX = computed.x.toFloat()
    card.translationY = computed.y.toFloat()
    syncTouchableRegionIfNeeded(card)
  }

  private fun handleDragTouch(event: MotionEvent): Boolean {
    val root = overlayRoot ?: return false
    val card = deskView ?: return false
    if (!isFloatingMode()) return false

    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        dragStartRawX = event.rawX
        dragStartRawY = event.rawY
        dragStartTransX = card.translationX
        dragStartTransY = card.translationY
        manualDragInSession = true
        return true
      }
      MotionEvent.ACTION_MOVE -> {
        val spec = buildDeskLayoutSpec(root)
        val minX = spec.sideMarginPx.toFloat()
        val maxX = (spec.viewportW - card.width - spec.sideMarginPx).coerceAtLeast(spec.sideMarginPx).toFloat()
        val minY = (spec.topInset + spec.sideMarginPx).toFloat()
        val maxY =
          (spec.viewportH - spec.bottomInset - card.height - spec.sideMarginPx)
            .coerceAtLeast(spec.topInset + spec.sideMarginPx)
            .toFloat()

        val nextX = (dragStartTransX + (event.rawX - dragStartRawX)).coerceIn(minX, maxX)
        val nextY = (dragStartTransY + (event.rawY - dragStartRawY)).coerceIn(minY, maxY)
        card.translationX = nextX
        card.translationY = nextY
        syncTouchableRegionIfNeeded(card)
        return true
      }
      MotionEvent.ACTION_UP,
      MotionEvent.ACTION_CANCEL -> {
        val rootW = root.width.coerceAtLeast(1)
        val rootH = root.height.coerceAtLeast(1)
        val xFraction = ((card.translationX + card.width / 2f) / rootW).coerceIn(0f, 1f)
        val yFraction = ((card.translationY + card.height / 2f) / rootH).coerceIn(0f, 1f)
        RuhiPrefs.saveFloatingPosition(this, xFraction, yFraction)
        currentSettings =
          currentSettings.copy(floatingXFraction = xFraction, floatingYFraction = yFraction)
        lastComputedDeskPos =
          ComputedDeskPos(
            x = card.translationX.roundToInt(),
            y = card.translationY.roundToInt(),
            usedCursor = false,
          )
        syncTouchableRegionIfNeeded(card)
        return true
      }
      else -> return false
    }
  }

  private fun syncTouchableRegionIfNeeded(card: View) {
    if (!isFloatingMode() || card.width <= 0 || card.height <= 0) return
    val curL = (card.left + card.translationX.roundToInt()).coerceAtLeast(0)
    val curT = (card.top + card.translationY.roundToInt()).coerceAtLeast(0)
    val curR = (curL + card.width).coerceAtLeast(curL)
    val curB = (curT + card.height).coerceAtLeast(curT)
    if (
      lastTouchableRect.left != curL ||
        lastTouchableRect.top != curT ||
        lastTouchableRect.right != curR ||
        lastTouchableRect.bottom != curB
    ) {
      requestComputeInsets()
    }
  }

  private fun requestComputeInsets() {
    overlayRoot?.requestLayout()
    window?.window?.decorView?.requestLayout()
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
