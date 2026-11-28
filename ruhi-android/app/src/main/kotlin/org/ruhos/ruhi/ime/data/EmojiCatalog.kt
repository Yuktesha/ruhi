package org.ruhos.ruhi.ime.data

import android.content.Context
import org.json.JSONArray

data class EmojiCategory(
  val id: String,
  val tabLabel: String,
  val title: String,
  val isKaomoji: Boolean = false,
  val items: List<String>,
)

object EmojiCatalog {
  const val CATEGORY_RECENT = "recent"
  const val CATEGORY_SMILEYS = "smileys"

  val DEFAULT_RECENT_EMOJIS: List<String> =
    listOf(
      "😂", "🤣", "😊", "❤️", "👍", "🙏", "😭", "😍",
      "🎉", "✨", "🔥", "👌", "😆", "🤔", "😅", "🥺",
      "🥰", "👏", "💪", "🤝", "🫶", "🙇‍♂️", "🙌", "😎",
    )

  private val staticCategories: List<EmojiCategory> =
    listOf(
      EmojiCategory(
        id = CATEGORY_SMILEYS,
        tabLabel = "😀",
        title = "表情",
        items =
          listOf(
            "😀", "😃", "😄", "😁", "😆", "😅", "😂", "🤣",
            "😊", "😇", "🙂", "🙃", "😉", "😌", "😍", "🥰",
            "😘", "😗", "😙", "😚", "😋", "😛", "😝", "😜",
            "🤪", "🤨", "🧐", "🤓", "😎", "🥸", "🤩", "🥳",
            "😏", "😒", "😞", "😔", "😟", "😕", "🙁", "☹️",
            "😣", "😖", "😫", "😩", "🥺", "😢", "😭", "😤",
            "😠", "😡", "🤬", "🤯", "😳", "🥵", "🥶", "😱",
            "😨", "😰", "😥", "😓", "🤗", "🤔", "🤭", "🤫",
            "🤥", "😶", "😐", "😑", "😬", "🙄", "😯",
          ),
      ),
      EmojiCategory(
        id = "gestures",
        tabLabel = "👋",
        title = "手勢愛心",
        items =
          listOf(
            "👍", "👎", "👌", "🤌", "🤏", "✌️", "🤞", "🫰",
            "🤟", "🤘", "🤙", "👈", "👉", "👆", "👇", "☝️",
            "👋", "🤚", "🖐️", "✋", "🖖", "👏", "🙌", "🫶",
            "👐", "🤲", "🤝", "🙏", "✍️", "💪", "❤️", "🧡",
            "💛", "💚", "💙", "💜", "🩷", "🩵", "🖤", "🤍",
            "🤎", "💔", "❤️‍🔥", "💕", "💞", "💓", "💗", "💖",
            "💘", "💝",
          ),
      ),
      EmojiCategory(
        id = "life",
        tabLabel = "🎉",
        title = "生活節慶",
        items =
          listOf(
            "🎉", "🎊", "🎈", "🎁", "🎂", "🍰", "🧁", "🧋",
            "☕", "🍵", "🍺", "🍻", "🥂", "🍷", "🍜", "🍲",
            "🍱", "🍣", "🥟", "🍕", "🍔", "🍟", "🍩", "🍪",
            "🍫", "🍎", "🍓", "🍉", "🎵", "🎶", "🎤", "🎧",
            "🎬", "🎮", "🎯", "🏆", "🥇", "🎨", "📷", "🎆",
            "✨", "🌟", "💫", "💐", "🌹", "🕯️", "🪔",
          ),
      ),
      EmojiCategory(
        id = "nature",
        tabLabel = "🐱",
        title = "自然動物",
        items =
          listOf(
            "🐱", "🐶", "🐭", "🐹", "🐰", "🦊", "🐻", "🐼",
            "🐨", "🐯", "🦁", "🐮", "🐷", "🐸", "🐵", "🐔",
            "🐧", "🐦", "🦆", "🦉", "🦋", "🐛", "🐝", "🐢",
            "🐍", "🐉", "🐳", "🐬", "🌸", "🌺", "🌻", "🌷",
            "🪷", "🌹", "🍀", "🌿", "🌱", "🌲", "🌳", "☀️",
            "🌤️", "⛅", "🌧️", "⚡", "❄️", "🌙", "⭐", "🌈",
          ),
      ),
      EmojiCategory(
        id = "travel",
        tabLabel = "🚗",
        title = "交通地點",
        items =
          listOf(
            "🚗", "🚕", "🚙", "🚌", "🚎", "🏎️", "🚓", "🚑",
            "🚒", "🚐", "🚚", "🚲", "🛵", "🏍️", "🚂", "🚄",
            "🚅", "🚆", "🚇", "✈️", "🚀", "⛵", "🚢", "🏠",
            "🏡", "🏢", "🏥", "🏫", "🏪", "🏬", "⛩️", "🗼",
            "🗺️", "🧭", "⏰", "⏱️", "🗓️", "📅", "🧳", "⛺",
            "🏖️", "⛰️", "🌋", "🏙️",
          ),
      ),
      EmojiCategory(
        id = "symbols",
        tabLabel = "💼",
        title = "工作符號",
        items =
          listOf(
            "💻", "🖥️", "📱", "⌨️", "🖱️", "✉️", "📧", "📝",
            "📄", "📋", "📁", "📂", "📌", "📍", "📎", "🔍",
            "🔎", "🔒", "🔓", "🔑", "⚙️", "🛠️", "💡", "🔋",
            "🔌", "💰", "💳", "🧾", "📈", "📉", "✅", "❌",
            "⭕", "❓", "❗", "‼️", "💯", "🔔", "🔕", "📣",
            "💬", "💭", "🕉️", "☸️", "☯️", "☮️", "♻️", "🆕",
          ),
      ),
      EmojiCategory(
        id = "kaomoji",
        tabLabel = "XD",
        title = "經典顏文字",
        isKaomoji = true,
        items =
          listOf(
            "XD",
            "^^",
            "QAQ",
            "Orz",
            "T_T",
            "O_O",
            "-_-",
            ">_<",
            "^_^",
            "(´･ω･`)",
            "(⁎⁍̴̛ᴗ⁍̴̛⁎)",
            "ヽ(✿ﾟ▽ﾟ)ノ",
            "٩(ˊᗜˋ*)و",
            "¯\\_(ツ)_/¯",
            "(=^･ω･^=)",
            "(´▽｀)",
            "(｡•́︿•̀｡)",
            "(๑•̀ㅂ•́)و✧",
            "(*ﾟ∀ﾟ*)",
            "(つ´ω`)つ",
            "m(_ _)m",
            "Σ(ﾟДﾟ)",
            "(¬_¬)",
            "╰(*°▽°*)╯",
          ),
      ),
    )

  fun categories(recentItems: List<String>): List<EmojiCategory> {
    val recent =
      EmojiCategory(
        id = CATEGORY_RECENT,
        tabLabel = "🕒",
        title = "最近使用",
        items = if (recentItems.isEmpty()) DEFAULT_RECENT_EMOJIS else recentItems,
      )
    return listOf(recent) + staticCategories
  }
}

class EmojiHistoryModel(
  initial: List<String> = emptyList(),
  val maxItems: Int = 32,
) {
  private val entries: MutableList<String> = mutableListOf()

  init {
    val limit = maxItems.coerceAtLeast(0)
    for (item in initial) {
      if (item.isNotBlank() && !entries.contains(item)) {
        entries.add(item)
        if (entries.size >= limit) break
      }
    }
  }

  fun record(emoji: String): Boolean {
    if (emoji.isBlank()) return false
    entries.remove(emoji)
    entries.add(0, emoji)
    val limit = maxItems.coerceAtLeast(0)
    while (entries.size > limit) {
      entries.removeAt(entries.lastIndex)
    }
    return true
  }

  fun items(): List<String> = entries.toList()

  fun toJsonString(): String {
    val arr = JSONArray()
    for (item in entries) {
      arr.put(item)
    }
    return arr.toString()
  }

  companion object {
    fun fromJsonString(raw: String, maxItems: Int = 32): EmojiHistoryModel {
      if (raw.isBlank()) {
        return EmojiHistoryModel(emptyList(), maxItems = maxItems)
      }
      val parsed = mutableListOf<String>()
      try {
        val arr = JSONArray(raw)
        for (i in 0 until arr.length()) {
          val item = arr.optString(i, "")
          if (item.isNotBlank()) {
            parsed.add(item)
          }
        }
      } catch (_: Exception) {
        return EmojiHistoryModel(emptyList(), maxItems = maxItems)
      }
      return EmojiHistoryModel(parsed, maxItems = maxItems)
    }
  }
}

class EmojiHistoryStore(context: Context) {
  private val prefs =
    context.applicationContext.getSharedPreferences(PREF_NAME, Context.MODE_PRIVATE)
  private val lock = Any()

  private fun loadModelLocked(): EmojiHistoryModel {
    val raw = prefs.getString(KEY_RECENT_JSON, "") ?: ""
    return EmojiHistoryModel.fromJsonString(raw)
  }

  private fun saveModelLocked(model: EmojiHistoryModel) {
    prefs.edit().putString(KEY_RECENT_JSON, model.toJsonString()).apply()
  }

  fun loadRecent(): List<String> = synchronized(lock) { loadModelLocked().items() }

  fun record(emoji: String): List<String> =
    synchronized(lock) {
      val model = loadModelLocked()
      if (model.record(emoji)) {
        saveModelLocked(model)
      }
      model.items()
    }

  companion object {
    private const val PREF_NAME = "ruhi_emoji_history_prefs"
    private const val KEY_RECENT_JSON = "recent_emojis_json"
  }
}
