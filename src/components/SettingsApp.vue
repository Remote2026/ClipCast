<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import {
  AlertCircle,
  Check,
  Clock3,
  Copy,
  ExternalLink,
  FileText,
  Image as ImageIcon,
  Link2,
  LockKeyhole,
  MonitorUp,
  Pause,
  Play,
  RefreshCcw,
  Settings2,
  Share2,
  Trash2,
  Upload,
  UserRound,
  Wifi,
} from "lucide-vue-next";
import {
  chooseAvatar,
  copyShareLink,
  getAppSnapshot,
  isTauriRuntime,
  openExternal,
  revokeShare,
  saveConfig,
} from "../lib/api";
import {
  fileKindLabel,
  formatBytes,
  formatDateTime,
  formatRemaining,
  shareTitle,
} from "../lib/format";
import {
  languageOptions,
  normalizeLanguage,
  setDocumentLanguage,
  t,
  type LanguageCode,
  type TranslationKey,
} from "../lib/i18n";
import { themeOptions } from "../lib/themes";
import type {
  AppConfig,
  AppSnapshot,
  NetworkInterface,
  RuntimeStatus,
  SaveConfigInput,
  ShareSummary,
} from "../types";
import BrandMark from "./BrandMark.vue";
import PreviewPanel from "./PreviewPanel.vue";
import SettingRow from "./SettingRow.vue";
import Toggle from "./Toggle.vue";

type Section = "connection" | "appearance" | "links" | "general";

const snapshot = ref<AppSnapshot | null>(null);
const config = ref<AppConfig | null>(null);
const status = ref<RuntimeStatus | null>(null);
const interfaces = ref<NetworkInterface[]>([]);
const shares = ref<ShareSummary[]>([]);
const avatarData = ref<string | null>(null);
const section = ref<Section>("connection");
const password = ref("");
const passwordConfirm = ref("");
const dirty = ref(false);
const saving = ref(false);
const saved = ref(false);
const error = ref<string | null>(null);
const copiedId = ref<string | null>(null);
const revokingId = ref<string | null>(null);
const retrying = ref(false);
let savedTimer: number | null = null;
let unlistenState: (() => void) | null = null;
let unlistenLinks: (() => void) | null = null;

const language = computed<LanguageCode>(() =>
  normalizeLanguage(config.value?.language ?? "en"),
);
const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(language.value, key, params);

const navItems = computed(() => [
  { id: "connection" as const, label: tr("nav.connection"), icon: Wifi },
  { id: "appearance" as const, label: tr("nav.appearance"), icon: ImageIcon },
  { id: "links" as const, label: tr("nav.links"), icon: Link2 },
  { id: "general" as const, label: tr("nav.general"), icon: Settings2 },
]);

const localThemes = computed(() =>
  themeOptions.map((item) => ({ ...item, label: tr(item.labelKey) })),
);

const isRunning = computed(
  () => Boolean(status.value?.running && config.value && !config.value.paused),
);

const currentUrl = computed(() => {
  if (!config.value || !status.value) return "";
  return (
    status.value.url ||
    `http://${config.value.bindIp === "0.0.0.0" ? "127.0.0.1" : config.value.bindIp}:${config.value.port}`
  );
});

const statusText = computed(() => {
  if (!config.value || !status.value) return "";
  if (status.value.lastError) return status.value.lastError;
  if (isRunning.value) {
    return tr("status.connected", { value: currentUrl.value.replace(/^https?:\/\//, "") });
  }
  if (config.value.paused) return tr("status.paused");
  return tr("status.notListening");
});

watch(
  language,
  (value) => {
    setDocumentLanguage(value);
  },
  { immediate: true },
);

function applySnapshot(next: AppSnapshot) {
  snapshot.value = next;
  config.value = next.config;
  status.value = next.status;
  interfaces.value = next.interfaces;
  shares.value = next.shares;
  avatarData.value = next.avatarData;
  dirty.value = false;
}

async function loadSnapshot() {
  error.value = null;
  for (let attempt = 0; attempt < 5; attempt += 1) {
    try {
      applySnapshot(await getAppSnapshot());
      return;
    } catch (reason) {
      if (attempt === 4) {
        error.value =
          reason instanceof Error ? reason.message : tr("settings.readError");
        return;
      }
      await new Promise((resolve) => window.setTimeout(resolve, 180 * (attempt + 1)));
    }
  }
}

async function refreshFromEvents() {
  try {
    const next = await getAppSnapshot();
    if (dirty.value) {
      // Keep the user's unsaved form edits; only runtime data is refreshed.
      snapshot.value = next;
      status.value = next.status;
      interfaces.value = next.interfaces;
      shares.value = next.shares;
      avatarData.value = next.avatarData;
    } else {
      applySnapshot(next);
    }
  } catch {
    // Background refresh failures are non-fatal.
  }
}

function retryLoad() {
  error.value = null;
  retrying.value = true;
  loadSnapshot().finally(() => {
    window.setTimeout(() => {
      retrying.value = false;
    }, 500);
  });
}

function patchConfig(patch: Partial<AppConfig>) {
  if (!config.value) return;
  config.value = { ...config.value, ...patch };
  dirty.value = true;
  saved.value = false;
  error.value = null;
}

// 监听开关是即时生效语义（停端口/停剪贴板），切换时就地保存，
// 避免"开关已关但后端仍在监听"的未保存陷阱。
async function toggleListener(value: boolean) {
  patchConfig({ paused: !value });
  await handleSave();
}

// 全部配置自动保存：停止修改 800ms 后落盘；失焦、最小化/隐藏、
// 关闭窗口时立即补存，保证退出前生效。没有保存按钮。
const AUTO_SAVE_DELAY = 800;
let autoSaveTimer: number | null = null;

function canAutoSave(): boolean {
  // 密码校验未通过时跳过自动保存，避免输入过程中反复报错；
  // 输入完成后下次触发会正常落盘。
  if (!config.value?.passwordEnabled) return true;
  if (snapshot.value?.config.passwordSet) return true;
  if (!password.value) return false;
  return password.value === passwordConfirm.value;
}

function scheduleAutoSave() {
  if (!dirty.value) return;
  if (autoSaveTimer) window.clearTimeout(autoSaveTimer);
  autoSaveTimer = window.setTimeout(() => {
    autoSaveTimer = null;
    if (dirty.value && canAutoSave()) void handleSave();
  }, AUTO_SAVE_DELAY);
}

function flushAutoSave() {
  if (autoSaveTimer) {
    window.clearTimeout(autoSaveTimer);
    autoSaveTimer = null;
  }
  if (dirty.value && canAutoSave()) void handleSave();
}

function onVisibilityChange() {
  if (document.hidden) flushAutoSave();
}

watch([config, password, passwordConfirm], scheduleAutoSave, { deep: true });

function onLanguageChange(event: Event) {
  const value = normalizeLanguage((event.target as HTMLSelectElement).value);
  patchConfig({ language: value });
}

async function handleSave() {
  if (!config.value) return;
  if (config.value.passwordEnabled && password.value && password.value !== passwordConfirm.value) {
    error.value = tr("error.passwordMismatch");
    return;
  }
  if (config.value.passwordEnabled && !snapshot.value?.config.passwordSet && !password.value) {
    error.value = tr("error.passwordRequired");
    return;
  }
  const input: SaveConfigInput = {
    port: config.value.port,
    bindIp: config.value.bindIp,
    passwordEnabled: config.value.passwordEnabled,
    password: password.value || undefined,
    expiryDays: config.value.expiryDays,
    topbarStyle: config.value.topbarStyle,
    nickname: config.value.nickname,
    signature: config.value.signature,
    autostart: config.value.autostart,
    paused: config.value.paused,
    language: language.value,
  };
  saving.value = true;
  error.value = null;
  try {
    const result = await saveConfig(input);
    config.value = result.config;
    status.value = result.status;
    avatarData.value = result.avatarData;
    if (snapshot.value) {
      snapshot.value = {
        ...snapshot.value,
        config: result.config,
        status: result.status,
        avatarData: result.avatarData,
      };
    }
    password.value = "";
    passwordConfirm.value = "";
    dirty.value = false;
    saved.value = true;
    if (savedTimer) window.clearTimeout(savedTimer);
    savedTimer = window.setTimeout(() => {
      saved.value = false;
    }, 2200);
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    saving.value = false;
  }
}

async function handleAvatar() {
  error.value = null;
  try {
    const result = await chooseAvatar();
    if (result) {
      avatarData.value = result;
      dirty.value = true;
    }
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

async function handleCopyLink(link: ShareSummary) {
  try {
    await copyShareLink(link.url);
    copiedId.value = link.id;
    window.setTimeout(() => {
      copiedId.value = null;
    }, 1400);
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

async function handleCopyAddress() {
  if (!status.value?.url) return;
  try {
    await copyShareLink(status.value.url);
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  }
}

async function handleRevoke(link: ShareSummary) {
  revokingId.value = link.id;
  error.value = null;
  try {
    await revokeShare(link.id);
    shares.value = shares.value.filter((item) => item.id !== link.id);
    if (status.value) {
      status.value = {
        ...status.value,
        activeLinks: Math.max(0, status.value.activeLinks - 1),
      };
    }
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    revokingId.value = null;
  }
}

onMounted(async () => {
  await loadSnapshot();
  window.addEventListener("blur", flushAutoSave);
  document.addEventListener("visibilitychange", onVisibilityChange);
  window.addEventListener("beforeunload", flushAutoSave);
  if (!isTauriRuntime()) return;
  unlistenState = await listen("clipcast://state-changed", () => {
    refreshFromEvents();
  });
  unlistenLinks = await listen("clipcast://links-changed", () => {
    refreshFromEvents();
  });
});

onBeforeUnmount(() => {
  unlistenState?.();
  unlistenLinks?.();
  if (savedTimer) window.clearTimeout(savedTimer);
  if (autoSaveTimer) window.clearTimeout(autoSaveTimer);
  window.removeEventListener("blur", flushAutoSave);
  document.removeEventListener("visibilitychange", onVisibilityChange);
  window.removeEventListener("beforeunload", flushAutoSave);
});
</script>

<template>
  <main v-if="!config || !status" class="receiver-state">
    <div class="receiver-state-inner">
      <template v-if="error">
        <AlertCircle aria-hidden="true" />
        <h1>{{ tr("settings.loadFailed") }}</h1>
        <p>{{ error }}</p>
        <button type="button" class="button button--secondary" style="margin-top: 14px" @click="retryLoad">
          {{ retrying ? tr("action.retrying") : tr("action.retry") }}
        </button>
      </template>
      <template v-else>
        <div
          class="spinner"
          style="margin: 0 auto 12px; border-color: #d7e5e1; border-top-color: var(--accent)"
        />
        <p>{{ tr("settings.loading") }}</p>
      </template>
    </div>
  </main>

  <div v-else class="settings-app">
    <header class="app-header">
      <div class="brand">
        <BrandMark />
        ClipCast
        <span class="brand-slogan">{{ tr("brand.tagline") }}</span>
      </div>
      <div class="header-actions">
        <select
          class="header-language"
          :value="language"
          :aria-label="tr('general.language')"
          @change="onLanguageChange"
        >
          <option v-for="item in languageOptions" :key="item.code" :value="item.code">
            {{ item.label }}
          </option>
        </select>
        <span class="header-divider" />
        <span class="header-switch">
          <Toggle
            :model-value="config.autostart"
            :label="tr('action.startWithSystem')"
            @update:model-value="patchConfig({ autostart: $event })"
          />
          {{ tr("action.startWithSystem") }}
        </span>
      </div>
    </header>

    <div class="settings-layout">
      <nav class="nav-rail" aria-label="Main navigation">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          class="nav-item"
          :class="{ 'nav-item--active': section === item.id }"
          :aria-current="section === item.id ? 'page' : undefined"
          @click="section = item.id"
        >
          <component :is="item.icon" :size="23" :stroke-width="1.8" aria-hidden="true" />
          {{ item.label }}
        </button>
      </nav>

      <main class="settings-content">
        <div v-if="error" class="error-banner" role="alert">
          <AlertCircle aria-hidden="true" />
          <span>{{ error }}</span>
        </div>

        <template v-if="section === 'connection'">
          <div class="page-heading">
            <div>
              <h1>{{ tr("settings.listening") }}</h1>
              <p>{{ tr("settings.listeningDesc") }}</p>
            </div>
            <span class="status-line" role="status">
              <span
                class="status-dot"
                :class="{
                  'status-dot--error': status.lastError,
                  'status-dot--on': !status.lastError && isRunning,
                }"
              />
              {{ statusText }}
            </span>
          </div>

          <section class="settings-section">
            <h2 class="section-title">{{ tr("network.title") }}</h2>
            <div class="settings-group">
              <SettingRow
                :icon="MonitorUp"
                :title="tr('network.port')"
                :hint="tr('network.portHint')"
              >
                <input
                  class="field-input"
                  type="number"
                  min="1024"
                  max="65535"
                  :value="config.port"
                  :aria-label="tr('network.port')"
                  @input="
                    patchConfig({
                      port: Math.min(
                        65535,
                        Math.max(0, Number(($event.target as HTMLInputElement).value)),
                      ),
                    })
                  "
                />
              </SettingRow>
              <SettingRow
                :icon="Wifi"
                :title="tr('network.interface')"
                :hint="tr('network.interfaceHint')"
              >
                <select
                  class="field-select"
                  :value="config.bindIp"
                  :aria-label="tr('network.interface')"
                  @change="patchConfig({ bindIp: ($event.target as HTMLSelectElement).value })"
                >
                  <option value="0.0.0.0">{{ tr("network.interfaceAuto") }}</option>
                  <option v-for="item in interfaces" :key="item.ip" :value="item.ip">
                    {{ item.name }} · {{ item.ip }}{{ item.isVirtual ? tr("network.virtualSuffix") : "" }}
                  </option>
                </select>
              </SettingRow>
              <SettingRow
                :icon="LockKeyhole"
                :title="tr('network.password')"
                :hint="tr('network.passwordHint')"
              >
                <Toggle
                  :model-value="config.passwordEnabled"
                  :label="tr('network.password')"
                  @update:model-value="
                    (value) => {
                      patchConfig({ passwordEnabled: value });
                      if (!value) {
                        password = '';
                        passwordConfirm = '';
                      }
                    }
                  "
                />
              </SettingRow>
              <div v-if="config.passwordEnabled" class="password-panel">
                <label>
                  {{
                    snapshot?.config.passwordSet
                      ? tr("network.passwordUpdate")
                      : tr("network.passwordNew")
                  }}
                  <input
                    class="field-input"
                    type="password"
                    autocomplete="new-password"
                    :value="password"
                    :placeholder="tr('network.passwordPlaceholder')"
                    @input="
                      password = ($event.target as HTMLInputElement).value;
                      dirty = true;
                      saved = false;
                    "
                  />
                </label>
                <label>
                  {{ tr("network.passwordConfirm") }}
                  <input
                    class="field-input"
                    type="password"
                    autocomplete="new-password"
                    :value="passwordConfirm"
                    :placeholder="tr('network.passwordConfirmPlaceholder')"
                    @input="
                      passwordConfirm = ($event.target as HTMLInputElement).value;
                      dirty = true;
                      saved = false;
                    "
                  />
                </label>
              </div>
              <SettingRow
                :icon="Clock3"
                :title="tr('network.expiry')"
                :hint="tr('network.expiryHint')"
              >
                <select
                  class="field-select"
                  :value="config.expiryDays"
                  :aria-label="tr('network.expiry')"
                  @change="
                    patchConfig({
                      expiryDays: Number(($event.target as HTMLSelectElement).value),
                    })
                  "
                >
                  <option v-for="days in [1, 3, 7, 30]" :key="days" :value="days">
                    {{ tr("network.days", { count: days }) }}
                  </option>
                </select>
              </SettingRow>
            </div>
          </section>
        </template>

        <template v-if="section === 'appearance'">
          <div class="page-heading">
            <div>
              <h1>{{ tr("appearance.title") }}</h1>
              <p>{{ tr("appearance.titleDesc") }}</p>
            </div>
          </div>
          <section class="settings-section">
            <h2 class="section-title">{{ tr("appearance.topbarSection") }}</h2>
            <div class="settings-group">
              <SettingRow
                :icon="ImageIcon"
                :title="tr('appearance.topbar')"
                :hint="tr('appearance.topbarHint')"
              >
                <div class="theme-picker" role="group" :aria-label="tr('appearance.topbar')">
                  <button
                    v-for="theme in localThemes"
                    :key="theme.value"
                    type="button"
                    :title="theme.label"
                    :aria-label="theme.label"
                    :aria-pressed="config.topbarStyle === theme.value"
                    class="theme-swatch"
                    :class="{ 'theme-swatch--active': config.topbarStyle === theme.value }"
                    :style="{ '--swatch': theme.swatch, '--check': theme.check }"
                    @click="patchConfig({ topbarStyle: theme.value })"
                  />
                </div>
              </SettingRow>
              <SettingRow
                :icon="UserRound"
                :title="tr('appearance.nickname')"
                :hint="tr('appearance.nicknameAppearanceHint')"
              >
                <input
                  class="field-input"
                  :value="config.nickname"
                  maxlength="48"
                  :aria-label="tr('appearance.nickname')"
                  @input="patchConfig({ nickname: ($event.target as HTMLInputElement).value })"
                />
              </SettingRow>
              <SettingRow
                :icon="FileText"
                :title="tr('appearance.signature')"
                :hint="tr('appearance.signatureAppearanceHint')"
              >
                <input
                  class="field-input"
                  :value="config.signature"
                  maxlength="120"
                  :placeholder="tr('brand.defaultSignature')"
                  :aria-label="tr('appearance.signature')"
                  @input="patchConfig({ signature: ($event.target as HTMLInputElement).value })"
                />
              </SettingRow>
              <SettingRow
                :icon="Upload"
                :title="tr('appearance.avatar')"
                :hint="tr('appearance.avatarAppearanceHint')"
              >
                <div class="avatar-control">
                  <img :src="avatarData || '/default-avatar.png'" alt="Current avatar" />
                  <button type="button" class="button button--secondary" @click="handleAvatar">
                    <Upload :size="16" aria-hidden="true" />
                    {{ tr("action.chooseImage") }}
                  </button>
                </div>
              </SettingRow>
            </div>
          </section>
        </template>

        <template v-if="section === 'links'">
          <div class="page-heading">
            <div>
              <h1>{{ tr("links.title") }}</h1>
              <p>{{ tr("links.desc") }}</p>
            </div>
            <span class="status-line">
              <span class="status-dot status-dot--on" />
              {{ tr("status.activeLinks", { count: shares.length }) }}
            </span>
          </div>
          <div class="links-toolbar">
            <span>{{ tr("links.toolbar") }}</span>
            <button type="button" class="button button--secondary" @click="loadSnapshot">
              <RefreshCcw :size="15" aria-hidden="true" />
              {{ tr("action.refresh") }}
            </button>
          </div>
          <div v-if="shares.length === 0" class="empty-state">
            <Share2 aria-hidden="true" />
            <strong>{{ tr("links.emptyTitle") }}</strong>
            <span>{{ tr("links.emptyDesc") }}</span>
          </div>
          <div v-else class="links-view">
            <article v-for="link in shares" :key="link.id" class="link-row">
              <div class="link-row-main">
                <div class="link-title-line">
                  <span class="link-kind">{{ fileKindLabel(link.kind, language) }}</span>
                  <strong>{{ shareTitle({ title: link.title, kind: link.kind, itemCount: link.itemCount }, language) }}</strong>
                </div>
                <div class="link-meta">
                  <span>{{ formatRemaining(link.expiresAt, language) }}</span>
                  <span>
                    {{ tr("links.created", { date: formatDateTime(link.createdAt, language) }) }}
                  </span>
                  <span>
                    {{
                      link.kind === "text"
                        ? tr("links.text", { size: formatBytes(link.totalSize) })
                        : tr("links.items", {
                            count: link.itemCount,
                            size: formatBytes(link.totalSize),
                          })
                    }}
                  </span>
                </div>
                <code class="link-url">{{ link.url }}</code>
              </div>
              <div class="link-actions">
                <button
                  type="button"
                  class="icon-button"
                  :title="copiedId === link.id ? tr('links.copied') : tr('links.copyLink')"
                  :aria-label="copiedId === link.id ? tr('links.copied') : tr('links.copyLink')"
                  @click="handleCopyLink(link)"
                >
                  <component :is="copiedId === link.id ? Check : Copy" :size="18" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  class="icon-button"
                  :title="tr('links.openLink')"
                  :aria-label="tr('links.openLink')"
                  @click="openExternal(link.url)"
                >
                  <ExternalLink :size="18" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  class="icon-button"
                  :title="tr('links.revokeLink')"
                  :aria-label="tr('links.revokeLink')"
                  :disabled="revokingId === link.id"
                  @click="handleRevoke(link)"
                >
                  <Trash2 :size="18" aria-hidden="true" />
                </button>
              </div>
            </article>
          </div>
        </template>

        <template v-if="section === 'general'">
          <div class="page-heading">
            <div>
              <h1>{{ tr("general.title") }}</h1>
              <p>{{ tr("general.desc") }}</p>
            </div>
          </div>
          <section class="settings-section">
            <h2 class="section-title">{{ tr("general.behavior") }}</h2>
            <div class="settings-group">
              <SettingRow
                :icon="RefreshCcw"
                :title="tr('action.startWithSystem')"
                :hint="tr('general.autostartHint')"
              >
                <Toggle
                  :model-value="config.autostart"
                  :label="tr('action.startWithSystem')"
                  @update:model-value="patchConfig({ autostart: $event })"
                />
              </SettingRow>
              <SettingRow
                :icon="isRunning ? Pause : Play"
                :title="tr('general.listener')"
                :hint="isRunning ? tr('general.listenerOnHint') : tr('general.listenerOffHint')"
              >
                <Toggle
                  :model-value="!config.paused"
                  :label="tr('general.listener')"
                  @update:model-value="toggleListener"
                />
              </SettingRow>
              <SettingRow
                :icon="Link2"
                :title="tr('general.localAddress')"
                :hint="status.url || tr('general.addressNotRunning')"
              >
                <button
                  type="button"
                  class="button button--secondary"
                  :disabled="!status.url"
                  @click="handleCopyAddress"
                >
                  <Copy :size="16" aria-hidden="true" />
                  {{ tr("action.copyAddress") }}
                </button>
              </SettingRow>
              <SettingRow
                :icon="Settings2"
                :title="tr('general.language')"
                :hint="tr('general.languageHint')"
              >
                <select
                  class="field-select"
                  :value="language"
                  :aria-label="tr('general.language')"
                  @change="onLanguageChange"
                >
                  <option v-for="item in languageOptions" :key="item.code" :value="item.code">
                    {{ item.label }}
                  </option>
                </select>
              </SettingRow>
            </div>
          </section>
          <section class="settings-section">
            <h2 class="section-title">{{ tr("general.dataTitle") }}</h2>
            <div class="settings-group">
              <SettingRow
                :icon="LockKeyhole"
                :title="tr('general.localFirst')"
                :hint="tr('general.localFirstHint')"
              >
                <span class="saved-badge">
                  <Check :size="15" aria-hidden="true" />
                  {{ tr("general.notUploaded") }}
                </span>
              </SettingRow>
              <SettingRow
                :icon="FileText"
                :title="tr('general.mapping')"
                :hint="tr('general.mappingHint')"
              >
                <span class="saved-badge">
                  <Check :size="15" aria-hidden="true" />
                  {{ tr("general.enabled") }}
                </span>
              </SettingRow>
            </div>
          </section>
        </template>
      </main>

      <PreviewPanel :config="config" :avatar-data="avatarData" />
    </div>

    <div class="save-dock">
      <span style="color: var(--muted); font-size: 12px">
        {{
          saving
            ? tr("action.saving")
            : dirty
              ? tr("footer.unsaved")
              : saved
                ? tr("footer.saved")
                : tr("footer.synced")
        }}
      </span>
    </div>
  </div>
</template>
