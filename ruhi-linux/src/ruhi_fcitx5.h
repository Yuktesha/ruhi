/* SPDX-License-Identifier: Apache-2.0 */
#ifndef RUHI_FCITX5_H
#define RUHI_FCITX5_H

#include <memory>
#include <string>
#include <vector>

#include <fcitx-utils/key.h>
#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/candidatelist.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextproperty.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/instance.h>
#include <fcitx/text.h>

#include "ruhi_session.h"

namespace ruhi_fcitx5 {

class RuhiFcitx5Engine;

/**
 * @brief 各別輸入脈絡（InputContext）專屬之如喜輸入工作階段狀態。
 *
 * 採延遲初始化（Lazy Initialization）策略，僅於該輸入脈絡實際啟用或接收按鍵事件時，
 * 方配置底層 Rust `RuhiSessionHandle`，以節省桌面多視窗環境下之記憶體負荷。
 */
class RuhiState final : public fcitx::InputContextProperty {
public:
    explicit RuhiState(RuhiFcitx5Engine *engine, fcitx::InputContext *ic);
    ~RuhiState() override;

    RuhiState(const RuhiState &) = delete;
    RuhiState &operator=(const RuhiState &) = delete;

    RuhiSessionHandle *ensureSession();
    RuhiSessionHandle *session() const { return session_; }

    bool hasBuffer() const { return hasBuffer_; }
    bool fullwidthMode() const { return fullwidthMode_; }
    const std::string &modeBadge() const { return modeBadge_; }
    const std::string &keyboardMode() const { return keyboardMode_; }

    void updateCachedState(bool hasBuffer, bool fullwidthMode,
                           std::string modeBadge, std::string keyboardMode);

private:
    RuhiFcitx5Engine *engine_;
    fcitx::InputContext *ic_;
    RuhiSessionHandle *session_ = nullptr;
    bool hasBuffer_ = false;
    bool fullwidthMode_ = false;
    std::string modeBadge_ = "許";
    std::string keyboardMode_ = "hsu";
};

/**
 * @brief 如喜候選詞條目，支援滑鼠點擊或快捷操作直接呼叫核心工作階段選字。
 */
class RuhiCandidateWord final : public fcitx::CandidateWord {
public:
    RuhiCandidateWord(RuhiFcitx5Engine *engine, fcitx::Text text, int globalIndex);

    void select(fcitx::InputContext *inputContext) const override;

private:
    RuhiFcitx5Engine *engine_;
    int globalIndex_;
};

/**
 * @brief 如喜（RuhI）通用智慧型輸入法之 Fcitx5 V2 引擎實作。
 */
class RuhiFcitx5Engine final : public fcitx::InputMethodEngineV2 {
public:
    explicit RuhiFcitx5Engine(fcitx::Instance *instance);
    ~RuhiFcitx5Engine() override;

    void activate(const fcitx::InputMethodEntry &entry,
                  fcitx::InputContextEvent &event) override;
    void deactivate(const fcitx::InputMethodEntry &entry,
                    fcitx::InputContextEvent &event) override;
    void reset(const fcitx::InputMethodEntry &entry,
               fcitx::InputContextEvent &event) override;
    void keyEvent(const fcitx::InputMethodEntry &entry,
                  fcitx::KeyEvent &keyEvent) override;

    std::string subModeLabelImpl(const fcitx::InputMethodEntry &entry,
                                 fcitx::InputContext &ic) override;
    std::string subModeIconImpl(const fcitx::InputMethodEntry &entry,
                                fcitx::InputContext &ic) override;

    RuhiSessionHandle *createSessionHandle() const;
    void selectCandidate(fcitx::InputContext *ic, int globalIndex);

private:
    static std::string resolveDataDir();
    static std::string resolveUserDataDir();
    static std::string buildConfigJson(const std::string &dataDir,
                                       const std::string &userDataDir);
    static std::string mapKeyToRuhiString(const fcitx::Key &key,
                                          bool hasBuffer,
                                          bool fullwidthMode);
    static size_t utf8CharOffsetToByteOffset(const std::string &utf8,
                                             size_t charOffset);

    void applySnapshot(fcitx::InputContext *ic, RuhiState *state,
                       const std::string &jsonStr);
    void clearInputPanel(fcitx::InputContext *ic);

    fcitx::Instance *instance_;
    std::string dataDir_;
    std::string userDataDir_;
    std::string configJson_;
    fcitx::FactoryFor<RuhiState> factory_;
};

/**
 * @brief Fcitx5 擴充模組工廠類別，負責建立 `RuhiFcitx5Engine` 實例。
 */
class RuhiAddonFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override;
};

} // namespace ruhi_fcitx5

#endif /* RUHI_FCITX5_H */
