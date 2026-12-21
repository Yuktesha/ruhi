package org.ruhos.ruhi.ime.data

import com.sun.net.httpserver.HttpServer
import java.io.File
import java.net.InetSocketAddress
import java.nio.file.Files
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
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

  private fun sha256Bytes(bytes: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

  @Test
  fun testHttp206ByteRangeResumeAndRetrySuccess() {
    val payload = ByteArray(1024) { i -> ((i * 37 + 13) and 0xFF).toByte() }
    val half = payload.size / 2
    val reqCount = AtomicInteger(0)
    val secondRange = AtomicReference<String?>(null)

    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/rlnm_zh_tw.bin") { exchange ->
      val n = reqCount.incrementAndGet()
      val range = exchange.requestHeaders.getFirst("Range")
      if (n == 1) {
        // 模擬連線中斷：宣稱送完整長度但只送出一半就關閉串流
        exchange.sendResponseHeaders(200, payload.size.toLong())
        exchange.responseBody.use { out ->
          out.write(payload, 0, half)
          out.flush()
        }
      } else {
        secondRange.set(range)
        val start = range?.removePrefix("bytes=")?.substringBefore('-')?.toIntOrNull() ?: 0
        val tail = payload.copyOfRange(start, payload.size)
        exchange.responseHeaders.add("Content-Range", "bytes $start-${payload.size - 1}/${payload.size}")
        exchange.sendResponseHeaders(206, tail.size.toLong())
        exchange.responseBody.use { out ->
          out.write(tail)
          out.flush()
        }
      }
    }
    server.start()
    val tmpDir = Files.createTempDirectory("ruhi_glm_resume").toFile()
    try {
      val port = server.address.port
      val manifest =
        GlmManifest(
          schemaVersion = 1,
          glmVersion = "1.0.0",
          minGlmVersion = "1.0.0",
          releaseTag = "glm-v1.0.0",
          packZipFilename = "",
          downloadBaseUrl = "http://127.0.0.1:$port",
          files = listOf(GlmFileSpec("rlnm_zh_tw.bin", payload.size.toLong(), sha256Bytes(payload))),
        )
      val res =
        AndroidGlmManager.downloadAndInstallCore(
          dataDir = tmpDir,
          manifest = manifest,
          networkGuard = {},
          isCancelled = { false },
          onProgress = {},
          retryBackoffMs = longArrayOf(10L, 10L, 10L),
        )
      assertTrue("resume download should succeed: ${res.exceptionOrNull()}", res.isSuccess)
      assertEquals(2, reqCount.get())
      assertEquals("bytes=$half-", secondRange.get())
      assertEquals(sha256Bytes(payload), AndroidGlmManager.sha256File(File(tmpDir, "rlnm_zh_tw.bin")))
      assertEquals(GlmStatusKind.UP_TO_DATE, AndroidGlmManager.inspectStatus(tmpDir, manifest).status)
    } finally {
      server.stop(0)
      tmpDir.deleteRecursively()
    }
  }

  @Test
  fun testHttp200FallbackOverwritesWithoutDoubling() {
    val payload = ByteArray(512) { i -> ((i * 19 + 5) and 0xFF).toByte() }
    val seenRange = AtomicReference<String?>(null)
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/rlnm_zh_tw.bin") { exchange ->
      seenRange.set(exchange.requestHeaders.getFirst("Range"))
      // 模擬不支援 Range 的伺服器直接回傳 200 完整檔案
      exchange.sendResponseHeaders(200, payload.size.toLong())
      exchange.responseBody.use { out ->
        out.write(payload)
        out.flush()
      }
    }
    server.start()
    val tmpDir = Files.createTempDirectory("ruhi_glm_200fb").toFile()
    try {
      File(tmpDir, "rlnm_zh_tw.bin.part").writeBytes(payload.copyOfRange(0, 128))
      val port = server.address.port
      val manifest =
        GlmManifest(
          schemaVersion = 1,
          glmVersion = "1.0.0",
          minGlmVersion = "1.0.0",
          releaseTag = "glm-v1.0.0",
          packZipFilename = "",
          downloadBaseUrl = "http://127.0.0.1:$port",
          files = listOf(GlmFileSpec("rlnm_zh_tw.bin", payload.size.toLong(), sha256Bytes(payload))),
        )
      val res =
        AndroidGlmManager.downloadAndInstallCore(
          dataDir = tmpDir,
          manifest = manifest,
          networkGuard = {},
          isCancelled = { false },
          onProgress = {},
          retryBackoffMs = longArrayOf(10L),
        )
      assertTrue("200 fallback should succeed: ${res.exceptionOrNull()}", res.isSuccess)
      assertEquals("bytes=128-", seenRange.get())
      val outFile = File(tmpDir, "rlnm_zh_tw.bin")
      assertEquals(payload.size.toLong(), outFile.length())
      assertEquals(sha256Bytes(payload), AndroidGlmManager.sha256File(outFile))
    } finally {
      server.stop(0)
      tmpDir.deleteRecursively()
    }
  }

  @Test
  fun testPauseCancelPreservesPartialFileForResume() {
    val payload = ByteArray(256 * 1024) { i -> ((i * 31 + 7) and 0xFF).toByte() }
    val paused = java.util.concurrent.atomic.AtomicBoolean(false)
    val seenSecondRange = AtomicReference<String?>(null)
    val reqCount = AtomicInteger(0)

    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/rlnm_zh_tw.bin") { exchange ->
      val n = reqCount.incrementAndGet()
      val range = exchange.requestHeaders.getFirst("Range")
      if (n == 1) {
        exchange.sendResponseHeaders(200, payload.size.toLong())
        exchange.responseBody.use { out ->
          val chunk = 64 * 1024
          out.write(payload, 0, chunk)
          out.flush()
          Thread.sleep(150)
          out.write(payload, chunk, payload.size - chunk)
          out.flush()
        }
      } else {
        seenSecondRange.set(range)
        val start = range?.removePrefix("bytes=")?.substringBefore('-')?.toIntOrNull() ?: 0
        val tail = payload.copyOfRange(start, payload.size)
        exchange.responseHeaders.add("Content-Range", "bytes $start-${payload.size - 1}/${payload.size}")
        exchange.sendResponseHeaders(206, tail.size.toLong())
        exchange.responseBody.use { out ->
          out.write(tail)
          out.flush()
        }
      }
    }
    server.start()
    val tmpDir = Files.createTempDirectory("ruhi_glm_pause").toFile()
    try {
      val port = server.address.port
      val manifest =
        GlmManifest(
          schemaVersion = 1,
          glmVersion = "1.0.0",
          minGlmVersion = "1.0.0",
          releaseTag = "glm-v1.0.0",
          packZipFilename = "",
          downloadBaseUrl = "http://127.0.0.1:$port",
          files = listOf(GlmFileSpec("rlnm_zh_tw.bin", payload.size.toLong(), sha256Bytes(payload))),
        )
      val r1 =
        AndroidGlmManager.downloadAndInstallCore(
          dataDir = tmpDir,
          manifest = manifest,
          networkGuard = {},
          isCancelled = { paused.get() },
          onProgress = { p -> if (p.fileDownloaded > 0L) paused.set(true) },
          retryBackoffMs = longArrayOf(10L),
        )
      assertTrue("first download should pause", r1.isFailure)
      val partialAfterPause = AndroidGlmManager.partialBytesInDir(tmpDir, manifest)
      assertTrue("partial file must be preserved on pause (got $partialAfterPause)", partialAfterPause > 0L)
      assertTrue("partial must be less than full payload", partialAfterPause < payload.size.toLong())

      val r2 =
        AndroidGlmManager.downloadAndInstallCore(
          dataDir = tmpDir,
          manifest = manifest,
          networkGuard = {},
          isCancelled = { false },
          onProgress = {},
          retryBackoffMs = longArrayOf(10L),
        )
      assertTrue("second download should resume and succeed: ${r2.exceptionOrNull()}", r2.isSuccess)
      assertEquals("bytes=$partialAfterPause-", seenSecondRange.get())
      assertEquals(sha256Bytes(payload), AndroidGlmManager.sha256File(File(tmpDir, "rlnm_zh_tw.bin")))
    } finally {
      server.stop(0)
      tmpDir.deleteRecursively()
    }
  }
}
