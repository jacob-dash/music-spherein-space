# sphere-music for the k3s cluster (sphere-server/k8s/apps/music). Build: scripts/apply-music.sh
# (buildah, from the working tree). The image holds the server, ffmpeg/ffprobe (static), yt-dlp
# (the standalone Linux build, checked against its release SHA2-256SUMS; seeded into the data
# volume on first start and kept current there by its own daily -U) and QuickJS, the small JS
# runtime yt-dlp uses for YouTube's challenges.
FROM docker.io/library/rust:1.99-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY web web
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/sphere-music /sphere-music

FROM docker.io/mwader/static-ffmpeg:8.0@sha256:415a41fa3167b890b9703d20bd0f00bf1e9dab8a4b6c27fef1445b2bf5f1ab4a AS ffmpeg

# Downloads, each checked against its SHA-256 (scripts/fetch-tools.py; this buildah has no ADD --checksum).
FROM docker.io/library/python:3.13-slim-trixie@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7 AS fetch
COPY scripts/fetch-tools.py /fetch-tools.py
RUN python3 /fetch-tools.py

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /sphere-music /app/sphere-music
COPY --from=ffmpeg /ffmpeg /ffprobe /usr/local/bin/
COPY --from=fetch /out/yt-dlp /opt/yt-dlp
COPY --from=fetch /out/qjs /usr/local/bin/qjs
COPY --from=fetch /out/tini /usr/local/bin/tini
ENV SPHERE_MUSIC_BIND=0.0.0.0 \
    SPHERE_MUSIC_DATA=/data \
    SPHERE_MUSIC_TMP=/work \
    SPHERE_MUSIC_LOG=stdout \
    MUSIC_LIBRARY=/library \
    MUSIC_FFMPEG=/usr/local/bin/ffmpeg \
    MUSIC_FFPROBE=/usr/local/bin/ffprobe \
    MUSIC_YTDLP_SEED=/opt/yt-dlp \
    MUSIC_JS_RUNTIME=quickjs:/usr/local/bin/qjs
USER 65532:65532
EXPOSE 8860
# tini is PID 1: it passes SIGTERM on (the server hands running downloads back to the queue and exits)
# and reaps orphaned tool processes, which the server itself would leave as zombies.
ENTRYPOINT ["/usr/local/bin/tini", "--", "/app/sphere-music"]
# Build identity for /healthz (scripts/build.sh in sphere-server/k8s passes it). It changes with every build, so it
# comes last and busts no cached layer.
ARG SPHERE_BUILD
ENV SPHERE_BUILD=$SPHERE_BUILD
