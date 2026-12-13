FROM rust:1.94.0-slim-trixie@sha256:f7bf1c266d9e48c8d724733fd97ba60464c44b743eb4f46f935577d3242d81d0 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
RUN cargo build --locked --release -p naru-api -p naru-worker

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS runtime
ENV NARU_STORAGE_ROOT=/data/storage
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates poppler-utils ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 /data/storage
USER 10001:10001

FROM runtime AS naru-worker
COPY --from=build /src/target/release/naru-worker /usr/local/bin/
ENTRYPOINT ["naru-worker"]

FROM runtime AS naru-api
COPY --from=build /src/target/release/naru-api /usr/local/bin/
ENV NARU_BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["naru-api"]
