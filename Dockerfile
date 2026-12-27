# syntax=docker/dockerfile:1

# Web 面（apps/hub-web: SolidJS 2 + Creo UI）を先に作り、rust stage の build.rs が dist を埋め込む。
FROM oven/bun:1-slim AS web-builder
WORKDIR /build
COPY apps/hub-web/package.json apps/hub-web/bun.lock apps/hub-web/
COPY apps/hub-web/vendor apps/hub-web/vendor
RUN cd apps/hub-web && bun install --frozen-lockfile
COPY apps/hub-web/scripts apps/hub-web/scripts
COPY apps/hub-web/src apps/hub-web/src
COPY apps/hub-web/tsconfig.json apps/hub-web/tsconfig.json
# テーマの一覧と downEdge のテーマ切替はロビーと共有している（Solid は single-solid.mjs で hub-web 側から解決）。
COPY apps/lobby-desktop/ui/src/theme.ts apps/lobby-desktop/ui/src/theme.ts
COPY apps/lobby-desktop/ui/src/theme-menu.css apps/lobby-desktop/ui/src/theme-menu.css
COPY apps/lobby-desktop/ui/src/components/ThemeMenu.tsx apps/lobby-desktop/ui/src/components/ThemeMenu.tsx
# favicon / apple-touch-icon（scripts/brand_assets.py の生成物）を build.mjs が hash 付きで dist/assets へ写す。
COPY assets/brand/generated/favicon.png assets/brand/generated/apple-touch-icon.png assets/brand/generated/
RUN cd apps/hub-web && bun run build

# builder/runtime の glibc 不一致による起動失敗を防ぐため、両方を trixie に固定する。
FROM rust:1.95-trixie AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler clang \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY . .
COPY --from=web-builder /build/apps/hub-web/dist apps/hub-web/dist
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
