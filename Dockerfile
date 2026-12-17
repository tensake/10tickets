FROM rust:1.99.0-trixie AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends python3 \
    && rustup target add wasm32-unknown-unknown \
    && cargo install --locked wasm-bindgen-cli --version 0.2.130
FROM toolchain AS build
WORKDIR /src
COPY . .
RUN bash scripts/build.sh

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -m 700 -o 10001 -g 10001 /data
COPY --from=build /src/target/release/tentickets /usr/local/bin/tentickets
COPY --from=build /src/web/dist/ /app/web/
COPY LICENSE /app/LICENSE
ENV TEN_BIND=0.0.0.0:7310 TEN_DATA=/data TEN_ASSETS=/app/web
USER 10001:10001
WORKDIR /app
EXPOSE 7310
ENTRYPOINT ["/usr/local/bin/tentickets"]
