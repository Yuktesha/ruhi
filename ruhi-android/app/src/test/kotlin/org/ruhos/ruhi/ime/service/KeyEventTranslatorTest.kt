package org.ruhos.ruhi.ime.service

import android.text.InputType
import android.view.KeyCharacterMap
import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyEventTranslatorTest {
  private val defaultPrefs = TranslatorPrefs(
    capsLockToggleMode = true,
    shiftSpaceAction = "passthrough",
    altSpaceToggleMode = true,
  )

  private fun idleHsuState() = TranslatorState(
    isReady = true,
    isPasswordOrRestricted = false,
    hasBuffer = false,
    keyboardMode = "hsu",
    fullwidthMode = false,
  )

  private fun activeHsuState() = idleHsuState().copy(hasBuffer = true)

  private fun idleEnglishState() = idleHsuState().copy(keyboardMode = "english")

  private fun activeEnglishState() = idleEnglishState().copy(hasBuffer = true)

  @Test
  fun passwordAndRestrictedFieldsAlwaysPassThrough() {
    assertTrue(
      KeyEventTranslator.isPasswordOrRestrictedInputType(
        InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
      )
    )
    assertTrue(
      KeyEventTranslator.isPasswordOrRestrictedInputType(
        InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
      )
    )
    assertTrue(KeyEventTranslator.isPasswordOrRestrictedInputType(InputType.TYPE_CLASS_NUMBER))
    assertFalse(KeyEventTranslator.isPasswordOrRestrictedInputType(InputType.TYPE_CLASS_TEXT))

    val action =
      KeyEventTranslator.translate(
        KeyInput(KeyEvent.KEYCODE_A, 'a'.code),
        idleHsuState().copy(isPasswordOrRestricted = true),
        defaultPrefs,
      )
    assertEquals(TranslatedKeyAction.PassThrough, action)
  }

  @Test
  fun shiftSpaceYieldsToSystemByDefaultAndSupportsConfigurableActions() {
    val shiftSpace = KeyInput(KeyEvent.KEYCODE_SPACE, ' '.code, isShiftPressed = true)
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(shiftSpace, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.ToggleMode,
      KeyEventTranslator.translate(
        shiftSpace,
        idleHsuState(),
        defaultPrefs.copy(shiftSpaceAction = "toggle_mode"),
      ),
    )
    assertEquals(
      TranslatedKeyAction.ToggleFullwidth,
      KeyEventTranslator.translate(
        shiftSpace,
        idleHsuState(),
        defaultPrefs.copy(shiftSpaceAction = "toggle_fullwidth"),
      ),
    )
  }

  @Test
  fun capsLockAndAltSpaceToggleMode() {
    assertEquals(
      TranslatedKeyAction.ToggleMode,
      KeyEventTranslator.translate(
        KeyInput(KeyEvent.KEYCODE_CAPS_LOCK, 0),
        idleHsuState(),
        defaultPrefs,
      ),
    )
    assertEquals(
      TranslatedKeyAction.ToggleMode,
      KeyEventTranslator.translate(
        KeyInput(KeyEvent.KEYCODE_SPACE, ' '.code, isAltPressed = true),
        idleEnglishState(),
        defaultPrefs,
      ),
    )
  }

  @Test
  fun ctrlShortcutsPassThroughWhenBufferEmpty() {
    val ctrlV = KeyInput(KeyEvent.KEYCODE_V, 'v'.code, isCtrlPressed = true)
    val ctrlC = KeyInput(KeyEvent.KEYCODE_C, 'c'.code, isCtrlPressed = true)
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(ctrlV, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(ctrlC, idleEnglishState(), defaultPrefs),
    )
  }

  @Test
  fun navigationAndEscapePassThroughWhenIdleAndInterceptedWhenComposing() {
    val esc = KeyInput(KeyEvent.KEYCODE_ESCAPE, 0)
    val enter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code)
    val shiftLeft = KeyInput(KeyEvent.KEYCODE_DPAD_LEFT, 0, isShiftPressed = true)

    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(esc, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(enter, idleHsuState(), defaultPrefs),
    )

    assertEquals(
      TranslatedKeyAction.SendKeyStr("Escape"),
      KeyEventTranslator.translate(esc, activeHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SendKeyStr("Enter"),
      KeyEventTranslator.translate(enter, activeHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SendKeyStr("Shift+Left"),
      KeyEventTranslator.translate(shiftLeft, activeHsuState(), defaultPrefs),
    )
  }

  @Test
  fun hsuIgnoresHardwareCapsLockAndPassesThroughIdleDigits() {
    val capsLedA = KeyInput(KeyEvent.KEYCODE_A, 'A'.code, isShiftPressed = false, isCapsLockOn = true)
    assertEquals(
      TranslatedKeyAction.SendKeyStr("a"),
      KeyEventTranslator.translate(capsLedA, idleHsuState(), defaultPrefs),
    )
    val idleDigit1 = KeyInput(KeyEvent.KEYCODE_1, '1'.code)
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(idleDigit1, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SendKeyStr("1"),
      KeyEventTranslator.translate(idleDigit1, activeHsuState(), defaultPrefs),
    )
  }

  @Test
  fun englishModePreservesUppercasePassesIdleSlashAndDeadKeys() {
    val shiftA = KeyInput(KeyEvent.KEYCODE_A, 'A'.code, isShiftPressed = true)
    assertEquals(
      TranslatedKeyAction.SendKeyStr("A"),
      KeyEventTranslator.translate(shiftA, idleEnglishState(), defaultPrefs),
    )
    val idleSlash = KeyInput(KeyEvent.KEYCODE_SLASH, '/'.code)
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(idleSlash, idleEnglishState(), defaultPrefs),
    )
    val deadAccent = KeyInput(KeyEvent.KEYCODE_E, KeyCharacterMap.COMBINING_ACCENT or '`'.code)
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(deadAccent, activeEnglishState(), defaultPrefs),
    )
  }

  @Test
  fun configurableSendShortcutsTriggerSubmitEditorActionInBothStates() {
    val ctrlEnter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code, isCtrlPressed = true)
    val altEnter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code, isAltPressed = true)
    val shiftEnter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code, isShiftPressed = true)
    val plainEnter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code)

    // Default: ctrl_enter
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(ctrlEnter, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(ctrlEnter, activeHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(plainEnter, idleHsuState(), defaultPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SendKeyStr("Enter"),
      KeyEventTranslator.translate(plainEnter, activeHsuState(), defaultPrefs),
    )

    // Alt+Enter
    val altPrefs = defaultPrefs.copy(hardwareSendShortcut = "alt_enter")
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(altEnter, idleHsuState(), altPrefs),
    )
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(ctrlEnter, idleHsuState(), altPrefs),
    )

    // Shift+Enter
    val shiftPrefs = defaultPrefs.copy(hardwareSendShortcut = "shift_enter")
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(shiftEnter, activeHsuState(), shiftPrefs),
    )

    // Fn+Enter and Ctrl/Fn dual trigger
    val fnEnter = KeyInput(KeyEvent.KEYCODE_ENTER, '\n'.code, isFunctionPressed = true)
    val fnOnlyPrefs = defaultPrefs.copy(hardwareSendShortcut = "fn_enter")
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(fnEnter, idleHsuState(), fnOnlyPrefs),
    )
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(ctrlEnter, idleHsuState(), fnOnlyPrefs),
    )

    val dualPrefs = defaultPrefs.copy(hardwareSendShortcut = "ctrl_or_fn_enter")
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(fnEnter, activeHsuState(), dualPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SubmitEditorAction,
      KeyEventTranslator.translate(ctrlEnter, idleHsuState(), dualPrefs),
    )

    // Off: idle passes through, composing falls back to engine Ctrl+Enter
    val offPrefs = defaultPrefs.copy(hardwareSendShortcut = "off")
    assertEquals(
      TranslatedKeyAction.PassThrough,
      KeyEventTranslator.translate(ctrlEnter, idleHsuState(), offPrefs),
    )
    assertEquals(
      TranslatedKeyAction.SendKeyStr("Ctrl+Enter"),
      KeyEventTranslator.translate(ctrlEnter, activeHsuState(), offPrefs),
    )
  }

  @Test
  fun miniEditorShortcutsWorkWhenComposingAndPassThroughWhenIdle() {
    val cases =
      listOf(
        KeyInput(KeyEvent.KEYCODE_A, 'a'.code, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+A"),
        KeyInput(KeyEvent.KEYCODE_Z, 'z'.code, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Z"),
        KeyInput(KeyEvent.KEYCODE_Y, 'y'.code, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Y"),
        KeyInput(KeyEvent.KEYCODE_Z, 'z'.code, isCtrlPressed = true, isShiftPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Shift+Z"),
        KeyInput(KeyEvent.KEYCODE_C, 'c'.code, isCtrlPressed = true) to TranslatedKeyAction.CopyDesk,
        KeyInput(KeyEvent.KEYCODE_X, 'x'.code, isCtrlPressed = true) to TranslatedKeyAction.CutDesk,
        KeyInput(KeyEvent.KEYCODE_V, 'v'.code, isCtrlPressed = true) to TranslatedKeyAction.PasteDesk,
        KeyInput(KeyEvent.KEYCODE_DPAD_LEFT, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Left"),
        KeyInput(KeyEvent.KEYCODE_DPAD_RIGHT, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Right"),
        KeyInput(KeyEvent.KEYCODE_DPAD_LEFT, 0, isCtrlPressed = true, isShiftPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Shift+Left"),
        KeyInput(KeyEvent.KEYCODE_MOVE_HOME, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Home"),
        KeyInput(KeyEvent.KEYCODE_MOVE_END, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("End"),
        KeyInput(KeyEvent.KEYCODE_DEL, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+BackSpace"),
        KeyInput(KeyEvent.KEYCODE_FORWARD_DEL, 0, isCtrlPressed = true) to TranslatedKeyAction.SendKeyStr("Ctrl+Delete"),
        KeyInput(KeyEvent.KEYCODE_DPAD_DOWN, 0, isShiftPressed = true) to TranslatedKeyAction.SendKeyStr("Shift+Down"),
        KeyInput(KeyEvent.KEYCODE_INSERT, 0) to TranslatedKeyAction.SendKeyStr("Insert"),
      )

    for ((input, expected) in cases) {
      assertEquals("Failed when active for $input", expected, KeyEventTranslator.translate(input, activeHsuState(), defaultPrefs))
      assertEquals("Failed pass-through when idle for $input", TranslatedKeyAction.PassThrough, KeyEventTranslator.translate(input, idleHsuState(), defaultPrefs))
    }
  }
}
