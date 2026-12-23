package org.ruhos.ruhi.ime.service

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Rect
import android.graphics.Region
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.hardware.SensorManager
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.InputType
import android.util.TypedValue
import android.view.Display
import android.view.Gravity
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.OrientationEventListener
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.CursorAnchorInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.util.Collections
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.MainActivity
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.config.RuhiPrefs
import org.ruhos.ruhi.ime.data.ClipboardHistoryStore
import org.ruhos.ruhi.ime.data.EmojiHistoryStore
import org.ruhos.ruhi.ime.data.RuhiAssetManager
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot
import org.ruhos.ruhi.ime.nativebridge.RuhiNativeBridge
import org.ruhos.ruhi.ime.ui.ComputedDeskPos
import org.ruhos.ruhi.ime.ui.CursorAnchor
import org.ruhos.ruhi.ime.ui.DeskDisplayModeResolver
import org.ruhos.ruhi.ime.ui.DeskLayoutSpec
import org.ruhos.ruhi.ime.ui.DeskPositionCalculator
import org.ruhos.ruhi.ime.ui.EditSelectionMath
import org.ruhos.ruhi.ime.ui.EditorFieldKey
import org.ruhos.ruhi.ime.ui.EnterCommitGuard
import org.ruhos.ruhi.ime.ui.ErrorCorrectionLevel
import org.ruhos.ruhi.ime.ui.ForcedOrientationTracker
import org.ruhos.ruhi.ime.ui.ForcedRotationGeometry
import org.ruhos.ruhi.ime.ui.ForcedRotationLayout
import org.ruhos.ruhi.ime.ui.InputDeskView
import org.ruhos.ruhi.ime.ui.LandscapeSplitDeskPositioner
import org.ruhos.ruhi.ime.ui.LandscapeSplitGeometry
import org.ruhos.ruhi.ime.ui.LandscapeSplitLayout
import org.ruhos.ruhi.ime.ui.OverlayViewportResolver
import org.ruhos.ruhi.ime.ui.ResolvedOverlayViewport
import org.ruhos.ruhi.ime.ui.RotationBufferPreserver
import org.ruhos.ruhi.ime.ui.SoftKeyActionKind
import org.ruhos.ruhi.ime.ui.SoftKeyboardMetricsCalculator
import org.ruhos.ruhi.ime.ui.SoftKeyboardView
import org.ruhos.ruhi.ime.ui.SoftPanelMode
import org.ruhos.ruhi.ime.ui.TouchErrorCorrector

class RuhiInputMethodService : InputMethodService() {
  private class RotatableDockSlot(context: Context) : FrameLayout(context) {
    private var forcedTarget: View? = null
    private var forcedDockWidthPx: Int = 0
    private var forcedDockMaxHeightPx: Int = 0

    init {
      clipChildren = false
      clipToPadding = false
    }

    fun setForcedDockMeasure(target: View, dockWidthPx: Int, maxDockHeightPx: Int) {
      forcedTarget = target
      forcedDockWidthPx = dockWidthPx.coerceAtLeast(1)
      forcedDockMaxHeightPx = maxDockHeightPx.coerceAtLeast(1)
    }

    fun clearForcedDockMeasure() {
      forcedTarget = null
      forcedDockWidthPx = 0
      forcedDockMaxHeightPx = 0
    }

    override fun measureChildWithMargins(
      child: View,
      parentWidthMeasureSpec: Int,
      widthUsed: Int,
      parentHeightMeasureSpec: Int,
      heightUsed: Int,
    ) {
      if (child === forcedTarget && forcedDockWidthPx > 0 && forcedDockMaxHeightPx > 0) {
        val childWSpec = MeasureSpec.makeMeasureSpec(forcedDockWidthPx, MeasureSpec.EXACTLY)
        val childHSpec = MeasureSpec.makeMeasureSpec(forcedDockMaxHeightPx, MeasureSpec.AT_MOST)
        child.measure(childWSpec, childHSpec)
      } else {
        super.measureChildWithMargins(
          child,
          parentWidthMeasureSpec,
          widthUsed,
          parentHeightMeasureSpec,
          heightUsed,
        )
      }
    }
  }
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

  private var workerHasBuffer: Boolean = false
  private var workerFullwidthMode: Boolean = false

  private val consumedKeyCodes: MutableSet<Int> = Collections.synchronizedSet(HashSet())

  private var overlayRoot: FrameLayout? = null
  private var rotatableSlot: RotatableDockSlot? = null
  private var dockedContainer: LinearLayout? = null
  private var softKeyboardView: SoftKeyboardView? = null
  private var deskView: InputDeskView? = null
  private var softKeyboardVisible: Boolean = false
  private var lastHasHardKeyboard: Boolean = false
  private var autoOpenedNumpad: Boolean = false
  private var pendingComputeInsetsPost: Boolean = false

  private val orientationTracker = ForcedOrientationTracker()
  private var orientationListener: OrientationEventListener? = null
  private var orientationListenerEnabled: Boolean = false
  private var activeForcedRotationDeg: Int = 0
  private val enterCommitGuard = EnterCommitGuard()
  private val rotationBufferPreserver = RotationBufferPreserver()
  private var lastStartInputPreservedBuffer: Boolean = false
  private val orientationDebounceRunnable = Runnable { pollOrientationDebounce() }

  private lateinit var clipboardStore: ClipboardHistoryStore
  private lateinit var emojiStore: EmojiHistoryStore
  private var clipboardManager: ClipboardManager? = null
  private val primaryClipListener =
    ClipboardManager.OnPrimaryClipChangedListener { captureCurrentPrimaryClip() }

  private var latestCursorAnchor: CursorAnchor? = null
  private var lastComputedDeskPos: ComputedDeskPos? = null
  private var manualDragInSession: Boolean = false
  private val lastTouchableRect = Rect()
  private val lastLandscapeSplitTouchableRect = Rect()
  private val lastSplitDeskTouchableRect = Rect()
  private var imeContainerListenerAttached: Boolean = false
  private var appSelectionAnchor: Int = -1
  private var currentTargetPackage: String = ""
  private var currentInputOptions: Int = 0
  private var currentInputType: Int = 0
  private var fieldSupportsSurroundingText: Boolean = false
  private var lastSyncedSurroundingPrefix: String? = null

  private var dragStartRawX = 0f
  private var dragStartRawY = 0f
  private var dragStartTransX = 0f
  private var dragStartTransY = 0f

  private fun hasConnectedHardKeyboard(): Boolean =
    resources.configuration.keyboard != Configuration.KEYBOARD_NOKEYS &&
      resources.configuration.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO

  override fun onCreate() {
    super.onCreate()
    val settings = RuhiPrefs.load(this)
    val hasHard = hasConnectedHardKeyboard()
    val nextSoftVisible = settings.shouldShowSoftKeyboard(hasHard)
    val targetCn = settings.effectiveChineseMode(nextSoftVisible)
    val initMode = if (settings.preferredInitialMode == "english") "english" else targetCn

    currentSettings = settings
    appliedConfigVersion = settings.configVersion
    lastHasHardKeyboard = hasHard
    softKeyboardVisible = nextSoftVisible
    latestKeyboardMode = initMode
    rotationBufferPreserver.syncInitialOrientation(resources.configuration.orientation)

    clipboardStore = ClipboardHistoryStore(applicationContext)
    emojiStore = EmojiHistoryStore(applicationContext)
    clipboardManager = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager
    clipboardManager?.addPrimaryClipChangedListener(primaryClipListener)

    engineExecutor.execute {
      try {
        val dataDir = RuhiAssetManager.ensureExtracted(applicationContext)
        val glmReport =
          org.ruhos.ruhi.ime.data.AndroidGlmManager.inspectStatus(
            dataDir,
            org.ruhos.ruhi.ime.data.AndroidGlmManager.loadManifest(applicationContext),
          )
        val handle =
          RuhiNativeBridge.nativeCreate(
            dataDir.absolutePath,
            settings.toEngineConfigJson(
              initialModeOverride = initMode,
              chineseModeOverride = targetCn,
              autoLiveHeadcodeOverride = nextSoftVisible && settings.softKeyboardAutoHeadcodeCandidates,
              neuralRerankerEnabledOverride = settings.enableNeuralReranker && glmReport.isUsable,
              enableMixedEnglishOverride = targetCn == "auto",
              autoPreferStandardOverride =
                targetCn == "auto" &&
                  nextSoftVisible &&
                  settings.softAutoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
            ),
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
        addOnLayoutChangeListener { _, l, t, r, b, ol, ot, or_, ob ->
          if ((r - l) != (or_ - ol) || (b - t) != (ob - ot)) {
            if (isFloatingMode()) {
              repositionFloatingDesk()
            } else if (isLandscapeSplitMode()) {
              repositionLandscapeSplitDesk()
              updateLandscapeSplitTouchableRect(dockedContainer?.height ?: 0)
              requestComputeInsets()
            }
          }
        }
      }

    val slot =
      RotatableDockSlot(this).apply {
        setBackgroundColor(Color.TRANSPARENT)
      }

    val dock =
      LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(Color.TRANSPARENT)
        addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
          val newH = (bottom - top).coerceAtLeast(0)
          val oldH = (oldBottom - oldTop).coerceAtLeast(0)
          if (isForcedRotatedMode()) {
            if (newH != oldH) {
              updateForcedRotationDockPlacement(newH)
            }
            return@addOnLayoutChangeListener
          }
          if (isLandscapeSplitMode()) {
            if (newH != oldH) {
              updateLandscapeSplitTouchableRect(newH)
              requestComputeInsets()
            }
            return@addOnLayoutChangeListener
          }
          if (!isFloatingMode() && newH != oldH) {
            requestComputeInsets()
          }
        }
      }

    val softKb =
      SoftKeyboardView(this) { kind, payload -> handleSoftKeyAction(kind, payload) }.apply {
        onClipboardPaste = { text -> handleClipboardPaste(text) }
        onClipboardTogglePin = { id ->
          setClipboardData(clipboardStore.togglePin(id), currentSettings.clipboardHistoryEnabled)
        }
        onClipboardDelete = { id ->
          setClipboardData(clipboardStore.delete(id), currentSettings.clipboardHistoryEnabled)
        }
        onClipboardClearUnpinned = {
          setClipboardData(clipboardStore.clearUnpinned(), currentSettings.clipboardHistoryEnabled)
        }
        onClipboardToggleEnabled = {
          val updated =
            RuhiPrefs.update(this@RuhiInputMethodService) {
              it.copy(clipboardHistoryEnabled = !it.clipboardHistoryEnabled)
            }
          currentSettings = updated
          if (updated.clipboardHistoryEnabled) {
            captureCurrentPrimaryClip()
          }
          setClipboardData(clipboardStore.loadEntries(), updated.clipboardHistoryEnabled)
        }
        onClipboardPanelOpened = {
          captureCurrentPrimaryClip()
          setClipboardData(clipboardStore.loadEntries(), currentSettings.clipboardHistoryEnabled)
        }
        onEmojiPick = { emoji -> handleEmojiPick(emoji) }
        onBottomInsetChanged = { requestComputeInsets() }
        setClipboardData(clipboardStore.loadEntries(), currentSettings.clipboardHistoryEnabled)
        setRecentEmojis(emojiStore.loadRecent())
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
        onToggleDeskMode = { togglePerAppDeskMode() },
        onCycleSendStrategy = { cyclePerAppSendStrategy() },
      )

    card.onCursorTap = { cpPos -> dispatchEngineOp { RuhiNativeBridge.nativeSetCursorPos(it, cpPos) } }

    card.setOnDragTouchListener { _, event -> handleDragTouch(event) }
    card.addOnLayoutChangeListener { view, l, t, r, b, ol, ot, or_, ob ->
      val sizeChanged = (r - l) != (or_ - ol) || (b - t) != (ob - ot)
      if (isFloatingMode()) {
        if (sizeChanged) {
          repositionFloatingDesk()
        }
        syncTouchableRegionIfNeeded(view)
      } else if (isLandscapeSplitMode()) {
        if (sizeChanged) {
          repositionLandscapeSplitDesk()
        } else {
          syncSplitTouchableRegionIfNeeded()
        }
      }
    }

    ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
      if (isFloatingMode()) {
        repositionFloatingDesk()
      } else if (isForcedRotatedMode() || isLandscapeSplitMode()) {
        applyDisplayModeLayout(currentSettings)
      }
      insets
    }

    dock.addView(
      softKb,
      LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
      ),
    )
    slot.addView(
      dock,
      FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
        Gravity.BOTTOM,
      ),
    )
    root.addView(
      slot,
      FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
        Gravity.BOTTOM,
      ),
    )

    overlayRoot = root
    rotatableSlot = slot
    dockedContainer = dock
    softKeyboardView = softKb
    deskView = card

    syncLayoutModeAndEngine(forceSyncEngine = false)
    return root
  }

  override fun onEvaluateInputViewShown(): Boolean {
    // 確保 Galaxy Z Flip 5 One UI 外接實體鍵盤時仍可顯示輸入座與候選字列
    return true
  }

  override fun onShowInputRequested(flags: Int, configChange: Boolean): Boolean {
    if (!isPasswordField && (hasConnectedHardKeyboard() || softKeyboardVisible)) {
      return true
    }
    return super.onShowInputRequested(flags, configChange)
  }

  override fun onEvaluateFullscreenMode(): Boolean {
    // 永不進入全螢幕編輯模式，維持 90° Flex Mode 與一般視窗正常輸入體驗
    return false
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    rotationBufferPreserver.onOrientationConfigChanged(
      newConfig.orientation,
      SystemClock.uptimeMillis(),
    )
    if (newConfig.orientation != Configuration.ORIENTATION_PORTRAIT) {
      orientationTracker.reset()
      activeForcedRotationDeg = 0
      mainHandler.removeCallbacks(orientationDebounceRunnable)
    }
    syncLayoutModeAndEngine(forceSyncEngine = false)
    syncOrientationListenerState()
  }

  override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
    super.onStartInput(attribute, restarting)
    consumedKeyCodes.clear()
    currentTargetPackage = attribute?.packageName.orEmpty().trim()
    currentInputOptions = attribute?.imeOptions ?: 0
    currentInputType = attribute?.inputType ?: 0
    isPasswordField =
      attribute != null && KeyEventTranslator.isPasswordOrRestrictedInputType(attribute.inputType)
    val nextField =
      EditorFieldKey(
        packageName = attribute?.packageName.orEmpty(),
        fieldId = attribute?.fieldId ?: 0,
        isNullOrEmpty = attribute == null || attribute.inputType == InputType.TYPE_NULL,
      )
    val preserveBuffer =
      rotationBufferPreserver.onStartInputDecision(
        nowMs = SystemClock.uptimeMillis(),
        currentOrientation = resources.configuration.orientation,
        restarting = restarting,
        nextField = nextField,
        isPasswordOrRestricted = isPasswordField,
      )
    lastStartInputPreservedBuffer = preserveBuffer

    if (!restarting) {
      manualDragInSession = false
      latestCursorAnchor = null
      lastComputedDeskPos = null
      appSelectionAnchor = -1
    }

    if (engineReady && engineHandle != 0L && latestHasBuffer && !preserveBuffer) {
      runEngineSync { RuhiNativeBridge.nativeReset(it) }
    }
    if (!restarting && engineReady && engineHandle != 0L) {
      syncSurroundingPrefixFromIc(resetField = true)
    }
    requestCursorTracking()
    mainHandler.post {
      syncLayoutModeAndEngine(forceSyncEngine = false)
      if (preserveBuffer && latestHasBuffer) {
        refreshDeskView()
      }
      if (!isPasswordField && hasConnectedHardKeyboard() && !isInputViewShown) {
        requestShowSelf(0)
      }
    }
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    if (info != null) {
      currentTargetPackage = info.packageName.orEmpty().trim()
      currentInputOptions = info.imeOptions
      currentInputType = info.inputType
    }
    syncLayoutModeAndEngine(forceSyncEngine = false)
    val inputClass = (info?.inputType ?: 0) and InputType.TYPE_MASK_CLASS
    val wantsNumpad =
      inputClass == InputType.TYPE_CLASS_NUMBER ||
        inputClass == InputType.TYPE_CLASS_PHONE ||
        inputClass == InputType.TYPE_CLASS_DATETIME
    if (wantsNumpad) {
      autoOpenedNumpad = true
      softKeyboardView?.setPanelMode(SoftPanelMode.NUMPAD)
    } else if (autoOpenedNumpad || (!restarting && !lastStartInputPreservedBuffer)) {
      autoOpenedNumpad = false
      softKeyboardView?.setPanelMode(SoftPanelMode.ALPHA)
    }
    requestCursorTracking()
    syncOrientationListenerState()
    syncWindowInsetsAndRelayout()
  }

  override fun onWindowShown() {
    super.onWindowShown()
    syncOrientationListenerState()
    syncWindowInsetsAndRelayout()
  }

  override fun onWindowHidden() {
    super.onWindowHidden()
    stopOrientationListener()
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
      if (!manualDragInSession) {
        if (isFloatingMode()) {
          repositionFloatingDesk()
        } else if (isLandscapeSplitMode()) {
          repositionLandscapeSplitDesk()
        }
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
    if (!manualDragInSession) {
      if (isFloatingMode()) {
        repositionFloatingDesk()
      } else if (isLandscapeSplitMode()) {
        repositionLandscapeSplitDesk()
      }
    }
  }

  override fun onComputeInsets(outInsets: Insets) {
    super.onComputeInsets(outInsets)
    val root = overlayRoot ?: return
    val card = deskView ?: return
    if (isFloatingMode()) {
      val overlayH = resolveOverlayViewport(root).heightPx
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
    } else if (isLandscapeSplitMode()) {
      val vp = resolveOverlayViewport(root)
      outInsets.contentTopInsets = vp.heightPx
      outInsets.visibleTopInsets = vp.heightPx
      outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_REGION
      outInsets.touchableRegion.setEmpty()
      val slot = rotatableSlot
      if (slot != null && slot.visibility == View.VISIBLE && slot.width > 0 && slot.height > 0) {
        outInsets.touchableRegion.op(slot.left, slot.top, slot.right, slot.bottom, Region.Op.UNION)
      } else if (!lastLandscapeSplitTouchableRect.isEmpty) {
        outInsets.touchableRegion.op(lastLandscapeSplitTouchableRect, Region.Op.UNION)
      }
      if (card.visibility == View.VISIBLE && card.width > 0 && card.height > 0) {
        val cl = (card.left + card.translationX.roundToInt()).coerceAtLeast(0)
        val ct = (card.top + card.translationY.roundToInt()).coerceAtLeast(0)
        val cr = (cl + card.width).coerceAtLeast(cl)
        val cb = (ct + card.height).coerceAtLeast(ct)
        outInsets.touchableRegion.op(cl, ct, cr, cb, Region.Op.UNION)
        lastSplitDeskTouchableRect.set(cl, ct, cr, cb)
      } else {
        lastSplitDeskTouchableRect.setEmpty()
      }
    } else {
      val dock =
        rotatableSlot?.takeIf { it.visibility == View.VISIBLE }
          ?: dockedContainer?.takeIf { it.visibility == View.VISIBLE }
          ?: card
      val topOfDock =
        if (dock.isAttachedToWindow && dock.height > 0) {
          val loc = IntArray(2)
          dock.getLocationInWindow(loc)
          loc[1].coerceAtLeast(0)
        } else if (root.height > 0 && dock.height > 0) {
          (root.height - dock.height).coerceAtLeast(0)
        } else {
          0
        }
      outInsets.contentTopInsets = topOfDock
      outInsets.visibleTopInsets = topOfDock
      outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_VISIBLE
    }
  }

  override fun onFinishInput() {
    super.onFinishInput()
    consumedKeyCodes.clear()
    val isPhysicallyRotating =
      activeForcedRotationDeg != 0 || orientationTracker.pendingTargetDeg != null
    val preserve =
      rotationBufferPreserver.shouldPreserveOnFinishInput(
        nowMs = SystemClock.uptimeMillis(),
        currentOrientation = resources.configuration.orientation,
        isPhysicallyRotating = isPhysicallyRotating,
      )
    if (!preserve && engineReady && engineHandle != 0L && latestHasBuffer) {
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
    val hasHard = hasConnectedHardKeyboard()
    val nextSoftVisible = latestCfg.shouldShowSoftKeyboard(hasHard)
    if (
      latestCfg.configVersion != appliedConfigVersion ||
        hasHard != lastHasHardKeyboard ||
        nextSoftVisible != softKeyboardVisible
    ) {
      syncLayoutModeAndEngine(forceSyncEngine = false)
    } else {
      currentSettings = latestCfg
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
        isFunctionPressed = event.isFunctionPressed,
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
        hardwareSendShortcut = latestCfg.hardwareSendShortcut,
      )

    val action = KeyEventTranslator.translate(keyInput, state, prefs)
    if (action == TranslatedKeyAction.PassThrough) {
      return super.onKeyDown(keyCode, event)
    }

    consumedKeyCodes.add(keyCode)
    val snap =
      when (action) {
        is TranslatedKeyAction.ToggleMode -> {
          val s =
            runEngineSync(
              op = { RuhiNativeBridge.nativeToggleMode(it) },
              onLateResult = { RuhiPrefs.saveLastKeyboardMode(this, it.keyboardMode) },
            )
          if (s != null) {
            RuhiPrefs.saveLastKeyboardMode(this, s.keyboardMode)
          }
          s
        }
        is TranslatedKeyAction.ToggleFullwidth ->
          runEngineSync { RuhiNativeBridge.nativeToggleFullwidth(it) }
        is TranslatedKeyAction.SubmitEditorAction -> {
          if (latestHasBuffer) {
            val s =
              runEngineSync(
                op = { RuhiNativeBridge.nativeCommitAll(it) },
                onLateResult = { performSubmitEditorAction() },
              )
            if (s != null) {
              applySnapshotToUi(s)
              performSubmitEditorAction()
            }
          } else {
            performSubmitEditorAction()
          }
          null
        }
        is TranslatedKeyAction.CopyDesk -> {
          copyDeskSelectionOrFull()
          null
        }
        is TranslatedKeyAction.CutDesk ->
          runEngineSync { cutDeskSelectionOrFull(it) }
        is TranslatedKeyAction.PasteDesk -> {
          pasteClipboardIntoDesk()
          null
        }
        is TranslatedKeyAction.SendKeyStr -> {
          val prefixToSync =
            if (!latestHasBuffer) prepareSurroundingPrefixForSync(resetField = false) else null
          runEngineSync {
            if (prefixToSync != null) {
              RuhiNativeBridge.nativeSetSurroundingPrefix(it, prefixToSync)
            }
            RuhiNativeBridge.nativeProcessKeyStr(it, action.key)
          }
        }
        TranslatedKeyAction.PassThrough -> null
      }

    if (snap != null) {
      applySnapshotToUi(snap)
    }
    if (!isPasswordField && !isInputViewShown) {
      mainHandler.post {
        if (!isInputViewShown) {
          requestShowSelf(0)
        }
      }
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
    stopOrientationListener()
    orientationListener = null
    clipboardManager?.removePrimaryClipChangedListener(primaryClipListener)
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

  private fun syncLayoutModeAndEngine(forceSyncEngine: Boolean) {
    val latestCfg = RuhiPrefs.load(this)
    currentSettings = latestCfg
    val hasHard = hasConnectedHardKeyboard()
    val nextSoftVisible = latestCfg.shouldShowSoftKeyboard(hasHard)
    val targetCn = latestCfg.effectiveChineseMode(nextSoftVisible)
    val visibilityChanged =
      nextSoftVisible != softKeyboardVisible || hasHard != lastHasHardKeyboard
    val configChanged = latestCfg.configVersion != appliedConfigVersion

    softKeyboardVisible = nextSoftVisible
    lastHasHardKeyboard = hasHard

    if (engineReady && engineHandle != 0L && (forceSyncEngine || configChanged || visibilityChanged)) {
      appliedConfigVersion = latestCfg.configVersion
      val initOverride = if (latestKeyboardMode == "english") "english" else targetCn
      val autoHcOverride = nextSoftVisible && latestCfg.softKeyboardAutoHeadcodeCandidates
      engineExecutor.execute {
        val h = engineHandle
        if (h == 0L) return@execute
        val dataDir = RuhiAssetManager.getDataDir(applicationContext)
        val glmReport =
          org.ruhos.ruhi.ime.data.AndroidGlmManager.inspectStatus(
            dataDir,
            org.ruhos.ruhi.ime.data.AndroidGlmManager.loadManifest(applicationContext),
          )
        val cfgJson =
          latestCfg.toEngineConfigJson(
            initialModeOverride = initOverride,
            chineseModeOverride = targetCn,
            autoLiveHeadcodeOverride = autoHcOverride,
            neuralRerankerEnabledOverride = latestCfg.enableNeuralReranker && glmReport.isUsable,
            enableMixedEnglishOverride = targetCn == "auto",
            autoPreferStandardOverride =
              targetCn == "auto" &&
                nextSoftVisible &&
                latestCfg.softAutoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
          )
        var snap = EngineSnapshot.fromJson(RuhiNativeBridge.nativeApplyConfig(h, cfgJson))
        if (latestKeyboardMode != "english" && latestKeyboardMode != targetCn) {
          val switched =
            EngineSnapshot.fromJson(RuhiNativeBridge.nativeSetKeyboardMode(h, targetCn))
          if (switched != null) {
            snap = switched
            RuhiPrefs.saveLastKeyboardMode(applicationContext, switched.keyboardMode)
          }
        }
        if (snap != null) {
          updateMirrors(snap)
          mainHandler.post { applySnapshotToUi(snap) }
        }
      }
    }

    applyDisplayModeLayout(latestCfg)
    configureImeWindowForMode()
    syncOrientationListenerState()
    refreshDeskView()
    repositionFloatingDesk()
  }

  private fun captureCurrentPrimaryClip() {
    if (!currentSettings.clipboardHistoryEnabled) return
    val clip = clipboardManager?.primaryClip ?: return
    if (clip.itemCount <= 0) return
    val extras = clip.description?.extras
    val isSensitive = extras?.getBoolean("android.content.extra.IS_SENSITIVE", false) == true
    if (isSensitive) return
    val text = clip.getItemAt(0)?.coerceToText(this)?.toString() ?: return
    if (text.isBlank()) return
    val updated = clipboardStore.record(text)
    softKeyboardView?.setClipboardData(updated, currentSettings.clipboardHistoryEnabled)
  }

  private fun handleClipboardPaste(text: String) {
    if (text.isEmpty()) return
    if (isPasswordField || !engineReady || engineHandle == 0L) {
      currentInputConnection?.commitText(text, 1)
    } else {
      dispatchEngineOp { RuhiNativeBridge.nativeInsertDirectText(it, text) }
    }
  }

  private fun handleEmojiPick(emoji: String) {
    if (emoji.isEmpty()) return
    if (isPasswordField || !engineReady || engineHandle == 0L) {
      currentInputConnection?.commitText(emoji, 1)
    } else {
      val updated = emojiStore.record(emoji)
      softKeyboardView?.setRecentEmojis(updated)
      dispatchEngineOp { RuhiNativeBridge.nativeInsertDirectText(it, emoji) }
    }
  }

  private fun currentEffectiveSendStrategy(
    settings: RuhiImeSettings = currentSettings,
  ): HardwareSendStrategy =
    HardwareKeyboardAppPolicy.resolveSendStrategy(
      configuredStrategyId = settings.hardwareSendStrategy,
      packageName = currentTargetPackage,
      imeOptions = currentInputOptions,
      inputType = currentInputType,
      perAppSendStrategies = settings.perAppSendStrategies,
    )

  private fun togglePerAppDeskMode() {
    val curEffective = effectiveDeskDisplayMode(currentSettings)
    val nextMode = HardwareKeyboardAppPolicy.nextDeskToggleMode(curEffective)
    val updated = RuhiPrefs.savePerAppDeskMode(this, currentTargetPackage, nextMode)
    currentSettings = updated
    appliedConfigVersion = updated.configVersion
    manualDragInSession = false
    lastComputedDeskPos = null
    applyDisplayModeLayout(updated)
    configureImeWindowForMode()
    refreshDeskView()
    syncWindowInsetsAndRelayout()
  }

  private fun cyclePerAppSendStrategy() {
    val curStrategy = currentEffectiveSendStrategy(currentSettings)
    val nextStrategy = HardwareKeyboardAppPolicy.nextSendStrategy(curStrategy)
    val updated = RuhiPrefs.savePerAppSendStrategy(this, currentTargetPackage, nextStrategy.id)
    currentSettings = updated
    appliedConfigVersion = updated.configVersion
    refreshDeskView()
  }

  private fun sendModifiedEnterCombo(metaState: Int) {
    val ic = currentInputConnection ?: return
    val now = SystemClock.uptimeMillis()
    ic.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER, 0, metaState))
    ic.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER, 0, metaState))
  }

  private fun performSubmitEditorAction() {
    val ic = currentInputConnection ?: return
    val info = currentInputEditorInfo
    val strategy =
      HardwareKeyboardAppPolicy.resolveSendStrategy(
        configuredStrategyId = currentSettings.hardwareSendStrategy,
        packageName = info?.packageName.orEmpty().ifBlank { currentTargetPackage },
        imeOptions = info?.imeOptions ?: currentInputOptions,
        inputType = info?.inputType ?: currentInputType,
        perAppSendStrategies = currentSettings.perAppSendStrategies,
      )
    when (strategy) {
      HardwareSendStrategy.CTRL_ENTER -> {
        sendModifiedEnterCombo(KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON)
      }
      HardwareSendStrategy.ALT_ENTER -> {
        sendModifiedEnterCombo(KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON)
      }
      HardwareSendStrategy.FN_ENTER -> {
        sendModifiedEnterCombo(KeyEvent.META_FUNCTION_ON)
      }
      HardwareSendStrategy.RAW_ENTER -> {
        sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
      }
      HardwareSendStrategy.EDITOR_ACTION,
      HardwareSendStrategy.AUTO -> {
        val actionId = (info?.imeOptions ?: currentInputOptions) and EditorInfo.IME_MASK_ACTION
        if (
          actionId != EditorInfo.IME_ACTION_NONE &&
            actionId != EditorInfo.IME_ACTION_UNSPECIFIED &&
            ic.performEditorAction(actionId)
        ) {
          return
        }
        if (sendDefaultEditorAction(true)) {
          return
        }
        if (ic.performEditorAction(EditorInfo.IME_ACTION_SEND)) {
          return
        }
        sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
      }
    }
  }

  private fun selectedDeskSlice(snap: EngineSnapshot?): String {
    val composed = snap?.composed.orEmpty()
    if (composed.isEmpty()) return ""
    val sCp = snap?.selectionStart ?: -1
    val eCp = snap?.selectionEnd ?: -1
    if (sCp >= 0 && eCp > sCp) {
      val totalCp = composed.codePointCount(0, composed.length)
      val sChar = composed.offsetByCodePoints(0, sCp.coerceIn(0, totalCp))
      val eChar = composed.offsetByCodePoints(0, eCp.coerceIn(0, totalCp))
      if (eChar > sChar) {
        return composed.substring(sChar, eChar)
      }
    }
    return composed
  }

  private fun copyDeskSelectionOrFull() {
    val text = selectedDeskSlice(latestSnapshot)
    if (text.isNotEmpty()) {
      mainHandler.post {
        clipboardManager?.setPrimaryClip(ClipData.newPlainText("RuhI", text))
      }
    }
  }

  private fun cutDeskSelectionOrFull(handle: Long): String? {
    val snapBefore = latestSnapshot
    val text = selectedDeskSlice(snapBefore)
    if (text.isNotEmpty()) {
      mainHandler.post {
        clipboardManager?.setPrimaryClip(ClipData.newPlainText("RuhI", text))
      }
    }
    val hasSel =
      snapBefore != null && snapBefore.selectionStart >= 0 && snapBefore.selectionEnd > snapBefore.selectionStart
    return if (hasSel) {
      RuhiNativeBridge.nativeProcessKeyStr(handle, "BackSpace")
    } else {
      RuhiNativeBridge.nativeReset(handle)
    }
  }

  private fun pasteClipboardIntoDesk() {
    mainHandler.post {
      val clipText =
        clipboardManager
          ?.primaryClip
          ?.takeIf { it.itemCount > 0 }
          ?.getItemAt(0)
          ?.coerceToText(this@RuhiInputMethodService)
          ?.toString()
          .orEmpty()
      if (clipText.isNotEmpty()) {
        handleClipboardPaste(clipText)
      }
    }
  }

  private fun sendNavKey(keyCode: Int, withShift: Boolean, withCtrl: Boolean = false) {
    val ic = currentInputConnection ?: return
    if (!withShift) {
      appSelectionAnchor = -1
      val meta = if (withCtrl) KeyEvent.META_CTRL_ON else 0
      val now = SystemClock.uptimeMillis()
      ic.sendKeyEvent(
        KeyEvent(now, now, KeyEvent.ACTION_DOWN, keyCode, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0)
      )
      ic.sendKeyEvent(
        KeyEvent(now, now, KeyEvent.ACTION_UP, keyCode, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0)
      )
      return
    }

    val mappedAction =
      when (keyCode) {
        KeyEvent.KEYCODE_DPAD_LEFT -> SoftKeyActionKind.LEFT
        KeyEvent.KEYCODE_DPAD_RIGHT -> SoftKeyActionKind.RIGHT
        KeyEvent.KEYCODE_MOVE_HOME -> SoftKeyActionKind.HOME
        KeyEvent.KEYCODE_MOVE_END -> SoftKeyActionKind.END
        else -> null
      }
    if (mappedAction != null && !withCtrl) {
      val et = ic.getExtractedText(ExtractedTextRequest(), 0)
      val text = et?.text
      if (text != null && et.selectionStart >= 0) {
        val (newAnchor, newStart, newEnd) =
          EditSelectionMath.computeNextSelection(
            text = text,
            selStart = et.selectionStart,
            selEnd = et.selectionEnd,
            anchor = appSelectionAnchor,
            action = mappedAction,
          )
        appSelectionAnchor = newAnchor
        ic.setSelection(newStart, newEnd)
        return
      }
    }

    val now = SystemClock.uptimeMillis()
    val shiftMeta = KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON
    val combinedMeta = shiftMeta or (if (withCtrl) KeyEvent.META_CTRL_ON else 0)
    ic.sendKeyEvent(
      KeyEvent(
        now,
        now,
        KeyEvent.ACTION_DOWN,
        KeyEvent.KEYCODE_SHIFT_LEFT,
        0,
        shiftMeta,
        KeyCharacterMap.VIRTUAL_KEYBOARD,
        0,
      )
    )
    ic.sendKeyEvent(
      KeyEvent(
        now,
        now,
        KeyEvent.ACTION_DOWN,
        keyCode,
        0,
        combinedMeta,
        KeyCharacterMap.VIRTUAL_KEYBOARD,
        0,
      )
    )
    ic.sendKeyEvent(
      KeyEvent(
        now,
        now,
        KeyEvent.ACTION_UP,
        keyCode,
        0,
        combinedMeta,
        KeyCharacterMap.VIRTUAL_KEYBOARD,
        0,
      )
    )
    ic.sendKeyEvent(
      KeyEvent(
        now,
        now,
        KeyEvent.ACTION_UP,
        KeyEvent.KEYCODE_SHIFT_LEFT,
        0,
        0,
        KeyCharacterMap.VIRTUAL_KEYBOARD,
        0,
      )
    )
  }

  private fun handleSoftKeyAction(kind: SoftKeyActionKind, payload: String) {
    val withShift = payload == "select"
    if (isPasswordField) {
      when (kind) {
        SoftKeyActionKind.ENGINE_KEY,
        SoftKeyActionKind.DIRECT_TEXT -> {
          if (payload.isNotEmpty()) {
            currentInputConnection?.commitText(payload, 1)
          }
        }
        SoftKeyActionKind.TAB -> sendDownUpKeyEvents(KeyEvent.KEYCODE_TAB)
        SoftKeyActionKind.BACKSPACE -> sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
        SoftKeyActionKind.ENTER,
        SoftKeyActionKind.NEWLINE -> sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
        SoftKeyActionKind.LEFT -> sendNavKey(KeyEvent.KEYCODE_DPAD_LEFT, withShift)
        SoftKeyActionKind.RIGHT -> sendNavKey(KeyEvent.KEYCODE_DPAD_RIGHT, withShift)
        SoftKeyActionKind.UP -> sendNavKey(KeyEvent.KEYCODE_DPAD_UP, withShift)
        SoftKeyActionKind.DOWN -> sendNavKey(KeyEvent.KEYCODE_DPAD_DOWN, withShift)
        SoftKeyActionKind.HOME -> sendNavKey(KeyEvent.KEYCODE_MOVE_HOME, withShift)
        SoftKeyActionKind.END -> sendNavKey(KeyEvent.KEYCODE_MOVE_END, withShift)
        SoftKeyActionKind.SELECT_ALL ->
          currentInputConnection?.performContextMenuAction(android.R.id.selectAll)
        SoftKeyActionKind.COPY ->
          currentInputConnection?.performContextMenuAction(android.R.id.copy)
        SoftKeyActionKind.CUT ->
          currentInputConnection?.performContextMenuAction(android.R.id.cut)
        SoftKeyActionKind.PASTE ->
          currentInputConnection?.performContextMenuAction(android.R.id.paste)
        SoftKeyActionKind.TOGGLE_MODE,
        SoftKeyActionKind.SWITCH_TO_SYMBOLS,
        SoftKeyActionKind.SWITCH_TO_ALPHA,
        SoftKeyActionKind.SWITCH_TO_NUMPAD,
        SoftKeyActionKind.SWITCH_TO_EDIT,
        SoftKeyActionKind.SWITCH_TO_CLIPBOARD,
        SoftKeyActionKind.SWITCH_TO_EMOJI,
        SoftKeyActionKind.TOGGLE_SELECT,
        SoftKeyActionKind.SHIFT -> {}
      }
      return
    }

    if (!engineReady || engineHandle == 0L) {
      when (kind) {
        SoftKeyActionKind.BACKSPACE -> sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
        SoftKeyActionKind.TAB -> sendDownUpKeyEvents(KeyEvent.KEYCODE_TAB)
        SoftKeyActionKind.ENTER ->
          if (!sendDefaultEditorAction(true)) sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
        SoftKeyActionKind.NEWLINE -> currentInputConnection?.commitText("\n", 1)
        SoftKeyActionKind.DIRECT_TEXT -> {
          if (payload.isNotEmpty()) currentInputConnection?.commitText(payload, 1)
        }
        SoftKeyActionKind.LEFT -> sendNavKey(KeyEvent.KEYCODE_DPAD_LEFT, withShift)
        SoftKeyActionKind.RIGHT -> sendNavKey(KeyEvent.KEYCODE_DPAD_RIGHT, withShift)
        SoftKeyActionKind.UP -> sendNavKey(KeyEvent.KEYCODE_DPAD_UP, withShift)
        SoftKeyActionKind.DOWN -> sendNavKey(KeyEvent.KEYCODE_DPAD_DOWN, withShift)
        SoftKeyActionKind.HOME -> sendNavKey(KeyEvent.KEYCODE_MOVE_HOME, withShift)
        SoftKeyActionKind.END -> sendNavKey(KeyEvent.KEYCODE_MOVE_END, withShift)
        SoftKeyActionKind.SELECT_ALL ->
          currentInputConnection?.performContextMenuAction(android.R.id.selectAll)
        SoftKeyActionKind.COPY ->
          currentInputConnection?.performContextMenuAction(android.R.id.copy)
        SoftKeyActionKind.CUT ->
          currentInputConnection?.performContextMenuAction(android.R.id.cut)
        SoftKeyActionKind.PASTE ->
          currentInputConnection?.performContextMenuAction(android.R.id.paste)
        else -> {}
      }
      return
    }

    when (kind) {
      SoftKeyActionKind.TOGGLE_MODE -> dispatchEngineOp { RuhiNativeBridge.nativeToggleMode(it) }
      SoftKeyActionKind.DIRECT_TEXT -> {
        if (payload.isNotEmpty()) {
          val prefixToSync =
            if (!latestHasBuffer) prepareSurroundingPrefixForSync(resetField = false) else null
          dispatchEngineOp {
            if (prefixToSync != null) {
              RuhiNativeBridge.nativeSetSurroundingPrefix(it, prefixToSync)
            }
            RuhiNativeBridge.nativeInsertDirectText(it, payload)
          }
        }
      }
      SoftKeyActionKind.ENGINE_KEY -> {
        if (payload == " ") {
          dispatchEngineWithBufferFallback(
            whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Space") },
            requireBufferOrFullwidth = true,
            whenEmpty = { currentInputConnection?.commitText(" ", 1) },
          )
        } else if (payload.isNotEmpty()) {
          val prefixToSync =
            if (!latestHasBuffer) prepareSurroundingPrefixForSync(resetField = false) else null
          dispatchEngineOp {
            if (prefixToSync != null) {
              RuhiNativeBridge.nativeSetSurroundingPrefix(it, prefixToSync)
            }
            RuhiNativeBridge.nativeProcessKeyStr(it, payload)
          }
        }
      }
      SoftKeyActionKind.BACKSPACE ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "BackSpace") },
          whenEmpty = { sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL) },
        )
      SoftKeyActionKind.ENTER ->
        dispatchEngineWithBufferFallback(
          whenBuffered = {
            enterCommitGuard.onEnterCommittedBuffer(SystemClock.uptimeMillis())
            RuhiNativeBridge.nativeProcessKeyStr(it, "Enter")
          },
          whenEmpty = {
            val level =
              ErrorCorrectionLevel.fromPref(currentSettings.softKeyboardErrorCorrectionMode)
            if (!enterCommitGuard.shouldSuppressEmptyEnter(SystemClock.uptimeMillis(), level)) {
              if (!sendDefaultEditorAction(true)) {
                sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
              }
            }
          },
        )
      SoftKeyActionKind.NEWLINE ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Shift+Enter") },
          whenEmpty = { currentInputConnection?.commitText("\n", 1) },
        )
      SoftKeyActionKind.LEFT ->
        dispatchEngineWithBufferFallback(
          whenBuffered = {
            RuhiNativeBridge.nativeProcessKeyStr(it, if (withShift) "Shift+Left" else "Left")
          },
          whenEmpty = { sendNavKey(KeyEvent.KEYCODE_DPAD_LEFT, withShift) },
        )
      SoftKeyActionKind.RIGHT ->
        dispatchEngineWithBufferFallback(
          whenBuffered = {
            RuhiNativeBridge.nativeProcessKeyStr(it, if (withShift) "Shift+Right" else "Right")
          },
          whenEmpty = { sendNavKey(KeyEvent.KEYCODE_DPAD_RIGHT, withShift) },
        )
      SoftKeyActionKind.UP ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Up") },
          whenEmpty = { sendNavKey(KeyEvent.KEYCODE_DPAD_UP, withShift) },
        )
      SoftKeyActionKind.DOWN ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Down") },
          whenEmpty = { sendNavKey(KeyEvent.KEYCODE_DPAD_DOWN, withShift) },
        )
      SoftKeyActionKind.HOME ->
        dispatchEngineWithBufferFallback(
          whenBuffered = {
            RuhiNativeBridge.nativeProcessKeyStr(it, if (withShift) "Shift+Home" else "Home")
          },
          whenEmpty = {
            val atLineStart =
              currentInputConnection?.getTextBeforeCursor(1, 0).let {
                it.isNullOrEmpty() || it == "\n"
              }
            sendNavKey(KeyEvent.KEYCODE_MOVE_HOME, withShift, withCtrl = atLineStart)
          },
        )
      SoftKeyActionKind.END ->
        dispatchEngineWithBufferFallback(
          whenBuffered = {
            RuhiNativeBridge.nativeProcessKeyStr(it, if (withShift) "Shift+End" else "End")
          },
          whenEmpty = {
            val atLineEnd =
              currentInputConnection?.getTextAfterCursor(1, 0).let {
                it.isNullOrEmpty() || it == "\n"
              }
            sendNavKey(KeyEvent.KEYCODE_MOVE_END, withShift, withCtrl = atLineEnd)
          },
        )
      SoftKeyActionKind.SELECT_ALL -> {
        engineExecutor.execute {
          val h = engineHandle
          if (!workerHasBuffer || h == 0L) {
            mainHandler.post {
              currentInputConnection?.performContextMenuAction(android.R.id.selectAll)
            }
          } else {
            val snap = EngineSnapshot.fromJson(RuhiNativeBridge.nativeProcessKeyStr(h, "Ctrl+A"))
            if (snap != null) {
              updateMirrors(snap)
              mainHandler.post { applySnapshotToUi(snap) }
            }
          }
        }
      }
      SoftKeyActionKind.COPY -> {
        engineExecutor.execute {
          val h = engineHandle
          if (!workerHasBuffer || h == 0L) {
            mainHandler.post { currentInputConnection?.performContextMenuAction(android.R.id.copy) }
          } else {
            copyDeskSelectionOrFull()
          }
        }
      }
      SoftKeyActionKind.CUT -> {
        engineExecutor.execute {
          val h = engineHandle
          if (!workerHasBuffer || h == 0L) {
            mainHandler.post { currentInputConnection?.performContextMenuAction(android.R.id.cut) }
          } else {
            val snap = EngineSnapshot.fromJson(cutDeskSelectionOrFull(h))
            if (snap != null) {
              updateMirrors(snap)
              mainHandler.post { applySnapshotToUi(snap) }
            }
          }
        }
      }
      SoftKeyActionKind.PASTE -> {
        engineExecutor.execute {
          val h = engineHandle
          if (!workerHasBuffer || h == 0L) {
            mainHandler.post {
              currentInputConnection?.performContextMenuAction(android.R.id.paste)
            }
          } else {
            pasteClipboardIntoDesk()
          }
        }
      }
      SoftKeyActionKind.TAB ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Tab") },
          whenEmpty = { sendDownUpKeyEvents(KeyEvent.KEYCODE_TAB) },
        )
      SoftKeyActionKind.TOGGLE_SELECT -> {
        appSelectionAnchor =
          if (payload == "on" && !latestHasBuffer) {
            currentInputConnection?.getExtractedText(ExtractedTextRequest(), 0)?.selectionStart ?: -1
          } else {
            -1
          }
      }
      SoftKeyActionKind.SWITCH_TO_SYMBOLS,
      SoftKeyActionKind.SWITCH_TO_ALPHA,
      SoftKeyActionKind.SWITCH_TO_NUMPAD,
      SoftKeyActionKind.SWITCH_TO_EDIT,
      SoftKeyActionKind.SWITCH_TO_CLIPBOARD,
      SoftKeyActionKind.SWITCH_TO_EMOJI,
      SoftKeyActionKind.SHIFT -> {}
    }
  }

  private fun captureSurroundingPrefixForSync(resetField: Boolean): String? {
    if (isPasswordField) {
      if (resetField) {
        fieldSupportsSurroundingText = false
        return ""
      }
      return null
    }
    val raw =
      runCatching { currentInputConnection?.getTextBeforeCursor(96, 0)?.toString() }.getOrNull()
    if (resetField) {
      fieldSupportsSurroundingText = !raw.isNullOrEmpty()
      return raw ?: ""
    }
    if (raw == null) return null
    if (raw.isNotEmpty()) {
      fieldSupportsSurroundingText = true
      return raw
    }
    return if (fieldSupportsSurroundingText) "" else null
  }

  private fun prepareSurroundingPrefixForSync(resetField: Boolean): String? {
    val captured = captureSurroundingPrefixForSync(resetField) ?: return null
    if (captured == lastSyncedSurroundingPrefix) return null
    lastSyncedSurroundingPrefix = captured
    return captured
  }

  private fun syncSurroundingPrefixFromIc(resetField: Boolean) {
    val prefix = prepareSurroundingPrefixForSync(resetField) ?: return
    if (!engineReady || engineHandle == 0L) return
    engineExecutor.execute {
      val h = engineHandle
      if (h != 0L) {
        RuhiNativeBridge.nativeSetSurroundingPrefix(h, prefix)
      }
    }
  }

  private fun dispatchEngineWithBufferFallback(
    whenBuffered: (Long) -> String?,
    requireBufferOrFullwidth: Boolean = false,
    whenEmpty: () -> Unit,
  ) {
    if (!engineReady || engineHandle == 0L) return
    engineExecutor.execute {
      val h = engineHandle
      if (h == 0L) return@execute
      val shouldRouteToEngine =
        workerHasBuffer || (requireBufferOrFullwidth && workerFullwidthMode)
      if (!shouldRouteToEngine) {
        mainHandler.post(whenEmpty)
        return@execute
      }
      val snap = EngineSnapshot.fromJson(whenBuffered(h)) ?: return@execute
      updateMirrors(snap)
      mainHandler.post { applySnapshotToUi(snap) }
    }
  }

  private fun runEngineSync(
    onLateResult: ((EngineSnapshot) -> Unit)? = null,
    op: (Long) -> String?,
  ): EngineSnapshot? {
    val handoff = AtomicInteger(0) // 0=pending, 1=caller_timed_out, 2=worker_done
    val future =
      engineExecutor.submit<EngineSnapshot?> {
        val h = engineHandle
        if (h == 0L) {
          handoff.set(2)
          return@submit null
        }
        val json = op(h)
        val snap = EngineSnapshot.fromJson(json)
        if (snap != null) {
          updateMirrors(snap)
          if (handoff.getAndSet(2) == 1) {
            mainHandler.post {
              applySnapshotToUi(snap)
              onLateResult?.invoke(snap)
            }
          }
        } else {
          handoff.set(2)
        }
        snap
      }
    return try {
      future.get(80, TimeUnit.MILLISECONDS)
    } catch (_: Exception) {
      if (handoff.getAndSet(1) == 2) {
        try {
          future.get()
        } catch (_: Exception) {
          null
        }
      } else {
        null
      }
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
    workerHasBuffer = snap.hasBuffer
    workerFullwidthMode = snap.fullwidthMode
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
    val typingCtx =
      TouchErrorCorrector.extractTypingContext(
        snap,
        snap.keyboardMode,
        SoftPanelMode.ALPHA,
        currentSettings.softAutoKeyLayout,
      )
    softKeyboardView?.renderState(
      keyboardMode = snap.keyboardMode,
      activeChineseMode = currentSettings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && snap.hasBuffer,
      settings = currentSettings,
      typingContext = typingCtx,
    )
    if (isLandscapeSplitMode()) {
      repositionLandscapeSplitDesk()
    }
  }

  private fun refreshDeskView() {
    val snap = latestSnapshot
    val showHwQuickControls = !softKeyboardVisible && hasConnectedHardKeyboard()
    val sendLabel = currentEffectiveSendStrategy(currentSettings).shortLabel
    deskView?.setHardwareQuickControls(
      visible = showHwQuickControls,
      isFloating = isFloatingMode(),
      sendStrategyLabel = sendLabel,
    )
    deskView?.render(snap, engineReady, isPasswordField)
    val mode = snap?.keyboardMode ?: latestKeyboardMode
    val typingCtx =
      TouchErrorCorrector.extractTypingContext(
        snap,
        mode,
        SoftPanelMode.ALPHA,
        currentSettings.softAutoKeyLayout,
      )
    softKeyboardView?.renderState(
      keyboardMode = mode,
      activeChineseMode = currentSettings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && (snap?.hasBuffer == true),
      settings = currentSettings,
      typingContext = typingCtx,
    )
    if (isLandscapeSplitMode()) {
      repositionLandscapeSplitDesk()
    }
  }

  private fun isSystemPortrait(): Boolean =
    resources.configuration.orientation == Configuration.ORIENTATION_PORTRAIT

  private fun isTabletOrLargeScreen(): Boolean {
    val isSecondaryDisplay =
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
        (window?.window?.decorView?.display?.displayId ?: Display.DEFAULT_DISPLAY) !=
          Display.DEFAULT_DISPLAY
    return DeskDisplayModeResolver.isTabletOrLargeScreen(
      smallestScreenWidthDp = resources.configuration.smallestScreenWidthDp,
      isSecondaryDisplay = isSecondaryDisplay,
    )
  }

  private fun effectiveDeskDisplayMode(settings: RuhiImeSettings = currentSettings): String =
    settings.effectiveDeskDisplayMode(isTabletOrLargeScreen(), currentTargetPackage)

  private fun isFloatingMode(settings: RuhiImeSettings = currentSettings): Boolean =
    settings.isFloatingDeskFor(isTabletOrLargeScreen(), currentTargetPackage) && !softKeyboardVisible

  private fun shouldTrackForcedOrientation(settings: RuhiImeSettings = currentSettings): Boolean =
    !isFloatingMode(settings) &&
      softKeyboardVisible &&
      settings.softKeyboardForceRotateLandscape &&
      isSystemPortrait()

  private fun isForcedRotatedMode(settings: RuhiImeSettings = currentSettings): Boolean =
    shouldTrackForcedOrientation(settings) && activeForcedRotationDeg != 0

  private fun isLandscapeSplitMode(settings: RuhiImeSettings = currentSettings): Boolean =
    !isFloatingMode(settings) &&
      softKeyboardVisible &&
      !isSystemPortrait() &&
      settings.softKeyboardLandscapeSplitMode != RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_FULL

  private fun ensureImeContainerLayoutListener(container: View) {
    if (imeContainerListenerAttached) return
    imeContainerListenerAttached = true
    container.addOnLayoutChangeListener { _, l, t, r, b, ol, ot, or_, ob ->
      if ((r - l) != (or_ - ol) || (b - t) != (ob - ot)) {
        if (isFloatingMode() || isLandscapeSplitMode() || isForcedRotatedMode()) {
          applyDisplayModeLayout(currentSettings)
        }
      }
    }
  }

  private fun resolveOverlayViewport(root: FrameLayout): ResolvedOverlayViewport {
    val dm = resources.displayMetrics
    val realBounds =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        (getSystemService(WINDOW_SERVICE) as? WindowManager)?.currentWindowMetrics?.bounds
      } else {
        null
      }
    val realW = realBounds?.width() ?: dm.widthPixels
    val realH = realBounds?.height() ?: dm.heightPixels

    val imeContainer = (root.parent?.parent as? View) ?: window?.window?.decorView
    if (imeContainer != null) {
      ensureImeContainerLayoutListener(imeContainer)
    }
    val containerW = imeContainer?.width ?: 0
    val containerH = imeContainer?.height ?: 0
    val rootLoc = IntArray(2)
    if (root.isAttachedToWindow) {
      root.getLocationOnScreen(rootLoc)
    }

    val rootInsets = ViewCompat.getRootWindowInsets(root)
    val sysBars = rootInsets?.getInsets(WindowInsetsCompat.Type.systemBars())
    val cutout = rootInsets?.getInsets(WindowInsetsCompat.Type.displayCutout())
    val navBottom =
      SoftKeyboardMetricsCalculator.resolveBottomInsetPx(
        rootInsets?.getInsets(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0,
        rootInsets?.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.navigationBars())?.bottom
          ?: 0,
        cutout?.bottom ?: 0,
      )
    val rawTopInset = maxOf(sysBars?.top ?: 0, cutout?.top ?: 0)
    val rawLeftInset = maxOf(sysBars?.left ?: 0, cutout?.left ?: 0)
    val rawRightInset = maxOf(sysBars?.right ?: 0, cutout?.right ?: 0)

    return OverlayViewportResolver.resolve(
      dmW = dm.widthPixels,
      dmH = dm.heightPixels,
      realWindowW = realW,
      realWindowH = realH,
      containerW = containerW,
      containerH = containerH,
      rootTopOnScreen = rootLoc[1],
      rawTopInset = rawTopInset,
      rawBottomInset = navBottom,
      rawLeftInset = rawLeftInset,
      rawRightInset = rawRightInset,
    )
  }

  private fun computeLandscapeSplitLayout(
    root: FrameLayout,
    measuredDockH: Int,
  ): LandscapeSplitLayout {
    val dm = resources.displayMetrics
    val vp = resolveOverlayViewport(root)
    return LandscapeSplitGeometry.compute(
      side = currentSettings.softKeyboardLandscapeSplitMode,
      viewportW = vp.widthPx,
      viewportH = vp.heightPx,
      measuredDockH = measuredDockH,
      topInset = vp.topInsetPx,
      bottomInset = vp.bottomInsetPx,
      leftInset = vp.leftInsetPx,
      rightInset = vp.rightInsetPx,
      density = dm.density,
    )
  }

  private fun updateLandscapeSplitTouchableRect(measuredDockH: Int) {
    val root = overlayRoot ?: return
    if (!isLandscapeSplitMode()) return
    val split = computeLandscapeSplitLayout(root, measuredDockH)
    lastLandscapeSplitTouchableRect.set(split.leftPx, split.topPx, split.rightPx, split.bottomPx)
  }

  private fun ensureOrientationListener() {
    if (orientationListener != null) return
    orientationListener =
      object : OrientationEventListener(this, SensorManager.SENSOR_DELAY_UI) {
        override fun onOrientationChanged(orientation: Int) {
          handleSensorOrientationChanged(orientation)
        }
      }
  }

  private fun syncOrientationListenerState() {
    val shouldEnable = shouldTrackForcedOrientation()
    if (!shouldEnable) {
      stopOrientationListener()
      if (activeForcedRotationDeg != 0) {
        activeForcedRotationDeg = 0
        applyDisplayModeLayout(currentSettings)
      }
      return
    }
    ensureOrientationListener()
    val listener = orientationListener ?: return
    if (!orientationListenerEnabled && listener.canDetectOrientation()) {
      listener.enable()
      orientationListenerEnabled = true
    }
  }

  private fun stopOrientationListener() {
    mainHandler.removeCallbacks(orientationDebounceRunnable)
    if (orientationListenerEnabled) {
      orientationListener?.disable()
      orientationListenerEnabled = false
    }
  }

  private fun handleSensorOrientationChanged(sensorDegrees: Int) {
    val next =
      orientationTracker.onSensorAngle(
        sensorDegrees = sensorDegrees,
        nowMs = SystemClock.uptimeMillis(),
        isSystemPortrait = isSystemPortrait(),
        enabled = shouldTrackForcedOrientation(),
      )
    if (next != null) {
      mainHandler.removeCallbacks(orientationDebounceRunnable)
      if (next != activeForcedRotationDeg) {
        activeForcedRotationDeg = next
        applyDisplayModeLayout(currentSettings)
      }
    } else if (orientationTracker.pendingTargetDeg != null) {
      mainHandler.removeCallbacks(orientationDebounceRunnable)
      mainHandler.postDelayed(orientationDebounceRunnable, 230L)
    }
  }

  private fun pollOrientationDebounce() {
    val next =
      orientationTracker.pollDebounce(
        nowMs = SystemClock.uptimeMillis(),
        isSystemPortrait = isSystemPortrait(),
        enabled = shouldTrackForcedOrientation(),
      )
    if (next != null && next != activeForcedRotationDeg) {
      activeForcedRotationDeg = next
      applyDisplayModeLayout(currentSettings)
    }
  }

  private fun computeForcedRotationLayout(
    root: FrameLayout,
    measuredDockH: Int,
  ): ForcedRotationLayout {
    val dm = resources.displayMetrics
    val viewportW = dm.widthPixels.coerceAtLeast(1)
    val viewportH = dm.heightPixels.coerceAtLeast(1)
    val rootInsets = ViewCompat.getRootWindowInsets(root)
    val visibleNavBottom = rootInsets?.getInsets(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0
    val stableNavBottom =
      rootInsets?.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0
    val cutout = rootInsets?.getInsets(WindowInsetsCompat.Type.displayCutout())
    val sysBars = rootInsets?.getInsets(WindowInsetsCompat.Type.systemBars())
    val navBottom =
      SoftKeyboardMetricsCalculator.resolveBottomInsetPx(
        visibleNavBottom,
        stableNavBottom,
        cutout?.bottom ?: 0,
      )
    val leftInset = maxOf(sysBars?.left ?: 0, cutout?.left ?: 0)
    val rightInset = maxOf(sysBars?.right ?: 0, cutout?.right ?: 0)
    return ForcedRotationGeometry.compute(
      rotationDeg = activeForcedRotationDeg,
      viewportW = viewportW,
      viewportH = viewportH,
      measuredDockH = measuredDockH,
      navBottomInset = navBottom,
      leftInset = leftInset,
      rightInset = rightInset,
      density = dm.density,
    )
  }

  private fun updateForcedRotationDockPlacement(measuredDockH: Int) {
    val root = overlayRoot ?: return
    val dock = dockedContainer ?: return
    if (!isForcedRotatedMode()) return
    val geom = computeForcedRotationLayout(root, measuredDockH)
    dock.pivotX = geom.pivotX
    dock.pivotY = geom.pivotY
    dock.rotation = geom.rotationDeg
    dock.translationX = geom.translationX
    dock.translationY = geom.translationY
  }

  private fun configureImeWindowForMode() {
    val win = window?.window ?: return
    win.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
    win.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
    win.setDimAmount(0f)
    win.findViewById<View>(android.R.id.inputArea)?.setBackgroundColor(Color.TRANSPARENT)
  }

  private fun applyDisplayModeLayout(settings: RuhiImeSettings) {
    val root = overlayRoot ?: return
    val slot = rotatableSlot ?: return
    val card = deskView ?: return
    val dock = dockedContainer ?: return
    val softKb = softKeyboardView ?: return
    val floating = isFloatingMode(settings)
    val forcedRotated = isForcedRotatedMode(settings)
    val landscapeSplit = isLandscapeSplitMode(settings)
    val vp = resolveOverlayViewport(root)
    val screenH = vp.heightPx

    if (floating) {
      slot.clearForcedDockMeasure()
      slot.setBackgroundColor(Color.TRANSPARENT)
      slot.elevation = 0f
      slot.visibility = View.GONE
      lastLandscapeSplitTouchableRect.setEmpty()
      lastSplitDeskTouchableRect.setEmpty()
      dock.rotation = 0f
      dock.translationX = 0f
      dock.translationY = 0f
      dock.visibility = View.GONE
      softKb.visibility = View.GONE
      softKb.setLandscapeSplitViewport(false)
      softKb.setForcedLandscapeViewport(false)
      if (card.parent !== root) {
        (card.parent as? ViewGroup)?.removeView(card)
        root.addView(card)
      }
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
      card.applyAppearance(
        settings,
        floatingCard = true,
        compactDockedWithSoftKb = false,
        forcedLandscape = false,
      )
    } else if (landscapeSplit) {
      root.minimumHeight = screenH
      root.layoutParams =
        (root.layoutParams ?: ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, screenH))
          .apply {
            width = ViewGroup.LayoutParams.MATCH_PARENT
            height = screenH
          }
      slot.visibility = View.VISIBLE
      slot.background =
        GradientDrawable().apply {
          shape = GradientDrawable.RECTANGLE
          cornerRadius = dp(12).toFloat()
          setColor(softKb.translucentBoardBgColor(settings.deskOpacityPercent))
          setStroke(dp(1), softKb.translucentBoardBorderColor())
        }
      slot.elevation = dp(6).toFloat()
      dock.visibility = View.VISIBLE
      softKb.visibility = View.VISIBLE

      if (card.parent !== root) {
        (card.parent as? ViewGroup)?.removeView(card)
        root.addView(card)
      }
      card.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.WRAP_CONTENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.TOP or Gravity.START,
        )

      val split = computeLandscapeSplitLayout(root, dock.height)
      val slotLp =
        FrameLayout.LayoutParams(
          split.panelWidthPx,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.BOTTOM or Gravity.START,
        ).apply {
          leftMargin = split.leftPx
          bottomMargin = (screenH - split.bottomPx).coerceAtLeast(0)
          rightMargin = (vp.widthPx - split.rightPx).coerceAtLeast(0)
        }
      slot.layoutParams = slotLp
      slot.setForcedDockMeasure(dock, split.panelWidthPx, split.maxPanelHeightPx)

      dock.rotation = 0f
      dock.translationX = 0f
      dock.translationY = 0f
      dock.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.BOTTOM,
        )

      softKb.setLandscapeSplitViewport(
        active = true,
        widthDp = split.effectiveWidthDp,
        heightDp = split.effectiveHeightDp,
        opacityPercent = settings.deskOpacityPercent,
      )
      lastLandscapeSplitTouchableRect.set(split.leftPx, split.topPx, split.rightPx, split.bottomPx)

      card.applyAppearance(
        settings,
        floatingCard = true,
        compactDockedWithSoftKb = false,
        forcedLandscape = false,
        splitSideFloating = true,
        splitAreaWidthPx = split.deskAreaWidthPx,
      )
      requestCursorTracking()
      repositionLandscapeSplitDesk()
    } else if (forcedRotated) {
      lastLandscapeSplitTouchableRect.setEmpty()
      lastSplitDeskTouchableRect.setEmpty()
      softKb.setLandscapeSplitViewport(false)
      slot.elevation = 0f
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
      slot.visibility = View.VISIBLE
      slot.setBackgroundColor(softKb.boardBackgroundColor())
      dock.visibility = View.VISIBLE
      softKb.visibility = View.VISIBLE
      if (card.parent !== dock) {
        (card.parent as? ViewGroup)?.removeView(card)
        dock.addView(
          card,
          0,
          LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
          ),
        )
      } else {
        card.layoutParams =
          LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
          )
      }
      card.translationX = 0f
      card.translationY = 0f

      val geom = computeForcedRotationLayout(root, dock.height)
      slot.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          geom.slotHeightPx,
          Gravity.BOTTOM,
        )
      slot.setForcedDockMeasure(dock, geom.dockWidthPx, geom.maxDockHeightPx)
      dock.layoutParams =
        FrameLayout.LayoutParams(
          geom.dockWidthPx,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.TOP or Gravity.START,
        )
      dock.pivotX = geom.pivotX
      dock.pivotY = geom.pivotY
      dock.rotation = geom.rotationDeg
      dock.translationX = geom.translationX
      dock.translationY = geom.translationY

      card.applyAppearance(
        settings,
        floatingCard = false,
        compactDockedWithSoftKb = true,
        forcedLandscape = true,
        forcedWidthPx = geom.dockWidthPx,
      )
      softKb.setForcedLandscapeViewport(true, geom.effectiveWidthDp, geom.effectiveHeightDp)
    } else {
      lastLandscapeSplitTouchableRect.setEmpty()
      lastSplitDeskTouchableRect.setEmpty()
      softKb.setLandscapeSplitViewport(false)
      slot.elevation = 0f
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
      slot.clearForcedDockMeasure()
      slot.setBackgroundColor(Color.TRANSPARENT)
      slot.visibility = View.VISIBLE
      slot.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.BOTTOM,
        )
      dock.rotation = 0f
      dock.translationX = 0f
      dock.translationY = 0f
      dock.layoutParams =
        FrameLayout.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
          Gravity.BOTTOM,
        )
      dock.visibility = View.VISIBLE
      softKb.visibility = if (softKeyboardVisible) View.VISIBLE else View.GONE
      softKb.setForcedLandscapeViewport(false)
      if (card.parent !== dock) {
        (card.parent as? ViewGroup)?.removeView(card)
        dock.addView(
          card,
          0,
          LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
          ),
        )
      } else {
        card.layoutParams =
          LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
          )
      }
      card.translationX = 0f
      card.translationY = 0f
      card.applyAppearance(
        settings,
        floatingCard = false,
        compactDockedWithSoftKb = softKeyboardVisible,
        forcedLandscape = false,
      )
    }

    val snap = latestSnapshot
    val mode = snap?.keyboardMode ?: latestKeyboardMode
    val typingCtx =
      TouchErrorCorrector.extractTypingContext(
        snap,
        mode,
        SoftPanelMode.ALPHA,
        currentSettings.softAutoKeyLayout,
      )
    softKb.renderState(
      keyboardMode = mode,
      activeChineseMode = settings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && latestHasBuffer,
      settings = settings,
      typingContext = typingCtx,
    )
    requestComputeInsets()
  }

  private fun syncSplitTouchableRegionIfNeeded() {
    val card = deskView ?: return
    val slot = rotatableSlot
    if (!isLandscapeSplitMode()) return
    val curDeskEmpty = card.visibility != View.VISIBLE || card.width <= 0 || card.height <= 0
    val curL = if (curDeskEmpty) 0 else (card.left + card.translationX.roundToInt()).coerceAtLeast(0)
    val curT = if (curDeskEmpty) 0 else (card.top + card.translationY.roundToInt()).coerceAtLeast(0)
    val curR = if (curDeskEmpty) 0 else (curL + card.width).coerceAtLeast(curL)
    val curB = if (curDeskEmpty) 0 else (curT + card.height).coerceAtLeast(curT)
    val deskChanged =
      lastSplitDeskTouchableRect.left != curL ||
        lastSplitDeskTouchableRect.top != curT ||
        lastSplitDeskTouchableRect.right != curR ||
        lastSplitDeskTouchableRect.bottom != curB
    var slotChanged = false
    if (slot != null && slot.width > 0 && slot.height > 0) {
      slotChanged =
        lastLandscapeSplitTouchableRect.left != slot.left ||
          lastLandscapeSplitTouchableRect.top != slot.top ||
          lastLandscapeSplitTouchableRect.right != slot.right ||
          lastLandscapeSplitTouchableRect.bottom != slot.bottom
    }
    if (deskChanged || slotChanged) {
      requestComputeInsets()
    }
  }

  private fun repositionLandscapeSplitDesk() {
    val root = overlayRoot ?: return
    val card = deskView ?: return
    if (!isLandscapeSplitMode()) return
    val dockH = dockedContainer?.height ?: 0
    val split = computeLandscapeSplitLayout(root, dockH)

    if (manualDragInSession) {
      val vp = resolveOverlayViewport(root)
      val maxX = (vp.widthPx - card.width - dp(6)).coerceAtLeast(dp(6)).toFloat()
      val maxY =
        (vp.heightPx - vp.bottomInsetPx - card.height - dp(6))
          .coerceAtLeast(vp.topInsetPx + dp(6))
          .toFloat()
      card.translationX = card.translationX.coerceIn(dp(6).toFloat(), maxX)
      card.translationY = card.translationY.coerceIn((vp.topInsetPx + dp(6)).toFloat(), maxY)
      syncSplitTouchableRegionIfNeeded()
      return
    }

    val targetW =
      if (card.isCompactIdle()) {
        card.measuredWidth.takeIf { it in 1..split.deskAreaWidthPx }
          ?: minOf(dp(170), split.deskAreaWidthPx)
      } else {
        split.deskAreaWidthPx
      }
    val desiredH = card.measureNaturalHeightPx(targetW)
    val placement =
      LandscapeSplitDeskPositioner.compute(
        areaLeft = split.deskAreaLeftPx,
        areaTop = split.deskAreaTopPx,
        areaRight = split.deskAreaRightPx,
        areaBottom = split.deskAreaBottomPx,
        cardWidthPx = targetW,
        desiredCardHeightPx = desiredH,
        cursor = latestCursorAnchor,
        cursorGapPx = dp(6),
        minUsableHeightPx = dp(58),
      )
    card.applySplitVerticalLimit(placement.maxCardHeight, placement.needsScroll)
    card.translationX = placement.x.toFloat()
    card.translationY = placement.y.toFloat()
    syncSplitTouchableRegionIfNeeded()
  }

  private fun requestCursorTracking() {
    if (
      effectiveDeskDisplayMode(currentSettings) == RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW ||
        isLandscapeSplitMode()
    ) {
      currentInputConnection?.requestCursorUpdates(
        InputConnection.CURSOR_UPDATE_IMMEDIATE or InputConnection.CURSOR_UPDATE_MONITOR
      )
    }
  }

  private fun buildDeskLayoutSpec(root: FrameLayout): DeskLayoutSpec {
    val vp = resolveOverlayViewport(root)
    return DeskLayoutSpec(
      viewportW = vp.widthPx.coerceAtLeast(1),
      viewportH = vp.heightPx.coerceAtLeast(1),
      topInset = vp.topInsetPx,
      bottomInset = vp.bottomInsetPx,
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
      if (manualDragInSession) RuhiImeSettings.DESK_MODE_FLOATING
      else effectiveDeskDisplayMode(currentSettings)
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
    val floatingMode = isFloatingMode()
    val splitMode = isLandscapeSplitMode()
    if (!floatingMode && !splitMode) return false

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
        val maxX =
          (spec.viewportW - card.width - spec.sideMarginPx)
            .coerceAtLeast(spec.sideMarginPx)
            .toFloat()
        val minY = (spec.topInset + spec.sideMarginPx).toFloat()
        val maxY =
          (spec.viewportH - spec.bottomInset - card.height - spec.sideMarginPx)
            .coerceAtLeast(spec.topInset + spec.sideMarginPx)
            .toFloat()

        val nextX = (dragStartTransX + (event.rawX - dragStartRawX)).coerceIn(minX, maxX)
        val nextY = (dragStartTransY + (event.rawY - dragStartRawY)).coerceIn(minY, maxY)
        card.translationX = nextX
        card.translationY = nextY
        if (floatingMode) {
          syncTouchableRegionIfNeeded(card)
        } else {
          syncSplitTouchableRegionIfNeeded()
        }
        return true
      }
      MotionEvent.ACTION_UP,
      MotionEvent.ACTION_CANCEL -> {
        if (floatingMode) {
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
        } else {
          syncSplitTouchableRegionIfNeeded()
        }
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

  private fun syncWindowInsetsAndRelayout() {
    overlayRoot?.let { ViewCompat.requestApplyInsets(it) }
    softKeyboardView?.syncWindowInsetsNow()
    deskView?.syncWindowInsetsNow()
    requestComputeInsets()
    mainHandler.post {
      val root = overlayRoot ?: return@post
      if (!root.isAttachedToWindow) return@post
      ViewCompat.requestApplyInsets(root)
      softKeyboardView?.syncWindowInsetsNow()
      deskView?.syncWindowInsetsNow()
      requestComputeInsets()
    }
  }

  private fun requestComputeInsets() {
    val root = overlayRoot
    val decor = window?.window?.decorView
    if (root?.isInLayout == true || decor?.isInLayout == true) {
      if (!pendingComputeInsetsPost) {
        pendingComputeInsetsPost = true
        mainHandler.post {
          pendingComputeInsetsPost = false
          overlayRoot?.requestLayout()
          window?.window?.decorView?.requestLayout()
        }
      }
      return
    }
    root?.requestLayout()
    decor?.requestLayout()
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
