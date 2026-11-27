package org.ruhos.ruhi.ime.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipboardHistoryStoreTest {

  @Test
  fun recordIgnoresBlankDeduplicatesAndPreservesPinnedStatus() {
    val model = ClipboardHistoryModel()
    assertFalse(model.record("", 100L))
    assertFalse(model.record("   \n\t ", 100L))
    assertTrue(model.orderedEntries().isEmpty())

    assertTrue(model.record("alpha", 100L))
    assertTrue(model.record("beta", 200L))
    val alphaId = model.orderedEntries().first { it.text == "alpha" }.id
    assertTrue(model.togglePin(alphaId))

    // Recording exact same text refreshes timestamp and preserves pinned=true
    assertTrue(model.record("alpha", 300L))
    val ordered = model.orderedEntries()
    assertEquals(2, ordered.size)
    assertEquals("alpha", ordered[0].text)
    assertTrue(ordered[0].pinned)
    assertEquals(300L, ordered[0].timestampMs)
    assertEquals("beta", ordered[1].text)
    assertFalse(ordered[1].pinned)
  }

  @Test
  fun pinnedEntriesAlwaysOrderBeforeUnpinnedByTimestampDesc() {
    val model = ClipboardHistoryModel()
    model.record("old-pinned", 10L)
    model.record("new-unpinned", 500L)
    model.record("newer-pinned", 20L)
    model.record("mid-unpinned", 300L)

    val entries = model.orderedEntries()
    model.togglePin(entries.first { it.text == "old-pinned" }.id)
    model.togglePin(entries.first { it.text == "newer-pinned" }.id)

    val ordered = model.orderedEntries()
    assertEquals(
      listOf("newer-pinned", "old-pinned", "new-unpinned", "mid-unpinned"),
      ordered.map { it.text },
    )
  }

  @Test
  fun togglePinDeleteAndClearUnpinnedWorkCorrectly() {
    val model = ClipboardHistoryModel()
    model.record("keep-me", 100L)
    model.record("drop-me", 200L)
    model.record("delete-me", 300L)

    val keepId = model.orderedEntries().first { it.text == "keep-me" }.id
    val delId = model.orderedEntries().first { it.text == "delete-me" }.id

    assertTrue(model.togglePin(keepId))
    assertFalse(model.togglePin("missing-id"))
    assertTrue(model.delete(delId))
    assertFalse(model.delete("missing-id"))

    assertTrue(model.clearUnpinned())
    assertFalse(model.clearUnpinned())

    val remaining = model.orderedEntries()
    assertEquals(1, remaining.size)
    assertEquals("keep-me", remaining[0].text)
    assertTrue(remaining[0].pinned)
  }

  @Test
  fun enforcesMaxPinnedAndMaxUnpinnedLimitsKeepingNewest() {
    val model = ClipboardHistoryModel(maxUnpinned = 3, maxPinned = 2)
    for (i in 1..5) {
      model.record("u$i", i * 10L)
    }
    val unpinned = model.orderedEntries()
    assertEquals(listOf("u5", "u4", "u3"), unpinned.map { it.text })

    model.record("p1", 100L)
    val p1Id = model.orderedEntries().first { it.text == "p1" }.id
    model.togglePin(p1Id)

    model.record("p2", 200L)
    val p2Id = model.orderedEntries().first { it.text == "p2" }.id
    model.togglePin(p2Id)

    model.record("p3", 300L)
    val p3Id = model.orderedEntries().first { it.text == "p3" }.id
    model.togglePin(p3Id)

    val pinned = model.orderedEntries().filter { it.pinned }
    assertEquals(listOf("p3", "p2"), pinned.map { it.text })
  }

  @Test
  fun jsonRoundtripAndMalformedJsonSafety() {
    val model = ClipboardHistoryModel()
    model.record("first", 1000L)
    model.record("second", 2000L)
    val firstId = model.orderedEntries().first { it.text == "first" }.id
    model.togglePin(firstId)

    val json = model.toJsonString()
    val restored = ClipboardHistoryModel.fromJsonString(json)
    assertEquals(model.orderedEntries(), restored.orderedEntries())

    assertTrue(ClipboardHistoryModel.fromJsonString("").orderedEntries().isEmpty())
    assertTrue(ClipboardHistoryModel.fromJsonString("{not valid json").orderedEntries().isEmpty())
    assertTrue(ClipboardHistoryModel.fromJsonString("[123, {}]").orderedEntries().isEmpty())
  }
}
