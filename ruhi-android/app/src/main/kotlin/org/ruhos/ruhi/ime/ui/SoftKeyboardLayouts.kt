package org.ruhos.ruhi.ime.ui

enum class SoftKeyActionKind {
  ENGINE_KEY,
  DIRECT_TEXT,
  TOGGLE_MODE,
  SWITCH_TO_SYMBOLS,
  SWITCH_TO_ALPHA,
  SHIFT,
  BACKSPACE,
  ENTER,
  TAB,
  UP,
  DOWN,
  LEFT,
  RIGHT,
  NEWLINE,
}

enum class SoftShiftState {
  OFF,
  ONCE,
  LOCKED,
}

data class SoftKeySpec(
  val label: String,
  val subLabel: String = "",
  val payload: String = "",
  val action: SoftKeyActionKind = SoftKeyActionKind.ENGINE_KEY,
  val weight: Float = 1f,
  val isAccent: Boolean = false,
  val isFunction: Boolean = false,
)

data class SoftKeyboardGrid(
  val utilityRow: List<SoftKeySpec>,
  val mainRows: List<List<SoftKeySpec>>,
  val isFourAlphaRows: Boolean,
)

object SoftKeyboardLayouts {
  private fun utilityRow(): List<SoftKeySpec> =
    listOf(
      SoftKeySpec(label = "◀", action = SoftKeyActionKind.LEFT, isFunction = true),
      SoftKeySpec(label = "▶", action = SoftKeyActionKind.RIGHT, isFunction = true),
      SoftKeySpec(label = "↓選字", action = SoftKeyActionKind.DOWN, isFunction = true),
      SoftKeySpec(label = "Tab聯想", action = SoftKeyActionKind.TAB, isFunction = true),
      SoftKeySpec(label = "換行", payload = "", action = SoftKeyActionKind.NEWLINE, isFunction = true),
    )

  private fun chineseBadgeLabel(activeChineseMode: String): String =
    when (activeChineseMode) {
      "standard" -> "注"
      "et26" -> "倚"
      else -> "許"
    }

  private fun chineseBottomActionRow(): List<SoftKeySpec> =
    listOf(
      SoftKeySpec(
        label = "123",
        action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
        weight = 1.3f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "歐",
        action = SoftKeyActionKind.TOGGLE_MODE,
        weight = 1.2f,
        isFunction = true,
      ),
      SoftKeySpec(
        label = "，",
        payload = "，",
        action = SoftKeyActionKind.DIRECT_TEXT,
        weight = 1.0f,
      ),
      SoftKeySpec(
        label = "空白 / 一聲",
        payload = " ",
        action = SoftKeyActionKind.ENGINE_KEY,
        weight = 3.2f,
      ),
      SoftKeySpec(
        label = "。",
        payload = "。",
        action = SoftKeyActionKind.DIRECT_TEXT,
        weight = 1.0f,
      ),
      SoftKeySpec(
        label = "↵",
        action = SoftKeyActionKind.ENTER,
        weight = 1.6f,
        isAccent = true,
        isFunction = true,
      ),
    )

  private fun daikienKey(symbol: String, key: String, isAccent: Boolean = false): SoftKeySpec =
    SoftKeySpec(
      label = symbol,
      subLabel = key,
      payload = key,
      action = SoftKeyActionKind.ENGINE_KEY,
      isAccent = isAccent,
    )

  private fun buildStandardGrid(): SoftKeyboardGrid {
    val row1 =
      listOf(
        daikienKey("ㄅ", "1"),
        daikienKey("ㄉ", "2"),
        daikienKey("ˇ", "3", isAccent = true),
        daikienKey("ˋ", "4", isAccent = true),
        daikienKey("ㄓ", "5"),
        daikienKey("ˊ", "6", isAccent = true),
        daikienKey("˙", "7", isAccent = true),
        daikienKey("ㄚ", "8"),
        daikienKey("ㄞ", "9"),
        daikienKey("ㄢ", "0"),
        daikienKey("ㄦ", "-"),
      )
    val row2 =
      listOf(
        daikienKey("ㄆ", "q"),
        daikienKey("ㄊ", "w"),
        daikienKey("ㄍ", "e"),
        daikienKey("ㄐ", "r"),
        daikienKey("ㄔ", "t"),
        daikienKey("ㄗ", "y"),
        daikienKey("ㄧ", "u"),
        daikienKey("ㄛ", "i"),
        daikienKey("ㄟ", "o"),
        daikienKey("ㄣ", "p"),
      )
    val row3 =
      listOf(
        daikienKey("ㄇ", "a"),
        daikienKey("ㄋ", "s"),
        daikienKey("ㄎ", "d"),
        daikienKey("ㄑ", "f"),
        daikienKey("ㄕ", "g"),
        daikienKey("ㄘ", "h"),
        daikienKey("ㄨ", "j"),
        daikienKey("ㄜ", "k"),
        daikienKey("ㄠ", "l"),
        daikienKey("ㄤ", ";"),
      )
    val row4 =
      listOf(
        daikienKey("ㄈ", "z"),
        daikienKey("ㄌ", "x"),
        daikienKey("ㄏ", "c"),
        daikienKey("ㄒ", "v"),
        daikienKey("ㄖ", "b"),
        daikienKey("ㄙ", "n"),
        daikienKey("ㄩ", "m"),
        daikienKey("ㄝ", ","),
        daikienKey("ㄡ", "."),
        daikienKey("ㄥ", "/"),
      )
    val row5 =
      listOf(
        SoftKeySpec(
          label = "123",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.3f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "歐",
          action = SoftKeyActionKind.TOGGLE_MODE,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "，",
          payload = "，",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 1.0f,
        ),
        SoftKeySpec(
          label = "空白 / 一聲",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 3.2f,
        ),
        SoftKeySpec(
          label = "。",
          payload = "。",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 1.0f,
        ),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.3f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.5f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(),
      mainRows = listOf(row1, row2, row3, row4, row5),
      isFourAlphaRows = true,
    )
  }

  private fun bopoHintKey(letter: String, hint: String): SoftKeySpec =
    SoftKeySpec(
      label = letter.uppercase(),
      subLabel = hint,
      payload = letter.lowercase(),
      action = SoftKeyActionKind.ENGINE_KEY,
    )

  private fun buildHsuGrid(): SoftKeyboardGrid {
    val row1 =
      listOf(
        bopoHintKey("q", ""),
        bopoHintKey("w", "ㄠ"),
        bopoHintKey("e", "ㄧㄝ"),
        bopoHintKey("r", "ㄖㄚ"),
        bopoHintKey("t", "ㄊ"),
        bopoHintKey("y", "ㄚ"),
        bopoHintKey("u", "ㄩ"),
        bopoHintKey("i", "ㄞ"),
        bopoHintKey("o", "ㄡ"),
        bopoHintKey("p", "ㄆ"),
      )
    val row2 =
      listOf(
        bopoHintKey("a", "ㄘㄟ"),
        bopoHintKey("s", "ㄙ˙"),
        bopoHintKey("d", "ㄉˊ"),
        bopoHintKey("f", "ㄈˇ"),
        bopoHintKey("g", "ㄍㄜ"),
        bopoHintKey("h", "ㄏㄛ"),
        bopoHintKey("j", "ㄓˋ"),
        bopoHintKey("k", "ㄎㄤ"),
        bopoHintKey("l", "ㄌㄥ"),
      )
    val row3 =
      listOf(
        bopoHintKey("z", "ㄗ"),
        bopoHintKey("x", "ㄨ"),
        bopoHintKey("c", "ㄕㄒ"),
        bopoHintKey("v", "ㄔㄑ"),
        bopoHintKey("b", "ㄅ"),
        bopoHintKey("n", "ㄋㄣ"),
        bopoHintKey("m", "ㄇㄢ"),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.5f,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(),
      mainRows = listOf(row1, row2, row3, chineseBottomActionRow()),
      isFourAlphaRows = false,
    )
  }

  private fun buildEt26Grid(): SoftKeyboardGrid {
    val row1 =
      listOf(
        bopoHintKey("q", "ㄔㄟ"),
        bopoHintKey("w", "ㄕㄝ"),
        bopoHintKey("e", "ㄧ"),
        bopoHintKey("r", "ㄖㄜ"),
        bopoHintKey("t", "ㄊㄤ"),
        bopoHintKey("y", ""),
        bopoHintKey("u", "ㄨ"),
        bopoHintKey("i", "ㄩㄞ"),
        bopoHintKey("o", "ㄛ"),
        bopoHintKey("p", "ㄆ"),
      )
    val row2 =
      listOf(
        bopoHintKey("a", "ㄘㄚ"),
        bopoHintKey("s", "ㄙ"),
        bopoHintKey("d", "ㄉˇ"),
        bopoHintKey("f", "ㄈˊ"),
        bopoHintKey("g", "ㄐ"),
        bopoHintKey("h", "ㄏㄦ"),
        bopoHintKey("j", "ㄓˋ"),
        bopoHintKey("k", "ㄎ˙"),
        bopoHintKey("l", "ㄌㄥ"),
      )
    val row3 =
      listOf(
        bopoHintKey("z", "ㄗㄠ"),
        bopoHintKey("x", "ㄒㄡ"),
        bopoHintKey("c", "ㄑ"),
        bopoHintKey("v", "ㄍ"),
        bopoHintKey("b", "ㄅ"),
        bopoHintKey("n", "ㄋㄣ"),
        bopoHintKey("m", "ㄇㄢ"),
        SoftKeySpec(
          label = "⌫",
          action = SoftKeyActionKind.BACKSPACE,
          weight = 1.5f,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(),
      mainRows = listOf(row1, row2, row3, chineseBottomActionRow()),
      isFourAlphaRows = false,
    )
  }

  private fun englishLetterKey(letter: String, shifted: Boolean): SoftKeySpec {
    val ch = if (shifted) letter.uppercase() else letter.lowercase()
    return SoftKeySpec(
      label = ch,
      payload = ch,
      action = SoftKeyActionKind.ENGINE_KEY,
    )
  }

  private fun buildEnglishGrid(
    activeChineseMode: String,
    shiftState: SoftShiftState,
  ): SoftKeyboardGrid {
    val shifted = shiftState != SoftShiftState.OFF
    val row1 = listOf("q", "w", "e", "r", "t", "y", "u", "i", "o", "p").map {
      englishLetterKey(it, shifted)
    }
    val row2 = listOf("a", "s", "d", "f", "g", "h", "j", "k", "l").map {
      englishLetterKey(it, shifted)
    }
    val row3 =
      buildList {
        add(
          SoftKeySpec(
            label = "⇧",
            action = SoftKeyActionKind.SHIFT,
            weight = 1.4f,
            isAccent = shifted,
            isFunction = true,
          )
        )
        listOf("z", "x", "c", "v", "b", "n", "m").forEach { add(englishLetterKey(it, shifted)) }
        add(
          SoftKeySpec(
            label = "⌫",
            action = SoftKeyActionKind.BACKSPACE,
            weight = 1.4f,
            isFunction = true,
          )
        )
      }
    val row4 =
      listOf(
        SoftKeySpec(
          label = "123",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = chineseBadgeLabel(activeChineseMode),
          action = SoftKeyActionKind.TOGGLE_MODE,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "Tab",
          action = SoftKeyActionKind.TAB,
          weight = 1.2f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "Space",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.8f,
        ),
        SoftKeySpec(
          label = ".",
          payload = ".",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 0.9f,
        ),
        SoftKeySpec(
          label = "↓",
          action = SoftKeyActionKind.DOWN,
          weight = 0.9f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.5f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  private fun directKey(ch: String): SoftKeySpec =
    SoftKeySpec(label = ch, payload = ch, action = SoftKeyActionKind.DIRECT_TEXT)

  private fun buildSymbolsGrid(symbolPage: Int): SoftKeyboardGrid {
    val page2 = symbolPage == 2
    val row1 =
      (if (page2) listOf("!", "@", "#", "$", "%", "^", "&", "*", "(", ")")
      else listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0"))
        .map(::directKey)
    val row2 =
      (if (page2) listOf("-", "_", "=", "+", "[", "]", "{", "}", "\\", "|")
      else listOf("，", "。", "、", "；", "：", "？", "！", "「", "」", "『"))
        .map(::directKey)
    val row3Items =
      if (page2) listOf("<", ">", "'", "\"", "~", "`", "·", "、", "；")
      else listOf("』", "（", "）", "—", "…", "～", "@", "#", "/")
    val row3 =
      buildList {
        row3Items.forEach { add(directKey(it)) }
        add(
          SoftKeySpec(
            label = "⌫",
            action = SoftKeyActionKind.BACKSPACE,
            weight = 1.4f,
            isFunction = true,
          )
        )
      }
    val row4 =
      listOf(
        SoftKeySpec(
          label = if (page2) "123" else "更多",
          payload = if (page2) "1" else "2",
          action = SoftKeyActionKind.SWITCH_TO_SYMBOLS,
          weight = 1.3f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = "返回",
          action = SoftKeyActionKind.SWITCH_TO_ALPHA,
          weight = 1.3f,
          isFunction = true,
        ),
        SoftKeySpec(
          label = ",",
          payload = ",",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 1.0f,
        ),
        SoftKeySpec(
          label = "空白",
          payload = " ",
          action = SoftKeyActionKind.ENGINE_KEY,
          weight = 2.8f,
        ),
        SoftKeySpec(
          label = ".",
          payload = ".",
          action = SoftKeyActionKind.DIRECT_TEXT,
          weight = 1.0f,
        ),
        SoftKeySpec(
          label = "↵",
          action = SoftKeyActionKind.ENTER,
          weight = 1.5f,
          isAccent = true,
          isFunction = true,
        ),
      )
    return SoftKeyboardGrid(
      utilityRow = utilityRow(),
      mainRows = listOf(row1, row2, row3, row4),
      isFourAlphaRows = false,
    )
  }

  fun buildGrid(
    layoutId: String,
    activeChineseMode: String,
    hasBuffer: Boolean,
    shiftState: SoftShiftState,
    symbolPage: Int = 1,
  ): SoftKeyboardGrid {
    @Suppress("UNUSED_VARIABLE")
    val unusedBufferFlag = hasBuffer
    return when (layoutId) {
      "standard" -> buildStandardGrid()
      "et26" -> buildEt26Grid()
      "english" -> buildEnglishGrid(activeChineseMode, shiftState)
      "symbols" -> buildSymbolsGrid(symbolPage)
      else -> buildHsuGrid()
    }
  }
}
