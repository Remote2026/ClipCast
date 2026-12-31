<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  AlertCircle,
  ChevronLeft,
  ChevronRight,
  Clock3,
  Download,
  ExternalLink,
  LockKeyhole,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-vue-next";
import { authenticateShare, fetchShare, getMockShare, isPreviewMode } from "../lib/api";
import { formatBytes, formatDateTime, formatRemaining, shareTitle } from "../lib/format";
import { mockImageData } from "../lib/media";
import {
  normalizeLanguage,
  setDocumentLanguage,
  t,
  type LanguageCode,
  type TranslationKey,
} from "../lib/i18n";
import { downloadUrlFor, imageUrl, zipUrl } from "../lib/urls";
import type { SharePublic } from "../types";
import FilesShare from "./FilesShare.vue";
import ReceiverTopbar from "./ReceiverTopbar.vue";
import TextShare from "./TextShare.vue";

const props = defineProps<{ shareId: string }>();

const language = ref<LanguageCode>("en");
const share = ref<SharePublic | null>(null);
const loading = ref(true);
const loadFailed = ref(false);
const password = ref("");
const passwordError = ref<string | null>(null);
const unlocking = ref(false);
const toast = ref<string | null>(null);
type LightboxImage = { url: string; name: string };
const lightboxImages = ref<LightboxImage[]>([]);
const lightboxIndex = ref<number | null>(null);
const lightboxActual = ref(false);
const currentLightbox = computed(() =>
  lightboxIndex.value === null ? null : lightboxImages.value[lightboxIndex.value] ?? null,
);
let toastTimer: number | null = null;

const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(language.value, key, params);

function showToast(message: string) {
  toast.value = message;
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = null;
  }, 1800);
}

function openLightbox(payload: LightboxImage) {
  const directImages = (share.value?.attachments ?? [])
    .filter((item) => item.isImage && !item.isDir)
    .map((item) => ({
      url: isPreviewMode()
        ? mockImageData(item.name)
        : imageUrl(share.value!.id, item.id),
      name: item.name,
    }));
  const index = directImages.findIndex((item) => item.url === payload.url);
  if (index >= 0) {
    lightboxImages.value = directImages;
    lightboxIndex.value = index;
  } else {
    lightboxImages.value = [payload];
    lightboxIndex.value = 0;
  }
  lightboxActual.value = false;
}

function closeLightbox() {
  lightboxIndex.value = null;
  lightboxActual.value = false;
}

function stepLightbox(delta: number) {
  if (lightboxIndex.value === null || lightboxImages.value.length < 2) return;
  lightboxIndex.value =
    (lightboxIndex.value + delta + lightboxImages.value.length) % lightboxImages.value.length;
  lightboxActual.value = false;
}

function onLightboxKey(event: KeyboardEvent) {
  if (lightboxIndex.value === null) return;
  if (event.key === "Escape") closeLightbox();
  if (event.key === "ArrowLeft") stepLightbox(-1);
  if (event.key === "ArrowRight") stepLightbox(1);
}

async function loadShare() {
  loading.value = true;
  loadFailed.value = false;
  try {
    const loaded = isPreviewMode()
      ? getMockShare(props.shareId)
      : await fetchShare(props.shareId);
    share.value = loaded;
    language.value = normalizeLanguage(loaded.language);
  } catch {
    share.value = null;
    loadFailed.value = true;
  } finally {
    loading.value = false;
  }
}

async function unlock(event: Event) {
  event.preventDefault();
  unlocking.value = true;
  passwordError.value = null;
  try {
    if (!isPreviewMode()) {
      await authenticateShare(props.shareId, password.value);
    }
    await loadShare();
  } catch {
    passwordError.value = tr("receiver.passwordError");
  } finally {
    unlocking.value = false;
  }
}

function downloadAllClick(event: MouseEvent) {
  if (!share.value) return;
  if (isPreviewMode()) {
    event.preventDefault();
    showToast(tr("receiver.demoDownload"));
    return;
  }
  if (share.value.attachments.length > 1) {
    event.preventDefault();
    share.value.attachments.forEach((attachment, index) => {
      window.setTimeout(() => {
        const anchor = document.createElement("a");
        anchor.href = attachment.isDir
          ? zipUrl(share.value!.id, attachment.id)
          : downloadUrlFor(share.value!.id, attachment.id);
        anchor.download = attachment.isDir ? `${attachment.name}.zip` : attachment.name;
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
      }, index * 180);
    });
  }
}

function downloadAllHref() {
  if (!share.value || share.value.attachments.length === 0) return "#";
  if (isPreviewMode()) return "#";
  const first = share.value.attachments[0];
  return first.isDir
    ? zipUrl(share.value.id, first.id)
    : downloadUrlFor(share.value.id, first.id);
}

watch(
  language,
  (value) => {
    setDocumentLanguage(value);
  },
  { immediate: true },
);

onMounted(() => {
  loadShare();
  window.addEventListener("keydown", onLightboxKey);
});
onBeforeUnmount(() => {
  if (toastTimer) window.clearTimeout(toastTimer);
  window.removeEventListener("keydown", onLightboxKey);
});
</script>

<template>
  <main class="receiver-page">
    <div v-if="loading" class="receiver-state">
      <div class="receiver-state-inner">
        <div
          class="spinner"
          style="margin: 0 auto 12px; border-color: #d7e5e1; border-top-color: var(--accent)"
        />
        <p>{{ tr("receiver.loading") }}</p>
      </div>
    </div>

    <div v-else-if="loadFailed || !share" class="receiver-state">
      <div class="receiver-state-inner">
        <AlertCircle aria-hidden="true" />
        <h1>{{ tr("receiver.unavailable") }}</h1>
        <p>{{ tr("receiver.unavailableDefault") }}</p>
      </div>
    </div>

    <template v-else-if="share.passwordRequired && !share.accessGranted">
      <ReceiverTopbar
        :share="share"
        :language="language"
      />
      <section class="password-gate">
        <div class="password-gate-icon">
          <LockKeyhole :size="22" aria-hidden="true" />
        </div>
        <h1>{{ tr("receiver.passwordTitle") }}</h1>
        <p>
          {{ tr("receiver.passwordDesc", { name: share.senderName || "ClipCast" }) }}
        </p>
        <form class="password-form" @submit="unlock">
          <label class="sr-only" for="share-password">{{ tr("receiver.passwordPlaceholder") }}</label>
          <input
            id="share-password"
            v-model="password"
            class="field-input"
            type="password"
            autofocus
            :placeholder="tr('receiver.passwordPlaceholder')"
          />
          <p v-if="passwordError" class="password-error">{{ passwordError }}</p>
          <button
            type="submit"
            class="button button--primary"
            :disabled="unlocking || !password"
          >
            <span v-if="unlocking" class="spinner" />
            <LockKeyhole v-else :size="16" aria-hidden="true" />
            {{ unlocking ? tr("action.generating") : tr("receiver.passwordButton") }}
          </button>
        </form>
      </section>
    </template>

    <template v-else>
      <ReceiverTopbar
        :share="share"
        :language="language"
      />
      <div class="receiver-shell">
        <header class="receiver-head">
          <div>
            <h1>
              {{
                shareTitle(
                  { title: share.title, kind: share.kind, itemCount: share.attachments.length },
                  language,
                )
              }}
            </h1>
            <div class="receiver-meta">
              <span>
                <Clock3 aria-hidden="true" />
                {{ formatDateTime(share.createdAt, language) }}
              </span>
              <span>
                <Clock3 aria-hidden="true" />
                {{ formatRemaining(share.expiresAt, language) }}
              </span>
              <span>
                {{
                  share.kind === "text"
                    ? formatBytes(share.totalSize)
                    : tr("receiver.items", {
                        count: share.attachments.length,
                        size: formatBytes(share.totalSize),
                      })
                }}
              </span>
            </div>
          </div>
          <a
            v-if="share.kind !== 'text' && share.attachments.length > 0"
            class="button button--secondary"
            :href="downloadAllHref()"
            @click="downloadAllClick"
          >
            <Download :size="17" aria-hidden="true" />
            {{ tr("action.downloadAll") }}
          </a>
        </header>

        <TextShare
          v-if="share.kind === 'text' && share.text !== null"
          :share="share"
          :language="language"
          @toast="showToast"
        />
        <FilesShare
          v-else
          :share="share"
          :language="language"
          @toast="showToast"
          @preview-image="openLightbox"
        />
      </div>
    </template>

    <div v-if="toast" class="toast" role="status">
      <span aria-hidden="true">✓</span>
      {{ toast }}
    </div>

    <div
      v-if="currentLightbox"
      class="lightbox"
      role="dialog"
      aria-modal="true"
      :aria-label="tr('receiver.imageAlt')"
      @click.self="closeLightbox"
    >
      <div class="lightbox-toolbar" @click.stop>
        <span class="lightbox-title">{{ currentLightbox.name }}</span>
        <button
          type="button"
          class="lightbox-tool"
          :title="lightboxActual ? tr('action.preview') : '100%'"
          :aria-label="lightboxActual ? tr('action.preview') : '100%'"
          @click="lightboxActual = !lightboxActual"
        >
          <ZoomOut v-if="lightboxActual" :size="16" aria-hidden="true" />
          <ZoomIn v-else :size="16" aria-hidden="true" />
          {{ lightboxActual ? tr("action.preview") : "100%" }}
        </button>
        <a
          class="lightbox-tool"
          :href="currentLightbox.url"
          target="_blank"
          rel="noopener noreferrer"
          :title="tr('links.openLink')"
        >
          <ExternalLink :size="16" aria-hidden="true" />
          <span class="lightbox-tool-label">{{ tr("links.openLink") }}</span>
        </a>
        <button
          type="button"
          class="lightbox-tool lightbox-tool--icon"
          :aria-label="tr('receiver.closePreview')"
          :title="tr('receiver.closePreview')"
          @click="closeLightbox"
        >
          <X :size="20" aria-hidden="true" />
        </button>
      </div>
      <div
        class="lightbox-stage"
        :class="{ 'lightbox-stage--actual': lightboxActual }"
        @click.self="closeLightbox"
      >
        <img
          class="lightbox-image"
          :class="{ 'lightbox-image--actual': lightboxActual }"
          :src="currentLightbox.url"
          :alt="currentLightbox.name || tr('receiver.imageAlt')"
          @click.stop
        />
      </div>
      <button
        v-if="lightboxImages.length > 1"
        type="button"
        class="lightbox-nav lightbox-nav--prev"
        aria-label="Previous image"
        @click.stop="stepLightbox(-1)"
      >
        <ChevronLeft :size="28" aria-hidden="true" />
      </button>
      <button
        v-if="lightboxImages.length > 1"
        type="button"
        class="lightbox-nav lightbox-nav--next"
        aria-label="Next image"
        @click.stop="stepLightbox(1)"
      >
        <ChevronRight :size="28" aria-hidden="true" />
      </button>
    </div>
  </main>
</template>
