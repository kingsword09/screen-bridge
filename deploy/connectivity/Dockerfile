FROM rust:1.91-bookworm@sha256:c1e5f19e773b7878c3f7a805dd00a495e747acbdc76fb2337a4ebf0418896b33 AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p screenbridge-signaling

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN useradd --system --uid 10001 --home-dir /nonexistent --shell /usr/sbin/nologin screenbridge
COPY --from=build /src/target/release/screenbridge-signal /usr/local/bin/screenbridge-signal
USER 10001:10001
ENV SCREENBRIDGE_SIGNAL_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/screenbridge-signal"]
