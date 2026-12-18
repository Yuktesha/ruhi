package org.ruhos.ruhi.ime.service

import android.text.InputType
import android.view.inputmethod.EditorInfo

enum class AppInputCategory {
  DOCUMENT_EDITOR,
  CHAT_SOCIAL,
  BROWSER_SEARCH,
  GENERAL,
}

enum class HardwareSendStrategy(
  val id: String,
  val shortLabel: String,
  val displayLabel: String,
) {
  AUTO(
    id = "auto",
    shortLabel = "送:自動",
    displayLabel = "自動依 APP 判斷〔預設〕",
  ),
  EDITOR_ACTION(
    id = "editor_action",
    shortLabel = "送:動作",
    displayLabel = "標準輸入動作鍵 (IME Action)",
  ),
  CTRL_ENTER(
    id = "ctrl_enter",
    shortLabel = "送:Ctrl↵",
    displayLabel = "送出 Ctrl+Enter 鍵碼",
  ),
  ALT_ENTER(
    id = "alt_enter",
    shortLabel = "送:Alt↵",
    displayLabel = "送出 Alt+Enter 鍵碼",
  ),
  FN_ENTER(
    id = "fn_enter",
    shortLabel = "送:Fn↵",
    displayLabel = "送出 Fn+Enter 鍵碼",
  ),
  RAW_ENTER(
    id = "raw_enter",
    shortLabel = "送:↵",
    displayLabel = "直接送出 Enter 鍵",
  );

  companion object {
    fun fromId(raw: String?): HardwareSendStrategy =
      values().firstOrNull { it.id == raw } ?: AUTO
  }
}

object HardwareKeyboardAppPolicy {
  private val DOCUMENT_EDITOR_PACKAGES =
    setOf(
      "com.google.android.apps.docs.editors.docs",
      "com.google.android.apps.docs",
      "com.microsoft.office.word",
      "com.microsoft.office.officehubrow",
      "com.microsoft.office.onenote",
      "notion.id",
      "md.obsidian",
      "com.google.android.keep",
      "com.samsung.android.app.notes",
      "com.evernote",
      "com.automattic.simplenote",
      "net.cozic.joplin",
      "cn.wps.moffice_eng",
      "net.gsantner.markor",
      "com.foxdebug.acode",
    )

  private val CHAT_SOCIAL_PACKAGES =
    setOf(
      "jp.naver.line.android",
      "org.telegram.messenger",
      "org.telegram.messenger.web",
      "com.whatsapp",
      "com.facebook.orca",
      "com.instagram.barcelona",
      "com.instagram.android",
      "com.discord",
      "com.Slack",
      "com.microsoft.teams",
      "com.google.android.apps.messaging",
      "com.tencent.mm",
      "org.thoughtcrime.securesms",
      "com.twitter.android",
      "com.x.android",
    )

  private val CTRL_ENTER_SEND_PACKAGES =
    setOf(
      "com.discord",
      "com.Slack",
      "com.microsoft.teams",
      "notion.id",
      "com.openai.chatgpt",
      "com.anthropic.claude",
      "com.google.android.apps.bard",
      "com.perplexity.app.android",
    )

  private val BROWSER_PACKAGES =
    setOf(
      "com.android.chrome",
      "org.mozilla.firefox",
      "com.microsoft.emmx",
      "com.brave.browser",
      "com.sec.android.app.sbrowser",
      "com.opera.browser",
    )

  fun classifyApp(packageName: String): AppInputCategory {
    val pkg = packageName.trim()
    if (pkg.isEmpty()) return AppInputCategory.GENERAL
    return when {
      pkg in DOCUMENT_EDITOR_PACKAGES -> AppInputCategory.DOCUMENT_EDITOR
      pkg in CHAT_SOCIAL_PACKAGES -> AppInputCategory.CHAT_SOCIAL
      pkg in BROWSER_PACKAGES -> AppInputCategory.BROWSER_SEARCH
      else -> AppInputCategory.GENERAL
    }
  }

  fun resolveDeskDisplayMode(
    configuredMode: String,
    appAwareAutoSwitch: Boolean,
    isTabletOrLargeScreen: Boolean,
    packageName: String,
    perAppDeskModes: Map<String, String>,
  ): String {
    val pkg = packageName.trim()
    if (pkg.isNotEmpty()) {
      when (perAppDeskModes[pkg]) {
        "dock_bottom",
        "cursor_follow",
        "floating" -> return perAppDeskModes[pkg]!!
      }
    }
    if (configuredMode == "dock_bottom" || configuredMode == "cursor_follow" || configuredMode == "floating") {
      return configuredMode
    }
    if (isTabletOrLargeScreen) {
      return "cursor_follow"
    }
    if (appAwareAutoSwitch && classifyApp(pkg) == AppInputCategory.DOCUMENT_EDITOR) {
      return "cursor_follow"
    }
    return "dock_bottom"
  }

  fun isFloatingEffective(
    configuredMode: String,
    appAwareAutoSwitch: Boolean,
    isTabletOrLargeScreen: Boolean,
    packageName: String,
    perAppDeskModes: Map<String, String>,
  ): Boolean {
    val resolved =
      resolveDeskDisplayMode(
        configuredMode = configuredMode,
        appAwareAutoSwitch = appAwareAutoSwitch,
        isTabletOrLargeScreen = isTabletOrLargeScreen,
        packageName = packageName,
        perAppDeskModes = perAppDeskModes,
      )
    return resolved == "cursor_follow" || resolved == "floating"
  }

  fun nextDeskToggleMode(currentEffectiveMode: String): String =
    if (currentEffectiveMode == "cursor_follow" || currentEffectiveMode == "floating") {
      "dock_bottom"
    } else {
      "cursor_follow"
    }

  fun resolveSendStrategy(
    configuredStrategyId: String,
    packageName: String,
    imeOptions: Int,
    inputType: Int,
    perAppSendStrategies: Map<String, String>,
  ): HardwareSendStrategy {
    val pkg = packageName.trim()
    if (pkg.isNotEmpty()) {
      val override = HardwareSendStrategy.fromId(perAppSendStrategies[pkg])
      if (override != HardwareSendStrategy.AUTO) {
        return override
      }
    }
    val global = HardwareSendStrategy.fromId(configuredStrategyId)
    if (global != HardwareSendStrategy.AUTO) {
      return global
    }

    if (pkg in CTRL_ENTER_SEND_PACKAGES) {
      return HardwareSendStrategy.CTRL_ENTER
    }

    val actionId = imeOptions and EditorInfo.IME_MASK_ACTION
    if (classifyApp(pkg) == AppInputCategory.DOCUMENT_EDITOR) {
      return if (
        actionId == EditorInfo.IME_ACTION_SEARCH || actionId == EditorInfo.IME_ACTION_GO
      ) {
        HardwareSendStrategy.EDITOR_ACTION
      } else {
        HardwareSendStrategy.RAW_ENTER
      }
    }

    if (
      actionId == EditorInfo.IME_ACTION_SEND ||
        actionId == EditorInfo.IME_ACTION_SEARCH ||
        actionId == EditorInfo.IME_ACTION_GO ||
        actionId == EditorInfo.IME_ACTION_DONE
    ) {
      return HardwareSendStrategy.EDITOR_ACTION
    }

    val isMultiLine = (inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE) != 0
    return if (!isMultiLine) {
      HardwareSendStrategy.EDITOR_ACTION
    } else {
      HardwareSendStrategy.EDITOR_ACTION
    }
  }

  fun nextSendStrategy(current: HardwareSendStrategy): HardwareSendStrategy =
    when (current) {
      HardwareSendStrategy.AUTO -> HardwareSendStrategy.EDITOR_ACTION
      HardwareSendStrategy.EDITOR_ACTION -> HardwareSendStrategy.CTRL_ENTER
      HardwareSendStrategy.CTRL_ENTER -> HardwareSendStrategy.FN_ENTER
      HardwareSendStrategy.FN_ENTER -> HardwareSendStrategy.ALT_ENTER
      HardwareSendStrategy.ALT_ENTER -> HardwareSendStrategy.RAW_ENTER
      HardwareSendStrategy.RAW_ENTER -> HardwareSendStrategy.AUTO
    }

  fun shortAppLabel(packageName: String): String {
    val pkg = packageName.trim()
    if (pkg.isEmpty()) return "未知 APP"
    return when (pkg) {
      "com.google.android.apps.docs.editors.docs" -> "Google 文件"
      "com.google.android.apps.docs" -> "Google 雲端硬碟"
      "com.microsoft.office.word" -> "Word"
      "com.microsoft.office.onenote" -> "OneNote"
      "notion.id" -> "Notion"
      "md.obsidian" -> "Obsidian"
      "com.google.android.keep" -> "Google Keep"
      "jp.naver.line.android" -> "LINE"
      "com.instagram.barcelona" -> "Threads"
      "com.discord" -> "Discord"
      "com.Slack" -> "Slack"
      "org.telegram.messenger" -> "Telegram"
      "com.whatsapp" -> "WhatsApp"
      "com.openai.chatgpt" -> "ChatGPT"
      "com.anthropic.claude" -> "Claude"
      "com.android.chrome" -> "Chrome"
      else -> pkg.substringAfterLast('.')
    }
  }
}
