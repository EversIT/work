{{/* The name of the chart, cut to what a name may be. */}}
{{- define "work.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/* The prefix of every object: the release name, unless it already contains the chart's name. */}}
{{- define "work.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- $name := default .Chart.Name .Values.nameOverride -}}
{{- if contains $name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}
{{- end -}}

{{- define "work.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
app.kubernetes.io/name: {{ include "work.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{/* Call with (dict "ctx" . "component" "backend"). */}}
{{- define "work.selectorLabels" -}}
app.kubernetes.io/name: {{ include "work.name" .ctx }}
app.kubernetes.io/instance: {{ .ctx.Release.Name }}
app.kubernetes.io/component: {{ .component }}
{{- end -}}

{{/* The Secret with the keys work reads: the one the chart makes, or one that exists already. */}}
{{- define "work.secretName" -}}
{{- default (printf "%s-secrets" (include "work.fullname" .)) .Values.secrets.existingSecret -}}
{{- end -}}

{{/* The image of a component. The tag is required: a production instance pins its version. */}}
{{- define "work.image" -}}
{{- $img := index .ctx.Values.image .component -}}
{{- $tag := required (printf "image.tag is required: set the release of work to run, for example --set image.tag=1.0.0 (see https://github.com/EversIT/work/releases)") .ctx.Values.image.tag -}}
{{- if $img.digest -}}
{{- printf "%s@%s" $img.repository $img.digest -}}
{{- else -}}
{{- printf "%s:%s" $img.repository $tag -}}
{{- end -}}
{{- end -}}

{{/* A secretKeyRef to one key of the Secret. Call with (dict "ctx" . "key" "jwtSecret" "optional" false). */}}
{{- define "work.secretRef" -}}
secretKeyRef:
  name: {{ include "work.secretName" .ctx }}
  key: {{ index .ctx.Values.secrets.keys .key }}
  {{- if .optional }}
  optional: true
  {{- end }}
{{- end -}}

{{/* The address the frontend proxies /api/v1 to. */}}
{{- define "work.backendUrl" -}}
{{- printf "http://%s-backend:%d" (include "work.fullname" .) (int .Values.backend.service.port) -}}
{{- end -}}

{{/* Pods of a component are spread over nodes and zones where they can be, never at the price of not starting. */}}
{{- define "work.spread" -}}
{{- if .ctx.Values.spreadPods }}
topologySpreadConstraints:
  - maxSkew: 1
    topologyKey: kubernetes.io/hostname
    whenUnsatisfiable: ScheduleAnyway
    labelSelector:
      matchLabels:
        {{- include "work.selectorLabels" . | nindent 8 }}
  - maxSkew: 1
    topologyKey: topology.kubernetes.io/zone
    whenUnsatisfiable: ScheduleAnyway
    labelSelector:
      matchLabels:
        {{- include "work.selectorLabels" . | nindent 8 }}
{{- end }}
{{- end -}}

{{/* What cannot work, said before anything is applied. */}}
{{- define "work.validate" -}}
{{- $v := .Values -}}
{{- if not $v.externalUrl -}}
{{- fail "externalUrl is required: the address people open work at, for example https://work.example.com (it is WORK_FRONTEND_URL, and what sign-in by SSO and links in mails use)" -}}
{{- end -}}
{{- if not (or (hasPrefix "https://" $v.externalUrl) (hasPrefix "http://" $v.externalUrl)) -}}
{{- fail "externalUrl must start with https:// (or http:// to try it out)" -}}
{{- end -}}
{{- if not $v.secrets.existingSecret -}}
{{- if not $v.secrets.values.jwtSecret -}}
{{- fail "secrets.values.jwtSecret is required (openssl rand -base64 48), or name a Secret that has it in secrets.existingSecret" -}}
{{- end -}}
{{- if and (not $v.postgresql.enabled) (not $v.secrets.values.databaseUrl) -}}
{{- fail "give the database: secrets.values.databaseUrl (postgres://user:password@host:5432/db?sslmode=require), a Secret with it in secrets.existingSecret, or postgresql.enabled=true to try it out" -}}
{{- end -}}
{{- if and $v.postgresql.enabled (not $v.secrets.values.postgresPassword) -}}
{{- fail "secrets.values.postgresPassword is required when postgresql.enabled is true" -}}
{{- end -}}
{{- end -}}
{{- $replicas := int $v.backend.replicaCount -}}
{{- if $v.backend.autoscaling.enabled -}}{{- $replicas = int $v.backend.autoscaling.minReplicas -}}{{- end -}}
{{- if and (gt $replicas 1) (eq $v.config.rateLimitBackend "memory") -}}
{{- fail "with more than one backend replica set config.rateLimitBackend to postgres: the counters of the lock-out and the rate limits must be shared, or every replica grants its own budget" -}}
{{- end -}}
{{- if and (gt $replicas 1) (eq $v.config.storage.type "local") (not (has "ReadWriteMany" $v.persistence.uploads.accessModes)) -}}
{{- fail "with more than one backend replica, files cannot live in a volume that only one node can mount: use config.storage.type s3 or azure, or a ReadWriteMany volume (persistence.uploads.accessModes)" -}}
{{- end -}}
{{- if not (has $v.config.storage.type (list "local" "s3" "azure")) -}}
{{- fail "config.storage.type is local, s3 or azure" -}}
{{- end -}}
{{- end -}}
