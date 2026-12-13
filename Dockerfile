# syntax=docker/dockerfile:1

# Binário estático (musl): ureq usa rustls + webpki-roots e o SQLite é embutido,
# então o runtime não precisa de OpenSSL, libsqlite nem ca-certificates.
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --release --locked && cp target/release/licitascanner /licitascanner

FROM alpine:3
# pdftotext acrescenta ~30 MB; sem ele os PDFs dos editais ficam fora da análise de riscos.
ARG WITH_PDFTOTEXT=false
RUN apk add --no-cache tzdata \
    && if [ "$WITH_PDFTOTEXT" = "true" ]; then apk add --no-cache poppler-utils; fi \
    && adduser -D -H -u 10001 radar \
    && mkdir /data && chown radar:radar /data
COPY --from=build /licitascanner /usr/local/bin/licitascanner
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV TZ=America/Sao_Paulo \
    RUN_AT=08:00 \
    RUN_ON_START=false \
    LICITASCANNER_ARGS="" \
    WEB=false \
    WEB_PORT=8080
EXPOSE 8080
USER radar
WORKDIR /data
VOLUME /data
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
