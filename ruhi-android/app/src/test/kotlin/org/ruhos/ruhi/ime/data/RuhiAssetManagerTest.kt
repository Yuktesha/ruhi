package org.ruhos.ruhi.ime.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.ruhos.ruhi.ime.config.RuhiPrefs

class RuhiAssetManagerTest {

  @Test
  fun mergeQuickUserDictEntryStripsBomAndExpandsWesternAbbrevs() {
    val withBom = "\uFEFF# header\n極簡\tㄐㄧˊ ㄐㄧㄢˇ\t750\tuser\tAndroid\tㄐㄐ\n"
    val added = RuhiAssetManager.mergeQuickUserDictEntry(withBom, "CorelDRAW", "", "CDR, c4d")
    assertFalse(added.startsWith("\uFEFF"))
    assertTrue(added.contains("CorelDRAW\t\t880\tuser\tAndroid\tcdr c4d"))

    // 同一詞彙再次加入應就地更新縮略碼而非新增重複列
    val updated = RuhiAssetManager.mergeQuickUserDictEntry(added, "CorelDRAW", "", "cdr")
    val corelLines = updated.lines().filter { it.startsWith("CorelDRAW\t") }
    assertEquals(1, corelLines.size)
    assertEquals("CorelDRAW\t\t880\tuser\tAndroid\tcdr", corelLines[0])
  }

  @Test
  fun normalizeKoreanLayoutMapsAllAliasesSafely() {
    assertEquals("dubeolsik", RuhiPrefs.normalizeKoreanLayout("dubeolsik"))
    assertEquals("dubeolsik", RuhiPrefs.normalizeKoreanLayout("korean_2set"))
    assertEquals("dubeolsik", RuhiPrefs.normalizeKoreanLayout("2SET"))
    assertEquals("romaja", RuhiPrefs.normalizeKoreanLayout("romaja"))
    assertEquals("romaja", RuhiPrefs.normalizeKoreanLayout(null))
  }
}
