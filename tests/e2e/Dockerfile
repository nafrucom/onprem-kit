FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock README.md ./
COPY src src
COPY tests tests
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
 cargo build --locked && cp target/debug/onprem-kit /usr/local/bin/ \
 && onprem-kit keygen /sign.key | tee /key.txt \
 && export ACME_PUBLIC_KEY="$(sed -n 's/^Public key: *//p' /key.txt)" \
 && cargo build --locked --example acme && cp target/debug/examples/acme /acme-new \
 && ACME_OLD=1 cargo build --locked --example acme && cp target/debug/examples/acme /acme-old

FROM debian:12-slim
RUN apt-get update && apt-get install -y --no-install-recommends systemd systemd-sysv python3 openssl ca-certificates curl procps
COPY --from=build /usr/local/bin/onprem-kit /usr/local/bin/
COPY --from=build /sign.key /acme-new /acme-old /
CMD ["/sbin/init"]
