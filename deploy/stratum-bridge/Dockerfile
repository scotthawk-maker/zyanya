# Multi-stage build for zyanya-stratum-bridge
FROM rust:1.83-slim-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    protobuf-compiler \
    libclang-dev \
    build-essential \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build
COPY . .

ENV CARGO_INCREMENTAL=0
RUN cargo build --release -p zyanya-stratum-bridge

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 1000 -U -s /usr/sbin/nologin zyanya

COPY --from=builder /build/target/release/zyanya-stratum-bridge /usr/local/bin/zyanya-stratum-bridge
RUN chmod 755 /usr/local/bin/zyanya-stratum-bridge

USER zyanya
EXPOSE 3334

ENTRYPOINT ["/usr/local/bin/zyanya-stratum-bridge"]
