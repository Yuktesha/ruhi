package org.ruhos.ruhi.ime.service

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HardwareKeyboardAppPolicyTest {
  @Test
  fun phoneAutoModeSwitchesFloatingForDocsAndDockedForChat() {
    val docsMode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = false,
        packageName = "com.google.android.apps.docs.editors.docs",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("cursor_follow", docsMode)

    val wordMode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = false,
        packageName = "com.microsoft.office.word",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("cursor_follow", wordMode)

    val notionMode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = false,
        packageName = "notion.id",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("cursor_follow", notionMode)

    val lineMode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = false,
        packageName = "jp.naver.line.android",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("dock_bottom", lineMode)

    val chromeMode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = false,
        packageName = "com.android.chrome",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("dock_bottom", chromeMode)
  }

  @Test
  fun phoneWithAppAwareDisabledKeepsDocsDocked() {
    val mode =
      HardwareKeyboardAppPolicy.resolveDeskDisplayMode(
        configuredMode = "auto",
        appAwareAutoSwitch = false,
        isTabletOrLargeScreen = false,
        packageName = "com.google.android.apps.docs.editors.docs",
        perAppDeskModes = emptyMap(),
      )
    assertEquals("dock_bottom", mode)
  }

  @Test
  fun tabletAutoAndPerAppOverridesWorkAsExpected() {
    assertTrue(
      HardwareKeyboardAppPolicy.isFloatingEffective(
        configuredMode = "auto",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = true,
        packageName = "jp.naver.line.android",
        perAppDeskModes = emptyMap(),
      )
    )

    // Per-app override beats both auto and global configured mode
    assertFalse(
      HardwareKeyboardAppPolicy.isFloatingEffective(
        configuredMode = "cursor_follow",
        appAwareAutoSwitch = true,
        isTabletOrLargeScreen = true,
        packageName = "jp.naver.line.android",
        perAppDeskModes = mapOf("jp.naver.line.android" to "dock_bottom"),
      )
    )
    assertTrue(
      HardwareKeyboardAppPolicy.isFloatingEffective(
        configuredMode = "dock_bottom",
        appAwareAutoSwitch = false,
        isTabletOrLargeScreen = false,
        packageName = "jp.naver.line.android",
        perAppDeskModes = mapOf("jp.naver.line.android" to "cursor_follow"),
      )
    )
  }

  @Test
  fun resolveSendStrategyAdaptsByAppAndHonorsOverrides() {
    // Discord / Slack / ChatGPT default to Ctrl+Enter
    assertEquals(
      HardwareSendStrategy.CTRL_ENTER,
      HardwareKeyboardAppPolicy.resolveSendStrategy(
        configuredStrategyId = "auto",
        packageName = "com.discord",
        imeOptions = EditorInfo.IME_ACTION_NONE,
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,
        perAppSendStrategies = emptyMap(),
      ),
    )

    // LINE / search bars default to EDITOR_ACTION
    assertEquals(
      HardwareSendStrategy.EDITOR_ACTION,
      HardwareKeyboardAppPolicy.resolveSendStrategy(
        configuredStrategyId = "auto",
        packageName = "jp.naver.line.android",
        imeOptions = EditorInfo.IME_ACTION_SEND,
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,
        perAppSendStrategies = emptyMap(),
      ),
    )

    // Google Docs multiline uses RAW_ENTER unless search bar
    assertEquals(
      HardwareSendStrategy.RAW_ENTER,
      HardwareKeyboardAppPolicy.resolveSendStrategy(
        configuredStrategyId = "auto",
        packageName = "com.google.android.apps.docs.editors.docs",
        imeOptions = EditorInfo.IME_ACTION_NONE,
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,
        perAppSendStrategies = emptyMap(),
      ),
    )

    // Per-app override beats global strategy
    assertEquals(
      HardwareSendStrategy.FN_ENTER,
      HardwareKeyboardAppPolicy.resolveSendStrategy(
        configuredStrategyId = "editor_action",
        packageName = "jp.naver.line.android",
        imeOptions = EditorInfo.IME_ACTION_SEND,
        inputType = InputType.TYPE_CLASS_TEXT,
        perAppSendStrategies = mapOf("jp.naver.line.android" to "fn_enter"),
      ),
    )
  }

  @Test
  fun nextSendStrategyCyclesCleanlyBackToAuto() {
    var cur = HardwareSendStrategy.AUTO
    val visited = mutableListOf<HardwareSendStrategy>()
    repeat(6) {
      cur = HardwareKeyboardAppPolicy.nextSendStrategy(cur)
      visited.add(cur)
    }
    assertEquals(
      listOf(
        HardwareSendStrategy.EDITOR_ACTION,
        HardwareSendStrategy.CTRL_ENTER,
        HardwareSendStrategy.FN_ENTER,
        HardwareSendStrategy.ALT_ENTER,
        HardwareSendStrategy.RAW_ENTER,
        HardwareSendStrategy.AUTO,
      ),
      visited,
    )
  }
}
