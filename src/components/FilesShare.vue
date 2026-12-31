<script setup lang="ts">
import { computed } from "vue";
import {
  Download,
  File,
  FileText,
  Film,
  Folder,
  Image as ImageIcon,
  Images,
  Music,
} from "lucide-vue-next";
import { isPreviewMode } from "../lib/api";
import { formatBytes } from "../lib/format";
import { mediaKind, mockImageData } from "../lib/media";
import { t, type LanguageCode, type TranslationKey } from "../lib/i18n";
import { downloadUrlFor, imageUrl, mediaUrl, zipUrl } from "../lib/urls";
import type { Attachment, SharePublic } from "../types";
import FolderBrowser from "./FolderBrowser.vue";

const props = defineProps<{
  share: SharePublic;
  language: LanguageCode;
}>();

const emit = defineEmits<{
  toast: [message: string];
  previewImage: [payload: { url: string; name: string }];
}>();

const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(props.language, key, params);
const images = computed(() =>
  props.share.attachments.filter((item) => item.isImage && !item.isDir),
);
const folders = computed(() => props.share.attachments.filter((item) => item.isDir));
const mediaAttachments = computed(() =>
  props.share.attachments.filter((item) => {
    const kind = mediaKind(item.name, item.mime);
    return !item.isDir && (kind === "video" || kind === "audio" || kind === "pdf");
  }),
);

function iconFor(attachment: Attachment) {
  if (attachment.isDir) return Folder;
  if (attachment.isImage) return ImageIcon;
  const kind = mediaKind(attachment.name, attachment.mime);
  if (kind === "video") return Film;
  if (kind === "audio") return Music;
  if (kind === "pdf") return FileText;
  return attachment.mime.startsWith("text/") ? FileText : File;
}

function attachmentType(attachment: Attachment) {
  if (attachment.isDir) return tr("receiver.folder");
  if (attachment.isImage) return tr("receiver.image");
  return attachment.mime || tr("receiver.file");
}

function downloadHref(attachment: Attachment) {
  if (isPreviewMode()) return "#";
  return attachment.isDir
    ? zipUrl(props.share.id, attachment.id)
    : downloadUrlFor(props.share.id, attachment.id);
}

function onDownloadClick(event: MouseEvent) {
  if (isPreviewMode()) {
    event.preventDefault();
    emit("toast", tr("receiver.demoDownload"));
  }
}

function openImage(attachment: Attachment) {
  if (isPreviewMode()) {
    emit("previewImage", {
      url: mockImageData(attachment.name),
      name: attachment.name,
    });
  } else {
    emit("previewImage", {
      url: imageUrl(props.share.id, attachment.id),
      name: attachment.name,
    });
  }
}

</script>

<template>
  <section class="share-section">
    <div class="share-section-head">
      <h2>{{ tr("receiver.sharedContent") }}</h2>
      <span v-if="folders.length" style="color: var(--muted); font-size: 12px">
        {{ tr("receiver.folderSupport") }}
      </span>
    </div>
    <div class="attachment-list">
      <div v-for="attachment in share.attachments" :key="attachment.id" class="attachment-row">
        <span class="attachment-icon">
          <component :is="iconFor(attachment)" :stroke-width="1.8" aria-hidden="true" />
        </span>
        <div class="attachment-name">
          <strong>{{ attachment.name }}</strong>
          <span>{{ attachmentType(attachment) }}</span>
        </div>
        <span class="attachment-size">
          {{ attachment.isDir ? tr("receiver.directory") : formatBytes(attachment.size) }}
        </span>
        <button
          v-if="attachment.isImage && !attachment.isDir"
          type="button"
          class="icon-link"
          :title="tr('action.previewImage')"
          :aria-label="`${tr('action.previewImage')} ${attachment.name}`"
          @click="openImage(attachment)"
        >
          <Images aria-hidden="true" />
        </button>
        <span v-else />
        <a
          class="icon-link"
          :href="downloadHref(attachment)"
          :title="attachment.isDir ? tr('receiver.archiveZip') : tr('action.download')"
          :aria-label="
            attachment.isDir
              ? `${tr('receiver.archiveZip')} ${attachment.name}`
              : `${tr('action.download')} ${attachment.name}`
          "
          @click="onDownloadClick"
        >
          <Download aria-hidden="true" />
        </a>
      </div>
    </div>
  </section>

  <section v-if="images.length > 0" class="gallery-panel" :aria-label="tr('receiver.image')">
    <div class="gallery-tabs">
      <span class="gallery-tab gallery-tab--active">
        <Images aria-hidden="true" />
        {{ tr("receiver.preview") }}
      </span>
    </div>
    <div
      class="gallery-grid"
      :class="{
        'gallery-grid--single': images.length === 1,
        'gallery-grid--double': images.length === 2,
        'gallery-grid--many': images.length >= 3,
      }"
    >
      <button
        v-for="image in images"
        :key="image.id"
        type="button"
        class="gallery-item"
        :aria-label="`${tr('action.previewImage')} ${image.name}`"
        style="padding: 0; border: 0; background: transparent; text-align: left"
        @click="openImage(image)"
      >
        <span class="gallery-image-wrap">
          <img
            :src="isPreviewMode() ? mockImageData(image.name) : imageUrl(share.id, image.id)"
            :alt="image.name"
            loading="lazy"
          />
        </span>
        <span>{{ image.name }}</span>
      </button>
    </div>
  </section>

  <section v-if="mediaAttachments.length > 0" class="gallery-panel media-panel" :aria-label="tr('receiver.preview')">
    <div class="gallery-tabs">
      <span class="gallery-tab gallery-tab--active">
        <Film aria-hidden="true" />
        {{ tr("receiver.preview") }}
      </span>
    </div>
    <div class="media-preview-list">
      <div v-for="attachment in mediaAttachments" :key="attachment.id" class="media-preview-item">
        <div class="media-preview-title">{{ attachment.name }}</div>
        <video
          v-if="mediaKind(attachment.name, attachment.mime) === 'video'"
          class="media-player media-player--video"
          :src="mediaUrl(share.id, attachment.id)"
          controls
          playsinline
          preload="metadata"
        />
        <audio
          v-else-if="mediaKind(attachment.name, attachment.mime) === 'audio'"
          class="media-player media-player--audio"
          :src="mediaUrl(share.id, attachment.id)"
          controls
          preload="metadata"
        />
        <iframe
          v-else
          class="media-pdf"
          :src="mediaUrl(share.id, attachment.id)"
          :title="attachment.name"
        />
      </div>
    </div>
  </section>

  <FolderBrowser
    v-for="folder in folders"
    :key="folder.id"
    :share-id="share.id"
    :attachment="folder"
    :language="language"
    @toast="emit('toast', $event)"
    @lightbox="emit('previewImage', $event)"
  />
</template>
