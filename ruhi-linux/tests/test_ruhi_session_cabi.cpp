/* SPDX-License-Identifier: Apache-2.0 */
#include "ruhi_session.h"

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>
#include <unistd.h>

namespace fs = std::filesystem;

namespace {

struct RuhiStringDeleter {
    void operator()(char *ptr) const noexcept {
        ruhi_session_free_string(ptr);
    }
};

using UniqueRuhiString = std::unique_ptr<char, RuhiStringDeleter>;

nlohmann::json parseAndFree(char *rawPtr, const char *ctx) {
    if (!rawPtr) {
        throw std::runtime_error(std::string(ctx) + ": C-ABI 回傳空指標");
    }
    UniqueRuhiString guard(rawPtr);
    const auto parsed = nlohmann::json::parse(guard.get(), nullptr, false);
    if (parsed.is_discarded() || !parsed.is_object()) {
        throw std::runtime_error(std::string(ctx) + ": 回傳無效 JSON：" +
                                 std::string(guard.get()));
    }
    return parsed;
}

void assertTrue(bool cond, const std::string &msg) {
    if (!cond) {
        throw std::runtime_error(msg);
    }
}

std::string resolveTestDataDir() {
    if (const char *env = std::getenv("RUHI_TEST_DATA_DIR")) {
        if (env[0] != '\0' && fs::is_regular_file(fs::path(env) / "lexicon_core.tsv")) {
            return std::string(env);
        }
    }

    const std::vector<fs::path> candidates = {
        fs::path("/mnt/c/ATGprjs/ruhi/ruhi_lexicon/data"),
        fs::path("../ruhi_lexicon/data"),
        fs::path("../../ruhi_lexicon/data"),
        fs::path("ruhi_lexicon/data"),
    };
    for (const auto &c : candidates) {
        std::error_code ec;
        if (fs::is_regular_file(c / "lexicon_core.tsv", ec)) {
            return fs::weakly_canonical(c, ec).string();
        }
    }
    throw std::runtime_error("找不到測試用 lexicon_core.tsv 資料目錄");
}

nlohmann::json typeKeys(RuhiSessionHandle *handle, const std::string &keys) {
    nlohmann::json last;
    for (char ch : keys) {
        const std::string keyStr(1, ch);
        last = parseAndFree(ruhi_session_process_key_str(handle, keyStr.c_str()),
                            "process_key_str");
    }
    return last;
}

} // namespace

int main() {
    const fs::path userDir =
        fs::path("/tmp") / ("ruhi_linux_cabi_test_" + std::to_string(::getpid()));
    std::error_code ec;
    fs::remove_all(userDir, ec);
    fs::create_directories(userDir, ec);

    struct DirGuard {
        fs::path dir;
        ~DirGuard() {
            std::error_code e;
            fs::remove_all(dir, e);
        }
    } dirGuard{userDir};

    const std::string dataDir = resolveTestDataDir();
    std::cout << "[INFO] data_dir=" << dataDir << "\n";
    std::cout << "[INFO] user_data_dir=" << userDir.string() << "\n";

    const nlohmann::json cfg = {
        {"user_data_dir", userDir.string()},
        {"enabled_keyboard_modes", {"hsu", "standard", "longkan", "english"}},
        {"initial_keyboard_mode", "hsu"},
        {"backtick_inline_mode", "aux_ime"},
        {"mount_extensions", true},
    };
    const std::string cfgStr = cfg.dump();

    RuhiSessionHandle *handle = ruhi_session_create(dataDir.c_str(), cfgStr.c_str());
    assertTrue(handle != nullptr, "ruhi_session_create 失敗");

    struct SessionGuard {
        RuhiSessionHandle *h;
        ~SessionGuard() { ruhi_session_destroy(h); }
    } sessionGuard{handle};

    // 1. 許氏雙拼：輸入 "cxrxj" -> composed == "輸入"，再按 "Return" -> committed_chunk == "輸入"
    {
        const auto s0 = parseAndFree(ruhi_session_get_state(handle), "get_state");
        assertTrue(s0.value("keyboard_mode", "") == "hsu",
                   "初始模式應為 hsu，實際：" + s0.value("keyboard_mode", ""));

        const auto typed = typeKeys(handle, "cxrxj");
        assertTrue(typed.value("has_buffer", false), "輸入 cxrxj 後應具緩衝區");
        assertTrue(typed.value("composed", "") == "輸入",
                   "cxrxj 應解碼為「輸入」，實際：" + typed.value("composed", ""));

        const auto ret = parseAndFree(
            ruhi_session_process_key_str(handle, "Return"), "Return");
        assertTrue(ret.value("committed_chunk", "") == "輸入",
                   "Return 後 committed_chunk 應為「輸入」，實際：" +
                       ret.value("committed_chunk", ""));
        assertTrue(!ret.value("has_buffer", true), "送出後緩衝區應清空");
        std::cout << "[PASS] 1. 許氏輸入 cxrxj -> 輸入 -> Return 送出\n";
    }

    // 2. 切換至標準大千 ("standard")："sc" + "Up" -> candidates 含 "你好"，選取後組字為 "你好"
    {
        const auto sw = parseAndFree(
            ruhi_session_set_keyboard_mode(handle, "standard"), "set_keyboard_mode");
        assertTrue(sw.value("keyboard_mode", "") == "standard",
                   "模式應切換為 standard");

        (void)typeKeys(handle, "sc");
        const auto up = parseAndFree(
            ruhi_session_process_key_str(handle, "Up"), "Up");
        assertTrue(up.value("show_candidates", false), "sc + Up 應顯示候選清單");

        const auto &cands = up.at("candidates");
        int nhIdx = -1;
        for (size_t i = 0; i < cands.size(); ++i) {
            if (cands[i].is_string() && cands[i].get<std::string>() == "你好") {
                nhIdx = static_cast<int>(i);
                break;
            }
        }
        assertTrue(nhIdx >= 0, "大千 sc + Up 候選清單應包含「你好」");

        const auto sel = parseAndFree(
            ruhi_session_select_candidate(handle, nhIdx), "select_candidate");
        assertTrue(sel.value("composed", "") == "你好",
                   "選取後應為「你好」，實際：" + sel.value("composed", ""));

        (void)parseAndFree(ruhi_session_reset(handle), "reset");
        std::cout << "[PASS] 2. 標準大千 sc + Up -> 選取「你好」\n";
    }

    // 3. 模式順向與逆向循環切換（涵蓋 longkan 與 english）
    {
        (void)parseAndFree(ruhi_session_set_keyboard_mode(handle, "hsu"), "set hsu");
        const auto c1 = parseAndFree(ruhi_session_cycle_mode(handle, 1), "cycle +1");
        assertTrue(c1.value("keyboard_mode", "") == "standard",
                   "hsu 順向應切至 standard");

        const auto c2 = parseAndFree(ruhi_session_cycle_mode(handle, 1), "cycle +1 (2)");
        assertTrue(c2.value("keyboard_mode", "") == "longkan",
                   "standard 順向應切至 longkan");
        assertTrue(c2.value("mode_badge", "") == "龍",
                   "longkan 徽章應為「龍」");

        const auto c3 = parseAndFree(ruhi_session_cycle_mode(handle, 1), "cycle +1 (3)");
        assertTrue(c3.value("keyboard_mode", "") == "english",
                   "longkan 順向應切至 english");

        const auto b1 = parseAndFree(ruhi_session_cycle_mode(handle, 0), "cycle -1");
        assertTrue(b1.value("keyboard_mode", "") == "longkan",
                   "english 逆向應退回 longkan");
        std::cout << "[PASS] 3. 多模式循環切換（hsu <-> standard <-> longkan <-> english）\n";
    }

    // 4. P2-4 擴充套件掛載測試（vi-telex: "vieejt" -> "việt"）與使用者目錄讀寫隔離驗證
    {
        const auto viSw = parseAndFree(
            ruhi_session_set_keyboard_mode(handle, "vi-telex"), "set vi-telex");
        assertTrue(viSw.value("keyboard_mode", "") == "vi-telex",
                   "應成功切換至 vi-telex 擴充套件");

        const auto viTyped = typeKeys(handle, "vieejt");
        const std::string viComposed = viTyped.value("composed", "");
        assertTrue(viComposed == "vi\xE1\xBB\x87t",
                   "vi-telex 輸入 vieejt 應組出「việt」，實際：" + viComposed);

        const auto viRet = parseAndFree(
            ruhi_session_process_key_str(handle, "Return"), "vi-telex Return");
        assertTrue(viRet.value("committed_chunk", "") == "vi\xE1\xBB\x87t",
                   "vi-telex Return 送出應為「việt」");
        std::cout << "[PASS] 4. P2-4 擴充套件 vi-telex (vieejt -> việt) 驗證通過\n";
    }

    // 5. 空指標釋放與無效索引保護
    ruhi_session_free_string(nullptr);
    assertTrue(ruhi_session_select_candidate(handle, -1) == nullptr,
               "負數候選索引應安全回傳 NULL");
    std::cout << "[PASS] 5. C-ABI 邊界保護與資源釋放檢查通過\n";

    return 0;
}
