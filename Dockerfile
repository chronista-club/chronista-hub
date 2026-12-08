# syntax=docker/dockerfile:1

# builder/runtime の glibc 不一致による起動失敗を防ぐため、両方を trixie に固定する。
FROM rust:1.95-trixie AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler clang \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY . .
# 低 RAM での並列ビルド OOM は --build-arg CARGO_BUILD_JOBS=1 で避ける。
ARG CARGO_BUILD_JOBS
RUN CARGO_PROFILE_RELEASE_OPT_LEVEL=2 \
    cargo build --locked --release ${CARGO_BUILD_JOBS:+--jobs ${CARGO_BUILD_JOBS}} \
    -p chronista-hub-server --bins --example quic_probe

FROM debian:trixie-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libstdc++6 \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /build/target/release/chronista-hub-server /usr/local/bin/chronista-hub-server
# host timer が追加 toolchain なしで QUIC 経路を点検できるよう probe を同梱する。
COPY --from=builder /build/target/release/examples/quic_probe /usr/local/bin/quic_probe
COPY migrations /app/migrations

EXPOSE 3000/tcp
EXPOSE 7879/udp

ENTRYPOINT ["chronista-hub-server"]
