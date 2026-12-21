package org.ruhos.ruhi.ime.data

import java.io.File
import java.nio.file.Files
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.ruhos.ruhi.ime.config.RuhiImeSettings

class AndroidGlmManagerTest {

  private fun sampleManifest(
    glmVersion: String = "1.2.0",
    minGlmVersion: String = "1.1.0",
    fileSize: Long = 11L,
  ): GlmManifest =
    GlmManifest(
      schemaVersion = 1,
      glmVersion = glmVersion,
      minGlmVersion = minGlmVersion,
      releaseTag = "glm-v$glmVersion",
      packZipFilename = "RuhI_GLMs_zh_tw_v$glmVersion.zip",
      downloadBaseUrl = "https://example.com/glm-v$glmVersion",
      files = listOf(GlmFileSpec(name = "rlnm_zh_tw.bin", size = fileSize, sha256 = "")),
    )

  private fun writeInstalledState(dir: File, version: String) {
    File(dir, AndroidGlmManager.INSTALLED_STATE_FILENAME).writeText(
      JSONObject().put("glm_version", version).toString(),
      Charsets.UTF_8,
    )
  }

  @Test
  fun testCompareSemverOrdering() {
    assertTrue(AndroidGlmManager.compareSemver("1.0.0", "1.0.0") == 0)
    assertTrue(AndroidGlmManager.compareSemver("v1.0.2", "1.0.10") < 0)
    assertTrue(AndroidGlmManager.compareSemver("2.0", "1.9.9") > 0)
    assertTrue(AndroidGlmManager.compareSemver("1.1.0", "1.1") == 0)
  }

  @Test
  fun testParseManifestAndSha256File() {
    val tmpDir = Files.createTempDirectory("ruhi_glm_test").toFile()
    try {
      val sample = File(tmpDir, "hello.bin")
      sample.writeBytes("hello world".toByteArray(Charsets.UTF_8))
      assertEquals(
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9",
        AndroidGlmManager.sha256File(sample),
      )

      val rawJson =
        """
        {
          "schema_version": 1,
          "glm_version": "1.0.0",
          "min_glm_version": "1.0.0",
          "release_tag": "glm-v1.0.0",
          "pack_zip_filename": "RuhI_GLMs_zh_tw_v1.0.0.zip",
          "download_base_url": "https://github.com/Yuktesha/ruhi/releases/download/glm-v1.0.0/",
          "files": [
            {"name": "rlnm_zh_tw.bin", "size": 105235048, "sha256": "0A76"}
          ]
        }
        """.trimIndent()
      val parsed = AndroidGlmManager.parseManifest(rawJson)
      assertEquals("1.0.0", parsed.glmVersion)
      assertEquals("glm-v1.0.0", parsed.releaseTag)
      assertEquals("https://github.com/Yuktesha/ruhi/releases/download/glm-v1.0.0", parsed.downloadBaseUrl)
      assertEquals(1, parsed.files.size)
      assertEquals("0a76", parsed.files[0].sha256)
    } finally {
      tmpDir.deleteRecursively()
    }
  }

  @Test
  fun testInspectAllFourStatusesAndCompatibilityContract() {
    val tmpDir = Files.createTempDirectory("ruhi_glm_status").toFile()
    try {
      val manifest = sampleManifest(glmVersion = "1.2.0", minGlmVersion = "1.1.0", fileSize = 11L)

      // 1. MISSING
      val missing = AndroidGlmManager.inspectStatus(tmpDir, manifest)
      assertEquals(GlmStatusKind.MISSING, missing.status)
      assertFalse(missing.isUsable)
      assertTrue(missing.needsInstallOrUpgrade)
      assertEquals(11L, missing.downloadBytes)

      File(tmpDir, "rlnm_zh_tw.bin").writeBytes("hello world".toByteArray(Charsets.UTF_8))

      // 2. OUTDATED (< min_glm_version) -> NOT usable (safe fallback)
      writeInstalledState(tmpDir, "1.0.5")
      val outdated = AndroidGlmManager.inspectStatus(tmpDir, manifest)
      assertEquals(GlmStatusKind.OUTDATED, outdated.status)
      assertFalse(outdated.isUsable)
      assertTrue(outdated.needsInstallOrUpgrade)

      // 3. UPDATE_AVAILABLE (min_glm_version <= ver < expected) -> USABLE (auto-compatible!)
      writeInstalledState(tmpDir, "1.1.0")
      val updateAvail = AndroidGlmManager.inspectStatus(tmpDir, manifest)
      assertEquals(GlmStatusKind.UPDATE_AVAILABLE, updateAvail.status)
      assertTrue(updateAvail.isUsable)
      assertFalse(updateAvail.needsInstallOrUpgrade)

      // 4. UP_TO_DATE
      writeInstalledState(tmpDir, "1.2.0")
      val upToDate = AndroidGlmManager.inspectStatus(tmpDir, manifest)
      assertEquals(GlmStatusKind.UP_TO_DATE, upToDate.status)
      assertTrue(upToDate.isUsable)
      assertFalse(upToDate.needsInstallOrUpgrade)

      // 5. Delete cleans models & state
      val freed = AndroidGlmManager.deleteInstalledModels(tmpDir, manifest)
      assertTrue(freed > 0L)
      assertEquals(GlmStatusKind.MISSING, AndroidGlmManager.inspectStatus(tmpDir, manifest).status)
    } finally {
      tmpDir.deleteRecursively()
    }
  }

  @Test
  fun testSettingsDefaultWifiOnlyAndEngineConfigOverride() {
    val s = RuhiImeSettings()
    assertFalse(s.enableNeuralReranker)
    assertTrue(s.glmWifiOnlyDownload)
    assertEquals(0L, s.glmReloadEpoch)

    val jDefault = JSONObject(s.toEngineConfigJson())
    assertFalse(jDefault.getBoolean("enable_neural_reranker"))
    assertEquals(0L, jDefault.getLong("glm_reload_epoch"))

    val jOverride =
      JSONObject(
        s.copy(enableNeuralReranker = true, glmReloadEpoch = 3L)
          .toEngineConfigJson(neuralRerankerEnabledOverride = false)
      )
    assertFalse(jOverride.getBoolean("enable_neural_reranker"))
    assertEquals(3L, jOverride.getLong("glm_reload_epoch"))
  }
}
