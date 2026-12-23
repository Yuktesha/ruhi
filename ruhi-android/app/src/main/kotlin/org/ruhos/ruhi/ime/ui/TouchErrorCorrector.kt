package org.ruhos.ruhi.ime.ui

import kotlin.math.abs
import kotlin.math.hypot
import org.ruhos.ruhi.ime.config.RuhiImeSettings
import org.ruhos.ruhi.ime.nativebridge.EngineSnapshot

enum class ErrorCorrectionLevel {
  OFF,
  STANDARD,
  STRONG;

  companion object {
    fun fromPref(raw: String?): ErrorCorrectionLevel =
      when (raw) {
        RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_OFF -> OFF
        RuhiImeSettings.SOFT_KB_ERROR_CORRECTION_STRONG -> STRONG
        else -> STANDARD
      }
  }
}

data class KeyHitBox(
  val index: Int,
  val spec: SoftKeySpec,
  val left: Float,
  val top: Float,
  val right: Float,
  val bottom: Float,
  val row: Int,
  val col: Int,
) {
  val width: Float
    get() = (right - left).coerceAtLeast(1f)

  val height: Float
    get() = (bottom - top).coerceAtLeast(1f)

  val centerX: Float
    get() = (left + right) * 0.5f

  val centerY: Float
    get() = (top + bottom) * 0.5f
}

data class TypingTouchContext(
  val keyboardMode: String,
  val panelMode: SoftPanelMode,
  val pendingBopomofo: String = "",
  val pendingWordPrefix: String = "",
  val hasBuffer: Boolean = false,
  val autoKeyLayout: String = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
)

data class TouchResolutionResult(
  val keyIndex: Int,
  val corrected: Boolean,
  val rejectedEdge: Boolean = false,
)

enum class BackspaceTickDecision {
  FIRE_IN_BUFFER,
  PAUSE_AFTER_BUFFER_CLEARED,
  WAIT_PAUSE,
  FIRE_COMMITTED,
}

class BackspaceRepeatGuard {
  private var activeLevel: ErrorCorrectionLevel = ErrorCorrectionLevel.STANDARD
  private var startedWithBuffer: Boolean = false
  private var boundaryPauseStarted: Boolean = false
  private var boundaryPauseDone: Boolean = false
  private var pauseUntilMs: Long = 0L

  fun onDown(hasBuffer: Boolean, nowMs: Long, level: ErrorCorrectionLevel) {
    activeLevel = level
    startedWithBuffer = hasBuffer
    boundaryPauseStarted = false
    boundaryPauseDone = false
    pauseUntilMs = nowMs
  }

  fun onRepeatTick(hasBuffer: Boolean, nowMs: Long): BackspaceTickDecision {
    if (activeLevel == ErrorCorrectionLevel.OFF) {
      return if (hasBuffer) BackspaceTickDecision.FIRE_IN_BUFFER
      else BackspaceTickDecision.FIRE_COMMITTED
    }
    if (hasBuffer) {
      return BackspaceTickDecision.FIRE_IN_BUFFER
    }
    if (startedWithBuffer && !boundaryPauseDone) {
      if (!boundaryPauseStarted) {
        boundaryPauseStarted = true
        val pauseMs = if (activeLevel == ErrorCorrectionLevel.STRONG) 650L else 480L
        pauseUntilMs = nowMs + pauseMs
        return BackspaceTickDecision.PAUSE_AFTER_BUFFER_CLEARED
      }
      if (nowMs < pauseUntilMs) {
        return BackspaceTickDecision.WAIT_PAUSE
      }
      boundaryPauseDone = true
    }
    return BackspaceTickDecision.FIRE_COMMITTED
  }

  fun repeatIntervalMs(inBuffer: Boolean, level: ErrorCorrectionLevel): Long {
    if (level == ErrorCorrectionLevel.OFF || inBuffer) {
      return 55L
    }
    return if (level == ErrorCorrectionLevel.STRONG) 85L else 75L
  }

  fun onUpOrCancel() {
    startedWithBuffer = false
    boundaryPauseStarted = false
    boundaryPauseDone = false
    pauseUntilMs = 0L
  }
}

class EnterCommitGuard {
  @Volatile private var lastBufferCommitMs: Long = Long.MIN_VALUE

  fun onEnterCommittedBuffer(nowMs: Long) {
    lastBufferCommitMs = nowMs
  }

  fun shouldSuppressEmptyEnter(nowMs: Long, level: ErrorCorrectionLevel): Boolean {
    if (level == ErrorCorrectionLevel.OFF || lastBufferCommitMs == Long.MIN_VALUE) {
      return false
    }
    val cooldownMs = if (level == ErrorCorrectionLevel.STRONG) 700L else 450L
    val elapsed = nowMs - lastBufferCommitMs
    return elapsed in 0L until cooldownMs
  }

  fun reset() {
    lastBufferCommitMs = Long.MIN_VALUE
  }
}

object TouchErrorCorrector {
  private val NON_STANDALONE_INITIALS =
    setOf("ㄅ", "ㄆ", "ㄇ", "ㄈ", "ㄉ", "ㄊ", "ㄋ", "ㄌ", "ㄍ", "ㄎ", "ㄏ", "ㄐ", "ㄑ", "ㄒ")

  private val VALID_MANDARIN_SYLLABLES: Set<String> =
    setOf(
      "ㄅ", "ㄅㄚ", "ㄅㄛ", "ㄅㄞ", "ㄅㄟ", "ㄅㄠ", "ㄅㄢ", "ㄅㄣ",
      "ㄅㄤ", "ㄅㄥ", "ㄅㄧ", "ㄅㄧㄝ", "ㄅㄧㄠ", "ㄅㄧㄢ", "ㄅㄧㄣ", "ㄅㄧㄤ",
      "ㄅㄧㄥ", "ㄅㄨ", "ㄆ", "ㄆㄚ", "ㄆㄛ", "ㄆㄞ", "ㄆㄟ", "ㄆㄠ",
      "ㄆㄡ", "ㄆㄢ", "ㄆㄣ", "ㄆㄤ", "ㄆㄥ", "ㄆㄧ", "ㄆㄧㄚ", "ㄆㄧㄝ",
      "ㄆㄧㄠ", "ㄆㄧㄢ", "ㄆㄧㄣ", "ㄆㄧㄥ", "ㄆㄨ", "ㄇ", "ㄇㄚ", "ㄇㄛ",
      "ㄇㄜ", "ㄇㄞ", "ㄇㄟ", "ㄇㄠ", "ㄇㄡ", "ㄇㄢ", "ㄇㄣ", "ㄇㄤ",
      "ㄇㄥ", "ㄇㄧ", "ㄇㄧㄝ", "ㄇㄧㄠ", "ㄇㄧㄡ", "ㄇㄧㄢ", "ㄇㄧㄣ", "ㄇㄧㄥ",
      "ㄇㄨ", "ㄈ", "ㄈㄚ", "ㄈㄛ", "ㄈㄟ", "ㄈㄡ", "ㄈㄢ", "ㄈㄣ",
      "ㄈㄤ", "ㄈㄥ", "ㄈㄧㄠ", "ㄈㄨ", "ㄉ", "ㄉㄚ", "ㄉㄜ", "ㄉㄞ",
      "ㄉㄟ", "ㄉㄠ", "ㄉㄡ", "ㄉㄢ", "ㄉㄤ", "ㄉㄥ", "ㄉㄧ", "ㄉㄧㄚ",
      "ㄉㄧㄝ", "ㄉㄧㄠ", "ㄉㄧㄡ", "ㄉㄧㄢ", "ㄉㄧㄥ", "ㄉㄨ", "ㄉㄨㄛ", "ㄉㄨㄟ",
      "ㄉㄨㄢ", "ㄉㄨㄣ", "ㄉㄨㄥ", "ㄊ", "ㄊㄚ", "ㄊㄜ", "ㄊㄞ", "ㄊㄠ",
      "ㄊㄡ", "ㄊㄢ", "ㄊㄤ", "ㄊㄥ", "ㄊㄧ", "ㄊㄧㄝ", "ㄊㄧㄠ", "ㄊㄧㄢ",
      "ㄊㄧㄥ", "ㄊㄨ", "ㄊㄨㄛ", "ㄊㄨㄟ", "ㄊㄨㄢ", "ㄊㄨㄣ", "ㄊㄨㄥ", "ㄋ",
      "ㄋㄚ", "ㄋㄜ", "ㄋㄞ", "ㄋㄟ", "ㄋㄠ", "ㄋㄡ", "ㄋㄢ", "ㄋㄣ",
      "ㄋㄤ", "ㄋㄥ", "ㄋㄧ", "ㄋㄧㄝ", "ㄋㄧㄠ", "ㄋㄧㄡ", "ㄋㄧㄢ", "ㄋㄧㄣ",
      "ㄋㄧㄤ", "ㄋㄧㄥ", "ㄋㄨ", "ㄋㄨㄛ", "ㄋㄨㄢ", "ㄋㄨㄣ", "ㄋㄨㄥ", "ㄋㄩ",
      "ㄋㄩㄝ", "ㄌ", "ㄌㄚ", "ㄌㄜ", "ㄌㄞ", "ㄌㄟ", "ㄌㄠ", "ㄌㄡ",
      "ㄌㄢ", "ㄌㄤ", "ㄌㄥ", "ㄌㄧ", "ㄌㄧㄚ", "ㄌㄧㄝ", "ㄌㄧㄠ", "ㄌㄧㄡ",
      "ㄌㄧㄢ", "ㄌㄧㄣ", "ㄌㄧㄤ", "ㄌㄧㄥ", "ㄌㄨ", "ㄌㄨㄛ", "ㄌㄨㄢ", "ㄌㄨㄣ",
      "ㄌㄨㄥ", "ㄌㄩ", "ㄌㄩㄝ", "ㄌㄩㄢ", "ㄍ", "ㄍㄚ", "ㄍㄜ", "ㄍㄞ",
      "ㄍㄟ", "ㄍㄠ", "ㄍㄡ", "ㄍㄢ", "ㄍㄣ", "ㄍㄤ", "ㄍㄥ", "ㄍㄨ",
      "ㄍㄨㄚ", "ㄍㄨㄛ", "ㄍㄨㄞ", "ㄍㄨㄟ", "ㄍㄨㄢ", "ㄍㄨㄣ", "ㄍㄨㄤ", "ㄍㄨㄥ",
      "ㄎ", "ㄎㄚ", "ㄎㄜ", "ㄎㄞ", "ㄎㄠ", "ㄎㄡ", "ㄎㄢ", "ㄎㄣ",
      "ㄎㄤ", "ㄎㄥ", "ㄎㄨ", "ㄎㄨㄚ", "ㄎㄨㄛ", "ㄎㄨㄞ", "ㄎㄨㄟ", "ㄎㄨㄢ",
      "ㄎㄨㄣ", "ㄎㄨㄤ", "ㄎㄨㄥ", "ㄏ", "ㄏㄚ", "ㄏㄜ", "ㄏㄞ", "ㄏㄟ",
      "ㄏㄠ", "ㄏㄡ", "ㄏㄢ", "ㄏㄣ", "ㄏㄤ", "ㄏㄥ", "ㄏㄨ", "ㄏㄨㄚ",
      "ㄏㄨㄛ", "ㄏㄨㄞ", "ㄏㄨㄟ", "ㄏㄨㄢ", "ㄏㄨㄣ", "ㄏㄨㄤ", "ㄏㄨㄥ", "ㄐ",
      "ㄐㄧ", "ㄐㄧㄚ", "ㄐㄧㄝ", "ㄐㄧㄠ", "ㄐㄧㄡ", "ㄐㄧㄢ", "ㄐㄧㄣ", "ㄐㄧㄤ",
      "ㄐㄧㄥ", "ㄐㄩ", "ㄐㄩㄝ", "ㄐㄩㄢ", "ㄐㄩㄣ", "ㄐㄩㄥ", "ㄑ", "ㄑㄧ",
      "ㄑㄧㄚ", "ㄑㄧㄝ", "ㄑㄧㄠ", "ㄑㄧㄡ", "ㄑㄧㄢ", "ㄑㄧㄣ", "ㄑㄧㄤ", "ㄑㄧㄥ",
      "ㄑㄩ", "ㄑㄩㄝ", "ㄑㄩㄢ", "ㄑㄩㄣ", "ㄑㄩㄥ", "ㄒ", "ㄒㄧ", "ㄒㄧㄚ",
      "ㄒㄧㄝ", "ㄒㄧㄠ", "ㄒㄧㄡ", "ㄒㄧㄢ", "ㄒㄧㄣ", "ㄒㄧㄤ", "ㄒㄧㄥ", "ㄒㄩ",
      "ㄒㄩㄝ", "ㄒㄩㄢ", "ㄒㄩㄣ", "ㄒㄩㄥ", "ㄓ", "ㄓㄚ", "ㄓㄜ", "ㄓㄞ",
      "ㄓㄟ", "ㄓㄠ", "ㄓㄡ", "ㄓㄢ", "ㄓㄣ", "ㄓㄤ", "ㄓㄥ", "ㄓㄨ",
      "ㄓㄨㄚ", "ㄓㄨㄛ", "ㄓㄨㄞ", "ㄓㄨㄟ", "ㄓㄨㄢ", "ㄓㄨㄣ", "ㄓㄨㄤ", "ㄓㄨㄥ",
      "ㄔ", "ㄔㄚ", "ㄔㄜ", "ㄔㄞ", "ㄔㄠ", "ㄔㄡ", "ㄔㄢ", "ㄔㄣ",
      "ㄔㄤ", "ㄔㄥ", "ㄔㄨ", "ㄔㄨㄚ", "ㄔㄨㄛ", "ㄔㄨㄞ", "ㄔㄨㄟ", "ㄔㄨㄢ",
      "ㄔㄨㄣ", "ㄔㄨㄤ", "ㄔㄨㄥ", "ㄕ", "ㄕㄚ", "ㄕㄜ", "ㄕㄞ", "ㄕㄟ",
      "ㄕㄠ", "ㄕㄡ", "ㄕㄢ", "ㄕㄣ", "ㄕㄤ", "ㄕㄥ", "ㄕㄨ", "ㄕㄨㄚ",
      "ㄕㄨㄛ", "ㄕㄨㄞ", "ㄕㄨㄟ", "ㄕㄨㄢ", "ㄕㄨㄣ", "ㄕㄨㄤ", "ㄖ", "ㄖㄜ",
      "ㄖㄠ", "ㄖㄡ", "ㄖㄢ", "ㄖㄣ", "ㄖㄤ", "ㄖㄥ", "ㄖㄨ", "ㄖㄨㄛ",
      "ㄖㄨㄟ", "ㄖㄨㄢ", "ㄖㄨㄣ", "ㄖㄨㄥ", "ㄗ", "ㄗㄚ", "ㄗㄜ", "ㄗㄞ",
      "ㄗㄟ", "ㄗㄠ", "ㄗㄡ", "ㄗㄢ", "ㄗㄣ", "ㄗㄤ", "ㄗㄥ", "ㄗㄨ",
      "ㄗㄨㄛ", "ㄗㄨㄟ", "ㄗㄨㄢ", "ㄗㄨㄣ", "ㄗㄨㄥ", "ㄘ", "ㄘㄚ", "ㄘㄜ",
      "ㄘㄞ", "ㄘㄠ", "ㄘㄡ", "ㄘㄢ", "ㄘㄣ", "ㄘㄤ", "ㄘㄥ", "ㄘㄨ",
      "ㄘㄨㄛ", "ㄘㄨㄟ", "ㄘㄨㄢ", "ㄘㄨㄣ", "ㄘㄨㄥ", "ㄙ", "ㄙㄚ", "ㄙㄜ",
      "ㄙㄞ", "ㄙㄟ", "ㄙㄠ", "ㄙㄡ", "ㄙㄢ", "ㄙㄣ", "ㄙㄤ", "ㄙㄥ",
      "ㄙㄨ", "ㄙㄨㄛ", "ㄙㄨㄟ", "ㄙㄨㄢ", "ㄙㄨㄣ", "ㄙㄨㄥ", "ㄚ", "ㄛ",
      "ㄜ", "ㄝ", "ㄞ", "ㄟ", "ㄠ", "ㄡ", "ㄢ", "ㄣ",
      "ㄤ", "ㄥ", "ㄦ", "ㄧ", "ㄧㄚ", "ㄧㄛ", "ㄧㄜ", "ㄧㄝ",
      "ㄧㄞ", "ㄧㄠ", "ㄧㄡ", "ㄧㄢ", "ㄧㄣ", "ㄧㄤ", "ㄧㄥ", "ㄨ",
      "ㄨㄚ", "ㄨㄛ", "ㄨㄞ", "ㄨㄟ", "ㄨㄢ", "ㄨㄣ", "ㄨㄤ", "ㄨㄥ",
      "ㄩ", "ㄩㄝ", "ㄩㄢ", "ㄩㄣ", "ㄩㄥ",
    )

  private val STANDALONE_SPOKEN_SYLLABLES: Set<String> =
    VALID_MANDARIN_SYLLABLES.filterNot { it in NON_STANDALONE_INITIALS }.toSet()

  private val VALID_MANDARIN_PREFIXES: Set<String> =
    buildSet {
      for (syl in VALID_MANDARIN_SYLLABLES) {
        for (len in 1..syl.length) {
          add(syl.substring(0, len))
        }
      }
    }

  private val VALID_PINYIN_SYLLABLES: Set<String> =
    setOf(
      "a", "ai", "an", "ang", "ao", "ba", "bai", "ban", "bang", "bao", "bei", "ben", "beng",
      "bi", "bian", "biang", "biao", "bie", "bin", "bing", "bo", "bu", "buo", "ca", "cai", "can",
      "cang", "cao", "ce", "cei", "cen", "ceng", "cha", "chai", "chan", "chang", "chao", "che",
      "chen", "cheng", "chi", "chih", "chong", "chou", "chu", "chua", "chuai", "chuan", "chuang",
      "chuei", "chuen", "chui", "chun", "chuo", "ci", "cia", "cian", "ciang", "ciao", "cie", "cih",
      "cin", "cing", "ciou", "ciu", "cong", "cou", "cu", "cuan", "cuei", "cuen", "cui", "cun",
      "cuo", "cyong", "cyu", "cyuan", "cyue", "cyun", "da", "dai", "dan", "dang", "dao", "de",
      "dei", "den", "deng", "di", "dia", "dian", "diao", "die", "ding", "diou", "diu", "dong",
      "dou", "du", "duan", "duei", "duen", "dui", "dun", "duo", "e", "eh", "ei", "en", "eng", "er",
      "fa", "fan", "fang", "fei", "fen", "feng", "fiao", "fo", "fong", "fou", "fu", "fuo", "ga",
      "gai", "gan", "gang", "gao", "ge", "gei", "gen", "geng", "gong", "gou", "gu", "gua", "guai",
      "guan", "guang", "guei", "guen", "gui", "gun", "guo", "ha", "hai", "han", "hang", "hao",
      "he", "hei", "hen", "heng", "hong", "hou", "hu", "hua", "huai", "huan", "huang", "huei",
      "huen", "hui", "hun", "huo", "jha", "jhai", "jhan", "jhang", "jhao", "jhe", "jhei", "jhen",
      "jheng", "jhih", "jhong", "jhou", "jhu", "jhua", "jhuai", "jhuan", "jhuang", "jhuei",
      "jhuen", "jhui", "jhun", "jhuo", "ji", "jia", "jian", "jiang", "jiao", "jie", "jin", "jing",
      "jiong", "jiou", "jiu", "ju", "juan", "jue", "jun", "jyong", "jyu", "jyuan", "jyue", "jyun",
      "ka", "kai", "kan", "kang", "kao", "ke", "kei", "ken", "keng", "kong", "kou", "ku", "kua",
      "kuai", "kuan", "kuang", "kuei", "kuen", "kui", "kun", "kuo", "la", "lai", "lan", "lang",
      "lao", "le", "lei", "leng", "li", "lia", "lian", "liang", "liao", "lie", "lin", "ling",
      "liou", "liu", "lo", "long", "lou", "lu", "luan", "lue", "luen", "lun", "luo", "lv", "lve",
      "lyu", "lyuan", "lyue", "ma", "mai", "man", "mang", "mao", "me", "mei", "men", "meng", "mi",
      "mian", "miao", "mie", "min", "ming", "miou", "miu", "mo", "mou", "mu", "muo", "na", "nai",
      "nan", "nang", "nao", "ne", "nei", "nen", "neng", "ni", "nian", "niang", "niao", "nie",
      "nin", "ning", "niou", "niu", "nong", "nou", "nu", "nuan", "nue", "nuen", "nun", "nuo",
      "nv", "nve", "nyu", "nyue", "o", "ou", "pa", "pai", "pan", "pang", "pao", "pei", "pen",
      "peng", "pi", "pia", "pian", "piao", "pie", "pin", "ping", "po", "pou", "pu", "puo", "qi",
      "qia", "qian", "qiang", "qiao", "qie", "qin", "qing", "qiong", "qiu", "qu", "quan", "que",
      "qun", "ran", "rang", "rao", "re", "ren", "reng", "ri", "rih", "rong", "rou", "ru", "ruan",
      "ruei", "ruen", "rui", "run", "ruo", "sa", "sai", "san", "sang", "sao", "se", "sei", "sen",
      "seng", "sha", "shai", "shan", "shang", "shao", "she", "shei", "shen", "sheng", "shi",
      "shih", "shou", "shu", "shua", "shuai", "shuan", "shuang", "shuei", "shuen", "shui",
      "shun", "shuo", "si", "sia", "sian", "siang", "siao", "sie", "sih", "sin", "sing", "siou",
      "siu", "song", "sou", "su", "suan", "suei", "suen", "sui", "sun", "suo", "syong", "syu",
      "syuan", "syue", "syun", "ta", "tai", "tan", "tang", "tao", "te", "tei", "teng", "ti",
      "tian", "tiao", "tie", "ting", "tong", "tou", "tu", "tuan", "tuei", "tuen", "tui", "tun",
      "tuo", "wa", "wai", "wan", "wang", "wei", "wen", "weng", "wo", "wong", "wu", "wun", "xi",
      "xia", "xian", "xiang", "xiao", "xie", "xin", "xing", "xiong", "xiu", "xu", "xuan", "xue",
      "xun", "ya", "yai", "yan", "yang", "yao", "ye", "yi", "yin", "ying", "yo", "yong", "you",
      "yu", "yuan", "yue", "yun", "za", "zai", "zan", "zang", "zao", "ze", "zei", "zen", "zeng",
      "zha", "zhai", "zhan", "zhang", "zhao", "zhe", "zhei", "zhen", "zheng", "zhi", "zhong",
      "zhou", "zhu", "zhua", "zhuai", "zhuan", "zhuang", "zhui", "zhun", "zhuo", "zi", "zih",
      "zong", "zou", "zu", "zuan", "zuei", "zuen", "zui", "zun", "zuo",
    )

  private val VALID_PINYIN_PREFIXES: Set<String> =
    buildSet {
      for (syl in VALID_PINYIN_SYLLABLES) {
        for (len in 1..syl.length) {
          add(syl.substring(0, len))
        }
      }
    }

  private val PINYIN_INITIAL_LETTERS: Set<Char> =
    VALID_PINYIN_SYLLABLES.map { it[0] }.toSet()

  private val COMMON_EN_BIGRAMS: Set<String> =
    setOf(
      "th", "he", "in", "er", "an", "re", "on", "at", "en", "nd", "ti", "es", "or", "te", "of",
      "ed", "is", "it", "al", "ar", "st", "to", "nt", "ng", "se", "ha", "as", "ou", "io", "le",
      "ve", "co", "me", "de", "hi", "ri", "ro", "ic", "ne", "ea", "ra", "ce", "li", "ch", "ll",
      "be", "ma", "si", "om", "ur", "ca", "el", "ta", "la", "ns", "di", "fo", "ho", "pe", "ec",
      "pr", "no", "ct", "us", "ac", "ot", "il", "tr", "ly", "nc", "et", "ut", "ss", "so", "rs",
      "un", "lo", "wa", "ge", "ie", "wh", "ee", "wi", "em", "ad", "qu", "sh", "pl", "bl", "cr",
    )

  private val IMPOSSIBLE_EN_BIGRAMS: Set<String> =
    setOf(
      "qx", "qz", "qj", "qk", "qv", "qw", "qy", "qg", "qd", "qb",
      "jq", "jx", "jz", "jf", "jg", "jk", "jp", "jw",
      "zq", "zx", "zj", "zk",
      "vx", "vz", "vq", "vw",
      "wq", "wx", "wj", "wz",
      "xj", "xk", "xz",
    )

  private data class TwoSetRole(
    val initial: String? = null,
    val medial: String? = null,
    val finalPart: String? = null,
    val isTone: Boolean = false,
  )

  private val HSU_ROLES: Map<String, TwoSetRole> =
    mapOf(
      "a" to TwoSetRole(initial = "ㄘ", finalPart = "ㄟ"),
      "b" to TwoSetRole(initial = "ㄅ"),
      "c" to TwoSetRole(initial = "ㄕ"),
      "d" to TwoSetRole(initial = "ㄉ", isTone = true),
      "e" to TwoSetRole(medial = "ㄧ", finalPart = "ㄝ"),
      "f" to TwoSetRole(initial = "ㄈ", isTone = true),
      "g" to TwoSetRole(initial = "ㄍ", finalPart = "ㄜ"),
      "h" to TwoSetRole(initial = "ㄏ", finalPart = "ㄛ"),
      "i" to TwoSetRole(finalPart = "ㄞ"),
      "j" to TwoSetRole(initial = "ㄓ", isTone = true),
      "k" to TwoSetRole(initial = "ㄎ", finalPart = "ㄤ"),
      "l" to TwoSetRole(initial = "ㄌ", finalPart = "ㄥ"),
      "m" to TwoSetRole(initial = "ㄇ", finalPart = "ㄢ"),
      "n" to TwoSetRole(initial = "ㄋ", finalPart = "ㄣ"),
      "o" to TwoSetRole(finalPart = "ㄡ"),
      "p" to TwoSetRole(initial = "ㄆ"),
      "r" to TwoSetRole(initial = "ㄖ", finalPart = "ㄚ"),
      "s" to TwoSetRole(initial = "ㄙ", isTone = true),
      "t" to TwoSetRole(initial = "ㄊ"),
      "u" to TwoSetRole(medial = "ㄩ"),
      "v" to TwoSetRole(initial = "ㄔ"),
      "w" to TwoSetRole(finalPart = "ㄠ"),
      "x" to TwoSetRole(medial = "ㄨ"),
      "y" to TwoSetRole(finalPart = "ㄚ"),
      "z" to TwoSetRole(initial = "ㄗ"),
      " " to TwoSetRole(isTone = true),
    )

  private val ET26_ROLES: Map<String, TwoSetRole> =
    mapOf(
      "a" to TwoSetRole(initial = "ㄘ", finalPart = "ㄚ"),
      "b" to TwoSetRole(initial = "ㄅ"),
      "c" to TwoSetRole(initial = "ㄑ"),
      "d" to TwoSetRole(initial = "ㄉ", isTone = true),
      "e" to TwoSetRole(medial = "ㄧ"),
      "f" to TwoSetRole(initial = "ㄈ", isTone = true),
      "g" to TwoSetRole(initial = "ㄐ"),
      "h" to TwoSetRole(initial = "ㄏ", finalPart = "ㄦ"),
      "i" to TwoSetRole(medial = "ㄩ", finalPart = "ㄞ"),
      "j" to TwoSetRole(initial = "ㄓ", isTone = true),
      "k" to TwoSetRole(initial = "ㄎ", isTone = true),
      "l" to TwoSetRole(initial = "ㄌ", finalPart = "ㄥ"),
      "m" to TwoSetRole(initial = "ㄇ", finalPart = "ㄢ"),
      "n" to TwoSetRole(initial = "ㄋ", finalPart = "ㄣ"),
      "o" to TwoSetRole(finalPart = "ㄛ"),
      "p" to TwoSetRole(initial = "ㄆ"),
      "q" to TwoSetRole(initial = "ㄔ", finalPart = "ㄟ"),
      "r" to TwoSetRole(initial = "ㄖ", finalPart = "ㄜ"),
      "s" to TwoSetRole(initial = "ㄙ"),
      "t" to TwoSetRole(initial = "ㄊ", finalPart = "ㄤ"),
      "u" to TwoSetRole(medial = "ㄨ"),
      "v" to TwoSetRole(initial = "ㄍ"),
      "w" to TwoSetRole(initial = "ㄕ", finalPart = "ㄝ"),
      "x" to TwoSetRole(initial = "ㄒ", finalPart = "ㄡ"),
      "z" to TwoSetRole(initial = "ㄗ", finalPart = "ㄠ"),
      " " to TwoSetRole(isTone = true),
    )

  private val TONE_LABELS = setOf("ˇ", "ˋ", "ˊ", "˙")

  private fun isBopomofoSymbol(c: Char): Boolean = c in '\u3105'..'\u3129'

  private fun isBopomofoInitial(s: String): Boolean =
    s.length == 1 && s[0] in '\u3105'..'\u3119'

  private fun isBopomofoMedial(s: String): Boolean = s == "ㄧ" || s == "ㄨ" || s == "ㄩ"

  private fun isBopomofoFinal(s: String): Boolean =
    s.length == 1 && s[0] in '\u311A'..'\u3126'

  private fun normalizeHsuPending(pending: String, incomingMedial: String): String {
    if (pending.isEmpty()) return ""
    val first = pending[0]
    if (incomingMedial == "ㄧ" || incomingMedial == "ㄩ") {
      val mapped =
        when (first) {
          'ㄓ', 'ㄍ' -> "ㄐ"
          'ㄔ' -> "ㄑ"
          'ㄕ' -> "ㄒ"
          else -> first.toString()
        }
      return mapped + pending.substring(1)
    }
    return pending
  }

  private fun splitBopomofoParts(bpm: String): Triple<String, String, String> {
    var init = ""
    var med = ""
    var fin = ""
    for (ch in bpm) {
      val s = ch.toString()
      when {
        isBopomofoInitial(s) && init.isEmpty() -> init = s
        isBopomofoMedial(s) && med.isEmpty() -> med = s
        isBopomofoFinal(s) && fin.isEmpty() -> fin = s
      }
    }
    return Triple(init, med, fin)
  }

  fun extractTypingContext(
    snapshot: EngineSnapshot?,
    fallbackMode: String,
    panelMode: SoftPanelMode,
    softAutoKeyLayout: String = RuhiImeSettings.SOFT_AUTO_LAYOUT_STANDARD,
  ): TypingTouchContext {
    val mode = snapshot?.keyboardMode ?: fallbackMode
    if (snapshot == null || !snapshot.hasBuffer) {
      return TypingTouchContext(
        keyboardMode = mode,
        panelMode = panelMode,
        hasBuffer = false,
        autoKeyLayout = softAutoKeyLayout,
      )
    }

    if (mode == "auto") {
      val composed = snapshot.composed
      val cpCount = composed.codePointCount(0, composed.length)
      val safeCursor = composed.offsetByCodePoints(0, snapshot.cursorPos.coerceIn(0, cpCount))
      var left = safeCursor
      while (left > 0 && isBopomofoSymbol(composed[left - 1])) {
        left--
      }
      var right = safeCursor
      while (right < composed.length && isBopomofoSymbol(composed[right])) {
        right++
      }
      var pendingBpm = if (right > left) composed.substring(left, right) else ""
      if (pendingBpm.isEmpty() && snapshot.preedit.isNotEmpty()) {
        val lastToken = snapshot.preedit.trimEnd().substringAfterLast(' ')
        if (lastToken.isNotEmpty() && lastToken.all { isBopomofoSymbol(it) }) {
          pendingBpm = lastToken
        }
      }
      var letterLeft = safeCursor
      while (letterLeft > 0 && composed[letterLeft - 1].isLetter()) {
        letterLeft--
      }
      val wordPrefix =
        if (safeCursor > letterLeft) composed.substring(letterLeft, safeCursor).lowercase()
        else snapshot.preedit.takeLastWhile { it.isLetter() }.lowercase()
      return TypingTouchContext(
        keyboardMode = mode,
        panelMode = panelMode,
        pendingBopomofo = pendingBpm,
        pendingWordPrefix = wordPrefix,
        hasBuffer = true,
        autoKeyLayout = softAutoKeyLayout,
      )
    }

    if (mode == "standard" || mode == "hsu" || mode == "et26") {
      val composed = snapshot.composed
      val cpCount = composed.codePointCount(0, composed.length)
      val safeCursor = composed.offsetByCodePoints(0, snapshot.cursorPos.coerceIn(0, cpCount))
      var left = safeCursor
      while (left > 0 && isBopomofoSymbol(composed[left - 1])) {
        left--
      }
      var right = safeCursor
      while (right < composed.length && isBopomofoSymbol(composed[right])) {
        right++
      }
      var pending = if (right > left) composed.substring(left, right) else ""
      if (pending.isEmpty() && snapshot.preedit.isNotEmpty()) {
        val lastToken = snapshot.preedit.trimEnd().substringAfterLast(' ')
        if (lastToken.isNotEmpty() && lastToken.all { isBopomofoSymbol(it) }) {
          pending = lastToken
        }
      }
      return TypingTouchContext(
        keyboardMode = mode,
        panelMode = panelMode,
        pendingBopomofo = pending,
        hasBuffer = true,
      )
    }

    if (mode == "pinyin") {
      val raw = snapshot.preedit.lowercase()
      val trailing =
        raw.substringAfterLast(' ').substringAfterLast('\'').filter { it in 'a'..'z' }
      return TypingTouchContext(
        keyboardMode = mode,
        panelMode = panelMode,
        pendingWordPrefix = trailing,
        hasBuffer = true,
      )
    }

    if (mode == "english") {
      val composed = snapshot.composed
      val cpCount = composed.codePointCount(0, composed.length)
      val safeCursor = composed.offsetByCodePoints(0, snapshot.cursorPos.coerceIn(0, cpCount))
      var left = safeCursor
      while (left > 0 && composed[left - 1].isLetter()) {
        left--
      }
      val prefix =
        if (safeCursor > left) composed.substring(left, safeCursor).lowercase()
        else snapshot.preedit.takeLastWhile { it.isLetter() }.lowercase()
      return TypingTouchContext(
        keyboardMode = mode,
        panelMode = panelMode,
        pendingWordPrefix = prefix,
        hasBuffer = true,
      )
    }

    return TypingTouchContext(
      keyboardMode = mode,
      panelMode = panelMode,
      hasBuffer = true,
    )
  }

  fun blendTapPoint(
    downX: Float,
    downY: Float,
    upX: Float,
    upY: Float,
    keyWidth: Float,
    level: ErrorCorrectionLevel,
  ): Pair<Float, Float> {
    if (level == ErrorCorrectionLevel.OFF) {
      return upX to upY
    }
    val dist = hypot(upX - downX, upY - downY)
    return if (dist <= keyWidth * 0.48f) {
      (0.75f * downX + 0.25f * upX) to (0.75f * downY + 0.25f * upY)
    } else {
      upX to upY
    }
  }

  fun resolveKey(
    boxes: List<KeyHitBox>,
    touchX: Float,
    touchY: Float,
    gridWidth: Float,
    gridHeight: Float,
    ctx: TypingTouchContext,
    level: ErrorCorrectionLevel,
  ): TouchResolutionResult {
    if (boxes.isEmpty()) {
      return TouchResolutionResult(-1, corrected = false)
    }
    val primary = findGeometricHit(boxes, touchX, touchY)
    if (level == ErrorCorrectionLevel.OFF) {
      return TouchResolutionResult(primary.index, corrected = false)
    }

    val guardResult = applyFunctionKeyGuard(boxes, primary, touchX, touchY, gridWidth, gridHeight, level)
    if (guardResult != null) {
      return guardResult
    }

    if (
      ctx.panelMode != SoftPanelMode.ALPHA ||
        primary.spec.action != SoftKeyActionKind.ENGINE_KEY
    ) {
      return TouchResolutionResult(primary.index, corrected = false)
    }

    val nx = abs(touchX - primary.centerX) / (primary.width * 0.5f)
    val ny = abs(touchY - primary.centerY) / (primary.height * 0.5f)
    val coreLimit = if (level == ErrorCorrectionLevel.STRONG) 0.44f else 0.56f
    if (nx <= coreLimit && ny <= coreLimit && !isClearlyImpossibleInContext(primary.spec, ctx)) {
      return TouchResolutionResult(primary.index, corrected = false)
    }

    val maxDim = maxOf(primary.width, primary.height)
    val searchRadius = 1.25f * maxDim
    val candidates =
      boxes.filter { box ->
        box.spec.action == SoftKeyActionKind.ENGINE_KEY &&
          (box.index == primary.index ||
            hypot(touchX - box.centerX, touchY - box.centerY) <= searchRadius)
      }
    if (candidates.size <= 1) {
      return TouchResolutionResult(primary.index, corrected = false)
    }

    var primaryCost = Float.MAX_VALUE
    var bestBox = primary
    var bestCost = Float.MAX_VALUE

    for (box in candidates) {
      val thumbBiasY = 0.04f * box.height
      val dx = (touchX - box.centerX) / (box.width * 0.5f)
      val dy = (touchY - (box.centerY + thumbBiasY)) / (box.height * 0.5f)
      val spatialCost = hypot(dx, dy)
      val delta = contextDelta(box.spec, ctx, level)
      val total = spatialCost + delta
      if (box.index == primary.index) {
        primaryCost = total
      }
      if (total < bestCost) {
        bestCost = total
        bestBox = box
      }
    }

    val switchMargin = if (level == ErrorCorrectionLevel.STRONG) 0.06f else 0.12f
    return if (bestBox.index != primary.index && bestCost + switchMargin < primaryCost) {
      TouchResolutionResult(bestBox.index, corrected = true)
    } else {
      TouchResolutionResult(primary.index, corrected = false)
    }
  }

  private fun findGeometricHit(boxes: List<KeyHitBox>, touchX: Float, touchY: Float): KeyHitBox {
    for (box in boxes) {
      if (touchX in box.left..box.right && touchY in box.top..box.bottom) {
        return box
      }
    }
    var best = boxes[0]
    var bestDist = Float.MAX_VALUE
    for (box in boxes) {
      val dist = hypot(touchX - box.centerX, touchY - box.centerY)
      if (dist < bestDist) {
        bestDist = dist
        best = box
      }
    }
    return best
  }

  private fun applyFunctionKeyGuard(
    boxes: List<KeyHitBox>,
    primary: KeyHitBox,
    touchX: Float,
    touchY: Float,
    gridWidth: Float,
    gridHeight: Float,
    level: ErrorCorrectionLevel,
  ): TouchResolutionResult? {
    val action = primary.spec.action
    val isGuarded =
      action == SoftKeyActionKind.ENTER ||
        action == SoftKeyActionKind.BACKSPACE ||
        action == SoftKeyActionKind.TOGGLE_MODE ||
        action == SoftKeyActionKind.SWITCH_TO_SYMBOLS ||
        action == SoftKeyActionKind.SWITCH_TO_EMOJI
    if (!isGuarded) return null

    // Outer-bezel palm strip guard on rightmost bottom-corner Enter/Backspace
    if (
      (action == SoftKeyActionKind.ENTER || action == SoftKeyActionKind.BACKSPACE) &&
        gridWidth > 0f &&
        gridHeight > 0f &&
        primary.right >= gridWidth - 2f
    ) {
      val outerMarginX = if (level == ErrorCorrectionLevel.STRONG) 0.16f else 0.10f
      val outerMarginY = if (level == ErrorCorrectionLevel.STRONG) 0.30f else 0.22f
      if (
        touchX >= primary.right - primary.width * outerMarginX &&
          touchY >= primary.bottom - primary.height * outerMarginY
      ) {
        return TouchResolutionResult(-1, corrected = false, rejectedEdge = true)
      }
    }

    // Inner-border guard: if user barely clipped the inner edge of Enter / Backspace / ToggleMode,
    // prefer the adjacent typing/punctuation key
    if (
      action == SoftKeyActionKind.ENTER ||
        action == SoftKeyActionKind.BACKSPACE ||
        action == SoftKeyActionKind.TOGGLE_MODE
    ) {
      val innerFrac = if (level == ErrorCorrectionLevel.STRONG) 0.22f else 0.16f
      val leftNeighbor =
        boxes.firstOrNull {
          it.row == primary.row &&
            it.col == primary.col - 1 &&
            !it.spec.isFunction &&
            (it.spec.action == SoftKeyActionKind.ENGINE_KEY ||
              it.spec.action == SoftKeyActionKind.DIRECT_TEXT)
        }
      if (leftNeighbor != null && touchX <= primary.left + primary.width * innerFrac) {
        return TouchResolutionResult(leftNeighbor.index, corrected = true)
      }
      val rightNeighbor =
        boxes.firstOrNull {
          it.row == primary.row &&
            it.col == primary.col + 1 &&
            !it.spec.isFunction &&
            (it.spec.action == SoftKeyActionKind.ENGINE_KEY ||
              it.spec.action == SoftKeyActionKind.DIRECT_TEXT)
        }
      if (rightNeighbor != null && touchX >= primary.right - primary.width * innerFrac) {
        return TouchResolutionResult(rightNeighbor.index, corrected = true)
      }
    }

    return null
  }

  private fun isClearlyImpossibleInContext(spec: SoftKeySpec, ctx: TypingTouchContext): Boolean {
    if (ctx.keyboardMode == "hsu" && spec.payload == "q") return true
    if (ctx.keyboardMode == "et26" && spec.payload == "y") return true
    if (ctx.keyboardMode == "standard" && ctx.pendingBopomofo.isNotEmpty()) {
      val sym = spec.label
      if (isBopomofoMedial(sym) || isBopomofoFinal(sym)) {
        val candidate = appendDaikienSymbol(ctx.pendingBopomofo, sym)
        if (candidate != null && candidate !in VALID_MANDARIN_PREFIXES) {
          return true
        }
      }
    }
    return false
  }

  private fun appendDaikienSymbol(pending: String, sym: String): String? {
    val (init, med, fin) = splitBopomofoParts(pending)
    return when {
      isBopomofoMedial(sym) -> if (med.isEmpty() && fin.isEmpty()) "$init$sym" else null
      isBopomofoFinal(sym) -> if (fin.isEmpty()) "$init$med$sym" else null
      else -> null
    }
  }

  private fun contextDelta(
    spec: SoftKeySpec,
    ctx: TypingTouchContext,
    level: ErrorCorrectionLevel,
  ): Float {
    val strong = level == ErrorCorrectionLevel.STRONG
    return when (ctx.keyboardMode) {
      "auto" ->
        when {
          ctx.pendingBopomofo.isNotEmpty() ->
            if (ctx.autoKeyLayout == RuhiImeSettings.SOFT_AUTO_LAYOUT_HSU) {
              deltaTwoSet(spec, ctx.pendingBopomofo, HSU_ROLES, unusedKey = "", isHsu = true, strong = strong)
            } else {
              deltaStandard(spec, ctx.pendingBopomofo, strong) * 0.6f
            }
          ctx.pendingWordPrefix.isNotEmpty() ->
            deltaEnglish(spec, ctx.pendingWordPrefix, strong)
          else -> 0f
        }
      "standard" -> deltaStandard(spec, ctx.pendingBopomofo, strong)
      "hsu" -> deltaTwoSet(spec, ctx.pendingBopomofo, HSU_ROLES, unusedKey = "q", isHsu = true, strong = strong)
      "et26" -> deltaTwoSet(spec, ctx.pendingBopomofo, ET26_ROLES, unusedKey = "y", isHsu = false, strong = strong)
      "pinyin" -> deltaPinyin(spec, ctx.pendingWordPrefix, strong)
      "english" -> deltaEnglish(spec, ctx.pendingWordPrefix, strong)
      else -> 0f
    }
  }

  private fun deltaStandard(spec: SoftKeySpec, pending: String, strong: Boolean): Float {
    val sym = spec.label
    if (pending.isEmpty()) {
      // Bare space or tone with empty pending is neutral/slight penalty vs real bopomofo keys
      if (sym in TONE_LABELS || spec.payload == " ") {
        return if (strong) 0.45f else 0.30f
      }
      return 0f
    }

    if (sym in TONE_LABELS || spec.payload == " ") {
      return if (pending in STANDALONE_SPOKEN_SYLLABLES) {
        if (strong) -0.88f else -0.60f
      } else {
        if (strong) 0.90f else 0.65f
      }
    }

    if (isBopomofoMedial(sym) || isBopomofoFinal(sym)) {
      val combined = appendDaikienSymbol(pending, sym)
      return if (combined != null && combined in VALID_MANDARIN_PREFIXES) {
        if (strong) -0.95f else -0.65f
      } else {
        if (strong) 1.20f else 0.85f
      }
    }

    if (isBopomofoInitial(sym)) {
      val (init, _, _) = splitBopomofoParts(pending)
      if (init.isNotEmpty()) {
        // Pending already has an initial; only valid if pending itself is a standalone syllable
        return if (pending in STANDALONE_SPOKEN_SYLLABLES) {
          if (strong) 0.25f else 0.15f
        } else {
          if (strong) 0.55f else 0.35f
        }
      }
      return if (strong) 0.40f else 0.25f
    }

    return 0f
  }

  private fun deltaTwoSet(
    spec: SoftKeySpec,
    pending: String,
    roles: Map<String, TwoSetRole>,
    unusedKey: String,
    isHsu: Boolean,
    strong: Boolean,
  ): Float {
    val key = spec.payload.lowercase()
    if (key == unusedKey) {
      return if (strong) 1.25f else 0.90f
    }
    val role = roles[key] ?: return 0f
    if (pending.isEmpty()) {
      return if (role.initial == null && role.medial == null && role.finalPart == null) {
        if (strong) 0.45f else 0.30f
      } else {
        0f
      }
    }

    val (init, med, fin) = splitBopomofoParts(pending)
    var canContinue = false

    if (role.isTone && pending in STANDALONE_SPOKEN_SYLLABLES) {
      canContinue = true
    }
    if (!canContinue && role.medial != null && fin.isEmpty()) {
      val normPending = if (isHsu) normalizeHsuPending(pending, role.medial) else pending
      val (nInit, nMed, _) = splitBopomofoParts(normPending)
      if (nMed.isEmpty() && "$nInit${role.medial}" in VALID_MANDARIN_PREFIXES) {
        canContinue = true
      }
    }
    if (!canContinue && role.finalPart != null && fin.isEmpty()) {
      if ("$init$med${role.finalPart}" in VALID_MANDARIN_SYLLABLES) {
        canContinue = true
      }
    }

    return if (canContinue) {
      if (strong) -0.80f else -0.55f
    } else if (role.initial != null && pending in STANDALONE_SPOKEN_SYLLABLES) {
      if (strong) 0.25f else 0.15f
    } else {
      if (strong) 0.90f else 0.60f
    }
  }

  private fun deltaPinyin(spec: SoftKeySpec, prefix: String, strong: Boolean): Float {
    val payload = spec.payload.lowercase()
    if (payload.length != 1) return 0f
    val ch = payload[0]
    if (ch !in 'a'..'z') return 0f

    if (prefix.isEmpty()) {
      return if (ch in PINYIN_INITIAL_LETTERS) {
        if (strong) -0.25f else -0.15f
      } else {
        if (strong) 1.10f else 0.75f
      }
    }

    val extended = prefix + ch
    if (extended in VALID_PINYIN_PREFIXES) {
      return if (strong) -0.85f else -0.58f
    }
    if (prefix in VALID_PINYIN_SYLLABLES && ch in PINYIN_INITIAL_LETTERS) {
      return if (strong) -0.15f else -0.10f
    }
    return if (strong) 1.05f else 0.72f
  }

  private fun deltaEnglish(spec: SoftKeySpec, prefix: String, strong: Boolean): Float {
    val payload = spec.payload.lowercase()
    if (payload.length != 1) return 0f
    val ch = payload[0]
    if (ch !in 'a'..'z' || prefix.isEmpty()) return 0f
    val bigram = "${prefix.last()}$ch"
    return when {
      bigram in COMMON_EN_BIGRAMS -> if (strong) -0.78f else -0.55f
      bigram in IMPOSSIBLE_EN_BIGRAMS -> if (strong) 0.95f else 0.65f
      else -> 0f
    }
  }
}

object EditSelectionMath {
  fun computeNextSelection(
    text: CharSequence,
    selStart: Int,
    selEnd: Int,
    anchor: Int,
    action: SoftKeyActionKind,
  ): Triple<Int, Int, Int> {
    val len = text.length
    val safeStart = selStart.coerceIn(0, len)
    val safeEnd = selEnd.coerceIn(safeStart, len)
    val resolvedAnchor =
      if (anchor in 0..len && (anchor == safeStart || anchor == safeEnd)) {
        anchor
      } else {
        safeStart
      }
    val active = if (resolvedAnchor == safeStart) safeEnd else safeStart

    val nextActive =
      when (action) {
        SoftKeyActionKind.LEFT -> (active - 1).coerceAtLeast(0)
        SoftKeyActionKind.RIGHT -> (active + 1).coerceAtMost(len)
        SoftKeyActionKind.HOME -> {
          var pos = active
          while (pos > 0 && text[pos - 1] != '\n') {
            pos--
          }
          pos
        }
        SoftKeyActionKind.END -> {
          var pos = active
          while (pos < len && text[pos] != '\n') {
            pos++
          }
          pos
        }
        else -> active
      }

    val newStart = minOf(resolvedAnchor, nextActive)
    val newEnd = maxOf(resolvedAnchor, nextActive)
    return Triple(resolvedAnchor, newStart, newEnd)
  }
}
