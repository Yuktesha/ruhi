package org.ruhos.ruhi.ime.data

import android.content.Context
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

data class ClipboardEntry(
  val id: String,
  val text: String,
  val timestampMs: Long,
  val pinned: Boolean = false,
)

class ClipboardHistoryModel(
  initial: List<ClipboardEntry> = emptyList(),
  val maxUnpinned: Int = 25,
  val maxPinned: Int = 20,
) {
  private val entries: MutableList<ClipboardEntry> = initial.toMutableList()

  init {
    enforceLimits()
  }

  fun record(text: String, nowMs: Long): Boolean {
    if (text.isBlank()) return false
    val existingIdx = entries.indexOfFirst { it.text == text }
    if (existingIdx >= 0) {
      val existing = entries.removeAt(existingIdx)
      entries.add(0, existing.copy(timestampMs = nowMs))
    } else {
      entries.add(
        0,
        ClipboardEntry(
          id = UUID.randomUUID().toString(),
          text = text,
          timestampMs = nowMs,
          pinned = false,
        ),
      )
    }
    enforceLimits()
    return true
  }

  fun togglePin(id: String): Boolean {
    val idx = entries.indexOfFirst { it.id == id }
    if (idx < 0) return false
    val cur = entries.removeAt(idx)
    entries.add(0, cur.copy(pinned = !cur.pinned))
    enforceLimits()
    return true
  }

  fun delete(id: String): Boolean {
    return entries.removeAll { it.id == id }
  }

  fun clearUnpinned(): Boolean {
    return entries.removeAll { !it.pinned }
  }

  fun orderedEntries(): List<ClipboardEntry> {
    val pinned = entries.filter { it.pinned }.sortedByDescending { it.timestampMs }
    val unpinned = entries.filter { !it.pinned }.sortedByDescending { it.timestampMs }
    return pinned + unpinned
  }

  fun toJsonString(): String {
    val arr = JSONArray()
    for (entry in orderedEntries()) {
      arr.put(
        JSONObject()
          .put("id", entry.id)
          .put("text", entry.text)
          .put("timestampMs", entry.timestampMs)
          .put("pinned", entry.pinned)
      )
    }
    return arr.toString()
  }

  private fun enforceLimits() {
    val safePinned = maxPinned.coerceAtLeast(0)
    val safeUnpinned = maxUnpinned.coerceAtLeast(0)
    val keptPinned = entries.filter { it.pinned }.sortedByDescending { it.timestampMs }.take(safePinned)
    val keptUnpinned =
      entries.filter { !it.pinned }.sortedByDescending { it.timestampMs }.take(safeUnpinned)
    entries.clear()
    entries.addAll(keptPinned)
    entries.addAll(keptUnpinned)
  }

  companion object {
    fun fromJsonString(
      raw: String,
      maxUnpinned: Int = 25,
      maxPinned: Int = 20,
    ): ClipboardHistoryModel {
      if (raw.isBlank()) {
        return ClipboardHistoryModel(emptyList(), maxUnpinned = maxUnpinned, maxPinned = maxPinned)
      }
      val parsed = mutableListOf<ClipboardEntry>()
      try {
        val arr = JSONArray(raw)
        for (i in 0 until arr.length()) {
          val obj = arr.optJSONObject(i) ?: continue
          val id = obj.optString("id", "")
          val text = obj.optString("text", "")
          if (id.isBlank() || text.isBlank()) continue
          val timestampMs = obj.optLong("timestampMs", 0L)
          val pinned = obj.optBoolean("pinned", false)
          parsed.add(
            ClipboardEntry(
              id = id,
              text = text,
              timestampMs = timestampMs,
              pinned = pinned,
            )
          )
        }
      } catch (_: Exception) {
        return ClipboardHistoryModel(emptyList(), maxUnpinned = maxUnpinned, maxPinned = maxPinned)
      }
      return ClipboardHistoryModel(parsed, maxUnpinned = maxUnpinned, maxPinned = maxPinned)
    }
  }
}

class ClipboardHistoryStore(context: Context) {
  private val prefs =
    context.applicationContext.getSharedPreferences(PREF_NAME, Context.MODE_PRIVATE)
  private val lock = Any()

  private fun loadModelLocked(): ClipboardHistoryModel {
    val raw = prefs.getString(KEY_ENTRIES_JSON, "") ?: ""
    return ClipboardHistoryModel.fromJsonString(raw)
  }

  private fun saveModelLocked(model: ClipboardHistoryModel) {
    prefs.edit().putString(KEY_ENTRIES_JSON, model.toJsonString()).apply()
  }

  fun loadEntries(): List<ClipboardEntry> =
    synchronized(lock) { loadModelLocked().orderedEntries() }

  fun record(text: String, nowMs: Long = System.currentTimeMillis()): List<ClipboardEntry> =
    synchronized(lock) {
      val model = loadModelLocked()
      if (model.record(text, nowMs)) {
        saveModelLocked(model)
      }
      model.orderedEntries()
    }

  fun togglePin(id: String): List<ClipboardEntry> =
    synchronized(lock) {
      val model = loadModelLocked()
      if (model.togglePin(id)) {
        saveModelLocked(model)
      }
      model.orderedEntries()
    }

  fun delete(id: String): List<ClipboardEntry> =
    synchronized(lock) {
      val model = loadModelLocked()
      if (model.delete(id)) {
        saveModelLocked(model)
      }
      model.orderedEntries()
    }

  fun clearUnpinned(): List<ClipboardEntry> =
    synchronized(lock) {
      val model = loadModelLocked()
      if (model.clearUnpinned()) {
        saveModelLocked(model)
      }
      model.orderedEntries()
    }

  companion object {
    private const val PREF_NAME = "ruhi_clipboard_history_prefs"
    private const val KEY_ENTRIES_JSON = "entries_json"
  }
}
