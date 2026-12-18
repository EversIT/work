# Node 26, as in CI. The digest makes builds reproducible; Dependabot moves it forward.
FROM docker.io/node:26-alpine3.24@sha256:0b8e30cad39525bc7475b098af04fae90f37a981945a51bc129288087ec9129f AS runner

RUN apk add --no-cache dumb-init

ENV NODE_ENV=production
ENV PORT=3000
ENV HOSTNAME=0.0.0.0
ENV NEXT_TELEMETRY_DISABLED=1

EXPOSE 3000

WORKDIR /usr/src/app

ARG APP_NAME
ENV APP_NAME=${APP_NAME}
# The build output folder under dist/apps.
ARG DIST_NAME=${APP_NAME}

COPY --chown=node:node dist/apps/${DIST_NAME}/standalone ./
COPY --chown=node:node dist/apps/${DIST_NAME}/static ./dist/apps/${DIST_NAME}/static
COPY --chown=node:node apps/${APP_NAME}/public ./apps/${APP_NAME}/public

# sharp (next/image) ships its native code as per-platform packages, and the build above ran on
# whatever machine built `dist`. Swap them for the ones of the platform this image is built for, so
# the same Dockerfile gives a working linux/amd64 and linux/arm64 image.
ARG TARGETARCH
RUN if [ -d node_modules/sharp ]; then \
      set -e; \
      arch=$([ "$TARGETARCH" = "arm64" ] && echo arm64 || echo x64); \
      sv=$(node -p "require('./node_modules/sharp/package.json').version"); \
      lv=$(node -p "require('./node_modules/sharp/package.json').optionalDependencies['@img/sharp-libvips-linuxmusl-$arch']"); \
      rm -rf node_modules/@img/sharp-*; \
      mkdir /tmp/sharp && cd /tmp/sharp; \
      npm install --no-package-lock --ignore-scripts --no-audit --no-fund "@img/sharp-linuxmusl-$arch@$sv" "@img/sharp-libvips-linuxmusl-$arch@$lv"; \
      cp -r node_modules/@img/. /usr/src/app/node_modules/@img/; \
      chown -R node:node /usr/src/app/node_modules/@img; \
      rm -rf /tmp/sharp /root/.npm; \
    fi

# The release this image belongs to (`0.2.0`), from the release tag; `dev` for other builds. The
# app shows it and compares it with the newest release.
ARG VERSION=dev
ENV WORK_VERSION=${VERSION}

USER node

ENTRYPOINT ["dumb-init", "--"]
CMD ["sh", "-c", "node apps/${APP_NAME}/server.js"]
