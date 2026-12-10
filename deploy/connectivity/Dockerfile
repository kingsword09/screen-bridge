FROM rust:1.91-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p screenbridge-signaling

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /nonexistent --shell /usr/sbin/nologin screenbridge
COPY --from=build /src/target/release/screenbridge-signal /usr/local/bin/screenbridge-signal
USER 10001:10001
ENV SCREENBRIDGE_SIGNAL_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/screenbridge-signal"]
