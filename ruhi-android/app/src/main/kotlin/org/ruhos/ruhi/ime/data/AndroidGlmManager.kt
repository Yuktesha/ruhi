package org.ruhos.ruhi.ime.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import java.io.EOFException
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.time.Instant
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONArray
import org.json.JSONObject
import org.ruhos.ruhi.ime.config.RuhiPrefs

data class GlmFileSpec(
  val name: String,
  val size: Long,
  val sha256: String,
)

data class GlmManifest(
  val schemaVersion: Int,
  val glmVersion: String,
  val minGlmVersion: String,
  val releaseTag: String,
  val packZipFilename: String,
  val downloadBaseUrl: String,
  val files: List<GlmFileSpec>,
) {
  val totalBytes: Long
    get() = files.sumOf { it.size }
}

enum class GlmStatusKind {
  UP_TO_DATE,
  MISSING,
  OUTDATED,
  UPDATE_AVAILABLE,
}

data class GlmCheckReport(
  val status: GlmStatusKind,
  val isUsable: Boolean,
  val needsInstallOrUpgrade: Boolean,
  val installedVersion: String?,
  val expectedVersion: String,
  val minVersion: String,
  val presentFiles: Int,
  val totalFiles: Int,
  val totalInstalledBytes: Long,
  val missingFiles: List<String>,
  val downloadBytes: Long,
  val downloadBaseUrl: String,
  val releaseTag: String,
)

data class GlmDownloadProgress(
  val fileIndex: Int,
  val totalFiles: Int,
  val fileName: String,
  val fileDownloaded: Long,
  val fileTotal: Long,
  val overallDownloaded: Long,
  val overallTotal: Long,
)

internal class HttpStatusException(val code: Int, message: String) : IOException(message)

object AndroidGlmManager {
  const val MANIFEST_FILENAME = "glm_manifest.json"
  const val INSTALLED_STATE_FILENAME = "glm_installed.json"
  private const val MAX_REDIRECTS = 6
  private const val MAX_RETRIES = 3
  private val RETRY_BACKOFF_MS = longArrayOf(1500L, 3000L, 5000L)
  private const val CONNECT_TIMEOUT_MS = 15_000
  private const val READ_TIMEOUT_MS = 30_000
  private const val BUFFER_BYTES = 64 * 1024

  private val FALLBACK_MANIFEST =
    GlmManifest(
      schemaVersion = 1,
      glmVersion = "1.0.0",
      minGlmVersion = "1.0.0",
      releaseTag = "glm-v1.0.0",
      packZipFilename = "RuhI_GLMs_zh_tw_v1.0.0.zip",
      downloadBaseUrl = "https://github.com/Yuktesha/ruhi/releases/download/glm-v1.0.0",
      files =
        listOf(
          GlmFileSpec(
            name = "rlnm_zh_tw.bin",
            size = 105_235_048L,
            sha256 = "0a76c67103dea11544dfa2bb93fe11d21ae2fc8d7d0d8465dedbeeef3f6ebfc9",
          ),
          GlmFileSpec(
            name = "rlnm_zh_tw_r2l.bin",
            size = 105_235_048L,
            sha256 = "b58f7fe9693fb576e56669e47d24c3f3ce3fdf963f88f4a481cb8588eef2ed93",
          ),
          GlmFileSpec(
            name = "bisem_zh_tw.glmb",
            size = 73_635_648L,
            sha256 = "032fde30dc21967046eda82903649200346b598e77160754eba3c832ca5d5eb8",
          ),
        ),
    )

  /** 比較點分語意版本號（忽略前導 v/V），回傳負數/0/正數。 */
  fun compareSemver(a: String, b: String): Int {
    fun parseParts(s: String): List<Long> {
      val trimmed = s.trim().trimStart('v', 'V')
      if (trimmed.isEmpty()) return listOf(0L)
      return trimmed.split('.').map { seg ->
        seg.takeWhile { it.isDigit() }.toLongOrNull() ?: 0L
      }
    }
    val pa = parseParts(a)
    val pb = parseParts(b)
    val n = maxOf(pa.size, pb.size)
    for (i in 0 until n) {
      val va = pa.getOrElse(i) { 0L }
      val vb = pb.getOrElse(i) { 0L }
      if (va != vb) return va.compareTo(vb)
    }
    return 0
  }

  fun parseManifest(jsonStr: String): GlmManifest {
    val obj = JSONObject(jsonStr.removePrefix("\uFEFF"))
    val filesArr = obj.optJSONArray("files") ?: JSONArray()
    val files = ArrayList<GlmFileSpec>(filesArr.length())
    for (i in 0 until filesArr.length()) {
      val f = filesArr.getJSONObject(i)
      files.add(
        GlmFileSpec(
          name = f.getString("name"),
          size = f.optLong("size", 0L),
          sha256 = f.optString("sha256", "").lowercase(),
        )
      )
    }
    return GlmManifest(
      schemaVersion = obj.optInt("schema_version", 1),
      glmVersion = obj.optString("glm_version", "1.0.0"),
      minGlmVersion = obj.optString("min_glm_version", obj.optString("glm_version", "1.0.0")),
      releaseTag = obj.optString("release_tag", "glm-v1.0.0"),
      packZipFilename = obj.optString("pack_zip_filename", ""),
      downloadBaseUrl = obj.optString("download_base_url", "").trimEnd('/'),
      files = files,
    )
  }

  fun loadManifest(dataDir: File): GlmManifest {
    val f = File(dataDir, MANIFEST_FILENAME)
    if (f.isFile) {
      try {
        val parsed = parseManifest(f.readText(Charsets.UTF_8))
        if (parsed.files.isNotEmpty()) return parsed
      } catch (_: Throwable) {
      }
    }
    return FALLBACK_MANIFEST
  }

  fun loadManifest(context: Context): GlmManifest {
    val dataDir = RuhiAssetManager.getDataDir(context)
    val local = File(dataDir, MANIFEST_FILENAME)
    if (local.isFile) {
      try {
        val parsed = parseManifest(local.readText(Charsets.UTF_8))
        if (parsed.files.isNotEmpty()) return parsed
      } catch (_: Throwable) {
      }
    }
    try {
      val raw =
        context.assets.open("ruhi_data/$MANIFEST_FILENAME").bufferedReader(Charsets.UTF_8).use {
          it.readText()
        }
      val parsed = parseManifest(raw)
      if (parsed.files.isNotEmpty()) return parsed
    } catch (_: Throwable) {
    }
    return FALLBACK_MANIFEST
  }

  /** 計算目前已下載完成之有效模型檔與合法 `.part` 暫存檔總位元組數（供斷點續傳進度顯示）。 */
  fun partialBytesInDir(dataDir: File, manifest: GlmManifest = loadManifest(dataDir)): Long {
    var total = 0L
    for (spec in manifest.files) {
      val target = File(dataDir, spec.name)
      val part = File(dataDir, "${spec.name}.part")
      if (target.isFile && (spec.size <= 0L || target.length() == spec.size)) {
        total += target.length()
      } else if (part.isFile) {
        val len = part.length()
        if (len > 0L && (spec.size <= 0L || len <= spec.size)) {
          total += len
        }
      }
    }
    return total
  }

  /** 純 JVM 狀態檢查（供 Android 執行期與單元測試共用）。 */
  fun inspectStatus(dataDir: File, manifest: GlmManifest = loadManifest(dataDir)): GlmCheckReport {
    val stateFile = File(dataDir, INSTALLED_STATE_FILENAME)
    val installedVerFromState: String? =
      if (stateFile.isFile) {
        try {
          val obj = JSONObject(stateFile.readText(Charsets.UTF_8).removePrefix("\uFEFF"))
          obj.optString("glm_version", "").takeIf { it.isNotBlank() }
        } catch (_: Throwable) {
          null
        }
      } else {
        null
      }

    var presentFiles = 0
    var totalInstalledBytes = 0L
    val missingFiles = mutableListOf<String>()
    var downloadBytes = 0L

    for (spec in manifest.files) {
      val p = File(dataDir, spec.name)
      val ok =
        if (p.isFile) {
          val len = p.length()
          val sizeOk = if (spec.size > 0L) len == spec.size else len > 0L
          if (sizeOk) {
            totalInstalledBytes += len
            true
          } else {
            false
          }
        } else {
          false
        }
      if (ok) {
        presentFiles += 1
      } else {
        missingFiles.add(spec.name)
        downloadBytes += spec.size
      }
    }

    val effectiveInstalledVer: String? =
      if (missingFiles.isNotEmpty()) {
        installedVerFromState
      } else {
        installedVerFromState ?: manifest.glmVersion
      }

    val status: GlmStatusKind =
      when {
        missingFiles.isNotEmpty() -> GlmStatusKind.MISSING
        effectiveInstalledVer == null -> GlmStatusKind.MISSING
        compareSemver(effectiveInstalledVer, manifest.minGlmVersion) < 0 -> GlmStatusKind.OUTDATED
        compareSemver(effectiveInstalledVer, manifest.glmVersion) < 0 -> GlmStatusKind.UPDATE_AVAILABLE
        else -> GlmStatusKind.UP_TO_DATE
      }

    // 雙門檻相容策略：UPDATE_AVAILABLE 代表舊版仍高於 min_glm_version，維持可用並溫和提示更新
    val isUsable = status == GlmStatusKind.UP_TO_DATE || status == GlmStatusKind.UPDATE_AVAILABLE
    val needsInstallOrUpgrade = status == GlmStatusKind.MISSING || status == GlmStatusKind.OUTDATED

    return GlmCheckReport(
      status = status,
      isUsable = isUsable,
      needsInstallOrUpgrade = needsInstallOrUpgrade,
      installedVersion = effectiveInstalledVer,
      expectedVersion = manifest.glmVersion,
      minVersion = manifest.minGlmVersion,
      presentFiles = presentFiles,
      totalFiles = manifest.files.size,
      totalInstalledBytes = totalInstalledBytes,
      missingFiles = missingFiles,
      downloadBytes = downloadBytes,
      downloadBaseUrl = manifest.downloadBaseUrl,
      releaseTag = manifest.releaseTag,
    )
  }

  /** 串流計算檔案 SHA-256（小寫 hex，64 KiB 分塊）。 */
  fun sha256File(file: File): String {
    val digest = MessageDigest.getInstance("SHA-256")
    val buf = ByteArray(BUFFER_BYTES)
    FileInputStream(file).use { input ->
      while (true) {
        val n = input.read(buf)
        if (n <= 0) break
        digest.update(buf, 0, n)
      }
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
  }

  fun isWifiOrUnmetered(context: Context): Boolean {
    val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
      ?: return false
    val network = cm.activeNetwork ?: return false
    val caps = cm.getNetworkCapabilities(network) ?: return false
    if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return false
    return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
      caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ||
      caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
  }

  fun downloadAndInstall(
    context: Context,
    dataDir: File,
    manifest: GlmManifest,
    wifiOnly: Boolean,
    isCancelled: () -> Boolean,
    onProgress: (GlmDownloadProgress) -> Unit,
  ): Result<Unit> =
    downloadAndInstallCore(
      dataDir = dataDir,
      manifest = manifest,
      networkGuard = {
        if (wifiOnly && !isWifiOrUnmetered(context)) {
          throw IllegalStateException("目前已啟用「僅於 Wi-Fi 環境下載」，請先連線 Wi-Fi 或關閉該限制後重試。")
        }
      },
      isCancelled = isCancelled,
      onProgress = onProgress,
    )

  internal fun downloadAndInstallCore(
    dataDir: File,
    manifest: GlmManifest,
    networkGuard: () -> Unit,
    isCancelled: () -> Boolean,
    onProgress: (GlmDownloadProgress) -> Unit,
    retryBackoffMs: LongArray = RETRY_BACKOFF_MS,
  ): Result<Unit> {
    try {
      networkGuard()
    } catch (t: Throwable) {
      return Result.failure(t)
    }
    if (!dataDir.exists() && !dataDir.mkdirs()) {
      return Result.failure(IllegalStateException("無法建立模型資料目錄：${dataDir.absolutePath}"))
    }
    val baseUrl = manifest.downloadBaseUrl.trimEnd('/')
    if (baseUrl.isEmpty() || manifest.files.isEmpty()) {
      return Result.failure(IllegalStateException("模型下載清單無效或缺少網址。"))
    }

    val overallTotal = manifest.files.sumOf { it.size.coerceAtLeast(0L) }
    var completedBefore = 0L
    val recordsObj = JSONObject()

    return try {
      manifest.files.forEachIndexed { idx, spec ->
        if (isCancelled()) throw InterruptedException("使用者已取消下載")
        val target = File(dataDir, spec.name)
        val part = File(dataDir, "${spec.name}.part")

        val alreadyValid =
          target.isFile &&
            (spec.size <= 0L || target.length() == spec.size) &&
            (spec.sha256.isBlank() || sha256File(target).equals(spec.sha256, ignoreCase = true))

        if (alreadyValid) {
          val rec =
            JSONObject()
              .put("size", target.length())
              .put("sha256", spec.sha256.ifBlank { sha256File(target) })
          recordsObj.put(spec.name, rec)
          completedBefore += spec.size.coerceAtLeast(target.length())
          onProgress(
            GlmDownloadProgress(
              fileIndex = idx + 1,
              totalFiles = manifest.files.size,
              fileName = spec.name,
              fileDownloaded = target.length(),
              fileTotal = spec.size.coerceAtLeast(target.length()),
              overallDownloaded = completedBefore,
              overallTotal = overallTotal.coerceAtLeast(completedBefore),
            )
          )
          return@forEachIndexed
        }

        val urlStr = "$baseUrl/${spec.name}"
        var attempt = 0
        while (true) {
          try {
            if (isCancelled()) throw InterruptedException("使用者已取消下載")
            if (attempt > 0) networkGuard()

            downloadSingleWithRedirects(
              urlStr = urlStr,
              destPart = part,
              expectedSize = spec.size,
              isCancelled = isCancelled,
            ) { fileBytes, fileTotal ->
              val effTotal = if (fileTotal > 0L) fileTotal else spec.size
              onProgress(
                GlmDownloadProgress(
                  fileIndex = idx + 1,
                  totalFiles = manifest.files.size,
                  fileName = spec.name,
                  fileDownloaded = fileBytes,
                  fileTotal = effTotal,
                  overallDownloaded = completedBefore + fileBytes,
                  overallTotal = overallTotal.coerceAtLeast(completedBefore + fileBytes),
                )
              )
            }

            if (spec.size > 0L && part.length() != spec.size) {
              if (part.length() < spec.size) {
                throw EOFException("${spec.name} 連線提早中斷（已下載 ${part.length()} / ${spec.size} bytes）")
              }
              part.delete()
              throw IllegalStateException(
                "${spec.name} 檔案大小不符（預期 ${spec.size}，實際 ${part.length()}）"
              )
            }
            val actualHash = sha256File(part)
            if (spec.sha256.isNotBlank() && !actualHash.equals(spec.sha256, ignoreCase = true)) {
              part.delete()
              throw IllegalStateException("${spec.name} SHA-256 校驗失敗，已自動捨棄損毀檔案。")
            }

            if (!part.renameTo(target)) {
              part.copyTo(target, overwrite = true)
              part.delete()
            }
            recordsObj.put(
              spec.name,
              JSONObject().put("size", target.length()).put("sha256", actualHash),
            )
            completedBefore += target.length()
            break
          } catch (e: InterruptedException) {
            throw e
          } catch (e: HttpStatusException) {
            val retryableHttp = e.code == 416 || e.code == 429 || e.code >= 500
            if (!retryableHttp || attempt >= MAX_RETRIES) {
              throw e
            }
            if (e.code == 416 && part.exists()) {
              part.delete()
            }
            val waitMs = retryBackoffMs.getOrElse(attempt) { retryBackoffMs.lastOrNull() ?: 1500L }
            attempt += 1
            sleepCancellable(waitMs, isCancelled)
          } catch (e: IOException) {
            if (attempt >= MAX_RETRIES) {
              throw e
            }
            val waitMs = retryBackoffMs.getOrElse(attempt) { retryBackoffMs.lastOrNull() ?: 1500L }
            attempt += 1
            sleepCancellable(waitMs, isCancelled)
          }
        }
      }

      val stateJson =
        JSONObject()
          .put("glm_version", manifest.glmVersion)
          .put("release_tag", manifest.releaseTag)
          .put("installed_at", Instant.now().toString())
          .put("files", recordsObj)
          .toString(2) + "\n"
      writeFileAtomic(File(dataDir, INSTALLED_STATE_FILENAME), stateJson)

      Result.success(Unit)
    } catch (e: InterruptedException) {
      // 暫停或取消時保留 .part 暫存檔，下次點擊「繼續下載」即可從斷點續傳
      val cachedBytes = partialBytesInDir(dataDir, manifest)
      val msg =
        if (cachedBytes > 0L) {
          val cachedMb = cachedBytes / (1024.0 * 1024.0)
          "已暫停下載（已保留 ${"%.1f".format(cachedMb)} MB 進度，點擊「繼續下載」即可從斷點續傳）"
        } else {
          "已暫停下載"
        }
      Result.failure(InterruptedException(msg))
    } catch (t: Throwable) {
      // 網路錯誤保留 .part 暫存檔，讓使用者再次點擊時直接從斷點續傳
      val hasPartial = partialBytesInDir(dataDir, manifest) > 0L
      val msg =
        if (hasPartial && t is IOException) {
          "${t.message ?: "下載中斷"}（已保留下載進度，再次點擊即可從斷點續傳）"
        } else {
          t.message ?: "下載失敗"
        }
      Result.failure(IllegalStateException(msg, t))
    }
  }

  private fun sleepCancellable(waitMs: Long, isCancelled: () -> Boolean) {
    var remaining = waitMs.coerceAtLeast(0L)
    while (remaining > 0L) {
      if (isCancelled()) throw InterruptedException("使用者已取消下載")
      val step = minOf(remaining, 150L)
      Thread.sleep(step)
      remaining -= step
    }
  }

  private fun parseContentRangeTotal(header: String?): Long? {
    if (header.isNullOrBlank()) return null
    val slash = header.lastIndexOf('/')
    if (slash < 0 || slash + 1 >= header.length) return null
    return header.substring(slash + 1).trim().toLongOrNull()
  }

  private fun downloadSingleWithRedirects(
    urlStr: String,
    destPart: File,
    expectedSize: Long,
    isCancelled: () -> Boolean,
    onBytes: (Long, Long) -> Unit,
  ) {
    if (destPart.isFile) {
      val existingLen = destPart.length()
      if (expectedSize > 0L && existingLen > expectedSize) {
        destPart.delete()
      } else if (expectedSize > 0L && existingLen == expectedSize) {
        onBytes(existingLen, expectedSize)
        return
      }
    }
    val existingBytes = if (destPart.isFile) destPart.length() else 0L

    var currentUrl = urlStr
    var conn: HttpURLConnection? = null
    try {
      var redirects = 0
      var responseCode: Int
      while (true) {
        if (isCancelled()) throw InterruptedException("使用者已取消下載")
        val c = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
          instanceFollowRedirects = false
          connectTimeout = CONNECT_TIMEOUT_MS
          readTimeout = READ_TIMEOUT_MS
          requestMethod = "GET"
          setRequestProperty("User-Agent", "RuhI-Android-IME/1.0")
          setRequestProperty("Accept-Encoding", "identity")
          if (existingBytes > 0L) {
            setRequestProperty("Range", "bytes=$existingBytes-")
          }
        }
        conn = c
        responseCode = c.responseCode
        if (responseCode in listOf(301, 302, 303, 307, 308)) {
          val loc = c.getHeaderField("Location")
            ?: throw HttpStatusException(responseCode, "伺服器重導向缺少 Location（HTTP $responseCode）")
          c.disconnect()
          conn = null
          redirects += 1
          if (redirects > MAX_REDIRECTS) {
            throw IOException("下載重導向次數過多（>$MAX_REDIRECTS）")
          }
          currentUrl = URL(URL(currentUrl), loc).toString()
          continue
        }
        if (responseCode == HttpURLConnection.HTTP_PARTIAL || responseCode == HttpURLConnection.HTTP_OK) {
          break
        }
        if (responseCode == 416) {
          if (destPart.exists()) destPart.delete()
          throw HttpStatusException(416, "續傳範圍不符（HTTP 416），將自動重新下載")
        }
        throw HttpStatusException(responseCode, "下載失敗：HTTP $responseCode（$urlStr）")
      }

      val activeConn = conn
      val resuming = responseCode == HttpURLConnection.HTTP_PARTIAL && existingBytes > 0L
      val bodyLen = activeConn.contentLengthLong
      val contentTotal =
        if (resuming) {
          parseContentRangeTotal(activeConn.getHeaderField("Content-Range"))
            ?: if (bodyLen > 0L) existingBytes + bodyLen else expectedSize
        } else {
          if (bodyLen > 0L) bodyLen else expectedSize
        }

      val buf = ByteArray(BUFFER_BYTES)
      var totalRead = if (resuming) existingBytes else 0L
      var lastEmitMs = 0L
      if (resuming) {
        onBytes(totalRead, contentTotal)
      }
      activeConn.inputStream.use { input ->
        FileOutputStream(destPart, resuming).use { output ->
          while (true) {
            if (isCancelled()) throw InterruptedException("使用者已取消下載")
            val n = input.read(buf)
            if (n <= 0) break
            output.write(buf, 0, n)
            totalRead += n
            val now = System.currentTimeMillis()
            if (now - lastEmitMs >= 120L) {
              lastEmitMs = now
              onBytes(totalRead, contentTotal)
            }
          }
          output.fd.sync()
        }
      }
      onBytes(totalRead, contentTotal)
    } finally {
      conn?.disconnect()
    }
  }

  private fun writeFileAtomic(target: File, content: String) {
    val tmp = File(target.parentFile, "${target.name}.tmp")
    tmp.writeText(content, Charsets.UTF_8)
    if (!tmp.renameTo(target)) {
      tmp.copyTo(target, overwrite = true)
      tmp.delete()
    }
  }

  fun deleteInstalledModels(
    dataDir: File,
    manifest: GlmManifest = loadManifest(dataDir),
  ): Long {
    var freed = 0L
    manifest.files.forEach { spec ->
      val f = File(dataDir, spec.name)
      if (f.exists()) {
        freed += f.length()
        f.delete()
      }
      val part = File(dataDir, "${spec.name}.part")
      if (part.exists()) {
        freed += part.length()
        part.delete()
      }
    }
    val stateFile = File(dataDir, INSTALLED_STATE_FILENAME)
    if (stateFile.exists()) {
      freed += stateFile.length()
      stateFile.delete()
    }
    return freed
  }
}

/** Process 層級之 GLMs 下載協調器：短暫切換 App（如查看簡訊認證碼）或旋轉螢幕時不會中斷下載。 */
object GlmDownloadCoordinator {
  data class UiState(
    val downloading: Boolean = false,
    val progress: GlmDownloadProgress? = null,
    val statusMessage: String? = null,
    val completedSeq: Long = 0L,
  )

  private val mainHandler = Handler(Looper.getMainLooper())
  private val executor =
    Executors.newSingleThreadExecutor { r ->
      Thread(r, "ruhi-glm-dl").apply { isDaemon = true }
    }
  private val pauseFlag = AtomicBoolean(false)
  private val listeners = CopyOnWriteArrayList<(UiState) -> Unit>()
  @Volatile private var currentState = UiState()

  fun state(): UiState = currentState

  fun addListener(listener: (UiState) -> Unit) {
    listeners.add(listener)
    mainHandler.post { listener(currentState) }
  }

  fun removeListener(listener: (UiState) -> Unit) {
    listeners.remove(listener)
  }

  private fun publish(next: UiState) {
    currentState = next
    mainHandler.post {
      for (l in listeners) {
        l(next)
      }
    }
  }

  fun clearMessage() {
    if (!currentState.downloading && currentState.statusMessage != null) {
      publish(currentState.copy(statusMessage = null))
    }
  }

  fun pause() {
    if (!currentState.downloading) return
    pauseFlag.set(true)
    publish(currentState.copy(statusMessage = "正在暫停下載（保留已下載進度）…"))
  }

  fun startOrResume(
    context: Context,
    manifest: GlmManifest,
    wifiOnly: Boolean,
  ) {
    if (currentState.downloading) return
    val appCtx = context.applicationContext
    pauseFlag.set(false)
    publish(
      currentState.copy(
        downloading = true,
        progress = null,
        statusMessage = null,
      )
    )
    executor.execute {
      val dataDir = RuhiAssetManager.ensureExtracted(appCtx)
      val res =
        AndroidGlmManager.downloadAndInstall(
          context = appCtx,
          dataDir = dataDir,
          manifest = manifest,
          wifiOnly = wifiOnly,
          isCancelled = { pauseFlag.get() },
          onProgress = { prog ->
            publish(currentState.copy(downloading = true, progress = prog))
          },
        )
      if (res.isSuccess) {
        RuhiPrefs.update(appCtx) {
          it.copy(
            enableNeuralReranker = true,
            glmReloadEpoch = it.glmReloadEpoch + 1L,
          )
        }
        publish(
          UiState(
            downloading = false,
            progress = null,
            statusMessage = "模型下載與 SHA-256 校驗完成，已啟用雙專家語意分析師！",
            completedSeq = currentState.completedSeq + 1L,
          )
        )
      } else {
        publish(
          UiState(
            downloading = false,
            progress = null,
            statusMessage = res.exceptionOrNull()?.message ?: "下載失敗，請稍後再試。",
            completedSeq = currentState.completedSeq + 1L,
          )
        )
      }
    }
  }
}
