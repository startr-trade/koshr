# The koshr image: the released static musl binary on a pinned Alpine with the two programs koshr
# runs, git and ssh-keygen. The binary is not compiled here: the build context holds the archives'
# binaries as koshr-amd64 and koshr-arm64 (see `make image` and the release workflow's `image` job).
FROM alpine:3.22@sha256:49340b346798875b5592e5d420241f2f9cfba5f47e62ebb1446a1b34734e898f AS base
RUN apk add --no-cache git openssh-keygen

FROM base
ARG TARGETARCH
ARG VERSION=0.0.0
LABEL org.opencontainers.image.source="https://github.com/startr-trade/koshr" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
COPY koshr-${TARGETARCH} /usr/local/bin/koshr
USER 10001:10001
WORKDIR /work
ENTRYPOINT ["koshr"]
