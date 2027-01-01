FROM rust:1.100.1-slim-trixie AS build
WORKDIR /app
COPY . .
# The caches make the next build fast. They are not part of the image, so the program is copied out of them.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/skybot /skybot

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /skybot /skybot
ENTRYPOINT ["/skybot"]
