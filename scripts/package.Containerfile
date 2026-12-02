ARG ALMA_IMAGE=almalinux:8
ARG RUST_IMAGE=rust:1.100.0-bookworm

FROM ${RUST_IMAGE} AS toolchain

FROM ${ALMA_IMAGE}
RUN dnf install -y \
      gcc gcc-c++ make cmake perl nasm binutils \
      tar gzip git curl ca-certificates python3 \
 && dnf clean all
COPY --from=toolchain /usr/local/rustup /usr/local/rustup
COPY --from=toolchain /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
