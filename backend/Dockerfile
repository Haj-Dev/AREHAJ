FROM docker.io/library/rust:1-slim-bookworm AS build
WORKDIR /src
ARG RELEASE_TAG=dev
ENV RELEASE_TAG=${RELEASE_TAG}
COPY Cargo.toml ./
COPY src ./src
RUN cargo build --release

FROM docker.io/library/debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/backend /usr/local/bin/backend
EXPOSE 8080
CMD ["backend"]
