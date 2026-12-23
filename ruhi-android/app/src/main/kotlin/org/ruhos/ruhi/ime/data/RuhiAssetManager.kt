package org.ruhos.ruhi.ime.data

import android.content.Context
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream

object RuhiAssetManager {
  private const val ASSET_ROOT = "ruhi_data"
  private const val DATA_DIR_NAME = "ruhi_data"
  private const val MANIFEST_ASSET = "manifest_version.txt"
  private const val MANIFEST_LOCAL = ".manifest_version"

  private val CORE_ASSET_FILES =
    listOf(
      "lexicon_core.bin",
      "lexicon_english.tsv",
      "transitions_user.tsv",
      "patterns_user.jsonl",
      "feature_weights.tsv",
      "morpheme_ontology.json",
      "glm_manifest.json",
      "ngram_zh_tw.bin",
      "symbols.tsv",
      "symbol_tree.tsv",
      "packs/pack_western_sanskrit.tsv",
    )

  private val OPTIONAL_ASSET_FILES = emptyList<String>()

  private const val DEFAULT_USER_DICT_CONTENT =
    "# 如喜個人自訂詞庫（Tab 分隔：詞彙\\t注音\\t權重\\t類別\\t備註\\t頭碼或自訂縮略碼）\n" +
      "# 歐文範例（注音欄留空，第 6 欄起填寫縮略碼如 cdr）：CorelDRAW\\t\\t880\\tuser\\tAndroid\\tcdr\n"

  fun getDataDir(context: Context): File = File(context.filesDir, DATA_DIR_NAME)

  fun getUserDictFile(context: Context): File = File(getDataDir(context), "user_dict.tsv")

  fun getVariantPrefsFile(context: Context): File = File(getDataDir(context), "variant_prefs.json")

  fun getCacheLmFile(context: Context): File = File(getDataDir(context), "user_cache_lm.tsv")

  fun ensureExtracted(context: Context): File {
    val targetDir = getDataDir(context)
    if (!targetDir.exists()) {
      targetDir.mkdirs()
    }

    val assetManifest = readAssetText(context, "$ASSET_ROOT/$MANIFEST_ASSET")?.trim().orEmpty()
    val localManifestFile = File(targetDir, MANIFEST_LOCAL)
    val localManifest =
      if (localManifestFile.exists()) localManifestFile.readText(Charsets.UTF_8).trim() else ""

    val coreMissing = CORE_ASSET_FILES.any { !File(targetDir, it).exists() }
    val needsSync = coreMissing || (assetManifest.isNotEmpty() && assetManifest != localManifest)

    if (needsSync) {
      for (rel in CORE_ASSET_FILES) {
        copyAssetAtomic(context, "$ASSET_ROOT/$rel", File(targetDir, rel))
      }
      for (rel in OPTIONAL_ASSET_FILES) {
        try {
          copyAssetAtomic(context, "$ASSET_ROOT/$rel", File(targetDir, rel))
        } catch (_: FileNotFoundException) {
        }
      }
      if (File(targetDir, "lexicon_core.bin").exists()) {
        val staleTsv = File(targetDir, "lexicon_core.tsv")
        if (staleTsv.exists()) {
          staleTsv.delete()
        }
      }
      if (assetManifest.isNotEmpty()) {
        val tmpManifest = File(targetDir, "$MANIFEST_LOCAL.tmp")
        tmpManifest.writeText(assetManifest, Charsets.UTF_8)
        if (!tmpManifest.renameTo(localManifestFile)) {
          tmpManifest.copyTo(localManifestFile, overwrite = true)
          tmpManifest.delete()
        }
      }
    }

    val templatesFile = File(targetDir, "templates.tsv")
    if (!templatesFile.exists()) {
      copyAssetAtomic(context, "$ASSET_ROOT/templates.tsv", templatesFile)
    }

    val userDictFile = getUserDictFile(context)
    if (!userDictFile.exists()) {
      userDictFile.writeText(DEFAULT_USER_DICT_CONTENT, Charsets.UTF_8)
    }

    return targetDir
  }

  fun readUserDict(context: Context): String {
    val dir = ensureExtracted(context)
    val file = File(dir, "user_dict.tsv")
    val raw = if (file.exists()) file.readText(Charsets.UTF_8) else DEFAULT_USER_DICT_CONTENT
    return raw.removePrefix("\uFEFF")
  }

  fun writeUserDict(context: Context, content: String) {
    val dir = ensureExtracted(context)
    val file = File(dir, "user_dict.tsv")
    val tmp = File(dir, "user_dict.tsv.tmp")
    val sanitized = content.removePrefix("\uFEFF")
    tmp.writeText(sanitized, Charsets.UTF_8)
    if (!tmp.renameTo(file)) {
      tmp.copyTo(file, overwrite = true)
      tmp.delete()
    }
  }

  fun calculateSafeWeight(word: String): Int =
    when (word.trim().codePointCount(0, word.trim().length)) {
      0, 1 -> 600
      2 -> 750
      3 -> 820
      else -> 880
    }

  fun parseAbbrevTokens(abbrevsRaw: String): List<String> {
    val seen = LinkedHashSet<String>()
    abbrevsRaw
      .split(Regex("[\\s,;，；]+"))
      .map { it.trim() }
      .filter { it.isNotEmpty() }
      .forEach { tok ->
        val norm = if (tok.all { it.code < 128 }) tok.lowercase() else tok
        seen.add(norm)
      }
    return seen.toList()
  }

  fun mergeQuickUserDictEntry(
    existingContent: String,
    word: String,
    bopomofo: String,
    abbrevsRaw: String,
  ): String {
    val cleanWord = word.trim().removePrefix("\uFEFF")
    if (cleanWord.isEmpty()) return existingContent.removePrefix("\uFEFF")
    val cleanBpm = bopomofo.trim()
    val abbrevs = parseAbbrevTokens(abbrevsRaw)
    val weight = calculateSafeWeight(cleanWord)

    val lines =
      existingContent
        .removePrefix("\uFEFF")
        .split('\n')
        .map { it.trimEnd('\r') }
        .toMutableList()
    while (lines.isNotEmpty() && lines.last().isEmpty()) {
      lines.removeAt(lines.lastIndex)
    }
    if (lines.isEmpty()) {
      DEFAULT_USER_DICT_CONTENT.trimEnd('\n').split('\n').forEach { lines.add(it) }
    }

    var updated = false
    for (i in lines.indices) {
      val trimmed = lines[i].trim()
      if (trimmed.isEmpty() || trimmed.startsWith("#")) continue
      val cols = lines[i].split('\t').toMutableList()
      if (cols.isNotEmpty() && cols[0].trim() == cleanWord) {
        val rowBpm = if (cleanBpm.isNotEmpty()) cleanBpm else cols.getOrNull(1).orEmpty().trim()
        val rowWeight = cols.getOrNull(2)?.trim()?.toIntOrNull() ?: weight
        val rowCat = cols.getOrNull(3)?.trim()?.ifEmpty { "user" } ?: "user"
        val rowNote = cols.getOrNull(4)?.trim()?.ifEmpty { "Android" } ?: "Android"
        lines[i] =
          if (abbrevs.isEmpty()) {
            "$cleanWord\t$rowBpm\t$rowWeight\t$rowCat\t$rowNote"
          } else {
            "$cleanWord\t$rowBpm\t$rowWeight\t$rowCat\t$rowNote\t${abbrevs.joinToString(" ")}"
          }
        updated = true
        break
      }
    }

    if (!updated) {
      val newLine =
        if (abbrevs.isEmpty()) {
          "$cleanWord\t$cleanBpm\t$weight\tuser\tAndroid"
        } else {
          "$cleanWord\t$cleanBpm\t$weight\tuser\tAndroid\t${abbrevs.joinToString(" ")}"
        }
      lines.add(newLine)
    }

    return lines.joinToString("\n") + "\n"
  }

  fun appendQuickUserDictEntry(
    context: Context,
    word: String,
    bopomofo: String,
    abbrevsRaw: String,
  ): String {
    val cur = readUserDict(context)
    val merged = mergeQuickUserDictEntry(cur, word, bopomofo, abbrevsRaw)
    writeUserDict(context, merged)
    return merged
  }

  private fun readAssetText(context: Context, path: String): String? {
    return try {
      context.assets.open(path).bufferedReader(Charsets.UTF_8).use { it.readText() }
    } catch (_: Exception) {
      null
    }
  }

  private fun copyAssetAtomic(context: Context, assetPath: String, destFile: File) {
    val parent = destFile.parentFile
    if (parent != null && !parent.exists()) {
      parent.mkdirs()
    }
    val tmp = File(destFile.parentFile, "${destFile.name}.tmp")
    context.assets.open(assetPath).use { input ->
      FileOutputStream(tmp).use { output ->
        input.copyTo(output, bufferSize = 128 * 1024)
        output.fd.sync()
      }
    }
    if (!tmp.renameTo(destFile)) {
      tmp.copyTo(destFile, overwrite = true)
      tmp.delete()
    }
  }
}
