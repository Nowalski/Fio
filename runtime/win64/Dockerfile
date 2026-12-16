FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git xz-utils unzip zstd gnupg make pkgconf cmake meson ninja-build \
    gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix binutils-mingw-w64-x86-64 \
    mingw-w64-tools nasm python3 python3-jinja2 python3-packaging autoconf automake libtool \
    && rm -rf /var/lib/apt/lists/*
