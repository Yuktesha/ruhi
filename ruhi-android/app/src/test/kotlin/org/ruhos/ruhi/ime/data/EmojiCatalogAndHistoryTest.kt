package org.ruhos.ruhi.ime.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EmojiCatalogAndHistoryTest {

  @Test
  fun catalogProvidesEightCategoriesWithDefaultRecentFallbackAndKaomoji() {
    val defaultCats = EmojiCatalog.categories(emptyList())
    assertEquals(8, defaultCats.size)
    assertEquals(
      listOf("recent", "smileys", "gestures", "life", "nature", "travel", "symbols", "kaomoji"),
      defaultCats.map { it.id },
    )
    assertEquals(
      listOf("🕒", "😀", "👋", "🎉", "🐱", "🚗", "💼", "XD"),
      defaultCats.map { it.tabLabel },
    )
    assertEquals(EmojiCatalog.DEFAULT_RECENT_EMOJIS, defaultCats[0].items)
    assertEquals(24, defaultCats[0].items.size)

    val kaomoji = defaultCats.last()
    assertTrue(kaomoji.isKaomoji)
    assertEquals(24, kaomoji.items.size)
    assertTrue(kaomoji.items.containsAll(listOf("XD", "QAQ", "Orz", "¯\\_(ツ)_/¯")))
    assertTrue(defaultCats.dropLast(1).none { it.isKaomoji })

    val customRecent = listOf("🔥", "✨")
    val customCats = EmojiCatalog.categories(customRecent)
    assertEquals(customRecent, customCats[0].items)
  }

  @Test
  fun historyModelDeduplicatesMovesToFrontAndEnforcesMaxItems() {
    val model = EmojiHistoryModel(maxItems = 32)
    assertFalse(model.record(""))
    assertFalse(model.record("   \t\n "))
    assertTrue(model.items().isEmpty())

    for (i in 1..36) {
      assertTrue(model.record("e$i"))
    }
    val afterCap = model.items()
    assertEquals(32, afterCap.size)
    assertEquals("e36", afterCap.first())
    assertEquals("e5", afterCap.last())

    // Recording an existing item moves it to index 0 without duplicating
    assertTrue(model.record("e10"))
    val afterPromo = model.items()
    assertEquals(32, afterPromo.size)
    assertEquals("e10", afterPromo.first())
    assertEquals(1, afterPromo.count { it == "e10" })
  }

  @Test
  fun historyModelJsonRoundtripAndMalformedSafety() {
    val model = EmojiHistoryModel()
    model.record("😀")
    model.record("XD")
    model.record("❤️")

    val json = model.toJsonString()
    val restored = EmojiHistoryModel.fromJsonString(json)
    assertEquals(listOf("❤️", "XD", "😀"), restored.items())

    assertTrue(EmojiHistoryModel.fromJsonString("").items().isEmpty())
    assertTrue(EmojiHistoryModel.fromJsonString("{bad json").items().isEmpty())
    assertTrue(EmojiHistoryModel.fromJsonString("[\"\", \"  \"]").items().isEmpty())
  }
}
