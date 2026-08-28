FROM rust:1.88-bookworm AS build

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    clang \
    libclang-dev \
    libopenblas-dev \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY modeling/Cargo.toml modeling/Cargo.lock ./
COPY modeling/src ./src

FROM build AS test
RUN --mount=type=cache,id=mortgage-model-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=mortgage-model-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=mortgage-model-debug-target,target=/src/target \
    cargo test --locked

FROM build AS release
RUN --mount=type=cache,id=mortgage-model-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=mortgage-model-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=mortgage-model-release-target,target=/src/target \
    cargo build --locked --release \
    && cp /src/target/release/mortgage-model /tmp/mortgage-model

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libopenblas0-pthread \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 model

COPY --from=release /tmp/mortgage-model /usr/local/bin/mortgage-model
USER model
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/mortgage-model"]
