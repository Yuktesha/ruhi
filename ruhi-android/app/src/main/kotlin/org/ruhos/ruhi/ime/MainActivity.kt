package org.ruhos.ruhi.ime

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.TextButton
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlin.math.roundToInt
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.config.RuhiPrefs
import org.ruhos.ruhi.ime.data.AndroidGlmManager
import org.ruhos.ruhi.ime.data.GlmDownloadCoordinator
import org.ruhos.ruhi.ime.data.GlmStatusKind
import org.ruhos.ruhi.ime.data.RuhiAssetManager
import org.ruhos.ruhi.ime.service.HardwareKeyboardAppPolicy
import org.ruhos.ruhi.ime.service.HardwareSendStrategy
import org.ruhos.ruhi.ime.ui.DeskDisplayModeResolver
import org.ruhos.ruhi.ime.ui.InputDeskView
import org.ruhos.ruhi.ime.ui.SoftKeyboardView
import org.ruhos.ruhi.ime.ui.theme.Theme

class MainActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    enableEdgeToEdge()
    setContent {
      Theme {
        Surface(
          modifier = Modifier.fillMaxSize(),
          color = MaterialTheme.colorScheme.background,
        ) {
          RuhiSettingsScreen()
        }
      }
    }
  }
}

private fun isRuhiImeEnabled(context: Context): Boolean {
  val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
  return imm.enabledInputMethodList.any { it.packageName == context.packageName }
}

private fun isRuhiImeSelected(context: Context): Boolean {
  val cur = Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
  return cur?.startsWith("${context.packageName}/") == true
}

private enum class SettingsTab(val label: String) {
  SETUP("啟用測試"),
  SOFT_KEYBOARD("軟鍵盤"),
  INPUT_DESK("輸入座"),
  HARDWARE_PREFS("實體偏好"),
  AI_DICT("AI 詞庫"),
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun RuhiSettingsScreen() {
  val context = LocalContext.current
  val lifecycleOwner = LocalLifecycleOwner.current

  var enabled by remember { mutableStateOf(isRuhiImeEnabled(context)) }
  var selected by remember { mutableStateOf(isRuhiImeSelected(context)) }
  var settings by remember { mutableStateOf(RuhiPrefs.load(context)) }
  var selectedTabIndex by rememberSaveable { mutableStateOf(0) }
  var testText by remember { mutableStateOf("") }
  var passwordTest by remember { mutableStateOf("") }
  var userDictText by remember { mutableStateOf(RuhiAssetManager.readUserDict(context)) }
  var quickWord by remember { mutableStateOf("") }
  var quickBpm by remember { mutableStateOf("") }
  var quickAbbrevs by remember { mutableStateOf("") }

  DisposableEffect(lifecycleOwner) {
    val obs = LifecycleEventObserver { _, event ->
      if (event == Lifecycle.Event.ON_RESUME) {
        enabled = isRuhiImeEnabled(context)
        selected = isRuhiImeSelected(context)
        settings = RuhiPrefs.load(context)
      }
    }
    lifecycleOwner.lifecycle.addObserver(obs)
    onDispose { lifecycleOwner.lifecycle.removeObserver(obs) }
  }

  fun updateSettings(transform: (RuhiImeSettings) -> RuhiImeSettings) {
    settings = RuhiPrefs.update(context, transform)
  }

  val appVersion = remember(context) { resolveAppVersionName(context) }
  val tabs = SettingsTab.entries
  val activeTabIdx = selectedTabIndex.coerceIn(tabs.indices)

  Column(
    modifier = Modifier.fillMaxSize().safeDrawingPadding(),
  ) {
    // 精簡常駐頁首
    Row(
      modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
      Surface(
        shape = RoundedCornerShape(8.dp),
        color = Color(0xFFFAF7F2),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
      ) {
        Image(
          painter = painterResource(id = R.drawable.ic_ruhi_logo),
          contentDescription = "RuhI Logo",
          modifier = Modifier.size(34.dp).clip(RoundedCornerShape(8.dp)),
        )
      }
      Column(modifier = Modifier.weight(1f)) {
        Text(
          text = "如喜（RuhI）設定",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.Bold,
          maxLines = 1,
        )
        Text(
          text =
            "v$appVersion · " +
              when {
                selected -> "已啟用使用中"
                enabled -> "已啟用，尚未切換"
                else -> "尚未在系統啟用"
              },
          style = MaterialTheme.typography.bodySmall,
          color =
            if (selected) MaterialTheme.colorScheme.primary
            else MaterialTheme.colorScheme.onSurfaceVariant,
          maxLines = 1,
        )
      }
    }

    // 常駐分頁頁籤列
    PrimaryScrollableTabRow(
      selectedTabIndex = activeTabIdx,
      edgePadding = 0.dp,
    ) {
      tabs.forEachIndexed { idx, tab ->
        Tab(
          selected = activeTabIdx == idx,
          onClick = { selectedTabIndex = idx },
          text = { Text(tab.label, maxLines = 1, softWrap = false) },
        )
      }
    }

    // 分頁內容區
    Column(modifier = Modifier.weight(1f).fillMaxWidth()) {
      when (tabs[activeTabIdx]) {
        SettingsTab.SETUP ->
          SetupAndTestTab(
            enabled = enabled,
            selected = selected,
            testText = testText,
            onTestTextChange = { testText = it },
            passwordTest = passwordTest,
            onPasswordTestChange = { passwordTest = it },
          )
        SettingsTab.SOFT_KEYBOARD ->
          SoftKeyboardTab(
            settings = settings,
            updateSettings = { transform -> updateSettings(transform) },
          )
        SettingsTab.INPUT_DESK ->
          InputDeskTab(
            settings = settings,
            updateSettings = { transform -> updateSettings(transform) },
          )
        SettingsTab.HARDWARE_PREFS ->
          HardwareAndPrefsTab(
            settings = settings,
            updateSettings = { transform -> updateSettings(transform) },
          )
        SettingsTab.AI_DICT ->
          AiAndDictTab(
            settings = settings,
            updateSettings = { transform -> updateSettings(transform) },
            userDictText = userDictText,
            onUserDictTextChange = { userDictText = it },
            quickWord = quickWord,
            onQuickWordChange = { quickWord = it },
            quickBpm = quickBpm,
            onQuickBpmChange = { quickBpm = it },
            quickAbbrevs = quickAbbrevs,
            onQuickAbbrevsChange = { quickAbbrevs = it },
          )
      }
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SetupAndTestTab(
  enabled: Boolean,
  selected: Boolean,
  testText: String,
  onTestTextChange: (String) -> Unit,
  passwordTest: String,
  onPasswordTestChange: (String) -> Unit,
) {
  val context = LocalContext.current
  Column(
    modifier =
      Modifier.fillMaxSize()
        .verticalScroll(rememberScrollState())
        .padding(horizontal = 16.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    // 1. 啟用與切換狀態卡
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
      ) {
        Text(
          text = "步驟一：啟用與切換輸入法",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )
        Text(
          text =
            "目前狀態：" +
              when {
                selected -> "已啟用並設為目前輸入法"
                enabled -> "已啟用，請切換至如喜輸入法"
                else -> "尚未在系統中啟用"
              },
          style = MaterialTheme.typography.bodyMedium,
          color =
            if (selected) MaterialTheme.colorScheme.primary
            else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
          Button(
            onClick = {
              context.startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
            }
          ) {
            Text(if (enabled) "管理系統鍵盤" else "前往啟用如喜")
          }
          OutlinedButton(
            onClick = {
              val imm =
                context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
              imm.showInputMethodPicker()
            }
          ) {
            Text("選擇目前輸入法")
          }
        }
      }
    }

    // 2. 外接鍵盤速查與實機測試區
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
      ) {
        Text(
          text = "步驟二：操作速查與實打測試",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )
        Text(
          text =
            "• 雙組態自動切換：外接鍵盤預設許氏＋浮動座；螢幕軟鍵盤預設大千 41 鍵＋底部連續座（皆可於各分頁自訂）\n" +
              "• 頂部 7 鍵工具列：[九宮] [編輯] [剪貼] [↑頭碼] [↓選字] [Tab] [換行]\n" +
              "• [↑頭碼] 智慧展開：支援二字以上高頻詞（如 ㄋㄏ➔你好、ㄊㄅ➔台北）、剛打過之近期詞置頂與歐文拼寫救援\n" +
              "• [↓選字] 與快選：展開同音字／歐文變音選單，外接鍵盤可用 asdfghjkl 或 1–9 快選（Esc 僅關選單）\n" +
              "• 輔助面板與游標：數值欄自動切九宮格；編輯盤支援選取／全選／剪貼；點擊組字座文字可直接移動游標\n" +
              "• Emoji 與顏文字：輕觸底排 [😊] 開啟 8 大分類表情與經典顏文字（XD / QAQ / Orz），支援最近使用與連續點選\n" +
              "• 中／歐與全半形：單按 Caps Lock（或 Alt + Space／點選底部徽章）切換；Shift + Space 預設禮讓系統\n" +
              "• 歐文與梵語 IAST：空白鍵自動勘誤（按一次退格還原）、Tab 語境聯想、預設啟用梵語縮寫（如 nmsk➔Namaskára）",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        OutlinedTextField(
          value = testText,
          onValueChange = onTestTextChange,
          modifier = Modifier.fillMaxWidth(),
          label = { Text("輸入測試欄（支援螢幕大千／許氏鍵盤與外接實體鍵盤）") },
          minLines = 3,
          maxLines = 5,
        )
        OutlinedTextField(
          value = passwordTest,
          onValueChange = onPasswordTestChange,
          modifier = Modifier.fillMaxWidth(),
          label = { Text("密碼欄直通測試（應自動放行，不攔截組字）") },
          visualTransformation = PasswordVisualTransformation(),
          keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
          singleLine = true,
        )
      }
    }

    Spacer(modifier = Modifier.height(16.dp))
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SoftKeyboardTab(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
) {
  val imeVisible = WindowInsets.ime.getBottom(LocalDensity.current) > 0
  val canPinPreview = LocalConfiguration.current.screenHeightDp >= 560 && !imeVisible
  var previewCollapsed by rememberSaveable { mutableStateOf(false) }

  Column(modifier = Modifier.fillMaxSize()) {
    if (canPinPreview) {
      if (!previewCollapsed) {
        Surface(
          modifier = Modifier.fillMaxWidth(),
          tonalElevation = 2.dp,
        ) {
          Column(modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)) {
            KeycapAppearancePreviewBox(
              settings = settings,
              updateSettings = updateSettings,
              showCaption = false,
              onToggleCollapse = { previewCollapsed = true },
            )
          }
        }
        HorizontalDivider()
      } else {
        Surface(
          modifier = Modifier.fillMaxWidth(),
          tonalElevation = 1.dp,
        ) {
          Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Text(
              text = "整體鍵盤即時預覽（已收合）",
              style = MaterialTheme.typography.labelLarge,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
              modifier = Modifier.weight(1f),
            )
            OutlinedButton(
              contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
              onClick = { previewCollapsed = false },
            ) {
              Text("展開預覽", maxLines = 1, softWrap = false)
            }
          }
        }
        HorizontalDivider()
      }
    }

    Column(
      modifier =
        Modifier.weight(1f)
          .fillMaxWidth()
          .verticalScroll(rememberScrollState())
          .padding(horizontal = 16.dp, vertical = 12.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      if (!canPinPreview && !imeVisible) {
        Card(modifier = Modifier.fillMaxWidth()) {
          Column(modifier = Modifier.padding(14.dp)) {
            KeycapAppearancePreviewBox(
              settings = settings,
              updateSettings = updateSettings,
            )
          }
        }
      }

      // Card A — 鍵面排列、比例與高度
      Card(modifier = Modifier.fillMaxWidth()) {
        Column(
          modifier = Modifier.padding(14.dp),
          verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
          Text(
            text = "鍵面排列、比例與高度",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
          )

          Text("螢幕觸控軟鍵盤中文排列", style = MaterialTheme.typography.labelLarge)
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                "auto" to "✨ 通用自動辨識（通）",
                "standard" to "標準大千（預設）",
                "hsu" to "許氏鍵盤",
                "et26" to "倚天 26 鍵",
                "pinyin" to "漢語／通用拼音",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.softChineseMode == id,
                  onClick = { updateSettings { it.copy(softChineseMode = id) } },
                  label = { Text(label) },
                )
              }
          }

          if (settings.softChineseMode == "auto") {
            Text("「通」螢幕軟鍵盤鍵面", style = MaterialTheme.typography.labelLarge)
            FlowRow(
              horizontalArrangement = Arrangement.spacedBy(8.dp),
              verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
              listOf(
                  RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD to "大千 41 鍵＋QWERTY 副標",
                  RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU to "許氏 26 鍵＋QWERTY 副標",
                )
                .forEach { (id, label) ->
                  FilterChip(
                    selected = settings.softAutoKeyLayout == id,
                    onClick = { updateSettings { it.copy(softAutoKeyLayout = id) } },
                    label = { Text(label) },
                  )
                }
            }
            if (settings.softAutoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD) {
              Text("「通」大千鍵帽雙標方向", style = MaterialTheme.typography.labelLarge)
              FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
              ) {
                listOf(
                    RuhiImeSettings.SOFT_AUTO_CORNER_EN_TOP_LEFT to "左上英文／右下注音（實體比例）",
                    RuhiImeSettings.SOFT_AUTO_CORNER_BOPO_TOP_LEFT to "左上注音／右下英文",
                  )
                  .forEach { (id, label) ->
                    FilterChip(
                      selected = settings.softAutoKeyCornerOrder == id,
                      onClick = { updateSettings { it.copy(softAutoKeyCornerOrder = id) } },
                      label = { Text(label) },
                    )
                  }
              }
            }
            Text(
              text =
                "「通」模式自動開啟中／歐免切換辨識；大千 41 鍵採實體鍵盤階梯比例並於 Z 左側配置 ⇧ Shift（可直接打大寫英文），許氏 26 鍵僅 4 排較省高度，可隨時切換比較手感。",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }

          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "鍵帽英文字體比例：${settings.softAutoEnScalePercent}%",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.softAutoEnScalePercent.toFloat(),
              onValueChange = { raw ->
                val next =
                  ((raw / 5f).roundToInt() * 5).coerceIn(
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
                  )
                if (next != settings.softAutoEnScalePercent) {
                  updateSettings { it.copy(softAutoEnScalePercent = next) }
                }
              },
              valueRange =
                RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT.toFloat()..
                  RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT.toFloat(),
            )
          }
          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "鍵帽注音字體比例：${settings.softAutoBopoScalePercent}%",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.softAutoBopoScalePercent.toFloat(),
              onValueChange = { raw ->
                val next =
                  ((raw / 5f).roundToInt() * 5).coerceIn(
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
                  )
                if (next != settings.softAutoBopoScalePercent) {
                  updateSettings { it.copy(softAutoBopoScalePercent = next) }
                }
              },
              valueRange =
                RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT.toFloat()..
                  RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT.toFloat(),
            )
          }
          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "鍵帽功能鍵字體比例：${settings.softFuncKeyScalePercent}%",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.softFuncKeyScalePercent.toFloat(),
              onValueChange = { raw ->
                val next =
                  ((raw / 5f).roundToInt() * 5).coerceIn(
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT,
                    RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT,
                  )
                if (next != settings.softFuncKeyScalePercent) {
                  updateSettings { it.copy(softFuncKeyScalePercent = next) }
                }
              },
              valueRange =
                RuhiImeSettings.SOFT_KEYCAP_SCALE_MIN_PERCENT.toFloat()..
                  RuhiImeSettings.SOFT_KEYCAP_SCALE_MAX_PERCENT.toFloat(),
            )
          }
          Text(
            text = "上述英文／注音與功能鍵（工具列、底排、編輯面板）字體比例一體適用於所有軟鍵盤模式（通、大千、許氏、倚天、拼音與英文）。",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )

          HorizontalDivider()

          Text("螢幕軟鍵盤按鍵高度", style = MaterialTheme.typography.labelLarge)
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                RuhiImeSettings.SOFT_KB_HEIGHT_COMPACT to "精簡",
                RuhiImeSettings.SOFT_KB_HEIGHT_NORMAL to "標準（預設）",
                RuhiImeSettings.SOFT_KB_HEIGHT_TALL to "加高護眼",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.softKeyboardHeightScale == id,
                  onClick = { updateSettings { it.copy(softKeyboardHeightScale = id) } },
                  label = { Text(label) },
                )
              }
          }
        }
      }

      // Card B — 鍵帽字色與背景色自訂
      Card(modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp)) {
          KeycapColorCustomizationSection(
            settings = settings,
            updateSettings = updateSettings,
          )
        }
      }

      // Card C — 軟鍵盤行為與顯示
      Card(modifier = Modifier.fillMaxWidth()) {
        Column(
          modifier = Modifier.padding(14.dp),
          verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
          Text(
            text = "軟鍵盤行為與顯示",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
          )

          Text("螢幕軟鍵盤顯示策略", style = MaterialTheme.typography.labelLarge)
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                RuhiImeSettings.SOFT_KB_AUTO to "自動（外接鍵盤時隱藏）",
                RuhiImeSettings.SOFT_KB_ALWAYS_SHOW to "永遠顯示",
                RuhiImeSettings.SOFT_KB_ALWAYS_HIDE to "永遠隱藏",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.softKeyboardVisibilityMode == id,
                  onClick = { updateSettings { it.copy(softKeyboardVisibilityMode = id) } },
                  label = { Text(label) },
                )
              }
          }

          Text("鍵盤誤觸容錯模式", style = MaterialTheme.typography.labelLarge)
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_OFF to "關閉",
                RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STANDARD to "標準容錯（預設）",
                RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STRONG to "強力容錯",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.softKeyboardErrorCorrectionMode == id,
                  onClick = { updateSettings { it.copy(softKeyboardErrorCorrectionMode = id) } },
                  label = { Text(label) },
                )
              }
          }
          Text(
            text =
              "依目前注音／拼音／英文拼寫狀態動態擴大合法後續按鍵感應熱區，並啟用雙拇指滾鍵、Enter 組字防誤送與退格鍵兩段防暴衝保護。",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )

          Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(modifier = Modifier.weight(1f)) {
              Text("APP 鎖直向時鍵盤區就地橫轉 90°", style = MaterialTheme.typography.bodyMedium)
              Text(
                "手機橫拿但前景 APP 未跟隨旋轉時，原本的直式鍵盤區就地擴展並將鍵盤與如喜輸入座橫轉 90°",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
            Switch(
              checked = settings.softKeyboardForceRotateLandscape,
              onCheckedChange = { checked ->
                updateSettings { it.copy(softKeyboardForceRotateLandscape = checked) }
              },
            )
          }

          Text("橫屏鍵盤版型", style = MaterialTheme.typography.labelLarge)
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_RIGHT to "左輸入座＋右鍵盤（預設）",
                RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_LEFT to "左鍵盤＋右輸入座",
                RuhiImeSettings.SOFT_KB_LANDSCAPE_SPLIT_FULL to "傳統全寬",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.softKeyboardLandscapeSplitMode == id,
                  onClick = { updateSettings { it.copy(softKeyboardLandscapeSplitMode = id) } },
                  label = { Text(label) },
                )
              }
          }
          Text(
            text =
              "APP 自行轉為橫向時，將半透明鍵盤停靠單側、半透明輸入座置於對側（依目標游標位置向下展開或向上貼邊長出並於滿高時出現捲軸），其餘透明區域維持背景 APP 可閱讀與滑動觸控。",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )

          Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(modifier = Modifier.weight(1f)) {
              Text("螢幕鍵盤自動顯示頭碼聯想詞", style = MaterialTheme.typography.bodyMedium)
              Text(
                "於螢幕鍵盤連續輸入 2 碼以上聲母／韻母（如許氏 in → 愛你、大千 ㄞㄋ → 愛你）時，自動在候選列顯示頭碼聯想詞，點一下即可直出，不按也能照常拼完注音。",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
            Switch(
              checked = settings.softKeyboardAutoHeadcodeCandidates,
              onCheckedChange = { checked ->
                updateSettings { it.copy(softKeyboardAutoHeadcodeCandidates = checked) }
              },
            )
          }

          Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(modifier = Modifier.weight(1f)) {
              Text("觸控按鍵震動回饋", style = MaterialTheme.typography.bodyMedium)
              Text(
                "按壓螢幕軟鍵盤按鍵時觸發微弱觸覺回饋",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
            Switch(
              checked = settings.softKeyboardHapticEnabled,
              onCheckedChange = { checked ->
                updateSettings { it.copy(softKeyboardHapticEnabled = checked) }
              },
            )
          }

          Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(modifier = Modifier.weight(1f)) {
              Text("啟用剪貼簿歷史記錄", style = MaterialTheme.typography.bodyMedium)
              Text(
                "自動保存複製之文字並排除密碼等敏感欄位，支援釘選與一鍵貼上",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
            Switch(
              checked = settings.clipboardHistoryEnabled,
              onCheckedChange = { checked ->
                updateSettings { it.copy(clipboardHistoryEnabled = checked) }
              },
            )
          }
        }
      }

      Spacer(modifier = Modifier.height(16.dp))
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun InputDeskPreviewBlock(
  settings: RuhiImeSettings,
  onToggleCollapse: (() -> Unit)? = null,
) {
  val previewAlpha = (settings.deskOpacityPercent / 100f).coerceIn(0.6f, 1f)
  val previewBadgeSp = 11.5f

  Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Row(
      modifier = Modifier.fillMaxWidth(),
      horizontalArrangement = Arrangement.spacedBy(8.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(
        text = "輸入座即時預覽",
        style = MaterialTheme.typography.labelLarge,
        modifier = Modifier.weight(1f),
      )
      if (onToggleCollapse != null) {
        OutlinedButton(
          contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
          onClick = onToggleCollapse,
        ) {
          Text("收合", maxLines = 1, softWrap = false)
        }
      }
    }

    Surface(
      modifier = Modifier.fillMaxWidth(),
      shape = RoundedCornerShape(14.dp),
      color = Color(0xFF12141A).copy(alpha = previewAlpha),
      border = BorderStroke(1.5.dp, Color(0xFFD2AE6D)),
      tonalElevation = 4.dp,
    ) {
      Column(
        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
      ) {
        AndroidView(
          modifier = Modifier.fillMaxWidth(),
          factory = { ctx ->
            TextView(ctx).apply {
              setTextColor(android.graphics.Color.parseColor("#F6F3EC"))
              setSingleLine(false)
              maxLines = Int.MAX_VALUE
              text = "正在使用如喜輸入座，多行組字清晰好讀。\n所見即所得，行距與實際輸入完全一致。"
            }
          },
          update = { tv ->
            InputDeskView.applyDeskTextTypography(
              textView = tv,
              fontSizeSp = settings.deskFontSizeSp,
              lineSpacingPercent = settings.deskLineSpacingPercent,
            )
          },
        )
        HorizontalDivider(thickness = 1.dp, color = Color(0x8CD2AE6D))
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(6.dp),
          verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
          Surface(
            shape = RoundedCornerShape(8.dp),
            color = Color(0x59D2AE6D),
            border = BorderStroke(1.dp, Color(0xFFD2AE6D)),
          ) {
            Text(
              text = "1 許氏",
              modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
              fontSize = settings.candidateFontSizeSp.sp,
              fontWeight = FontWeight.Bold,
              color = Color.White,
            )
          }
          Surface(
            shape = RoundedCornerShape(8.dp),
            color = Color(0xFF242730),
          ) {
            Text(
              text = "2 序事",
              modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
              fontSize = settings.candidateFontSizeSp.sp,
              color = Color(0xFFF6F3EC),
            )
          }
        }
        HorizontalDivider(thickness = 1.dp, color = Color(0x47D2AE6D))
        Surface(
          modifier = Modifier.fillMaxWidth(),
          shape = RoundedCornerShape(8.dp),
          color = Color(0x2BD2AE6D),
          border = BorderStroke(1.dp, Color(0x78D2AE6D)),
        ) {
          Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 3.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp),
          ) {
            if (settings.isFloatingDesk) {
              Text(
                text = "⋮⋮",
                fontSize = previewBadgeSp.sp,
                fontWeight = FontWeight.Bold,
                color = Color(0xFFD2AE6D),
              )
            }
            Surface(
              shape = RoundedCornerShape(5.dp),
              color = Color(0x4FD2AE6D),
              border = BorderStroke(1.dp, Color(0xFFD2AE6D)),
            ) {
              Text(
                text = "許",
                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                fontSize = previewBadgeSp.sp,
                fontWeight = FontWeight.Bold,
                color = Color(0xFFF3DCAB),
              )
            }
            Surface(
              shape = RoundedCornerShape(5.dp),
              color = Color(0x26D2AE6D),
              border = BorderStroke(1.dp, Color(0x6BD2AE6D)),
            ) {
              Text(
                text = "半",
                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                fontSize = previewBadgeSp.sp,
                color = Color(0xFFE6C98F),
              )
            }
            Spacer(modifier = Modifier.weight(1f))
            Surface(
              shape = RoundedCornerShape(5.dp),
              color = Color(0x4FD2AE6D),
              border = BorderStroke(1.dp, Color(0xFFD2AE6D)),
            ) {
              Text(
                text = "送",
                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                fontSize = previewBadgeSp.sp,
                fontWeight = FontWeight.Bold,
                color = Color(0xFFF3DCAB),
              )
            }
            Surface(
              shape = RoundedCornerShape(5.dp),
              color = Color(0x26D2AE6D),
              border = BorderStroke(1.dp, Color(0x6BD2AE6D)),
            ) {
              Text(
                text = "✕",
                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                fontSize = previewBadgeSp.sp,
                color = Color(0xFFE6C98F),
              )
            }
          }
        }
      }
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun InputDeskTab(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
) {
  val imeVisible = WindowInsets.ime.getBottom(LocalDensity.current) > 0
  val canPinPreview = LocalConfiguration.current.screenHeightDp >= 560 && !imeVisible
  var previewCollapsed by rememberSaveable { mutableStateOf(false) }

  Column(modifier = Modifier.fillMaxSize()) {
    if (canPinPreview) {
      if (!previewCollapsed) {
        Surface(
          modifier = Modifier.fillMaxWidth(),
          tonalElevation = 2.dp,
        ) {
          Column(modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)) {
            InputDeskPreviewBlock(
              settings = settings,
              onToggleCollapse = { previewCollapsed = true },
            )
          }
        }
        HorizontalDivider()
      } else {
        Surface(
          modifier = Modifier.fillMaxWidth(),
          tonalElevation = 1.dp,
        ) {
          Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Text(
              text = "輸入座即時預覽（已收合）",
              style = MaterialTheme.typography.labelLarge,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
              modifier = Modifier.weight(1f),
            )
            OutlinedButton(
              contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
              onClick = { previewCollapsed = false },
            ) {
              Text("展開預覽", maxLines = 1, softWrap = false)
            }
          }
        }
        HorizontalDivider()
      }
    }

    Column(
      modifier =
        Modifier.weight(1f)
          .fillMaxWidth()
          .verticalScroll(rememberScrollState())
          .padding(horizontal = 16.dp, vertical = 12.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      if (!canPinPreview && !imeVisible) {
        Card(modifier = Modifier.fillMaxWidth()) {
          Column(modifier = Modifier.padding(14.dp)) {
            InputDeskPreviewBlock(settings = settings)
          }
        }
      }

      // Card A — 字體、行距與透明度
      Card(modifier = Modifier.fillMaxWidth()) {
        Column(
          modifier = Modifier.padding(14.dp),
          verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
          Text(
            text = "字體、行距與透明度",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
          )

          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "組字輸入座字體大小：${settings.deskFontSizeSp} sp",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.deskFontSizeSp.toFloat(),
              onValueChange = { raw ->
                val next = raw.roundToInt().coerceIn(15, 34)
                if (next != settings.deskFontSizeSp) {
                  updateSettings { it.copy(deskFontSizeSp = next) }
                }
              },
              valueRange = 15f..34f,
              steps = 18,
            )
          }

          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "候選字列字體大小：${settings.candidateFontSizeSp} sp",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.candidateFontSizeSp.toFloat(),
              onValueChange = { raw ->
                val next = raw.roundToInt().coerceIn(13, 30)
                if (next != settings.candidateFontSizeSp) {
                  updateSettings { it.copy(candidateFontSizeSp = next) }
                }
              },
              valueRange = 13f..30f,
              steps = 16,
            )
          }

          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text =
                "組字區行距倍率：${"%.2f".format(settings.deskLineSpacingPercent / 100f)}×（${settings.deskLineSpacingPercent}%）",
              style = MaterialTheme.typography.labelLarge,
            )
            Text(
              text =
                "預設 1.15×（與實際輸入座共用同一組行高引擎，所見即所得）；可於 0.90×～1.60× 自由微調",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Slider(
              value = settings.deskLineSpacingPercent.toFloat(),
              onValueChange = { raw ->
                val next =
                  ((raw / 5f).roundToInt() * 5).coerceIn(
                    RuhiImeSettings.DESK_LINE_SPACING_MIN_PERCENT,
                    RuhiImeSettings.DESK_LINE_SPACING_MAX_PERCENT,
                  )
                if (next != settings.deskLineSpacingPercent) {
                  updateSettings { it.copy(deskLineSpacingPercent = next) }
                }
              },
              valueRange =
                RuhiImeSettings.DESK_LINE_SPACING_MIN_PERCENT.toFloat()..
                  RuhiImeSettings.DESK_LINE_SPACING_MAX_PERCENT.toFloat(),
              steps = 13,
            )
          }

          Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
              text = "輸入座／橫屏鍵盤背景不透明度：${settings.deskOpacityPercent}%",
              style = MaterialTheme.typography.labelLarge,
            )
            Slider(
              value = settings.deskOpacityPercent.toFloat(),
              onValueChange = { raw ->
                val next = raw.roundToInt().coerceIn(60, 100)
                if (next != settings.deskOpacityPercent) {
                  updateSettings { it.copy(deskOpacityPercent = next) }
                }
              },
              valueRange = 60f..100f,
            )
          }
        }
      }

      // Card B — 外接鍵盤輸入座顯示模式
      Card(modifier = Modifier.fillMaxWidth()) {
        Column(
          modifier = Modifier.padding(14.dp),
          verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
          Text(
            text = "外接鍵盤輸入座顯示模式",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
          )

          val isTabletDetected =
            DeskDisplayModeResolver.isTabletOrLargeScreen(
              smallestScreenWidthDp = LocalConfiguration.current.smallestScreenWidthDp,
              isSecondaryDisplay = false,
            )
          Text(
            text =
              if (isTabletDetected) {
                "目前偵測為平板／大螢幕：自動模式採用「浮動模式」"
              } else {
                "目前偵測為手機螢幕：自動模式預設「底部停駐輸入座（最高 35%）」；啟用 APP 感知時，於 Google 文件／Word／Notion 等文書軟體自動切換「游標跟隨」"
              },
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )
          FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
          ) {
            listOf(
                RuhiImeSettings.DESK_MODE_AUTO to "自動偵測（依螢幕／APP 切換）",
                RuhiImeSettings.DESK_MODE_DOCK_BOTTOM to "底部停駐固定區域輸入座",
                RuhiImeSettings.DESK_MODE_CURSOR_FOLLOW to "游標跟隨（智慧浮動）",
                RuhiImeSettings.DESK_MODE_FLOATING to "可拖曳浮動座",
              )
              .forEach { (id, label) ->
                FilterChip(
                  selected = settings.deskDisplayMode == id,
                  onClick = { updateSettings { it.copy(deskDisplayMode = id) } },
                  label = { Text(label) },
                )
              }
          }
          Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
              Text(
                text = "手機外接鍵盤 APP 感知自動切換",
                style = MaterialTheme.typography.bodyMedium,
              )
              Text(
                text =
                  "僅在「自動偵測」生效：文書編輯器（Google 文件、Word、Notion、Obsidian）浮動跟隨游標；聊天與搜尋維持底部停駐，亦可在輸入座按 [浮/底] 記憶個別 APP。",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
            Switch(
              checked = settings.deskAppAwareAutoSwitch,
              onCheckedChange = { checked ->
                updateSettings { it.copy(deskAppAwareAutoSwitch = checked) }
              },
            )
          }
          if (settings.perAppDeskModes.isNotEmpty()) {
            val summary =
              settings.perAppDeskModes.entries.joinToString("、") { (pkg, mode) ->
                val modeLbl =
                  if (mode == RuhiImeSettings.DESK_MODE_DOCK_BOTTOM) "底部停駐" else "浮動"
                "${HardwareKeyboardAppPolicy.shortAppLabel(pkg)}=$modeLbl"
              }
            Text(
              text = "已記憶之個別 APP 顯示模式：$summary",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.primary,
            )
            OutlinedButton(
              onClick = { updateSettings { it.copy(perAppDeskModes = emptyMap()) } },
            ) {
              Text("清除個別 APP 輸入座記憶 (${settings.perAppDeskModes.size})")
            }
          }
        }
      }

      Spacer(modifier = Modifier.height(16.dp))
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HardwareAndPrefsTab(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
) {
  Column(
    modifier =
      Modifier.fillMaxSize()
        .verticalScroll(rememberScrollState())
        .padding(horizontal = 16.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    // Card A — 外接實體鍵盤
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
      ) {
        Text(
          text = "外接實體鍵盤",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )

        Text("外接實體鍵盤中文排列", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              "auto" to "✨ 通用自動辨識（通）",
              "hsu" to "許氏鍵盤（預設）",
              "standard" to "標準大千",
              "et26" to "倚天 26 鍵",
              "pinyin" to "漢語／通用拼音",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.hardwareChineseMode == id,
                onClick = { updateSettings { it.copy(hardwareChineseMode = id) } },
                label = { Text(label) },
              )
            }
        }

        HorizontalDivider()

        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.SpaceBetween,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Column(modifier = Modifier.weight(1f)) {
            Text("Caps Lock 切換中／歐模式", style = MaterialTheme.typography.bodyMedium)
            Text(
              "啟用時會抑制硬體大寫燈號，避免許氏鍵位誤轉大寫",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
          Switch(
            checked = settings.capsLockToggleMode,
            onCheckedChange = { checked ->
              updateSettings { it.copy(capsLockToggleMode = checked) }
            },
          )
        }

        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.SpaceBetween,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Column(modifier = Modifier.weight(1f)) {
            Text("Alt + Space 備用中／歐切換", style = MaterialTheme.typography.bodyMedium)
            Text(
              "部分藍牙鍵盤無獨立 Caps Lock 時的備用組合鍵",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
          Switch(
            checked = settings.altSpaceToggleMode,
            onCheckedChange = { checked ->
              updateSettings { it.copy(altSpaceToggleMode = checked) }
            },
          )
        }

        HorizontalDivider()

        Text("Shift + Space 行為", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              RuhiImeSettings.SHIFT_SPACE_PASSTHROUGH to "禮讓系統（預設）",
              RuhiImeSettings.SHIFT_SPACE_TOGGLE_MODE to "切換中／歐",
              RuhiImeSettings.SHIFT_SPACE_TOGGLE_FULLWIDTH to "切換全／半形",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.shiftSpaceAction == id,
                onClick = { updateSettings { it.copy(shiftSpaceAction = id) } },
                label = { Text(label) },
              )
            }
        }
        if (settings.shiftSpaceAction != RuhiImeSettings.SHIFT_SPACE_PASSTHROUGH) {
          Card(
            colors =
              CardDefaults.cardColors(
                containerColor = MaterialTheme.colorScheme.secondaryContainer
              )
          ) {
            Text(
              text =
                "提醒：Samsung One UI 預設會在系統層攔截 Shift + Space。\n" +
                  "請前往「設定 → 一般管理 → 實體鍵盤 → 變更語言的捷徑」取消勾選 Shift + Space。",
              modifier = Modifier.padding(10.dp),
              style = MaterialTheme.typography.bodySmall,
            )
          }
        }

        HorizontalDivider()

        Text("外接鍵盤送出訊息快捷鍵", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              RuhiImeSettings.HARDWARE_SEND_CTRL_OR_FN_ENTER to "Ctrl+Enter / Fn+Enter〔雙軌預設〕",
              RuhiImeSettings.HARDWARE_SEND_CTRL_ENTER to "僅 Ctrl + Enter",
              RuhiImeSettings.HARDWARE_SEND_FN_ENTER to "僅 Fn + Enter",
              RuhiImeSettings.HARDWARE_SEND_ALT_ENTER to "Alt + Enter",
              RuhiImeSettings.HARDWARE_SEND_SHIFT_ENTER to "Shift + Enter",
              RuhiImeSettings.HARDWARE_SEND_OFF to "關閉",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.hardwareSendShortcut == id,
                onClick = { updateSettings { it.copy(hardwareSendShortcut = id) } },
                label = { Text(label) },
              )
            }
        }
        Spacer(modifier = Modifier.height(6.dp))
        Text("外接鍵盤送出訊號策略（依 APP 自動適配或單 APP 記憶）", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          HardwareSendStrategy.values().forEach { strategy ->
            FilterChip(
              selected = settings.hardwareSendStrategy == strategy.id,
              onClick = { updateSettings { it.copy(hardwareSendStrategy = strategy.id) } },
              label = { Text(strategy.displayLabel) },
            )
          }
        }
        Text(
          text =
            "按下快捷鍵時先送出組字並依策略發送送出訊號（LINE/Threads 自動送 Action；Discord/Slack/Notion/AI 對話自動送 Ctrl+Enter；亦可點輸入座右方 [送:...] 針對目前 APP 獨立切換）。",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (settings.perAppSendStrategies.isNotEmpty()) {
          val summary =
            settings.perAppSendStrategies.entries.joinToString("、") { (pkg, id) ->
              val lbl = HardwareSendStrategy.fromId(id).shortLabel
              "${HardwareKeyboardAppPolicy.shortAppLabel(pkg)}=$lbl"
            }
          Text(
            text = "已記憶之個別 APP 送出策略：$summary",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.primary,
          )
          OutlinedButton(
            onClick = { updateSettings { it.copy(perAppSendStrategies = emptyMap()) } },
          ) {
            Text("清除個別 APP 送出記憶 (${settings.perAppSendStrategies.size})")
          }
        }
      }
    }

    // Card B — 多語與輸入行為偏好
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
      ) {
        Text(
          text = "多語與輸入行為偏好",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )

        Text("韓語鍵盤配置", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              "romaja" to "羅馬拼音 RR〔預設〕",
              "dubeolsik" to "標準兩式 Dubeolsik",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.koreanLayout == id,
                onClick = { updateSettings { it.copy(koreanLayout = id) } },
                label = { Text(label) },
              )
            }
        }

        HorizontalDivider()

        Text("歐文子語言套件", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              "en" to "English (en)",
              "sa_am" to "梵語轉寫 (sa_am)",
              "fr" to "Français (fr)",
              "de" to "Deutsch (de)",
              "es" to "Español (es)",
            )
            .forEach { (code, label) ->
              val checked = settings.westernLanguages.contains(code)
              FilterChip(
                selected = checked,
                onClick = {
                  if (code == "en" && checked && settings.westernLanguages.size <= 1) {
                    return@FilterChip
                  }
                  updateSettings { cur ->
                    val next = cur.westernLanguages.toMutableSet()
                    if (checked) next.remove(code) else next.add(code)
                    if (next.isEmpty()) next.add("en")
                    cur.copy(westernLanguages = next)
                  }
                },
                label = { Text(label) },
              )
            }
        }

        HorizontalDivider()

        Text("候選窗快選鍵", style = MaterialTheme.typography.labelLarge)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          listOf("auto" to "自動（統一許氏 asdfghjkl）", "1234" to "統一數字 1–9")
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.candidateQuickKey == id,
                onClick = { updateSettings { it.copy(candidateQuickKey = id) } },
                label = { Text(label) },
              )
            }
        }

        Text("選字候選排序優先順序（↓）", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              RuhiImeSettings.CANDIDATE_PRIORITY_FREQUENCY to "頻率與近期慣用（預設）",
              RuhiImeSettings.CANDIDATE_PRIORITY_WORD_FIRST to "同音詞優先",
              RuhiImeSettings.CANDIDATE_PRIORITY_CHAR_FIRST to "同音字優先",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.candidatePriority == id,
                onClick = { updateSettings { it.copy(candidatePriority = id) } },
                label = { Text(label) },
              )
            }
        }
        Text(
          text = "三種排序皆支援近期選用的同音字詞自動往前排（類 Gboard），與 Windows／Linux 完全同步。",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Text("許氏半形模式標點", style = MaterialTheme.typography.labelLarge)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          listOf("fullwidth" to "中文全形標點（預設）", "consistent" to "一致性半形標點")
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.halfwidthPunctMode == id,
                onClick = { updateSettings { it.copy(halfwidthPunctMode = id) } },
                label = { Text(label) },
              )
            }
        }

        Text("標點結算模式", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              "C" to "全手動長句〔預設，按 Enter 送出〕",
              "B" to "智慧句末送出〔逗號保留，句末送出〕",
              "A" to "經典即時送出",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.punctuationCommitMode == id,
                onClick = { updateSettings { it.copy(punctuationCommitMode = id) } },
                label = { Text(label) },
              )
            }
        }

        Text("Tab 鍵分工模式", style = MaterialTheme.typography.labelLarge)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          listOf("associative" to "聯想補全優先（預設）", "boundary_cut" to "手動斷詞優先")
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.tabKeyMode == id,
                onClick = { updateSettings { it.copy(tabKeyMode = id) } },
                label = { Text(label) },
              )
            }
        }
      }
    }

    Spacer(modifier = Modifier.height(16.dp))
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AiAndDictTab(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
  userDictText: String,
  onUserDictTextChange: (String) -> Unit,
  quickWord: String,
  onQuickWordChange: (String) -> Unit,
  quickBpm: String,
  onQuickBpmChange: (String) -> Unit,
  quickAbbrevs: String,
  onQuickAbbrevsChange: (String) -> Unit,
) {
  val context = LocalContext.current
  Column(
    modifier =
      Modifier.fillMaxSize()
        .verticalScroll(rememberScrollState())
        .padding(horizontal = 16.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    // 雙專家 AI 語意分析師（GLMs，選配離線加速）
    GlmModelsCard(
      settings = settings,
      updateSettings = updateSettings,
    )

    // 異體雙寫自動記憶（variant_prefs.json）
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
      ) {
        Text(
          text = "異體雙寫自動記憶（variant_prefs.json）",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )

        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.SpaceBetween,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Column(modifier = Modifier.weight(1f)) {
            Text("啟用異體字選字偏好自動記憶", style = MaterialTheme.typography.bodyMedium)
            Text(
              "依平時選字習慣自動記憶異體寫法並於下次輸入優先呈現",
              style = MaterialTheme.typography.bodySmall,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
          Switch(
            checked = settings.variantMemoryEnabled,
            onCheckedChange = { checked ->
              updateSettings { it.copy(variantMemoryEnabled = checked) }
            },
          )
        }

        Text("異體字偏好預設集", style = MaterialTheme.typography.labelLarge)
        FlowRow(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          listOf(
              "general" to "一般自動學習",
              "official_tw" to "公文書正寫（臺北／臺灣／公佈）",
              "custom" to "手動自訂",
            )
            .forEach { (id, label) ->
              FilterChip(
                selected = settings.variantPreset == id,
                onClick = { updateSettings { it.copy(variantPreset = id) } },
                label = { Text(label) },
              )
            }
        }

        Text(
          text = "古文／文言模式（classical_mode）：${settings.classicalMode}（auto 自動偵測｜off 關閉｜explicit 手動切換）",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
      }
    }

    // 個人自訂詞庫編輯區
    Card(modifier = Modifier.fillMaxWidth()) {
      Column(
        modifier = Modifier.padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
      ) {
        Text(
          text = "個人自訂詞庫（user_dict.tsv）",
          style = MaterialTheme.typography.titleMedium,
          fontWeight = FontWeight.SemiBold,
        )
        Text(
          text =
            "格式：「詞彙<Tab>注音[<Tab>權重][<Tab>縮略碼]」。中文詞支援自動注音頭碼（按 [↑頭碼] / ` 快查）；歐文詞可留空注音並設定縮略碼（如 cdr ➔ CorelDRAW），切至歐文模式輸入縮略碼按 Tab 即展開。儲存後下次組字自動熱重載，更新 APK 不會覆蓋此檔。",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
          OutlinedTextField(
            value = quickWord,
            onValueChange = onQuickWordChange,
            label = { Text("詞彙（如 CorelDRAW）") },
            singleLine = true,
            modifier = Modifier.weight(1.2f),
          )
          OutlinedTextField(
            value = quickAbbrevs,
            onValueChange = onQuickAbbrevsChange,
            label = { Text("自訂縮略碼（如 cdr）") },
            singleLine = true,
            modifier = Modifier.weight(1f),
          )
        }
        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalAlignment = Alignment.CenterVertically,
        ) {
          OutlinedTextField(
            value = quickBpm,
            onValueChange = onQuickBpmChange,
            label = { Text("注音（歐文可留空）") },
            singleLine = true,
            modifier = Modifier.weight(1f),
          )
          Button(
            onClick = {
              val w = quickWord.trim()
              if (w.isEmpty()) {
                Toast.makeText(context, "請先輸入詞彙名稱", Toast.LENGTH_SHORT).show()
              } else {
                onUserDictTextChange(
                  RuhiAssetManager.appendQuickUserDictEntry(context, w, quickBpm, quickAbbrevs)
                )
                onQuickWordChange("")
                onQuickBpmChange("")
                onQuickAbbrevsChange("")
                Toast.makeText(context, "已快速加入「$w」並儲存", Toast.LENGTH_SHORT).show()
              }
            }
          ) {
            Text("➕ 快速加入並儲存")
          }
        }
        OutlinedTextField(
          value = userDictText,
          onValueChange = onUserDictTextChange,
          modifier = Modifier.fillMaxWidth(),
          minLines = 4,
          maxLines = 8,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          Button(
            onClick = {
              RuhiAssetManager.writeUserDict(context, userDictText)
              Toast.makeText(context, "已儲存個人詞庫", Toast.LENGTH_SHORT).show()
            }
          ) {
            Text("儲存個人詞庫")
          }
          OutlinedButton(
            onClick = { onUserDictTextChange(RuhiAssetManager.readUserDict(context)) }
          ) {
            Text("重新載入")
          }
        }
      }
    }

    Spacer(modifier = Modifier.height(16.dp))
  }
}

private fun resolveAppVersionName(context: Context): String =
  runCatching {
    val pkgInfo =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        context.packageManager.getPackageInfo(
          context.packageName,
          PackageManager.PackageInfoFlags.of(0),
        )
      } else {
        @Suppress("DEPRECATION")
        context.packageManager.getPackageInfo(context.packageName, 0)
      }
    pkgInfo.versionName?.takeIf { it.isNotBlank() } ?: "0.9.261221.1"
  }.getOrDefault("0.9.261221.1")

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun GlmModelsCard(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
) {
  val context = LocalContext.current
  val lifecycleOwner = LocalLifecycleOwner.current
  val manifest = remember { AndroidGlmManager.loadManifest(context) }
  var report by remember {
    mutableStateOf(AndroidGlmManager.inspectStatus(RuhiAssetManager.getDataDir(context), manifest))
  }
  var partialBytes by remember {
    mutableStateOf(AndroidGlmManager.partialBytesInDir(RuhiAssetManager.getDataDir(context), manifest))
  }
  var dlState by remember { mutableStateOf(GlmDownloadCoordinator.state()) }
  var localMessage by remember { mutableStateOf<String?>(null) }

  DisposableEffect(Unit) {
    val listener: (GlmDownloadCoordinator.UiState) -> Unit = { st ->
      val prevSeq = dlState.completedSeq
      dlState = st
      if (st.completedSeq != prevSeq || !st.downloading) {
        val dataDir = RuhiAssetManager.getDataDir(context)
        report = AndroidGlmManager.inspectStatus(dataDir, manifest)
        partialBytes = AndroidGlmManager.partialBytesInDir(dataDir, manifest)
        if (st.completedSeq != prevSeq) {
          val fresh = RuhiPrefs.load(context)
          updateSettings { fresh }
        }
      }
    }
    GlmDownloadCoordinator.addListener(listener)
    onDispose { GlmDownloadCoordinator.removeListener(listener) }
  }

  DisposableEffect(lifecycleOwner) {
    val obs = LifecycleEventObserver { _, event ->
      if (event == Lifecycle.Event.ON_RESUME) {
        val dataDir = RuhiAssetManager.getDataDir(context)
        report = AndroidGlmManager.inspectStatus(dataDir, manifest)
        partialBytes = AndroidGlmManager.partialBytesInDir(dataDir, manifest)
        dlState = GlmDownloadCoordinator.state()
      }
    }
    lifecycleOwner.lifecycle.addObserver(obs)
    onDispose { lifecycleOwner.lifecycle.removeObserver(obs) }
  }

  DisposableEffect(dlState.downloading) {
    val window = (context as? Activity)?.window
    if (dlState.downloading) {
      window?.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    } else {
      window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
    onDispose {
      window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
  }

  val downloading = dlState.downloading
  val progress = dlState.progress
  val statusMessage = dlState.statusMessage ?: localMessage

  val totalMb = manifest.totalBytes / (1024.0 * 1024.0)
  val installedMb = report.totalInstalledBytes / (1024.0 * 1024.0)

  Card(modifier = Modifier.fillMaxWidth()) {
    Column(
      modifier = Modifier.padding(14.dp),
      verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
      Text(
        text = "雙專家 AI 語意分析師（GLMs，選配離線加速）",
        style = MaterialTheme.typography.titleMedium,
        fontWeight = FontWeight.SemiBold,
      )

      val statusSummary =
        when (report.status) {
          GlmStatusKind.UP_TO_DATE ->
            "已安裝最新相容模型 v${report.installedVersion}（${"%.1f".format(installedMb)} MB，${report.presentFiles}/${report.totalFiles} 檔）。"
          GlmStatusKind.UPDATE_AVAILABLE ->
            "已安裝 v${report.installedVersion}（自動相容運作中），已有新版 v${report.expectedVersion} 可選配更新。"
          GlmStatusKind.OUTDATED ->
            "本機模型版本 v${report.installedVersion} 低於最低需求 v${report.minVersion}，目前自動安全降級為純離線核心引擎，建議更新。"
          GlmStatusKind.MISSING -> {
            if (partialBytes > 0L) {
              val cachedMb = partialBytes / (1024.0 * 1024.0)
              "尚未完成下載（已暫存 ${"%.1f".format(cachedMb)} / ${"%.0f".format(totalMb)} MB，支援斷點續傳；目前使用輕量離線核心引擎）。"
            } else {
              "尚未安裝選配模型（目前使用輕量離線核心引擎，完整運作免下載；如欲啟用需約 ${"%.0f".format(totalMb)} MB）。"
            }
          }
        }

      Text(
        text = statusSummary,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
      )

      val hwInfo =
        remember(context) {
          val cores = Runtime.getRuntime().availableProcessors()
          val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
          val memInfo = ActivityManager.MemoryInfo()
          am?.getMemoryInfo(memInfo)
          val totalRamGb =
            if (memInfo.totalMem > 0L) memInfo.totalMem / (1024.0 * 1024.0 * 1024.0) else 0.0
          val soc =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
              Build.SOC_MODEL.takeIf { it.isNotBlank() && !it.equals("UNKNOWN", ignoreCase = true) }
            } else {
              null
            }
          val deviceLabel = if (soc != null) "${Build.MODEL} / $soc" else Build.MODEL
          val isLowSpec = (totalRamGb in 0.1..5.99) || cores < 6
          Triple(deviceLabel, cores, totalRamGb to isLowSpec)
        }
      val (hwDeviceLabel, hwCores, ramPair) = hwInfo
      val (hwRamGb, hwIsLowSpec) = ramPair
      var showEnableConfirm by remember { mutableStateOf(false) }

      Surface(
        shape = RoundedCornerShape(10.dp),
        color =
          if (hwIsLowSpec) {
            MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.72f)
          } else {
            MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.65f)
          },
        modifier = Modifier.fillMaxWidth(),
      ) {
        Column(
          modifier = Modifier.padding(10.dp),
          verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
          Text(
            text = "本機硬體：$hwDeviceLabel（$hwCores 核心 · ${"%.1f".format(hwRamGb)} GB RAM）",
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            color =
              if (hwIsLowSpec) {
                MaterialTheme.colorScheme.onErrorContainer
              } else {
                MaterialTheme.colorScheme.onSecondaryContainer
              },
          )
          Text(
            text =
              if (hwIsLowSpec) {
                "提醒：本機記憶體或核心數較有限，且手機端目前採純 CPU 離線推論，開啟語意分析師可能造成明顯打字延遲或耗電；建議優先使用內建輕量離線核心。"
              } else {
                "提醒：手機端目前為純 CPU 多執行緒離線推論（尚未啟用行動 GPU 加速），長句輸入時可能較純核心略增延遲與耗電；若覺卡頓可隨時關閉，不影響基礎智慧選字。"
              },
            style = MaterialTheme.typography.bodySmall,
            color =
              if (hwIsLowSpec) {
                MaterialTheme.colorScheme.onErrorContainer
              } else {
                MaterialTheme.colorScheme.onSecondaryContainer
              },
          )
        }
      }

      if (showEnableConfirm) {
        AlertDialog(
          onDismissRequest = { showEnableConfirm = false },
          title = { Text("啟用本機 AI 語意分析師？") },
          text = {
            Text(
              "偵測到：$hwDeviceLabel（$hwCores 核心 · ${"%.1f".format(hwRamGb)} GB RAM）。\n\n" +
                "手機端目前為純 CPU 多執行緒離線推論，長句輸入時可能略增延遲與耗電；若覺得卡頓可隨時關閉。",
            )
          },
          confirmButton = {
            Button(
              onClick = {
                showEnableConfirm = false
                updateSettings { it.copy(enableNeuralReranker = true) }
              },
            ) {
              Text("確定啟用")
            }
          },
          dismissButton = {
            TextButton(onClick = { showEnableConfirm = false }) {
              Text("暫不啟用")
            }
          },
        )
      }

      Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Column(modifier = Modifier.weight(1f)) {
          Text("啟用雙專家語意分析師", style = MaterialTheme.typography.bodyMedium)
          Text(
            "Deep-XL 105M 雙向（ARM64 多執行緒 CPU 離線推論）",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )
        }
        Switch(
          checked = settings.enableNeuralReranker && report.isUsable,
          enabled = report.isUsable && !downloading,
          onCheckedChange = { checked ->
            if (checked) {
              showEnableConfirm = true
            } else {
              updateSettings { it.copy(enableNeuralReranker = false) }
            }
          },
        )
      }

      Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Column(modifier = Modifier.weight(1f)) {
          Text("僅於 Wi-Fi 環境下載模型", style = MaterialTheme.typography.bodyMedium)
          Text(
            "預設開啟，避免消耗行動網路流量",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
          )
        }
        Switch(
          checked = settings.glmWifiOnlyDownload,
          enabled = !downloading,
          onCheckedChange = { checked ->
            updateSettings { it.copy(glmWifiOnlyDownload = checked) }
          },
        )
      }

      if (downloading) {
        val p = progress
        val frac =
          if (p != null && p.overallTotal > 0L) {
            (p.overallDownloaded.toFloat() / p.overallTotal.toFloat()).coerceIn(0f, 1f)
          } else {
            0f
          }
        LinearProgressIndicator(
          progress = { frac },
          modifier = Modifier.fillMaxWidth(),
        )
        Text(
          text =
            if (p != null) {
              "下載中（${p.fileIndex}/${p.totalFiles}）${p.fileName}：${"%.1f".format(p.overallDownloaded / (1024.0 * 1024.0))} / ${"%.1f".format(p.overallTotal / (1024.0 * 1024.0))} MB"
            } else {
              "準備連線下載中…"
            },
          style = MaterialTheme.typography.bodySmall,
        )
      }

      if (!statusMessage.isNullOrBlank()) {
        Text(
          text = statusMessage,
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.primary,
        )
      }

      FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
      ) {
        if (!downloading) {
          val showDownloadBtn = report.status != GlmStatusKind.UP_TO_DATE
          if (showDownloadBtn) {
            val btnLabel =
              when (report.status) {
                GlmStatusKind.MISSING -> {
                  if (partialBytes > 0L) {
                    val cachedMb = partialBytes / (1024.0 * 1024.0)
                    "繼續下載（已暫存 ${"%.1f".format(cachedMb)} / ${"%.0f".format(totalMb)} MB）"
                  } else {
                    "下載雙專家模型 (~${"%.0f".format(totalMb)} MB)"
                  }
                }
                GlmStatusKind.OUTDATED -> "升級必要模型 (~${"%.0f".format(totalMb)} MB)"
                GlmStatusKind.UPDATE_AVAILABLE -> "更新至 v${report.expectedVersion}"
                GlmStatusKind.UP_TO_DATE -> "已是最新版"
              }
            Button(
              onClick = {
                localMessage = null
                GlmDownloadCoordinator.startOrResume(
                  context = context,
                  manifest = manifest,
                  wifiOnly = settings.glmWifiOnlyDownload,
                )
              }
            ) {
              Text(btnLabel)
            }
          }

          if (report.presentFiles > 0 || partialBytes > 0L) {
            OutlinedButton(
              onClick = {
                val dataDir = RuhiAssetManager.getDataDir(context)
                val freed = AndroidGlmManager.deleteInstalledModels(dataDir, manifest)
                report = AndroidGlmManager.inspectStatus(dataDir, manifest)
                partialBytes = AndroidGlmManager.partialBytesInDir(dataDir, manifest)
                GlmDownloadCoordinator.clearMessage()
                updateSettings {
                  it.copy(
                    enableNeuralReranker = false,
                    glmReloadEpoch = it.glmReloadEpoch + 1L,
                  )
                }
                localMessage = "已移除本機模型／暫存，釋放 ${"%.1f".format(freed / (1024.0 * 1024.0))} MB。"
              }
            ) {
              Text(if (report.presentFiles > 0) "移除本機模型（釋放空間）" else "清除下載暫存")
            }
          }
        } else {
          OutlinedButton(
            onClick = {
              GlmDownloadCoordinator.pause()
            }
          ) {
            Text("暫停下載（保留進度）")
          }
        }
      }

      Text(
        text = "下載提示：停留本頁下載期間螢幕會自動保持恆亮；暫時切換 App（如查看簡訊認證碼）會持續下載不重置，就算中斷或暫停也會保留進度，回來點擊「繼續下載」即可從斷點續傳。驗證完成後，日後升級相容版 APK 不會重複下載這 271 MB 模型。",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
      )

      Text(
        text = "隱私說明：預設 100% 離線不連網，僅於手動點擊下載時連線至官方 GitHub Release（${manifest.releaseTag}）並執行 SHA-256 校驗；舊版相容模型仍可繼續運作。",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
      )
    }
  }
}

private fun parseComposeColorOrFallback(hex: String, fallback: Color): Color {
  val norm = RuhiPrefs.normalizeHexColor(hex)
  if (norm.isEmpty()) return fallback
  return try {
    Color(android.graphics.Color.parseColor(norm))
  } catch (_: IllegalArgumentException) {
    fallback
  }
}

private data class KeycapColorPreset(
  val label: String,
  val bgHex: String,
  val toneBgHex: String,
  val enHex: String,
  val bopoHex: String,
)

private data class KeycapColorChannelSpec(
  val shortLabel: String,
  val title: String,
  val currentHex: String,
  val fallbackColor: Color,
  val swatches: List<String>,
  val onPickHex: (String) -> Unit,
)

private class TrueScaleKeyboardPreviewHost(context: Context) : FrameLayout(context) {
  val keyboardView =
    SoftKeyboardView(context) { _, _ -> }.apply {
      setPreviewMode(true)
    }

  init {
    clipChildren = true
    clipToPadding = true
    addView(keyboardView, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
  }

  fun render(settings: RuhiImeSettings) {
    keyboardView.renderState(
      keyboardMode = settings.softChineseMode,
      activeChineseMode = settings.softChineseMode,
      hasBuffer = false,
      settings = settings,
    )
    requestLayout()
  }

  private fun fullWidthPx(availW: Int): Int =
    (resources.configuration.screenWidthDp * resources.displayMetrics.density)
      .roundToInt()
      .coerceAtLeast(availW)
      .coerceAtLeast(1)

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    val availW =
      if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
        fullWidthPx(1)
      } else {
        MeasureSpec.getSize(widthMeasureSpec).coerceAtLeast(1)
      }
    val fullW = fullWidthPx(availW)
    val scale = (availW.toFloat() / fullW.toFloat()).coerceIn(0.45f, 1.0f)
    keyboardView.measure(
      MeasureSpec.makeMeasureSpec(fullW, MeasureSpec.EXACTLY),
      MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
    )
    val scaledH = (keyboardView.measuredHeight * scale).roundToInt().coerceAtLeast(1)
    setMeasuredDimension(availW, scaledH)
  }

  override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
    val availW = (right - left).coerceAtLeast(1)
    val fullW = fullWidthPx(availW)
    val scale = (availW.toFloat() / fullW.toFloat()).coerceIn(0.45f, 1.0f)
    val childH = keyboardView.measuredHeight.coerceAtLeast(1)
    keyboardView.pivotX = 0f
    keyboardView.pivotY = 0f
    keyboardView.scaleX = scale
    keyboardView.scaleY = scale
    keyboardView.layout(0, 0, fullW, childH)
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun KeycapAppearancePreviewBox(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
  showCaption: Boolean = true,
  onToggleCollapse: (() -> Unit)? = null,
) {
  val scaleChanged =
    settings.softAutoEnScalePercent != 100 ||
      settings.softAutoBopoScalePercent != 100 ||
      settings.softFuncKeyScalePercent != 100
  val colorChanged =
    settings.softKeycapBgHex.isNotEmpty() ||
      settings.softKeycapToneBgHex.isNotEmpty() ||
      settings.softKeycapEnColorHex.isNotEmpty() ||
      settings.softKeycapBopoColorHex.isNotEmpty()

  Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    FlowRow(
      modifier = Modifier.fillMaxWidth(),
      horizontalArrangement = Arrangement.spacedBy(6.dp),
      verticalArrangement = Arrangement.spacedBy(4.dp),
      itemVerticalAlignment = Alignment.CenterVertically,
    ) {
      Text(
        text = "整體鍵盤即時預覽",
        style = MaterialTheme.typography.labelLarge,
        maxLines = 1,
        softWrap = false,
      )
      if (scaleChanged) {
        OutlinedButton(
          modifier = Modifier.heightIn(min = 30.dp),
          contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
          onClick = {
            updateSettings {
              it.copy(
                softAutoEnScalePercent = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
                softAutoBopoScalePercent = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
                softFuncKeyScalePercent = RuhiImeSettings.SOFT_KEYCAP_SCALE_DEFAULT_PERCENT,
              )
            }
          },
        ) {
          Text("重設比例", maxLines = 1, softWrap = false)
        }
      }
      if (colorChanged) {
        OutlinedButton(
          modifier = Modifier.heightIn(min = 30.dp),
          contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
          onClick = {
            updateSettings {
              it.copy(
                softKeycapBgHex = "",
                softKeycapToneBgHex = "",
                softKeycapEnColorHex = "",
                softKeycapBopoColorHex = "",
              )
            }
          },
        ) {
          Text("重設配色", maxLines = 1, softWrap = false)
        }
      }
      if (onToggleCollapse != null) {
        OutlinedButton(
          modifier = Modifier.heightIn(min = 30.dp),
          contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
          onClick = onToggleCollapse,
        ) {
          Text("收合", maxLines = 1, softWrap = false)
        }
      }
    }

    if (showCaption) {
      Text(
        text = "1:1 等比還原實際全寬鍵盤；切換排列、高度、字體比例或配色皆即時同步",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
      )
    }

    Surface(
      modifier = Modifier.fillMaxWidth(),
      shape = RoundedCornerShape(10.dp),
      border = BorderStroke(1.dp, Color(0xFF454B59)),
    ) {
      AndroidView(
        modifier = Modifier.fillMaxWidth(),
        factory = { ctx -> TrueScaleKeyboardPreviewHost(ctx).apply { render(settings) } },
        update = { host -> host.render(settings) },
      )
    }
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun KeycapColorCustomizationSection(
  settings: RuhiImeSettings,
  updateSettings: ((RuhiImeSettings) -> RuhiImeSettings) -> Unit,
) {
  val presets =
    remember {
      listOf(
        KeycapColorPreset("系統預設", "", "", "", ""),
        KeycapColorPreset("如喜曜金", "#23262E", "#2B3B55", "#CBD5E1", "#F3C97A"),
        KeycapColorPreset("復古雙色", "#2C3038", "#6B2737", "#F8FAFC", "#F58634"),
        KeycapColorPreset("護眼松綠", "#1F2925", "#26463A", "#A7F3D0", "#F1F5F9"),
        KeycapColorPreset("宣紙淺色", "#F4EFE6", "#DCE7F7", "#334155", "#1E3A8A"),
      )
    }
  var selectedChannelIdx by remember { mutableStateOf(0) }
  val channels =
    listOf(
      KeycapColorChannelSpec(
        shortLabel = "鍵帽背景",
        title = "鍵帽背景色",
        currentHex = settings.softKeycapBgHex,
        fallbackColor = Color(0xFF2E323C),
        swatches = listOf("#23262E", "#18181B", "#2C3038", "#1F2925", "#1E293B", "#3B2F2F", "#F4EFE6", "#FFFFFF"),
        onPickHex = { hex -> updateSettings { it.copy(softKeycapBgHex = hex) } },
      ),
      KeycapColorChannelSpec(
        shortLabel = "聲調背景",
        title = "聲調鍵背景色",
        currentHex = settings.softKeycapToneBgHex,
        fallbackColor = Color(0xFF23385A),
        swatches = listOf("#2B3B55", "#6B2737", "#26463A", "#4C3620", "#3B2E5A", "#1E3A5F", "#DCE7F7", "#FDE68A"),
        onPickHex = { hex -> updateSettings { it.copy(softKeycapToneBgHex = hex) } },
      ),
      KeycapColorChannelSpec(
        shortLabel = "英文字色",
        title = "英文字色",
        currentHex = settings.softKeycapEnColorHex,
        fallbackColor = Color(0xFFF3F4F6),
        swatches = listOf("#F8FAFC", "#CBD5E1", "#93C5FD", "#F3C97A", "#A7F3D0", "#FDA4AF", "#334155", "#111827"),
        onPickHex = { hex -> updateSettings { it.copy(softKeycapEnColorHex = hex) } },
      ),
      KeycapColorChannelSpec(
        shortLabel = "注音字色",
        title = "注音字色",
        currentHex = settings.softKeycapBopoColorHex,
        fallbackColor = Color(0xFFF3F4F6),
        swatches = listOf("#F3C97A", "#F58634", "#F8FAFC", "#93C5FD", "#86EFAC", "#FDE047", "#1E3A8A", "#111827"),
        onPickHex = { hex -> updateSettings { it.copy(softKeycapBopoColorHex = hex) } },
      ),
    )

  Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Text(
      text = "鍵帽字色與背景色自訂",
      style = MaterialTheme.typography.titleSmall,
      fontWeight = FontWeight.SemiBold,
    )

    Text("一鍵配色預設", style = MaterialTheme.typography.labelLarge)
    FlowRow(
      horizontalArrangement = Arrangement.spacedBy(8.dp),
      verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
      presets.forEach { preset ->
        val selected =
          settings.softKeycapBgHex == preset.bgHex &&
            settings.softKeycapToneBgHex == preset.toneBgHex &&
            settings.softKeycapEnColorHex == preset.enHex &&
            settings.softKeycapBopoColorHex == preset.bopoHex
        FilterChip(
          selected = selected,
          onClick = {
            updateSettings {
              it.copy(
                softKeycapBgHex = preset.bgHex,
                softKeycapToneBgHex = preset.toneBgHex,
                softKeycapEnColorHex = preset.enHex,
                softKeycapBopoColorHex = preset.bopoHex,
              )
            }
          },
          label = { Text(preset.label) },
        )
      }
    }

    Text("細調色彩通道", style = MaterialTheme.typography.labelLarge)
    FlowRow(
      horizontalArrangement = Arrangement.spacedBy(8.dp),
      verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
      channels.forEachIndexed { idx, channel ->
        val resolvedDotColor = parseComposeColorOrFallback(channel.currentHex, channel.fallbackColor)
        FilterChip(
          selected = selectedChannelIdx == idx,
          onClick = { selectedChannelIdx = idx },
          leadingIcon = {
            Surface(
              modifier = Modifier.size(12.dp),
              shape = CircleShape,
              color = resolvedDotColor,
              border = BorderStroke(1.dp, Color(0xFF9CA3AF)),
            ) {}
          },
          label = { Text(channel.shortLabel, maxLines = 1, softWrap = false) },
        )
      }
    }

    val activeChannel = channels[selectedChannelIdx.coerceIn(channels.indices)]
    KeycapColorChannelRow(
      channelKey = selectedChannelIdx,
      title = activeChannel.title,
      currentHex = activeChannel.currentHex,
      swatches = activeChannel.swatches,
      onPickHex = activeChannel.onPickHex,
    )
  }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun KeycapColorChannelRow(
  channelKey: Int,
  title: String,
  currentHex: String,
  swatches: List<String>,
  onPickHex: (String) -> Unit,
) {
  var showHexInput by remember(channelKey) { mutableStateOf(false) }
  var hexDraft by remember(channelKey, currentHex) { mutableStateOf(currentHex.ifEmpty { "#" }) }
  val curDisplay = currentHex.ifEmpty { "系統預設" }

  Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    Text(
      text = "$title：$curDisplay",
      style = MaterialTheme.typography.labelLarge,
    )
    FlowRow(
      horizontalArrangement = Arrangement.spacedBy(8.dp),
      verticalArrangement = Arrangement.spacedBy(6.dp),
      itemVerticalAlignment = Alignment.CenterVertically,
    ) {
      swatches.forEach { hex ->
        val isSelected = currentHex.equals(hex, ignoreCase = true)
        val swatchColor = parseComposeColorOrFallback(hex, Color.Gray)
        Surface(
          modifier =
            Modifier.size(26.dp).clickable {
              onPickHex(hex)
              showHexInput = false
            },
          shape = CircleShape,
          color = swatchColor,
          border =
            BorderStroke(
              width = if (isSelected) 2.5.dp else 1.dp,
              color = if (isSelected) MaterialTheme.colorScheme.primary else Color(0xFF6B7280),
            ),
        ) {}
      }
      FilterChip(
        selected = currentHex.isEmpty(),
        onClick = {
          onPickHex("")
          showHexInput = false
        },
        label = { Text("預設") },
      )
      FilterChip(
        selected = showHexInput,
        onClick = { showHexInput = !showHexInput },
        label = { Text("#") },
      )
    }
    if (showHexInput) {
      Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        OutlinedTextField(
          value = hexDraft,
          onValueChange = { hexDraft = it.take(7) },
          modifier = Modifier.weight(1f),
          label = { Text("自訂色碼 (#RRGGBB)") },
          singleLine = true,
        )
        val normDraft = RuhiPrefs.normalizeHexColor(hexDraft)
        Button(
          enabled = normDraft.isNotEmpty(),
          contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
          onClick = {
            onPickHex(normDraft)
            showHexInput = false
          },
        ) {
          Text("套用")
        }
      }
    }
  }
}
