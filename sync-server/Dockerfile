FROM rust:1-slim-bookworm AS builder

WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock LICENSE ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY LICENSE /usr/share/doc/mori-sync-server/LICENSE

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
COPY --from=builder /src/target/release/mori-sync-server /usr/local/bin/mori-sync-server

ENV MORI_SYNC_DATA_DIR=/data \
    MORI_SYNC_BIND=0.0.0.0:8787 \
    MORI_SYNC_REGISTER_MODE=open \
    MORI_SYNC_DEFAULT_QUOTA_MB=100 \
    MORI_SYNC_MAX_TOTAL_GB=50 \
    MORI_SYNC_MAX_SNAPSHOT_MB=20 \
    MORI_SYNC_MAX_MEDIA_MB=5 \
    MORI_SYNC_KEEP_SNAPSHOTS=2

VOLUME ["/data"]
EXPOSE 8787

ENTRYPOINT ["/usr/local/bin/mori-sync-server"]
CMD ["serve"]
