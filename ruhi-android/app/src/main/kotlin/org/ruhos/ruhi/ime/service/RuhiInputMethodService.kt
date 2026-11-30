package org.ruhos.ruhi.ime.service

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.inputmethodservice.InputMethodService
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.CursorAnchorInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.util.Collections
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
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
import org.ruhos.ruhi.ime.ui.DeskLayoutSpec
import org.ruhos.ruhi.ime.ui.DeskPositionCalculator
import org.ruhos.ruhi.ime.ui.InputDeskView
import org.ruhos.ruhi.ime.ui.SoftKeyActionKind
import org.ruhos.ruhi.ime.ui.SoftKeyboardView
import org.ruhos.ruhi.ime.ui.SoftPanelMode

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

  private var workerHasBuffer: Boolean = false
  private var workerFullwidthMode: Boolean = false

  private val consumedKeyCodes: MutableSet<Int> = Collections.synchronizedSet(HashSet())

  private var overlayRoot: FrameLayout? = null
  private var dockedContainer: LinearLayout? = null
  private var softKeyboardView: SoftKeyboardView? = null
  private var deskView: InputDeskView? = null
  private var softKeyboardVisible: Boolean = false
  private var lastHasHardKeyboard: Boolean = false
  private var autoOpenedNumpad: Boolean = false
  private var pendingComputeInsetsPost: Boolean = false

  private lateinit var clipboardStore: ClipboardHistoryStore
  private lateinit var emojiStore: EmojiHistoryStore
  private var clipboardManager: ClipboardManager? = null
  private val primaryClipListener =
    ClipboardManager.OnPrimaryClipChangedListener { captureCurrentPrimaryClip() }

  private var latestCursorAnchor: CursorAnchor? = null
  private var lastComputedDeskPos: ComputedDeskPos? = null
  private var manualDragInSession: Boolean = false
  private val lastTouchableRect = Rect()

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

    clipboardStore = ClipboardHistoryStore(applicationContext)
    emojiStore = EmojiHistoryStore(applicationContext)
    clipboardManager = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager
    clipboardManager?.addPrimaryClipChangedListener(primaryClipListener)

    engineExecutor.execute {
      try {
        val dataDir = RuhiAssetManager.ensureExtracted(applicationContext)
        val handle =
          RuhiNativeBridge.nativeCreate(
            dataDir.absolutePath,
            settings.toEngineConfigJson(
              initialModeOverride = initMode,
              chineseModeOverride = targetCn,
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
      }

    val dock =
      LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(Color.TRANSPARENT)
        addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
          if (!isFloatingMode() && (bottom - top) != (oldBottom - oldTop)) {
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
      )

    card.onCursorTap = { cpPos -> dispatchEngineOp { RuhiNativeBridge.nativeSetCursorPos(it, cpPos) } }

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

    dock.addView(
      softKb,
      LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
      ),
    )
    root.addView(
      dock,
      FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
        Gravity.BOTTOM,
      ),
    )

    overlayRoot = root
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

  override fun onEvaluateFullscreenMode(): Boolean {
    // 永不進入全螢幕編輯模式，維持 90° Flex Mode 與一般視窗正常輸入體驗
    return false
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    syncLayoutModeAndEngine(forceSyncEngine = true)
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

    if (engineReady && engineHandle != 0L && latestHasBuffer && !restarting) {
      runEngineSync { RuhiNativeBridge.nativeReset(it) }
    }
    requestCursorTracking()
    mainHandler.post { syncLayoutModeAndEngine(forceSyncEngine = false) }
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    syncLayoutModeAndEngine(forceSyncEngine = false)
    val inputClass = (info?.inputType ?: 0) and InputType.TYPE_MASK_CLASS
    val wantsNumpad =
      inputClass == InputType.TYPE_CLASS_NUMBER ||
        inputClass == InputType.TYPE_CLASS_PHONE ||
        inputClass == InputType.TYPE_CLASS_DATETIME
    if (wantsNumpad) {
      autoOpenedNumpad = true
      softKeyboardView?.setPanelMode(SoftPanelMode.NUMPAD)
    } else if (autoOpenedNumpad || !restarting) {
      autoOpenedNumpad = false
      softKeyboardView?.setPanelMode(SoftPanelMode.ALPHA)
    }
    requestCursorTracking()
    syncWindowInsetsAndRelayout()
  }

  override fun onWindowShown() {
    super.onWindowShown()
    syncWindowInsetsAndRelayout()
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
      val dock = dockedContainer?.takeIf { it.visibility == View.VISIBLE } ?: card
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
      val cfgJson =
        latestCfg.toEngineConfigJson(
          initialModeOverride = initOverride,
          chineseModeOverride = targetCn,
        )
      engineExecutor.execute {
        val h = engineHandle
        if (h == 0L) return@execute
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

  private fun sendNavKey(keyCode: Int, withShift: Boolean, withCtrl: Boolean = false) {
    val ic = currentInputConnection ?: return
    var meta = 0
    if (withShift) meta = meta or KeyEvent.META_SHIFT_ON
    if (withCtrl) meta = meta or KeyEvent.META_CTRL_ON
    val now = SystemClock.uptimeMillis()
    ic.sendKeyEvent(
      KeyEvent(now, now, KeyEvent.ACTION_DOWN, keyCode, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0)
    )
    ic.sendKeyEvent(
      KeyEvent(now, now, KeyEvent.ACTION_UP, keyCode, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0)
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
          dispatchEngineOp { RuhiNativeBridge.nativeInsertDirectText(it, payload) }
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
          dispatchEngineOp { RuhiNativeBridge.nativeProcessKeyStr(it, payload) }
        }
      }
      SoftKeyActionKind.BACKSPACE ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "BackSpace") },
          whenEmpty = { sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL) },
        )
      SoftKeyActionKind.ENTER ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Enter") },
          whenEmpty = {
            if (!sendDefaultEditorAction(true)) {
              sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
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
          if (!workerHasBuffer) {
            mainHandler.post {
              currentInputConnection?.performContextMenuAction(android.R.id.selectAll)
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
            val text = latestSnapshot?.composed.orEmpty()
            if (text.isNotEmpty()) {
              mainHandler.post {
                clipboardManager?.setPrimaryClip(ClipData.newPlainText("RuhI", text))
              }
            }
          }
        }
      }
      SoftKeyActionKind.CUT -> {
        engineExecutor.execute {
          val h = engineHandle
          if (!workerHasBuffer || h == 0L) {
            mainHandler.post { currentInputConnection?.performContextMenuAction(android.R.id.cut) }
          } else {
            val text = latestSnapshot?.composed.orEmpty()
            if (text.isNotEmpty()) {
              mainHandler.post {
                clipboardManager?.setPrimaryClip(ClipData.newPlainText("RuhI", text))
              }
            }
            val snap = EngineSnapshot.fromJson(RuhiNativeBridge.nativeReset(h))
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
        }
      }
      SoftKeyActionKind.TAB ->
        dispatchEngineWithBufferFallback(
          whenBuffered = { RuhiNativeBridge.nativeProcessKeyStr(it, "Tab") },
          whenEmpty = { sendDownUpKeyEvents(KeyEvent.KEYCODE_TAB) },
        )
      SoftKeyActionKind.SWITCH_TO_SYMBOLS,
      SoftKeyActionKind.SWITCH_TO_ALPHA,
      SoftKeyActionKind.SWITCH_TO_NUMPAD,
      SoftKeyActionKind.SWITCH_TO_EDIT,
      SoftKeyActionKind.SWITCH_TO_CLIPBOARD,
      SoftKeyActionKind.SWITCH_TO_EMOJI,
      SoftKeyActionKind.TOGGLE_SELECT,
      SoftKeyActionKind.SHIFT -> {}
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
    softKeyboardView?.renderState(
      keyboardMode = snap.keyboardMode,
      activeChineseMode = currentSettings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && snap.hasBuffer,
      settings = currentSettings,
    )
  }

  private fun refreshDeskView() {
    val snap = latestSnapshot
    deskView?.render(snap, engineReady, isPasswordField)
    softKeyboardView?.renderState(
      keyboardMode = snap?.keyboardMode ?: latestKeyboardMode,
      activeChineseMode = currentSettings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && (snap?.hasBuffer == true),
      settings = currentSettings,
    )
  }

  private fun isFloatingMode(settings: RuhiImeSettings = currentSettings): Boolean =
    settings.isFloatingDesk && !softKeyboardVisible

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
    val dock = dockedContainer ?: return
    val softKb = softKeyboardView ?: return
    val floating = isFloatingMode(settings)
    val screenH = resources.displayMetrics.heightPixels

    if (floating) {
      dock.visibility = View.GONE
      softKb.visibility = View.GONE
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
      dock.visibility = View.VISIBLE
      softKb.visibility = if (softKeyboardVisible) View.VISIBLE else View.GONE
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
    }

    card.applyAppearance(
      settings,
      floatingCard = floating,
      compactDockedWithSoftKb = softKeyboardVisible,
    )
    softKb.renderState(
      keyboardMode = latestSnapshot?.keyboardMode ?: latestKeyboardMode,
      activeChineseMode = settings.effectiveChineseMode(softKeyboardVisible),
      hasBuffer = engineReady && latestHasBuffer,
      settings = settings,
    )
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
