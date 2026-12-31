<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import {
  Clock3,
  File,
  FileText,
  Folder,
  Image as ImageIcon,
  Link2,
  X,
} from "lucide-vue-next";
import {
  acceptPending,
  copyShareLink,
  discardPending,
  getPopupContext,
  isTauriRuntime,
  openExternal,
  pausePopupTimer,
  setPopupFocusable,
} from "../lib/api";
import { formatBytes, shareTitle } from "../lib/format";
import {
  normalizeLanguage,
  setDocumentLanguage,
  t,
  type LanguageCode,
  type TranslationKey,
} from "../lib/i18n";
import type { PendingShare } from "../types";
import PopupActions from "./PopupActions.vue";

type PopupAction = "copy" | "preview";

const pending = ref<PendingShare | null>(null);
const recoveryUrl = ref<string | null>(null);
const language = ref<LanguageCode>("en");
const seconds = ref(3);
const hovered = ref(false);
const busy = ref<PopupAction | null>(null);
const error = ref<string | null>(null);
let deadline = Date.now() + 3000;
let remaining = 3000;
let timer: number | null = null;
let unlisten: (() => void) | null = null;

const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(language.value, key, params);

const itemSummary = computed(() => {
  if (!pending.value) return "";
  if (pending.value.kind === "text") return tr("popup.textSummary");
  const count = pending.value.items.length;
  if (count === 1) return formatBytes(pending.value.totalSize);
  return tr("popup.items", {
    count,
    size: formatBytes(pending.value.totalSize),
  });
});

const displayTitle = computed(() => {
  if (!pending.value) return "";
  return shareTitle(
    {
      title: pending.value.title,
      kind: pending.value.kind,
      itemCount: pending.value.items.length,
    },
    language.value,
  );
});

async function loadContext() {
  try {
    const context = await getPopupContext();
    language.value = normalizeLanguage(context.language);
    setDocumentLanguage(language.value);
    pending.value = context.pending;
    recoveryUrl.value = null;
    error.value = null;
    seconds.value = 3;
    remaining = 3000;
    deadline = Date.now() + remaining;
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : tr("popup.errorRead");
  }
}

function onHover(isHovered: boolean) {
  if (hovered.value === isHovered) return;
  if (isHovered && busy.value) return;
  hovered.value = isHovered;
  if (isHovered) {
    remaining = Math.max(0, deadline - Date.now());
    seconds.value = Math.max(1, Math.ceil(remaining / 1000));
    pausePopupTimer(true).catch(() => undefined);
  } else {
    deadline = Date.now() + remaining;
    pausePopupTimer(false, Math.max(100, remaining)).catch(() => undefined);
  }
}

async function dismiss() {
  pending.value = null;
  recoveryUrl.value = null;
  error.value = null;
  hovered.value = false;
  try {
    await discardPending();
  } catch {
    // The popup is closed locally even if the backend call fails.
  }
}

async function runAction(action: PopupAction) {
  busy.value = action;
  error.value = null;
  let url = recoveryUrl.value;
  try {
    if (!url) {
      const result = await acceptPending();
      url = result.url;
      recoveryUrl.value = url;
      pending.value = null;
    }
    if (action === "copy") {
      await copyShareLink(url);
    } else {
      await openExternal(url);
    }
    await discardPending();
    recoveryUrl.value = null;
  } catch (reason) {
    const message = reason instanceof Error ? reason.message : String(reason);
    error.value = recoveryUrl.value
      ? tr("popup.errorAction", { message })
      : tr("popup.errorGenerate", { message });
  } finally {
    busy.value = null;
  }
}

function tickTimer() {
  if (hovered.value || busy.value || recoveryUrl.value || !pending.value) return;
  const left = Math.max(0, deadline - Date.now());
  remaining = left;
  seconds.value = Math.max(0, Math.ceil(left / 1000));
  if (left <= 0) {
    discardPending().catch(() => undefined);
    pending.value = null;
  }
}

onMounted(async () => {
  document.documentElement.classList.add("popup-mode");
  await loadContext();
  timer = window.setInterval(tickTimer, 100);
  if (isTauriRuntime()) {
    unlisten = await listen("clipcast://pending-changed", () => {
      loadContext();
    });
  }
});

onBeforeUnmount(() => {
  document.documentElement.classList.remove("popup-mode");
  if (timer) window.clearInterval(timer);
  unlisten?.();
});
</script>

<template>
  <main class="popup-page">
    <section
      class="popup-card"
      aria-label="ClipCast Quick Share"
      @pointerenter="(event) => event.pointerType === 'mouse' && onHover(true)"
      @pointerleave="(event) => event.pointerType === 'mouse' && onHover(false)"
      @pointerdown="setPopupFocusable(true)"
    >
      <div class="popup-top">
        <span class="popup-brand">
          <Link2 aria-hidden="true" />
          ClipCast
        </span>
        <span class="popup-top-right">
          <span
            v-if="pending && !recoveryUrl"
            class="popup-timer"
            :class="{ 'popup-timer--paused': hovered }"
          >
            <Clock3 :size="12" aria-hidden="true" />
            {{ hovered ? tr("popup.paused") : `${seconds}s` }}
          </span>
          <button
            type="button"
            class="popup-close"
            :aria-label="tr('popup.dismiss')"
            :title="tr('popup.dismiss')"
            @click="dismiss"
          >
            <X :size="12" aria-hidden="true" />
          </button>
        </span>
      </div>

      <template v-if="pending && !recoveryUrl">
        <div class="popup-content">
          <div class="popup-preview">
            <img v-if="pending.items[0]?.inlineData" :src="pending.items[0].inlineData" alt="" />
            <FileText v-else-if="pending.kind === 'text'" aria-hidden="true" />
            <ImageIcon v-else-if="pending.items[0]?.isImage" aria-hidden="true" />
            <Folder v-else-if="pending.items[0]?.isDir" aria-hidden="true" />
            <File v-else aria-hidden="true" />
          </div>
          <div class="popup-copy">
            <strong>{{ displayTitle }}</strong>
            <p :class="{ 'popup-note--error': error }">{{ error || itemSummary }}</p>
          </div>
        </div>
        <PopupActions
          :busy="busy"
          :preview-label="tr('action.preview')"
          :copy-label="tr('action.copy')"
          @action="runAction"
        />
      </template>

      <template v-else-if="recoveryUrl">
        <div class="popup-recovery">
          <span class="popup-recovery-label">{{ tr("popup.generated") }}</span>
          <code class="popup-url">{{ recoveryUrl }}</code>
        </div>
        <p v-if="error" class="popup-note popup-note--error">{{ error }}</p>
        <PopupActions
          :busy="busy"
          :preview-label="tr('action.preview')"
          :copy-label="tr('action.copy')"
          @action="runAction"
        />
      </template>

      <div v-else class="popup-empty">{{ tr("popup.noPending") }}</div>
    </section>
  </main>
</template>
