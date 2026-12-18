FROM rust:1.99.0-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends python3 \
    && rustup target add wasm32-unknown-unknown \
    && cargo install --locked wasm-bindgen-cli --version 0.2.130
WORKDIR /src
COPY . .
RUN bash scripts/build.sh

# Certificates and the empty volume directory are architecture independent.
FROM --platform=$BUILDPLATFORM debian:trixie-slim AS runtime-files
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && install -d -m 700 /data

FROM debian:trixie-slim AS runtime
COPY --from=runtime-files /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=runtime-files --chown=10001:10001 --chmod=0700 /data /data
COPY LICENSE /app/LICENSE
LABEL org.opencontainers.image.licenses=GPL-3.0-only
ENV TEN_BIND=0.0.0.0:7310 TEN_DATA=/data TEN_ASSETS=/app/web
USER 10001:10001
WORKDIR /app
EXPOSE 7310
ENTRYPOINT ["/usr/local/bin/tentickets"]

# CI supplies the extracted, tested archive for each target in this context.
FROM runtime AS packaged
ARG TARGETARCH
COPY --from=release /${TARGETARCH}/tentickets /usr/local/bin/tentickets
COPY --from=release /${TARGETARCH}/web/dist/ /app/web/

FROM runtime AS local
COPY --from=build /src/target/release/tentickets /usr/local/bin/tentickets
COPY --from=build /src/web/dist/ /app/web/
