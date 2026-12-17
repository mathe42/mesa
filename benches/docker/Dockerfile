# The measuring environment of S6 (ADR 0016): PostgreSQL from the official
# image, Rust in the same version as on the Windows machine, and what the
# bundled SQLite needs to compile. Mesa, SQLite and PostgreSQL run in one
# container, all over Unix sockets.
FROM postgres:19-trixie

RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential ca-certificates curl git \
 && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.98.1
# Overrides `channel = "stable"` of rust-toolchain.toml: the same compiler
# as in the Windows run.
ENV RUSTUP_TOOLCHAIN=1.98.1
