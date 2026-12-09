# Multi-stage Linux build for Cloud Run (asia-east1)
# Build context must include:
#   - ruhi-core/
#   - ruhi-wordchain-api/
#   - ruhi_lexicon/data/{lexicon_core.bin,ngram_zh_tw.bin,rlnm_zh_tw.bin,rlnm_zh_tw_r2l.bin,morpheme_ontology.json}
#   - wordchain_data/{lexicon_scored.json,zhuyin_map.json,word_overrides.json,story_data.js}

FROM rust:bookworm AS builder
WORKDIR /app

COPY ruhi-core ./ruhi-core
COPY ruhi-wordchain-api ./ruhi-wordchain-api
COPY ruhi_lexicon/data/morpheme_ontology.json ./ruhi_lexicon/data/morpheme_ontology.json
COPY ruhi_lexicon/data/cjk_geo_hierarchy.tsv ./ruhi_lexicon/data/cjk_geo_hierarchy.tsv
COPY ruhi_lexicon/data/kangxi_strokes_bmp.bin ./ruhi_lexicon/data/kangxi_strokes_bmp.bin

RUN cargo build --release --manifest-path /app/ruhi-wordchain-api/Cargo.toml

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /srv

COPY --from=builder /app/ruhi-wordchain-api/target/release/ruhi-wordchain-api /usr/local/bin/ruhi-wordchain-api
COPY ruhi_lexicon/data/lexicon_core.bin /srv/ruhi_data/lexicon_core.bin
COPY ruhi_lexicon/data/ngram_zh_tw.bin /srv/ruhi_data/ngram_zh_tw.bin
COPY ruhi_lexicon/data/rlnm_zh_tw.bin /srv/ruhi_data/rlnm_zh_tw.bin
COPY ruhi_lexicon/data/rlnm_zh_tw_r2l.bin /srv/ruhi_data/rlnm_zh_tw_r2l.bin
COPY ruhi_lexicon/data/morpheme_ontology.json /srv/ruhi_data/morpheme_ontology.json
COPY wordchain_data /srv/wordchain_data

ENV PORT=8080 \
    RUHI_DATA_DIR=/srv/ruhi_data \
    WORDCHAIN_DATA_DIR=/srv/wordchain_data \
    RLNM_THREADS=2 \
    RATE_LIMIT_RPM=60 \
    DEGRADED_MODE=false

EXPOSE 8080
CMD ["/usr/local/bin/ruhi-wordchain-api"]
