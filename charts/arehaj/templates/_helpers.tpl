{{/*
Expand the name of the chart.
*/}}
{{- define "arehaj.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Create a fully qualified app name.
*/}}
{{- define "arehaj.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- $name := default .Chart.Name .Values.nameOverride }}
{{- if contains $name .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}
{{- end }}

{{/*
Chart label value.
*/}}
{{- define "arehaj.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Common labels.
*/}}
{{- define "arehaj.labels" -}}
helm.sh/chart: {{ include "arehaj.chart" . }}
{{ include "arehaj.selectorLabels" . }}
{{- if .Chart.AppVersion }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{/*
Selector labels shared by every component.
*/}}
{{- define "arehaj.selectorLabels" -}}
app.kubernetes.io/name: {{ include "arehaj.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/*
Render a component image. Expects a dict with "root" and "image".
*/}}
{{- define "arehaj.image" -}}
{{- $repository := .image.repository }}
{{- if .root.Values.global.imageRegistry }}
{{- $repository = printf "%s/%s" .root.Values.global.imageRegistry .image.repository }}
{{- end }}
{{- /* toString: numeric tags such as 20261208 arrive as numbers from --set or YAML. */}}
{{- printf "%s:%s" $repository (toString (default .root.Chart.AppVersion .image.tag)) }}
{{- end }}

{{/*
Database connection settings. A bundled database wins over external values.
*/}}
{{- define "arehaj.database.host" -}}
{{- if .Values.database.enabled }}
{{- printf "%s-db" (include "arehaj.fullname" .) }}
{{- else }}
{{- required "externalDatabase.host is required when database.enabled is false" .Values.externalDatabase.host }}
{{- end }}
{{- end }}

{{- define "arehaj.database.port" -}}
{{- if .Values.database.enabled }}
{{- 5432 }}
{{- else }}
{{- .Values.externalDatabase.port }}
{{- end }}
{{- end }}

{{- define "arehaj.database.name" -}}
{{- if .Values.database.enabled }}
{{- .Values.database.name }}
{{- else }}
{{- .Values.externalDatabase.name }}
{{- end }}
{{- end }}

{{- define "arehaj.database.user" -}}
{{- if .Values.database.enabled }}
{{- .Values.database.user }}
{{- else }}
{{- .Values.externalDatabase.user }}
{{- end }}
{{- end }}

{{- define "arehaj.database.sslMode" -}}
{{- if .Values.database.enabled }}
{{- .Values.database.sslMode }}
{{- else }}
{{- .Values.externalDatabase.sslMode }}
{{- end }}
{{- end }}

{{/*
Name of the Secret that holds the database password.
*/}}
{{- define "arehaj.database.secretName" -}}
{{- if .Values.database.enabled }}
{{- default (printf "%s-db-credentials" (include "arehaj.fullname" .)) .Values.database.existingSecret }}
{{- else }}
{{- default (printf "%s-db-credentials" (include "arehaj.fullname" .)) .Values.externalDatabase.existingSecret }}
{{- end }}
{{- end }}

{{- define "arehaj.database.secretKey" -}}
{{- if .Values.database.enabled }}
{{- default "password" .Values.database.existingSecretPasswordKey }}
{{- else }}
{{- default "password" .Values.externalDatabase.existingSecretPasswordKey }}
{{- end }}
{{- end }}
