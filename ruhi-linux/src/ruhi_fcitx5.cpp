/* SPDX-License-Identifier: Apache-2.0 */
#include "ruhi_fcitx5.h"

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <utility>
#include <vector>

#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/keysym.h>
#include <fcitx-utils/textformatflags.h>
#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/userinterface.h>
#include <nlohmann/json.hpp>

namespace fs = std::filesystem;

namespace ruhi_fcitx5 {

namespace {

struct RuhiStringDeleter {
    void operator()(char *ptr) const noexcept {
        ruhi_session_free_string(ptr);
    }
};

using UniqueRuhiString = std::unique_ptr<char, RuhiStringDeleter>;

std::string takeRuhiString(char *ptr) {
    if (!ptr) {
        return {};
    }
    UniqueRuhiString guard(ptr);
    return std::string(guard.get());
}

std::string readEnvNonEmpty(const char *name) {
    const char *val = std::getenv(name);
    if (!val || val[0] == '\0') {
        return {};
    }
    return std::string(val);
}

bool isValidDataDir(const fs::path &dir) {
    std::error_code ec;
    return fs::is_regular_file(dir / "lexicon_core.tsv", ec);
}

std::string extractSurroundingPrefixUtf8(const std::string &fullText,
                                         std::size_t cursorPos,
                                         std::size_t anchorPos,
                                         std::size_t maxChars) {
    if (fullText.empty() || maxChars == 0) {
        return {};
    }
    const std::size_t endChars = std::min(cursorPos, anchorPos);
    std::vector<std::size_t> charStarts;
    charStarts.reserve(std::min<std::size_t>(fullText.size(), endChars + 1));
    std::size_t pos = 0;
    while (pos < fullText.size() && charStarts.size() < endChars) {
        charStarts.push_back(pos);
        const unsigned char b = static_cast<unsigned char>(fullText[pos]);
        std::size_t step = 1;
        if ((b & 0xE0) == 0xC0) {
            step = 2;
        } else if ((b & 0xF0) == 0xE0) {
            step = 3;
        } else if ((b & 0xF8) == 0xF0) {
            step = 4;
        }
        pos = std::min(fullText.size(), pos + step);
    }
    if (charStarts.empty()) {
        return {};
    }
    const std::size_t keepFromIdx =
        charStarts.size() > maxChars ? (charStarts.size() - maxChars) : 0;
    const std::size_t startByte = charStarts[keepFromIdx];
    return fullText.substr(startByte, pos - startByte);
}

} // namespace

// ---------------------------------------------------------------------------
// RuhiState
// ---------------------------------------------------------------------------

RuhiState::RuhiState(RuhiFcitx5Engine *engine, fcitx::InputContext *ic)
    : engine_(engine), ic_(ic) {}

RuhiState::~RuhiState() {
    if (session_) {
        ruhi_session_destroy(session_);
        session_ = nullptr;
    }
}

RuhiSessionHandle *RuhiState::ensureSession() {
    if (!session_ && engine_) {
        session_ = engine_->createSessionHandle();
        if (session_) {
            const std::string snap = takeRuhiString(ruhi_session_get_state(session_));
            if (!snap.empty()) {
                const auto parsed = nlohmann::json::parse(snap, nullptr, false);
                if (!parsed.is_discarded() && parsed.is_object()) {
                    hasBuffer_ = parsed.value("has_buffer", false);
                    fullwidthMode_ = parsed.value("fullwidth_mode", false);
                    modeBadge_ = parsed.value("mode_badge", std::string("許"));
                    keyboardMode_ = parsed.value("keyboard_mode", std::string("hsu"));
                }
            }
        }
    }
    return session_;
}

void RuhiState::updateCachedState(bool hasBuffer, bool fullwidthMode,
                                  std::string modeBadge, std::string keyboardMode) {
    hasBuffer_ = hasBuffer;
    fullwidthMode_ = fullwidthMode;
    if (!modeBadge.empty()) {
        modeBadge_ = std::move(modeBadge);
    }
    if (!keyboardMode.empty()) {
        keyboardMode_ = std::move(keyboardMode);
    }
}

// ---------------------------------------------------------------------------
// RuhiCandidateWord
// ---------------------------------------------------------------------------

RuhiCandidateWord::RuhiCandidateWord(RuhiFcitx5Engine *engine,
                                     fcitx::Text text,
                                     int globalIndex)
    : fcitx::CandidateWord(std::move(text)),
      engine_(engine),
      globalIndex_(globalIndex) {}

void RuhiCandidateWord::select(fcitx::InputContext *inputContext) const {
    if (engine_ && inputContext) {
        engine_->selectCandidate(inputContext, globalIndex_);
    }
}

// ---------------------------------------------------------------------------
// RuhiFcitx5Engine
// ---------------------------------------------------------------------------

RuhiFcitx5Engine::RuhiFcitx5Engine(fcitx::Instance *instance)
    : instance_(instance),
      dataDir_(resolveDataDir()),
      userDataDir_(resolveUserDataDir()),
      configJson_(buildConfigJson(dataDir_, userDataDir_)),
      factory_([this](fcitx::InputContext &ic) {
          return new RuhiState(this, &ic);
      }) {
    if (instance_) {
        instance_->inputContextManager().registerProperty("ruhiState", &factory_);
    }
}

RuhiFcitx5Engine::~RuhiFcitx5Engine() {
    if (factory_.registered()) {
        factory_.unregister();
    }
}

std::string RuhiFcitx5Engine::resolveDataDir() {
    const std::string envDataDir = readEnvNonEmpty("RUHI_DATA_DIR");
    if (!envDataDir.empty()) {
        return envDataDir;
    }

    const std::string xdgDataHome = readEnvNonEmpty("XDG_DATA_HOME");
    const std::string home = readEnvNonEmpty("HOME");

    fs::path userLocalData;
    if (!xdgDataHome.empty()) {
        userLocalData = fs::path(xdgDataHome) / "ruhi" / "data";
    } else if (!home.empty()) {
        userLocalData = fs::path(home) / ".local" / "share" / "ruhi" / "data";
    }

    if (!userLocalData.empty() && isValidDataDir(userLocalData)) {
        return userLocalData.string();
    }

    const fs::path systemData("/usr/share/ruhi/data");
    if (isValidDataDir(systemData)) {
        return systemData.string();
    }

    if (!userLocalData.empty()) {
        return userLocalData.string();
    }
    return systemData.string();
}

std::string RuhiFcitx5Engine::resolveUserDataDir() {
    const std::string xdgDataHome = readEnvNonEmpty("XDG_DATA_HOME");
    if (!xdgDataHome.empty()) {
        return (fs::path(xdgDataHome) / "ruhi").string();
    }
    const std::string home = readEnvNonEmpty("HOME");
    if (!home.empty()) {
        return (fs::path(home) / ".local" / "share" / "ruhi").string();
    }
    return "/tmp/ruhi";
}

std::string RuhiFcitx5Engine::buildConfigJson(const std::string &dataDir,
                                              const std::string &userDataDir) {
    nlohmann::json cfg = nlohmann::json::object();

    fs::path configPath;
    const std::string xdgConfigHome = readEnvNonEmpty("XDG_CONFIG_HOME");
    const std::string home = readEnvNonEmpty("HOME");
    if (!xdgConfigHome.empty()) {
        configPath = fs::path(xdgConfigHome) / "ruhi" / "config.json";
    } else if (!home.empty()) {
        configPath = fs::path(home) / ".config" / "ruhi" / "config.json";
    }

    std::error_code ec;
    if (!configPath.empty() && fs::is_regular_file(configPath, ec)) {
        std::ifstream ifs(configPath);
        if (ifs.is_open()) {
            auto parsed = nlohmann::json::parse(ifs, nullptr, false);
            if (!parsed.is_discarded() && parsed.is_object()) {
                cfg = std::move(parsed);
            }
        }
    }

    if (!cfg.contains("user_data_dir") || !cfg["user_data_dir"].is_string() ||
        cfg["user_data_dir"].get<std::string>().empty()) {
        cfg["user_data_dir"] = userDataDir;
    }

    if (!cfg.contains("enabled_keyboard_modes") ||
        !cfg["enabled_keyboard_modes"].is_array() ||
        cfg["enabled_keyboard_modes"].empty()) {
        cfg["enabled_keyboard_modes"] = nlohmann::json::array({
            "hsu", "standard", "et26", "pinyin", "longkan", "four_corner",
            "cangjie", "array30", "japanese", "korean", "english"
        });
    }

    if (!cfg.contains("backtick_inline_mode") ||
        !cfg["backtick_inline_mode"].is_string()) {
        cfg["backtick_inline_mode"] = "aux_ime";
    }

    if (!cfg.contains("mount_extensions") ||
        !cfg["mount_extensions"].is_boolean()) {
        cfg["mount_extensions"] = true;
    }

    if (!cfg.contains("enable_neural_reranker") ||
        !cfg["enable_neural_reranker"].is_boolean()) {
        const bool hasNeuralModel =
            fs::is_regular_file(fs::path(dataDir) / "rlnm_zh_tw.bin", ec);
        cfg["enable_neural_reranker"] = hasNeuralModel;
    }

    return cfg.dump();
}

RuhiSessionHandle *RuhiFcitx5Engine::createSessionHandle() const {
    return ruhi_session_create(dataDir_.c_str(), configJson_.c_str());
}

size_t RuhiFcitx5Engine::utf8CharOffsetToByteOffset(const std::string &utf8,
                                                    size_t charOffset) {
    size_t chars = 0;
    size_t bytes = 0;
    const size_t len = utf8.size();
    while (bytes < len && chars < charOffset) {
        const unsigned char c = static_cast<unsigned char>(utf8[bytes]);
        size_t charBytes = 1;
        if ((c & 0x80U) == 0x00U) {
            charBytes = 1;
        } else if ((c & 0xE0U) == 0xC0U) {
            charBytes = 2;
        } else if ((c & 0xF0U) == 0xE0U) {
            charBytes = 3;
        } else if ((c & 0xF8U) == 0xF0U) {
            charBytes = 4;
        }
        if (bytes + charBytes > len) {
            bytes = len;
            break;
        }
        bytes += charBytes;
        ++chars;
    }
    return bytes;
}

std::string RuhiFcitx5Engine::mapKeyToRuhiString(const fcitx::Key &key,
                                                 bool hasBuffer,
                                                 bool fullwidthMode) {
    const fcitx::KeyStates states = key.states();
    const bool hasCtrl = states.test(fcitx::KeyState::Ctrl);
    const bool hasShift = states.test(fcitx::KeyState::Shift);
    const bool hasAlt = states.test(fcitx::KeyState::Alt);
    const bool hasSuper = states.test(fcitx::KeyState::Super);

    // 放行 Alt 與 Super 系統級快捷鍵
    if (hasAlt || hasSuper) {
        return {};
    }

    const fcitx::KeySym sym = key.sym();

    // Ctrl 組合鍵僅於組字緩衝區作用中時處理核心編輯指令，其餘 Ctrl+C / Ctrl+V 等一律放行
    if (hasCtrl) {
        if (!hasBuffer) {
            return {};
        }
        if (sym == FcitxKey_BackSpace && !hasShift) {
            return "Ctrl+BackSpace";
        }
        if (sym == FcitxKey_Delete && !hasShift) {
            return "Ctrl+Delete";
        }
        if ((sym == FcitxKey_Return || sym == FcitxKey_KP_Enter) && !hasShift) {
            return "Ctrl+Return";
        }
        if (sym == FcitxKey_Up) {
            return hasShift ? "Ctrl+Shift+Up" : "Ctrl+Up";
        }
        if (sym == FcitxKey_Down) {
            return hasShift ? "Ctrl+Shift+Down" : "Ctrl+Down";
        }
        if (sym == FcitxKey_Left) {
            return hasShift ? "Ctrl+Shift+Left" : "Ctrl+Left";
        }
        if (sym == FcitxKey_Right) {
            return hasShift ? "Ctrl+Shift+Right" : "Ctrl+Right";
        }
        if ((sym == FcitxKey_a || sym == FcitxKey_A) && !hasShift) {
            return "Ctrl+A";
        }
        if (sym == FcitxKey_z || sym == FcitxKey_Z) {
            return hasShift ? "Ctrl+Shift+Z" : "Ctrl+Z";
        }
        if ((sym == FcitxKey_y || sym == FcitxKey_Y || sym == FcitxKey_r || sym == FcitxKey_R) &&
            !hasShift) {
            return "Ctrl+Y";
        }
        return {};
    }

    switch (sym) {
    case FcitxKey_Return:
    case FcitxKey_KP_Enter:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Return" : "Return";

    case FcitxKey_BackSpace:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+BackSpace" : "BackSpace";

    case FcitxKey_Delete:
        return hasBuffer ? "Delete" : std::string();

    case FcitxKey_Insert:
        return (hasBuffer && !hasShift) ? "Insert" : std::string();

    case FcitxKey_Escape:
        return hasBuffer ? "Escape" : std::string();

    case FcitxKey_Tab:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Tab" : "Tab";

    case FcitxKey_ISO_Left_Tab:
        return hasBuffer ? "Shift+Tab" : std::string();

    case FcitxKey_space:
    case FcitxKey_KP_Space:
        // Shift+Space 已於 keyEvent 前段處理全半形切換；未組字且半形時將空白鍵直接放行予應用程式
        if (!hasBuffer && !fullwidthMode) {
            return {};
        }
        return "Space";

    case FcitxKey_Up:
        return hasBuffer ? "Up" : std::string();

    case FcitxKey_Down:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Down" : "Down";

    case FcitxKey_Left:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Left" : "Left";

    case FcitxKey_Right:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Right" : "Right";

    case FcitxKey_Home:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+Home" : "Home";

    case FcitxKey_End:
        if (!hasBuffer) {
            return {};
        }
        return hasShift ? "Shift+End" : "End";

    case FcitxKey_Page_Up:
        return hasBuffer ? "PageUp" : std::string();

    case FcitxKey_Page_Down:
        return hasBuffer ? "PageDown" : std::string();

    case FcitxKey_KP_Decimal:
    case FcitxKey_KP_Separator:
        return hasBuffer ? "KP_Decimal" : std::string();

    case FcitxKey_KP_0:
    case FcitxKey_KP_1:
    case FcitxKey_KP_2:
    case FcitxKey_KP_3:
    case FcitxKey_KP_4:
    case FcitxKey_KP_5:
    case FcitxKey_KP_6:
    case FcitxKey_KP_7:
    case FcitxKey_KP_8:
    case FcitxKey_KP_9: {
        if (!hasBuffer && !fullwidthMode) {
            return {};
        }
        const char digit = static_cast<char>('0' + (sym - FcitxKey_KP_0));
        return std::string(1, digit);
    }

    case FcitxKey_KP_Add:
        return hasBuffer ? "KP_Add" : std::string();
    case FcitxKey_KP_Subtract:
        return hasBuffer ? "KP_Subtract" : std::string();
    case FcitxKey_KP_Multiply:
        return hasBuffer ? "KP_Multiply" : std::string();
    case FcitxKey_KP_Divide:
        return hasBuffer ? "KP_Divide" : std::string();
    case FcitxKey_KP_Equal:
        return hasBuffer ? "KP_Equal" : std::string();

    default:
        break;
    }

    // 可列印 ASCII 字元（0x21..0x7E，空白鍵 0x20 已於上方處理）
    if (sym >= 0x21U && sym <= 0x7EU) {
        return std::string(1, static_cast<char>(sym));
    }

    return {};
}

void RuhiFcitx5Engine::clearInputPanel(fcitx::InputContext *ic) {
    if (!ic) {
        return;
    }
    ic->inputPanel().reset();
    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

void RuhiFcitx5Engine::applySnapshot(fcitx::InputContext *ic,
                                     RuhiState *state,
                                     const std::string &jsonStr) {
    if (!ic || !state || jsonStr.empty()) {
        return;
    }

    const auto j = nlohmann::json::parse(jsonStr, nullptr, false);
    if (j.is_discarded() || !j.is_object()) {
        return;
    }

    const std::string prevBadge = state->modeBadge();
    const bool prevFullwidth = state->fullwidthMode();

    const bool hasBuffer = j.value("has_buffer", false);
    const bool showCandidates = j.value("show_candidates", false);
    const bool fullwidthMode = j.value("fullwidth_mode", false);
    const std::string modeBadge = j.value("mode_badge", std::string("許"));
    const std::string keyboardMode = j.value("keyboard_mode", std::string("hsu"));
    const std::string quickKeyMode = j.value("quick_key_mode", std::string("1234"));
    const std::string composed = j.value("composed", std::string());
    const std::string preeditRaw = j.value("preedit", std::string());
    const size_t cursorPosChars = j.value("cursor_pos", static_cast<size_t>(0));
    const int selectionStart = j.value("selection_start", -1);
    const int selectionEnd = j.value("selection_end", -1);
    const int candidateIdx = j.value("candidate_idx", 0);
    const int pageSize = j.value("page_size", 9);
    const std::string committedChunk = j.value("committed_chunk", std::string());

    std::vector<std::string> candidates;
    if (j.contains("candidates") && j["candidates"].is_array()) {
        for (const auto &item : j["candidates"]) {
            if (item.is_string()) {
                candidates.push_back(item.get<std::string>());
            }
        }
    }

    state->updateCachedState(hasBuffer, fullwidthMode, modeBadge, keyboardMode);

    if (!committedChunk.empty()) {
        ic->commitString(committedChunk);
    }

    auto &panel = ic->inputPanel();
    panel.reset();

    const std::string displayText = !composed.empty() ? composed : preeditRaw;
    if (hasBuffer && !displayText.empty()) {
        fcitx::Text preeditText;
        if (!composed.empty() && selectionStart >= 0 && selectionEnd > selectionStart) {
            const size_t sByte = utf8CharOffsetToByteOffset(
                displayText, static_cast<size_t>(selectionStart));
            const size_t eByte = utf8CharOffsetToByteOffset(
                displayText, static_cast<size_t>(selectionEnd));
            if (sByte > 0) {
                preeditText.append(displayText.substr(0, sByte),
                                   fcitx::TextFormatFlag::Underline);
            }
            if (eByte > sByte) {
                preeditText.append(displayText.substr(sByte, eByte - sByte),
                                   fcitx::TextFormatFlags{
                                       fcitx::TextFormatFlag::Underline,
                                       fcitx::TextFormatFlag::HighLight});
            }
            if (eByte < displayText.size()) {
                preeditText.append(displayText.substr(eByte),
                                   fcitx::TextFormatFlag::Underline);
            }
        } else {
            preeditText.append(displayText, fcitx::TextFormatFlag::Underline);
        }

        const size_t cursorByte =
            utf8CharOffsetToByteOffset(displayText, cursorPosChars);
        preeditText.setCursor(static_cast<int>(cursorByte));

        if (ic->capabilityFlags().test(fcitx::CapabilityFlag::Preedit)) {
            panel.setClientPreedit(preeditText);
        } else {
            panel.setPreedit(preeditText);
        }
    }

    if (hasBuffer || showCandidates) {
        std::string auxStr = "[如喜 | " + state->modeBadge();
        if (fullwidthMode) {
            auxStr += "·全";
        }
        auxStr += "]";
        panel.setAuxUp(fcitx::Text(std::move(auxStr)));
    }

    if (showCandidates && !candidates.empty()) {
        auto candList = std::make_unique<fcitx::CommonCandidateList>();
        const int effPageSize = (pageSize > 0 && pageSize <= 10) ? pageSize : 9;
        candList->setPageSize(effPageSize);
        candList->setLayoutHint(fcitx::CandidateLayoutHint::Horizontal);

        if (quickKeyMode == "asdf") {
            candList->setLabels(
                {"a. ", "s. ", "d. ", "f. ", "g. ", "h. ", "j. ", "k. ", "l. "});
        } else {
            candList->setLabels(
                {"1. ", "2. ", "3. ", "4. ", "5. ", "6. ", "7. ", "8. ", "9. "});
        }

        for (size_t i = 0; i < candidates.size(); ++i) {
            candList->append<RuhiCandidateWord>(
                this, fcitx::Text(candidates[i]), static_cast<int>(i));
        }

        const int totalCands = static_cast<int>(candidates.size());
        const int clampedIdx =
            (candidateIdx >= 0 && candidateIdx < totalCands) ? candidateIdx : 0;
        candList->setGlobalCursorIndex(clampedIdx);
        panel.setCandidateList(std::move(candList));
    }

    ic->updatePreedit();
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
    if (prevBadge != state->modeBadge() || prevFullwidth != state->fullwidthMode()) {
        ic->updateUserInterface(fcitx::UserInterfaceComponent::StatusArea);
    }
}

void RuhiFcitx5Engine::activate(const fcitx::InputMethodEntry &entry,
                                fcitx::InputContextEvent &event) {
    FCITX_UNUSED(entry);
    auto *ic = event.inputContext();
    if (!ic) {
        return;
    }
    auto *state = ic->propertyFor(&factory_);
    if (state) {
        state->ensureSession();
    }
    ic->updateUserInterface(fcitx::UserInterfaceComponent::StatusArea);
}

void RuhiFcitx5Engine::deactivate(const fcitx::InputMethodEntry &entry,
                                  fcitx::InputContextEvent &event) {
    FCITX_UNUSED(entry);
    auto *ic = event.inputContext();
    if (!ic) {
        return;
    }
    clearInputPanel(ic);
}

void RuhiFcitx5Engine::reset(const fcitx::InputMethodEntry &entry,
                             fcitx::InputContextEvent &event) {
    FCITX_UNUSED(entry);
    auto *ic = event.inputContext();
    if (!ic) {
        return;
    }
    auto *state = ic->propertyFor(&factory_);
    if (state && state->session()) {
        const std::string snap =
            takeRuhiString(ruhi_session_reset(state->session()));
        applySnapshot(ic, state, snap);
        return;
    }
    clearInputPanel(ic);
}

void RuhiFcitx5Engine::keyEvent(const fcitx::InputMethodEntry &entry,
                                fcitx::KeyEvent &keyEvent) {
    FCITX_UNUSED(entry);
    if (keyEvent.isRelease()) {
        return;
    }

    auto *ic = keyEvent.inputContext();
    if (!ic) {
        return;
    }
    auto *state = ic->propertyFor(&factory_);
    if (!state) {
        return;
    }
    RuhiSessionHandle *session = state->ensureSession();
    if (!session) {
        return;
    }

    const fcitx::Key key = keyEvent.key();
    const fcitx::KeyStates states = key.states();
    const bool hasCtrl = states.test(fcitx::KeyState::Ctrl);
    const bool hasShift = states.test(fcitx::KeyState::Shift);
    const bool hasAlt = states.test(fcitx::KeyState::Alt);
    const bool hasSuper = states.test(fcitx::KeyState::Super);

    // Caps Lock 模式切換（Ctrl+CapsLock 順向循環、Shift+CapsLock 逆向循環、單按對切）
    if (key.sym() == FcitxKey_Caps_Lock && !hasAlt && !hasSuper) {
        std::string snap;
        if (hasCtrl && !hasShift) {
            snap = takeRuhiString(ruhi_session_cycle_mode(session, 1));
        } else if (hasShift && !hasCtrl) {
            snap = takeRuhiString(ruhi_session_cycle_mode(session, 0));
        } else if (!hasCtrl && !hasShift) {
            snap = takeRuhiString(ruhi_session_toggle_mode(session));
        }
        if (!snap.empty()) {
            applySnapshot(ic, state, snap);
            keyEvent.filterAndAccept();
            return;
        }
    }

    // Shift + Space：半形／全形切換
    if (key.sym() == FcitxKey_space && hasShift && !hasCtrl && !hasAlt && !hasSuper) {
        const std::string snap =
            takeRuhiString(ruhi_session_toggle_fullwidth(session));
        if (!snap.empty()) {
            applySnapshot(ic, state, snap);
            keyEvent.filterAndAccept();
            return;
        }
    }

    const std::string ruhiKey =
        mapKeyToRuhiString(key, state->hasBuffer(), state->fullwidthMode());
    if (ruhiKey.empty()) {
        return;
    }

    if (!state->hasBuffer() &&
        ic->capabilityFlags().test(fcitx::CapabilityFlag::SurroundingText) &&
        ic->surroundingText().isValid()) {
        const auto &st = ic->surroundingText();
        const std::string prefix = extractSurroundingPrefixUtf8(
            st.text(), st.cursor(), st.anchor(), 192);
        if (!prefix.empty()) {
            takeRuhiString(
                ruhi_session_set_surrounding_prefix(session, prefix.c_str()));
        }
    }

    const std::string snap =
        takeRuhiString(ruhi_session_process_key_str(session, ruhiKey.c_str()));
    if (snap.empty()) {
        return;
    }

    const auto parsed = nlohmann::json::parse(snap, nullptr, false);
    if (parsed.is_discarded() || !parsed.is_object()) {
        return;
    }

    const std::string action = parsed.value("action", std::string());
    const bool hasBufferAfter = parsed.value("has_buffer", false);
    const std::string committedChunk =
        parsed.value("committed_chunk", std::string());

    if (action == "none" && !hasBufferAfter && committedChunk.empty()) {
        return;
    }

    applySnapshot(ic, state, snap);
    keyEvent.filterAndAccept();
}

void RuhiFcitx5Engine::selectCandidate(fcitx::InputContext *ic, int globalIndex) {
    if (!ic || globalIndex < 0) {
        return;
    }
    auto *state = ic->propertyFor(&factory_);
    if (!state || !state->session()) {
        return;
    }
    const std::string snap =
        takeRuhiString(ruhi_session_select_candidate(state->session(), globalIndex));
    applySnapshot(ic, state, snap);
}

std::string RuhiFcitx5Engine::subModeLabelImpl(const fcitx::InputMethodEntry &entry,
                                               fcitx::InputContext &ic) {
    FCITX_UNUSED(entry);
    auto *state = ic.propertyFor(&factory_);
    if (!state) {
        return "許";
    }
    if (state->fullwidthMode()) {
        return state->modeBadge() + "·全";
    }
    return state->modeBadge();
}

std::string RuhiFcitx5Engine::subModeIconImpl(const fcitx::InputMethodEntry &entry,
                                              fcitx::InputContext &ic) {
    FCITX_UNUSED(entry);
    FCITX_UNUSED(ic);
    return "fcitx-ruhi";
}

fcitx::AddonInstance *RuhiAddonFactory::create(fcitx::AddonManager *manager) {
    return new RuhiFcitx5Engine(manager->instance());
}

} // namespace ruhi_fcitx5

FCITX_ADDON_FACTORY(ruhi_fcitx5::RuhiAddonFactory);
