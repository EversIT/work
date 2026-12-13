<script setup lang="ts">
/**
 * Writes a complete `.env` for the compose file, with fresh secrets made in the browser
 * (crypto.getRandomValues): nothing typed here leaves the page.
 */
import { computed, onMounted, reactive, ref } from 'vue';

const form = reactive({
  url: 'https://work.example.com',
  version: 'latest',
  encryption: true,
  backupKey: true,
  closedRegistration: false,
  smtp: false,
  smtpHost: 'smtp.example.com',
  smtpPort: '587',
  smtpUser: '',
  smtpPass: '',
  smtpFrom: 'work <noreply@example.com>',
  smtpTls: 'starttls',
});

const bytes = (n: number) => crypto.getRandomValues(new Uint8Array(n));
const hex = (n: number) =>
  Array.from(bytes(n), (b) => b.toString(16).padStart(2, '0')).join('');
const base64 = (n: number) => btoa(String.fromCharCode(...bytes(n)));

const secrets = reactive({ db: '', jwt: '', enc: '', backup: '' });
const ready = ref(false);
function regenerate() {
  secrets.db = hex(24);
  secrets.jwt = base64(48);
  secrets.enc = base64(32);
  secrets.backup = base64(32);
}

onMounted(async () => {
  regenerate();
  ready.value = true;
  // The newest release, so the tags are pinned from the start (see "Images and versions").
  try {
    const r = await fetch(
      'https://api.github.com/repos/EversIT/work/releases/latest',
      { headers: { Accept: 'application/vnd.github+json' } },
    );
    if (r.ok) {
      const tag = String((await r.json()).tag_name ?? '').replace(/^v/, '');
      if (/^\d+\.\d+\.\d+$/.test(tag) && form.version === 'latest')
        form.version = tag;
    }
  } catch {
    // Offline or rate limited: `latest` works too.
  }
});

const url = computed(() => form.url.trim().replace(/\/+$/, ''));
const urlProblem = computed(() => {
  if (!/^https?:\/\/[^/\s]+$/.test(url.value))
    return 'Give the full address with https:// and no path, e.g. https://work.example.com';
  if (
    url.value.startsWith('http://') &&
    !/^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(url.value)
  )
    return 'Plain http only works for a trial: sign-in cookies and passkeys need https.';
  return '';
});

const env = computed(() => {
  if (!ready.value) return '';
  const v = form.version.trim() || 'latest';
  const lines = [
    '# work: generated on the docs site. Keep this file private (chmod 600 .env).',
    '',
    `WORK_BACKEND_IMAGE=eversit/work-backend:${v}`,
    `WORK_FRONTEND_IMAGE=eversit/work-frontend:${v}`,
    '',
    'POSTGRES_USER=work',
    'POSTGRES_DB=work',
    `POSTGRES_PASSWORD=${secrets.db}`,
    '',
    `WORK_JWT_SECRET=${secrets.jwt}`,
    `WORK_FRONTEND_URL=${url.value}`,
  ];
  if (url.value.startsWith('http://') && !urlProblem.value) {
    lines.push(
      '',
      '# Trial without a reverse proxy: reachable from other machines.',
    );
    lines.push('WORK_PUBLISH_ADDR=0.0.0.0');
  }
  if (form.closedRegistration)
    lines.push(
      '',
      '# Only invited people get an account.',
      'WORK_REGISTRATION_ENABLED=false',
    );
  if (form.encryption)
    lines.push(
      '',
      '# Two-factor sign-in, Slack, encrypted files. Do not lose or change it.',
      `WORK_ENCRYPTION_KEY=${secrets.enc}`,
    );
  if (form.backupKey)
    lines.push(
      '',
      '# Encrypts backups. Keep a copy apart from the backups, or they cannot be restored.',
      `WORK_BACKUP_KEY=${secrets.backup}`,
    );
  if (form.smtp)
    lines.push(
      '',
      `WORK_SMTP_HOST=${form.smtpHost.trim()}`,
      `WORK_SMTP_PORT=${form.smtpPort.trim()}`,
      `WORK_SMTP_USER=${form.smtpUser.trim()}`,
      // Single quotes: Compose reads `$` and `#` in them literally.
      `WORK_SMTP_PASS=${form.smtpPass.includes("'") ? form.smtpPass : `'${form.smtpPass}'`}`,
      `WORK_SMTP_FROM=${form.smtpFrom.trim()}`,
      `WORK_SMTP_TLS=${form.smtpTls}`,
    );
  return lines.join('\n') + '\n';
});

/** The same, as one command to paste into the server's terminal. */
const command = computed(
  () => `cat > .env <<'EOF'\n${env.value}EOF\nchmod 600 .env\n`,
);

const copied = ref<'' | 'file' | 'command'>('');
async function copy(what: 'file' | 'command') {
  await navigator.clipboard.writeText(
    what === 'file' ? env.value : command.value,
  );
  copied.value = what;
  setTimeout(() => (copied.value = ''), 1800);
}
function download() {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([env.value], { type: 'text/plain' }));
  a.download = '.env';
  a.click();
  URL.revokeObjectURL(a.href);
}
</script>

<template>
  <div class="envgen">
    <div class="envgen-form">
      <label class="envgen-field envgen-wide">
        <span>Address people open in the browser</span>
        <input
          v-model="form.url"
          type="url"
          spellcheck="false"
          autocomplete="off"
        />
        <small v-if="urlProblem" class="envgen-warn">{{ urlProblem }}</small>
      </label>
      <label class="envgen-field">
        <span>Version</span>
        <input v-model="form.version" spellcheck="false" autocomplete="off" />
      </label>

      <label class="envgen-check">
        <input v-model="form.encryption" type="checkbox" />
        <span>
          <b>Encryption key</b>: two-factor sign-in, Slack and encrypted files
        </span>
      </label>
      <label class="envgen-check">
        <input v-model="form.backupKey" type="checkbox" />
        <span><b>Backup key</b>: encrypted backups</span>
      </label>
      <label class="envgen-check">
        <input v-model="form.closedRegistration" type="checkbox" />
        <span
          ><b>Invite only</b>: no self-registration (create your own account
          first)</span
        >
      </label>
      <label class="envgen-check">
        <input v-model="form.smtp" type="checkbox" />
        <span><b>E-mail</b>: password reset, invitations, notifications</span>
      </label>

      <div v-if="form.smtp" class="envgen-smtp">
        <label class="envgen-field">
          <span>SMTP host</span>
          <input v-model="form.smtpHost" spellcheck="false" />
        </label>
        <label class="envgen-field">
          <span>Port</span>
          <input v-model="form.smtpPort" inputmode="numeric" />
        </label>
        <label class="envgen-field">
          <span>TLS</span>
          <select v-model="form.smtpTls">
            <option value="starttls">starttls (587)</option>
            <option value="tls">tls (465)</option>
            <option value="none">none</option>
          </select>
        </label>
        <label class="envgen-field">
          <span>User</span>
          <input
            v-model="form.smtpUser"
            spellcheck="false"
            autocomplete="off"
          />
        </label>
        <label class="envgen-field">
          <span>Password</span>
          <input
            v-model="form.smtpPass"
            type="password"
            autocomplete="new-password"
          />
        </label>
        <label class="envgen-field">
          <span>Sender</span>
          <input v-model="form.smtpFrom" spellcheck="false" />
        </label>
      </div>
    </div>

    <div class="envgen-out">
      <div class="envgen-bar">
        <span class="envgen-name">.env</span>
        <button type="button" @click="regenerate">New secrets</button>
        <button type="button" @click="download">Download</button>
        <button type="button" @click="copy('file')">
          {{ copied === 'file' ? 'Copied' : 'Copy' }}
        </button>
        <button type="button" class="envgen-primary" @click="copy('command')">
          {{ copied === 'command' ? 'Copied' : 'Copy as command' }}
        </button>
      </div>
      <pre><code>{{ env }}</code></pre>
    </div>
    <p class="envgen-note">
      The secrets are made in your browser; nothing you type here is sent
      anywhere.
      <b>Copy as command</b> gives one command that writes the file and makes it
      private: paste it into the terminal on your server, in the
      <code>work</code> folder.
    </p>
  </div>
</template>

<style scoped>
.envgen {
  margin: 20px 0;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  overflow: hidden;
  background: var(--vp-c-bg-soft);
}
.envgen-form {
  display: grid;
  grid-template-columns: 1fr;
  gap: 12px 16px;
  padding: 16px 20px;
}
@media (min-width: 640px) {
  .envgen-form {
    grid-template-columns: 3fr 1fr;
  }
  .envgen-check,
  .envgen-smtp {
    grid-column: 1 / -1;
  }
}
.envgen-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 13px;
  font-weight: 500;
  color: var(--vp-c-text-2);
  min-width: 0;
}
.envgen-field input,
.envgen-field select {
  font: inherit;
  font-weight: 400;
  font-size: 14px;
  color: var(--vp-c-text-1);
  background: var(--vp-c-bg);
  border: 1px solid var(--vp-c-divider);
  border-radius: 8px;
  padding: 6px 10px;
  width: 100%;
}
.envgen-field input:focus,
.envgen-field select:focus {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: -1px;
}
.envgen-warn {
  color: var(--vp-c-warning-1);
  font-weight: 400;
}
.envgen-check {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  font-size: 14px;
  line-height: 1.5;
  cursor: pointer;
}
.envgen-check input {
  margin-top: 4px;
  accent-color: var(--vp-c-brand-1);
}
.envgen-check b {
  color: var(--vp-c-text-1);
}
.envgen-smtp {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
  gap: 12px 16px;
  padding: 12px 0 0 24px;
}
.envgen-out {
  border-top: 1px solid var(--vp-c-divider);
  background: var(--vp-code-block-bg);
}
.envgen-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--vp-c-divider);
}
.envgen-name {
  margin-right: auto;
  font-family: var(--vp-font-family-mono);
  font-size: 13px;
  color: var(--vp-c-text-2);
}
.envgen-bar button {
  font-size: 13px;
  font-weight: 500;
  padding: 4px 10px;
  border-radius: 6px;
  border: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
}
.envgen-bar button:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-brand-1);
}
.envgen-bar .envgen-primary {
  background: var(--vp-button-brand-bg);
  border-color: transparent;
  color: #fff;
}
.envgen-bar .envgen-primary:hover {
  background: var(--vp-button-brand-hover-bg);
  color: #fff;
}
.envgen pre {
  margin: 0;
  padding: 14px 20px;
  overflow-x: auto;
  font-family: var(--vp-font-family-mono);
  font-size: 13px;
  line-height: 1.6;
  color: var(--vp-code-block-color, var(--vp-c-text-1));
}
.envgen-note {
  margin: 0 !important;
  padding: 10px 20px 14px;
  font-size: 13px;
  color: var(--vp-c-text-2);
  border-top: 1px solid var(--vp-c-divider);
}
</style>
