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

# The release this image belongs to (`0.2.0`), from the release tag; `dev` for other builds. The
# app shows it and compares it with the newest release.
ARG VERSION=dev
ENV WORK_VERSION=${VERSION}

USER node

ENTRYPOINT ["dumb-init", "--"]
CMD ["sh", "-c", "node apps/${APP_NAME}/server.js"]
