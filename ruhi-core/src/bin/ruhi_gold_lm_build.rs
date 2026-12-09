// SPDX-License-Identifier: Apache-2.0
// ruhi-core/src/bin/ruhi_gold_lm_build.rs —
// 以純 GOLD v1.0 引擎編譯 `GLMP0001` 二進位語言包，並於嚴格盲測隔離前提下訓練與量化
// `GLMT0001` 純 GOLD INT8 因果微架構 Transformer 本機語意分析師 (`zh_tw_semantic_analyst.glmt`)，
// 完成 FNV-1a／SHA-256 驗證後同步部署至四處資料鏡像。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ruhi::router::generated_gold_tokenizer as gtk;
use ruhi::router::generated_gold_transformer_lm as gt;
use ruhi::router::generated_gold_transformer_v2 as gt2;
use ruhi::router::GoldSemanticAnalyst;
use serde_json::Value;

const PACK_STEMS: &[&str] = &[
    "zh_en_tech",
    "en_us_semantic",
    "ja_jp_semantic",
    "ko_kr_semantic",
];

/// 純非評測區臺灣正體中文與中英技術混打同音消歧訓練語句（嚴禁接觸 test.tsv / typing_tw.tsv / dev.tsv）。
const CURATED_TAIWAN_ZH_SEQUENCES: &[&str] = &[
    // 同音核心消歧對比：程式 vs 城市
    "寫 程式",
    "用 GOLD 寫 程式",
    "用 Rust 寫 程式",
    "我 用 GOLD 寫 程式",
    "開始 寫 程式",
    "正在 寫 程式",
    "工程師 寫 程式",
    "這座 城市",
    "美麗 城市",
    "這座 美麗 城市",
    "現代化 城市",
    "繁華 城市",
    // 本地語意分析師與 GOLD 生態系
    "本地 AI 語意 分析",
    "純本機 語意 分析師",
    "本地 GOLD 語意 分析師",
    "如喜 智慧型 輸入法",
    "如喜 輸入法 引擎",
    "自然 語言 處理",
    "因果 注意力 模型",
    "張量 量化 推理",
    "多語 語意 重排",
    "語言 模型 訓練",
    "編譯器 最佳化 設計",
    "資料 結構 演算法",
    "演算法 設計 分析",
    "記憶體 安全 檢查",
    "檔案 路徑 設定",
    "系統 效能 評估",
    "測試 系統 穩定",
    "開發 核心 專案",
    "執行 單元 測試",
    "驗證 完整 正確性",
    "正式 發布 版本",
    "已經 完成 部署",
    "重新 啟動 服務",
    "建立 完善 制度",
    "做出 正確 決定",
    "值得 深入 推薦",
    // 高頻同音對比：反應 vs 反映 / 權利 vs 權力 / 必須 vs 必需 / 在家裡 vs 再一次
    "反應 迅速",
    "市場 反應 迅速",
    "生理 反應 正常",
    "反映 問題",
    "直接 反映 問題",
    "真實 反映 現況",
    "權利 義務",
    "基本 權利 保障",
    "權力 結構",
    "權力 制衡 機制",
    "在家 裡",
    "我 在家 裡 休息",
    "再 一次",
    "請 再 一次 確認",
    "難以 辨識",
    "清楚 辨識 字詞",
    "臨床 檢驗",
    "血液 檢驗 報告",
    "必須 遵守 規範",
    "生活 必需 品",
    "取得 良好 成果",
    "取消 預約 申請",
    "完整 記錄 過程",
    "錄影 畫面 清晰",
    "影響 系統 運作",
    "電影 音響 效果",
    "經驗 累積 豐富",
    "風景 優美 宜人",
    "避免 錯誤 發生",
    "克服 困難 挑戰",
    "提供 完整 方案",
    "改善 使用 體驗",
    "提升 輸入 效率",
    "保留 傳統 文化",
    // 跨標點子句邊界語氣詞消歧（區分「，嗯，」與構詞實詞「感恩／恩惠」）
    "<punct> 嗯 <punct>",
    "<eos> 嗯 <punct>",
    "嗯 <punct> 嗯 <punct> 嗯",
    "<punct> 嗯 <punct> 目前",
    "<punct> 嗯 <punct> 好的",
    "<punct> 嗯 <punct> 我 知道了",
    "<punct> 喔 <punct>",
    "<punct> 啊 <punct>",
    "<punct> 唉 <punct>",
    "<punct> 咦 <punct>",
    "<punct> 欸 <punct>",
    "<punct> 喂 <punct>",
    "感 恩",
    "報 恩",
    "謝 恩",
    "恩 惠",
    "恩 人",
    "恩 情",
    "恩 師",
    "恩 典",
];

/// 純非評測區臺灣正體中文 v1.1 子詞／字元級成語與跨標點語意語料（嚴禁接觸 test.tsv / typing_tw.tsv / dev.tsv）。
const CURATED_V2_IDIOM_AND_SEMANTIC_TEXTS: &[(&str, usize)] = &[
    // 四字成語與衍生四字詞（「豔驚四座」「技驚四座」「語驚四座」「驚豔四座」）
    ("豔驚四座", 5),
    ("能否豔驚四座", 5),
    ("如喜能否豔驚四座", 4),
    ("作品豔驚四座", 4),
    ("表現豔驚四座", 4),
    ("寫出豔驚四座的文章", 3),
    ("展現豔驚四座的實力", 3),
    ("技驚四座", 4),
    ("出手技驚四座", 3),
    ("語驚四座", 4),
    ("演說語驚四座", 3),
    ("驚豔四座", 4),
    ("全場驚豔四座", 3),
    ("造型十分驚豔", 2),
    ("讓人相當驚豔", 2),
    // 對比專名（避免誤吸成語語境）
    ("燕京大學歷史悠久", 2),
    ("燕京古城文化", 2),
    ("古都燕京印象", 2),
    ("記京筆記", 1),
    ("雨京時節", 1),
    // 常見高頻四字成語
    ("名聞遐邇的學者", 3),
    ("表現脫穎而出", 3),
    ("彼此相得益彰", 3),
    ("構思匠心獨運", 3),
    ("技術爐火純青", 3),
    ("風格獨樹一幟", 3),
    ("令人耳目一新", 3),
    ("內容引人入勝", 3),
    ("事情水到渠成", 3),
    ("方法事半功倍", 3),
    ("計畫一舉兩得", 3),
    ("功能相輔相成", 3),
    ("學習循序漸進", 3),
    ("品質精益求精", 3),
    ("知識融會貫通", 3),
    ("設計別出心裁", 3),
    ("照顧無微不至", 3),
    ("進度突飛猛進", 3),
    ("業績蒸蒸日上", 3),
    ("工具如虎添翼", 3),
    ("效果錦上添花", 3),
    ("關鍵畫龍點睛", 3),
    ("地位舉足輕重", 3),
    ("舞台大放異彩", 3),
    ("才華光芒四射", 3),
    ("新人一鳴驚人", 3),
    ("氣勢不同凡響", 3),
    ("得獎實至名歸", 3),
    ("榮譽當之無愧", 3),
    ("結果不負眾望", 3),
    ("人選眾望所歸", 3),
    ("處理遊刃有餘", 3),
    ("操作得心應手", 3),
    ("建築嘆為觀止", 3),
    ("發揮淋漓盡致", 3),
    ("記憶歷歷在目", 3),
    ("經典念念不忘", 3),
    // 同音實詞消歧
    ("用GOLD寫程式", 4),
    ("開始寫程式", 3),
    ("工程師寫程式", 3),
    ("這座美麗城市", 4),
    ("現代繁華城市", 3),
    ("本地AI語意分析", 3),
    ("純本機語意分析師", 3),
    ("市場反應迅速", 3),
    ("生理反應正常", 3),
    ("直接反映問題", 3),
    ("真實反映現況", 3),
    ("基本權利義務", 3),
    ("國家權力結構", 3),
    ("我現在在家裡", 3),
    ("請再一次確認", 3),
    ("這個字難以辨識", 3),
    ("醫院臨床檢驗", 3),
    ("系統必須遵守規範", 3),
    ("日常工作必需品", 3),
    ("完整記錄過程", 3),
    ("電影音響震撼", 3),
    ("影響系統穩定", 3),
    // 跨標點語氣詞與實詞消歧
    ("，嗯，", 4),
    ("。嗯，", 4),
    ("，嗯，嗯，嗯，", 4),
    ("，嗯，目前正常", 3),
    ("，嗯，我知道了", 3),
    ("？嗯，很有道理", 3),
    ("，喔，原來如此", 2),
    ("心存感恩", 4),
    ("衷心報恩", 3),
    ("滴水謝恩", 3),
    ("師長恩惠", 3),
    ("生命恩人", 3),
    ("銘記恩情", 3),
];

fn find_repo_root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .ok_or_else(|| "cannot resolve repo root from CARGO_MANIFEST_DIR".to_string())?;
    Ok(root.to_path_buf())
}

fn mirror_dirs(root: &Path) -> [PathBuf; 4] {
    [
        root.join("ruhi_lexicon").join("data").join("gold_lm"),
        root.join("data").join("gold_lm"),
        root.join("scripts").join("data").join("gold_lm"),
        root.join("dist").join("data").join("gold_lm"),
    ]
}

fn build_glmp_packs(root: &Path, src_dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut outputs = Vec::new();
    for stem in PACK_STEMS {
        let tsv_path = src_dir.join(format!("{}.glm.tsv", stem));
        if !tsv_path.is_file() {
            return Err(format!("missing source TSV: {}", tsv_path.display()));
        }
        let mut analyst = GoldSemanticAnalyst::new();
        let summary = analyst.mount_tsv_file(&tsv_path)?;
        let glmp_bytes = analyst.export_model_glmp_bytes(&summary.id)?;

        // 驗證往返解碼與 FNV-1a 校驗和
        let mut verifier = GoldSemanticAnalyst::new();
        let dec_sum = verifier.mount_glmp_bytes(&glmp_bytes)?;
        if dec_sum.id != summary.id
            || dec_sum.unigrams != summary.unigrams
            || dec_sum.bigrams != summary.bigrams
            || dec_sum.trigrams != summary.trigrams
        {
            return Err(format!("GLMP0001 roundtrip mismatch for {}", stem));
        }

        let file_name = format!("{}.glmp", stem);
        println!(
            "[GLMP0001] {} -> {} ({} bytes | U={} B={} T={})",
            tsv_path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            file_name,
            glmp_bytes.len(),
            dec_sum.unigrams,
            dec_sum.bigrams,
            dec_sum.trigrams
        );
        outputs.push((file_name, glmp_bytes));
    }
    let _ = root;
    Ok(outputs)
}

fn is_clean_cjk_or_ascii_token(tok: &str) -> bool {
    let t = tok.trim();
    if t.is_empty() || t.contains('<') || t.contains('>') || t.contains('_') {
        return false;
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() > 4 {
        return false;
    }
    chars.iter().all(|c| {
        c.is_ascii_alphanumeric()
            || ('\u{4E00}'..='\u{9FFF}').contains(c)
            || ('\u{3400}'..='\u{4DBF}').contains(c)
    })
}

fn collect_blind_isolated_training_corpus(
    root: &Path,
    gold_dir: &Path,
) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let mut seqs: Vec<(Vec<String>, usize)> = Vec::new();
    let mut tok_freq: HashMap<String, usize> = HashMap::new();
    let mut curated_tokens: BTreeSet<String> = BTreeSet::new();

    // 1. 納入策展高辨識度臺灣正體中文與中英混打語料（權重較高以穩定核心同音對比）
    for &line in CURATED_TAIWAN_ZH_SEQUENCES {
        let toks: Vec<String> = line.split_whitespace().map(|s| s.to_string()).collect();
        if toks.len() >= 2 {
            for t in &toks {
                curated_tokens.insert(t.clone());
                *tok_freq.entry(t.clone()).or_insert(0) += 100;
            }
            seqs.push((toks, 2));
        }
    }

    // 2. 自 homophone_context_profiles.json（已嚴格盲測過濾 test.tsv / typing_tw.tsv）抽取高信賴二元語境對
    let profile_path = root
        .join("ruhi_lexicon")
        .join("data")
        .join("homophone_context_profiles.json");
    if profile_path.is_file() {
        let raw = fs::read_to_string(&profile_path)
            .map_err(|e| format!("failed to read {}: {}", profile_path.display(), e))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("invalid JSON in homophone_context_profiles.json: {}", e))?;
        if let Some(groups) = val.get("groups").and_then(Value::as_array) {
            let mut extracted = Vec::<(String, String, u64)>::new();
            for grp in groups {
                let Some(members) = grp.get("member_profiles").and_then(Value::as_object) else {
                    continue;
                };
                for (member, prof) in members {
                    if !is_clean_cjk_or_ascii_token(member) {
                        continue;
                    }
                    let Some(feats) = prof
                        .get("top_discriminative_contexts")
                        .and_then(Value::as_array)
                    else {
                        continue;
                    };
                    for f in feats {
                        let fname = f.get("feature").and_then(Value::as_str).unwrap_or("");
                        let mcnt = f.get("member_count").and_then(Value::as_u64).unwrap_or(0);
                        let ccnt = f
                            .get("competitor_count")
                            .and_then(Value::as_u64)
                            .unwrap_or(1);
                        if mcnt < 15 || ccnt > 0 {
                            continue;
                        }
                        if let Some(left) = fname.strip_prefix("L1:") {
                            if is_clean_cjk_or_ascii_token(left) {
                                extracted.push((left.to_string(), member.to_string(), mcnt));
                            }
                        } else if let Some(right) = fname.strip_prefix("R1:") {
                            if is_clean_cjk_or_ascii_token(right) {
                                extracted.push((member.to_string(), right.to_string(), mcnt));
                            }
                        }
                    }
                }
            }
            extracted.sort_by(|a, b| b.2.cmp(&a.2));
            let mut seen_pairs = HashSet::new();
            for (a, b, cnt) in extracted.into_iter().take(120) {
                if seen_pairs.insert((a.clone(), b.clone())) {
                    *tok_freq.entry(a.clone()).or_insert(0) += (cnt as usize).min(40);
                    *tok_freq.entry(b.clone()).or_insert(0) += (cnt as usize).min(40);
                    seqs.push((vec![a, b], 1));
                }
            }
        }
    }

    // 3. 自 data/gold_lm/zh_en_tech.glm.tsv 抽取高信心雙語科技詞對
    let tech_tsv = gold_dir.join("zh_en_tech.glm.tsv");
    if tech_tsv.is_file() {
        let raw = fs::read_to_string(&tech_tsv)
            .map_err(|e| format!("failed to read {}: {}", tech_tsv.display(), e))?;
        let mut tech_added = 0usize;
        for line in raw.lines() {
            if tech_added >= 45 {
                break;
            }
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 4 && (cols[0] == "B" || cols[0] == "BI") {
                if let Ok(lp) = cols[3].parse::<f64>() {
                    if lp >= -0.35
                        && is_clean_cjk_or_ascii_token(cols[1])
                        && is_clean_cjk_or_ascii_token(cols[2])
                    {
                        let a = cols[1].to_string();
                        let b = cols[2].to_string();
                        *tok_freq.entry(a.clone()).or_insert(0) += 20;
                        *tok_freq.entry(b.clone()).or_insert(0) += 20;
                        seqs.push((vec![a, b], 1));
                        tech_added += 1;
                    }
                }
            }
        }
    }

    // 4. 建構詞表（上限 256 詞元，保留所有策展核心詞 + 跨標點邊界詞元 + 高頻自動語境詞）
    let mut vocab_set: BTreeSet<String> = curated_tokens;
    let mut ranked: Vec<(String, usize)> = tok_freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (tok, _) in ranked {
        if vocab_set.len() >= 256 {
            break;
        }
        vocab_set.insert(tok);
    }
    let vocab: Vec<String> = vocab_set.iter().cloned().collect();

    let mut final_seqs = Vec::new();
    for (toks, rep) in seqs {
        if toks.iter().all(|t| vocab_set.contains(t)) {
            for _ in 0..rep {
                final_seqs.push(toks.clone());
            }
        }
    }

    Ok((vocab, final_seqs))
}

fn train_and_build_glmt(root: &Path, gold_dir: &Path) -> Result<Vec<u8>, String> {
    let (vocab, seqs) = collect_blind_isolated_training_corpus(root, gold_dir)?;
    println!(
        "[GLMT0001] Blind-isolated training corpus: vocab={}, sequences={}",
        vocab.len(),
        seqs.len()
    );

    let d_model = 16;
    let n_heads = 2;
    let d_ff = 32;
    let max_seq = 8;
    let mut model = gt::tlm_init_ref(&vocab, d_model, n_heads, d_ff, max_seq, 20261209);

    let t0 = Instant::now();
    let loss0 = gt::tlm_train_corpus_ref(&mut model, &seqs, 1, 0.085);
    let loss_mid = gt::tlm_train_corpus_ref(&mut model, &seqs, 18, 0.085);
    let loss_end = gt::tlm_train_corpus_ref(&mut model, &seqs, 16, 0.055);
    let train_secs = t0.elapsed().as_secs_f64();

    println!(
        "[GLMT0001] Pure-GOLD Transformer training completed in {:.2}s: loss epoch1={:.4} -> epoch19={:.4} -> epoch35={:.4}",
        train_secs, loss0, loss_mid, loss_end
    );
    if loss_end >= loss0 * 0.70 {
        return Err(format!(
            "Transformer training loss did not converge sufficiently: {} -> {}",
            loss0, loss_end
        ));
    }

    let qm = gt::tlm_quantize_ref(&model);
    let packed = gt::qtlm_encode_pack_ref(&qm);

    // 驗證解碼、SHA-256 完整性與量化前後推論一致度
    let dec = gt::qtlm_decode_pack_ref(&packed);
    if !gt::qtlm_status_ok(dec.status.clone()) {
        return Err(format!("GLMT0001 decode check failed: {:?}", dec.status));
    }
    if dec.sha256.len() != 64 {
        return Err("GLMT0001 SHA-256 length invalid".to_string());
    }

    let probes: &[(&[&str], &str, &str)] = &[
        (&["寫"], "程式", "城市"),
        (&["這座"], "城市", "程式"),
        (&["用", "GOLD", "寫"], "程式", "城市"),
        (&["本地", "AI", "語意"], "分析", "問題"),
        (&["反應"], "迅速", "問題"),
        (&["反映"], "問題", "迅速"),
        (&["<punct>"], "嗯", "恩"),
        (&["<eos>"], "嗯", "恩"),
        (&["嗯", "<punct>"], "嗯", "恩"),
        (&["感"], "恩", "嗯"),
    ];
    for &(ctx, better, worse) in probes {
        let ctx_vec: Vec<String> = ctx.iter().map(|s| s.to_string()).collect();
        let sc_better = gt::qtlm_score_next_ref(&dec.model, &ctx_vec, &better.to_string());
        let sc_worse = gt::qtlm_score_next_ref(&dec.model, &ctx_vec, &worse.to_string());
        println!(
            "[GLMT0001] Probe {:?} -> '{}' ({:.3}) vs '{}' ({:.3})",
            ctx, better, sc_better, worse, sc_worse
        );
        if sc_better <= sc_worse {
            return Err(format!(
                "Probe {:?} failed: '{}' ({:.3}) did not beat '{}' ({:.3})",
                ctx, better, sc_better, worse, sc_worse
            ));
        }
    }

    // 基準單次推論延遲量測
    let ctx_bench: Vec<String> = vec!["用".into(), "GOLD".into(), "寫".into()];
    let cand_bench = "程式".to_string();
    let t_inf = Instant::now();
    let mut sink = 0.0_f64;
    for _ in 0..200 {
        sink += gt::qtlm_score_next_ref(&dec.model, &ctx_bench, &cand_bench);
    }
    let avg_us = (t_inf.elapsed().as_secs_f64() * 1_000_000.0) / 200.0;
    println!(
        "[GLMT0001] Verified INT8 Transformer ({} bytes | SHA-256={} | avg inference={:.1} us | sink={:.3})",
        packed.len(),
        dec.sha256,
        avg_us,
        sink
    );

    Ok(packed)
}

fn train_and_build_gltk_and_glmt2() -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut tok_corpus: Vec<String> = Vec::new();
    let mut weighted_texts: Vec<(&str, usize)> = Vec::new();
    for &(txt, rep) in CURATED_V2_IDIOM_AND_SEMANTIC_TEXTS {
        for _ in 0..rep {
            tok_corpus.push(txt.to_string());
        }
        weighted_texts.push((txt, rep));
    }

    // 訓練純 GOLD CJK + BPE 子詞分詞器 (保留全字元回退並萃取高頻二字子詞)
    let tok = gtk::bpe_train_ref(&tok_corpus, 24, 4);
    let tok_pack = gtk::tok_encode_pack_ref(&tok);
    let tok_dec = gtk::tok_decode_pack_ref(&tok_pack);
    if !gtk::gltk_status_ok(tok_dec.status.clone()) {
        return Err(format!("GLTK0001 decode check failed: {:?}", tok_dec.status));
    }
    if tok_dec.sha256.len() != 64 {
        return Err("GLTK0001 SHA-256 length invalid".to_string());
    }

    // 驗證衍生四字詞與未見組合零 <unk> 覆蓋
    for probe in ["豔驚四座", "驚語四座", "寫出豔驚四座，嗯！"] {
        let ids = gtk::tok_encode_ids_ref(&tok_dec.tok, &probe.to_string());
        if ids.is_empty() || ids.iter().any(|&id| id == 0) {
            return Err(format!("GLTK0001 produced <unk> on `{}`: {:?}", probe, ids));
        }
    }

    println!(
        "[GLTK0001] Built subword tokenizer: vocab={}, merges={}, {} bytes (SHA-256={})",
        tok_dec.tok.vocab.len(),
        tok_dec.tok.merges.len(),
        tok_pack.len(),
        tok_dec.sha256
    );

    let max_rep = weighted_texts.iter().map(|&(_, r)| r).max().unwrap_or(1);
    let mut train_seqs: Vec<Vec<String>> = Vec::new();
    for pass in 0..max_rep {
        for &(txt, rep) in &weighted_texts {
            if pass < rep {
                let mut seq = Vec::new();
                if !txt.starts_with('，') && !txt.starts_with('。') && !txt.starts_with('？') {
                    seq.push("<bos>".to_string());
                }
                seq.extend(gtk::tok_encode_ref(&tok_dec.tok, &txt.to_string()));
                if seq.len() >= 2 {
                    train_seqs.push(seq);
                }
            }
        }
    }

    let n_layers = 2;
    let d_model = 24;
    let n_heads = 2;
    let d_ff = 48;
    let max_seq = 16;
    let mut model = gt2::tlm2_init_ref(
        &tok_dec.tok.vocab,
        n_layers,
        d_model,
        n_heads,
        d_ff,
        max_seq,
        20261209,
    );

    let t0 = Instant::now();
    let loss0 = gt2::tlm2_train_corpus_ref(&mut model, &train_seqs, 1, 0.032);
    let loss_mid = gt2::tlm2_train_corpus_ref(&mut model, &train_seqs, 18, 0.024);
    let loss_end = gt2::tlm2_train_corpus_ref(&mut model, &train_seqs, 22, 0.014);
    let train_secs = t0.elapsed().as_secs_f64();

    println!(
        "[GLMT0002] Pure-GOLD v2 Multi-Layer Transformer ({}L d={} h={}) trained in {:.2}s: loss epoch1={:.4} -> epoch19={:.4} -> epoch35={:.4}",
        n_layers, d_model, n_heads, train_secs, loss0, loss_mid, loss_end
    );
    if loss_end >= loss0 * 0.65 {
        return Err(format!(
            "Transformer v2 training loss did not converge sufficiently: {} -> {}",
            loss0, loss_end
        ));
    }

    let qm = gt2::tlm2_quantize_ref(&model);
    let packed = gt2::qtlm2_encode_pack_ref(&qm);
    let dec = gt2::qtlm2_decode_pack_ref(&packed);
    if !gt2::qtlm2_status_ok(dec.status.clone()) {
        return Err(format!("GLMT0002 decode check failed: {:?}", dec.status));
    }
    if dec.sha256.len() != 64 {
        return Err("GLMT0002 SHA-256 length invalid".to_string());
    }

    let seq_probes: &[(&str, &str, &str)] = &[
        ("", "豔驚四座", "燕京四座"),
        ("能否", "豔驚四座", "燕京四座"),
        ("", "技驚四座", "記京四座"),
        ("", "語驚四座", "雨京四座"),
        ("用GOLD寫", "程式", "城市"),
        ("這座美麗", "城市", "程式"),
        ("，", "嗯", "恩"),
        ("心存感", "恩", "嗯"),
    ];
    for &(ctx_str, better_str, worse_str) in seq_probes {
        let mut ctx_toks = if ctx_str.is_empty() {
            vec!["<bos>".to_string()]
        } else {
            let mut v = Vec::new();
            if !ctx_str.starts_with('，') && !ctx_str.starts_with('。') && !ctx_str.starts_with('？') {
                v.push("<bos>".to_string());
            }
            v.extend(gtk::tok_encode_ref(&tok_dec.tok, &ctx_str.to_string()));
            v
        };
        if ctx_toks.len() > 8 {
            ctx_toks = ctx_toks[ctx_toks.len() - 8..].to_vec();
        }
        let b_toks = gtk::tok_encode_ref(&tok_dec.tok, &better_str.to_string());
        let w_toks = gtk::tok_encode_ref(&tok_dec.tok, &worse_str.to_string());
        let sc_better = gt2::qtlm2_score_sequence_ref(&dec.model, &ctx_toks, &b_toks);
        let sc_worse = gt2::qtlm2_score_sequence_ref(&dec.model, &ctx_toks, &w_toks);
        println!(
            "[GLMT0002] Probe {:?} -> '{}' ({:.3}) vs '{}' ({:.3})",
            ctx_str, better_str, sc_better, worse_str, sc_worse
        );
        if sc_better <= sc_worse {
            return Err(format!(
                "V2 Probe {:?} failed: '{}' ({:.3}) did not beat '{}' ({:.3})",
                ctx_str, better_str, sc_better, worse_str, sc_worse
            ));
        }
    }

    // 驗證裝置端 On-Device LoRA 快速微調
    let mut lora = gt2::qtlm2_lora_init(dec.model.cfg.vocab_size, dec.model.cfg.d_model, 4, 8.0, 99);
    let lora_ctx = vec!["<bos>".to_string(), "能".to_string(), "否".to_string()];
    let before_lora = gt2::qtlm2_score_next_lora_ref(&dec.model, &lora, &lora_ctx, &"驚".to_string());
    let mut l_start = 0.0;
    let mut l_end = 0.0;
    for step in 0..6 {
        let loss = gt2::qtlm2_lora_adapt_step_ref(
            &dec.model,
            &mut lora,
            &lora_ctx,
            &"驚".to_string(),
            0.22,
        );
        if step == 0 {
            l_start = loss;
        }
        l_end = loss;
    }
    let after_lora = gt2::qtlm2_score_next_lora_ref(&dec.model, &lora, &lora_ctx, &"驚".to_string());
    if after_lora <= before_lora {
        return Err(format!(
            "LoRA adaptation check failed: score {} -> {}, loss {} -> {}",
            before_lora, after_lora, l_start, l_end
        ));
    }
    println!(
        "[GLMT0002] On-Device LoRA probe ok: score {:.3} -> {:.3} (loss {:.3} -> {:.3})",
        before_lora, after_lora, l_start, l_end
    );

    // 基準推論延遲量測
    let ctx_bench: Vec<String> = vec!["<bos>".into(), "能".into(), "否".into()];
    let cand_bench = gtk::tok_encode_ref(&tok_dec.tok, &"豔驚四座".to_string());
    let t_inf = Instant::now();
    let mut sink = 0.0_f64;
    for _ in 0..200 {
        sink += gt2::qtlm2_score_sequence_ref(&dec.model, &ctx_bench, &cand_bench);
    }
    let avg_us = (t_inf.elapsed().as_secs_f64() * 1_000_000.0) / 200.0;
    println!(
        "[GLMT0002] Verified v2 Transformer ({} bytes | SHA-256={} | avg seq inference={:.1} us | sink={:.3})",
        packed.len(),
        dec.sha256,
        avg_us,
        sink
    );

    Ok((tok_pack, packed))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = find_repo_root()?;
    let mirrors = mirror_dirs(&root);
    let primary_dir = &mirrors[0];
    if !primary_dir.is_dir() {
        return Err(format!("missing primary gold_lm dir: {}", primary_dir.display()).into());
    }

    let mut artifacts = build_glmp_packs(&root, primary_dir)?;
    let glmt_bytes = train_and_build_glmt(&root, primary_dir)?;
    artifacts.push(("zh_tw_semantic_analyst.glmt".to_string(), glmt_bytes));
    let (gltk_bytes, glmt2_bytes) = train_and_build_gltk_and_glmt2()?;
    artifacts.push(("zh_tw_subword.gltk".to_string(), gltk_bytes));
    artifacts.push(("zh_tw_transformer_v2.glmt2".to_string(), glmt2_bytes));

    for dir in &mirrors {
        fs::create_dir_all(dir)?;
        for (name, data) in &artifacts {
            let dst = dir.join(name);
            fs::write(&dst, data)?;
        }
        println!("[SYNC] Wrote {} GOLD v1.1 artifacts -> {}", artifacts.len(), dir.display());
    }

    Ok(())
}
