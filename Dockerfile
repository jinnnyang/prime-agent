# syntax=docker/dockerfile:1

# Build stage for the sandboxed Prime Agent runtime.
FROM rust:1.98.1-bookworm AS builder

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get -o Acquire::Retries=5 update \
    && apt-get -o Acquire::Retries=5 install -y --no-install-recommends \
        ca-certificates \
        python3 \
        python3-pip \
        python3-venv \
    && rm -rf /var/lib/apt/lists/* \
    && python3 -m pip install --no-cache-dir --break-system-packages uv

WORKDIR /src
COPY . .

ARG CATALOG_MODE=network
RUN cargo build --release --locked -p pa-cli --bin prime-agent \
    && if [ "$CATALOG_MODE" = "fixture" ]; then \
        python3 scripts/release/bundle_catalog.py generate --fixture --out /tmp/catalog; \
    else \
        python3 scripts/release/bundle_catalog.py generate --network --out /tmp/catalog; \
    fi \
    && mkdir -p /out/prime-agent \
    && cp target/release/prime-agent /out/prime-agent/prime-agent \
    && cp -a prime-agent-runtime /out/prime-agent/prime-agent-runtime \
    && cp -a skills /out/prime-agent/skills \
    && cp LICENSE README.md /out/prime-agent/ \
    && cp /tmp/catalog/models.bundled.json /tmp/catalog/mcp-services.bundled.json /out/prime-agent/ \
    && version="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)" \
    && printf '{\n  "name": "prime-agent",\n  "version": "%s",\n  "bin": {"prime-agent": "prime-agent"},\n  "piConfig": {"name": "prime-agent", "configDir": ".prime/agent"}\n}\n' "$version" > /out/prime-agent/package.json

FROM node:22-bookworm-slim AS runtime

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get -o Acquire::Retries=5 update \
    && apt-get -o Acquire::Retries=5 install -y --no-install-recommends \
        bash \
        ca-certificates \
        curl \
        git \
        python3 \
        python3-venv \
        xdg-utils \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/local/bin/uv /usr/local/bin/uv
COPY --from=builder /out/prime-agent /opt/prime-agent

RUN ln -s /opt/prime-agent/prime-agent /usr/local/bin/prime-agent \
    && useradd --create-home --shell /bin/bash prime \
    && mkdir -p /home/prime/.prime/agent /workspace \
    && chmod 0777 /home/prime /home/prime/.prime /home/prime/.prime/agent

ENV HOME=/home/prime \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    PATH=/usr/local/bin:/home/prime/.local/bin:/usr/bin:/bin \
    UV_CACHE_DIR=/home/prime/.cache/uv

WORKDIR /workspace
USER prime
ENTRYPOINT ["/opt/prime-agent/prime-agent"]
