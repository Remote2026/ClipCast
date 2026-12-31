<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import {
  ArrowLeft,
  ChevronRight,
  Download,
  File,
  FileCode2,
  FileText,
  Film,
  Folder,
  FolderOpen,
  Image as ImageIcon,
  Music,
  PackageOpen,
  X,
} from "lucide-vue-next";
import { getMockBrowserNodes, isPreviewMode } from "../lib/api";
import { formatBytes } from "../lib/format";
import { mockImageData } from "../lib/media";
import { t, type LanguageCode, type TranslationKey } from "../lib/i18n";
import {
  browseUrl,
  fileUrlFor,
  folderImageUrl,
  mediaUrlForPath,
  previewUrl,
  zipUrl,
} from "../lib/urls";
import type { Attachment, BrowserNode } from "../types";

const props = defineProps<{
  shareId: string;
  attachment: Attachment;
  language: LanguageCode;
}>();

const emit = defineEmits<{
  toast: [message: string];
  lightbox: [payload: { url: string; name: string }];
}>();

type PreviewState =
  | { kind: "text"; name: string; text: string }
  | { kind: "image" | "video" | "audio" | "pdf"; name: string; url: string };

const path = ref("");
const nodes = ref<BrowserNode[]>([]);
const loading = ref(false);
const preview = ref<PreviewState | null>(null);

const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(props.language, key, params);
const parentPath = computed(() =>
  path.value.includes("/") ? path.value.slice(0, path.value.lastIndexOf("/")) : "",
);
const zipHref = computed(() =>
  isPreviewMode() ? "#" : zipUrl(props.shareId, props.attachment.id),
);

async function loadDirectory(nextPath: string) {
  loading.value = true;
  preview.value = null;
  try {
    if (isPreviewMode()) {
      nodes.value = getMockBrowserNodes(nextPath);
    } else {
      const response = await fetch(browseUrl(props.shareId, props.attachment.id, nextPath), {
        credentials: "same-origin",
      });
      const body = (await response.json()) as BrowserNode[] | { error?: string };
      if (!response.ok || !Array.isArray(body)) {
        throw new Error("Unable to read folder");
      }
      nodes.value = body;
    }
    path.value = nextPath;
  } catch {
    emit("toast", tr("receiver.browseError"));
  } finally {
    loading.value = false;
  }
}

async function openNode(node: BrowserNode) {
  if (node.isDir) {
    await loadDirectory(node.relPath);
    return;
  }
  if (isPreviewMode()) {
    if (node.previewKind === "image") {
      preview.value = { kind: "image", name: node.name, url: mockImageData(node.name) };
    } else if (node.previewKind === "text") {
      preview.value = {
        kind: "text",
        name: node.name,
        text: "# ClipCast folder preview\n\nThis is the demo README.md. The app reads the real original file after permission checks.",
      };
    } else {
      emit("toast", tr("receiver.previewUnsupported"));
    }
    return;
  }
  if (node.previewKind === "text") {
    try {
      const response = await fetch(previewUrl(props.shareId, props.attachment.id, node.relPath), {
        credentials: "same-origin",
      });
      const body = (await response.json()) as { name?: string; text?: string; error?: string };
      if (!response.ok || body.text === undefined) throw new Error("preview failed");
      preview.value = {
        kind: "text",
        name: body.name || node.name,
        text: body.text,
      };
    } catch {
      emit("toast", tr("receiver.previewError"));
    }
  } else if (node.previewKind === "image") {
    preview.value = {
      kind: "image",
      name: node.name,
      url: folderImageUrl(props.shareId, props.attachment.id, node.relPath),
    };
  } else if (
    node.previewKind === "video" ||
    node.previewKind === "audio" ||
    node.previewKind === "pdf"
  ) {
    preview.value = {
      kind: node.previewKind,
      name: node.name,
      url: mediaUrlForPath(props.shareId, props.attachment.id, node.relPath),
    };
  } else {
    emit("toast", tr("receiver.previewUnsupported"));
  }
}

onMounted(() => loadDirectory(""));
watch(() => props.attachment.id, () => loadDirectory(""));

function onDownloadClick(event: MouseEvent) {
  if (isPreviewMode()) {
    event.preventDefault();
    emit("toast", tr("receiver.demoDownload"));
  }
}

</script>

<template>
  <section class="folder-browser">
    <div class="folder-toolbar">
      <span class="folder-path">
        <FolderOpen :size="17" aria-hidden="true" />
        {{ attachment.name }}{{ path ? ` / ${path}` : "" }}
      </span>
      <a
        class="button button--secondary"
        :href="zipHref"
        style="min-height: 34px; padding: 0 10px; font-size: 12px"
        @click="onDownloadClick"
      >
        <PackageOpen :size="15" aria-hidden="true" />
        {{ tr("receiver.archiveZip") }}
      </a>
    </div>

    <div class="folder-list">
      <div v-if="path" class="folder-row">
        <span />
        <button type="button" @click="loadDirectory(parentPath)">
          <ArrowLeft aria-hidden="true" />
          <span>{{ tr("receiver.backParent") }}</span>
        </button>
        <span class="attachment-size" />
        <span />
      </div>
      <div
        v-if="loading"
        class="folder-row"
        style="grid-template-columns: 1fr; justify-content: center; color: var(--muted)"
      >
        {{ tr("receiver.readingFolder") }}
      </div>
      <div
        v-else-if="nodes.length === 0"
        class="folder-row"
        style="grid-template-columns: 1fr; justify-content: center; color: var(--muted)"
      >
        {{ tr("receiver.emptyFolder") }}
      </div>
      <template v-else>
        <div v-for="node in nodes" :key="node.relPath" class="folder-row">
          <span />
          <button type="button" @click="openNode(node)">
            <component
              :is="
                node.isDir
                  ? Folder
                  : node.previewKind === 'image'
                    ? ImageIcon
                    : node.previewKind === 'video'
                      ? Film
                      : node.previewKind === 'audio'
                        ? Music
                        : node.previewKind === 'pdf'
                          ? FileText
                    : node.previewKind === 'text'
                      ? FileCode2
                      : File
              "
              aria-hidden="true"
            />
            <span>{{ node.name }}</span>
          </button>
          <span class="attachment-size">
            {{ node.isDir ? tr("receiver.directory") : formatBytes(node.size) }}
          </span>
          <ChevronRight
            v-if="node.isDir"
            :size="16"
            style="color: var(--muted)"
            aria-hidden="true"
          />
          <a
            v-else
            class="icon-link"
            :href="isPreviewMode() ? '#' : fileUrlFor(shareId, attachment.id, node.relPath)"
            :aria-label="`${tr('action.download')} ${node.name}`"
            @click="onDownloadClick"
          >
            <Download aria-hidden="true" />
          </a>
        </div>
      </template>
    </div>

    <div v-if="preview" class="folder-preview">
      <div class="folder-preview-head">
        <span>{{ preview.name }}</span>
        <button
          type="button"
          class="icon-button"
          :aria-label="tr('receiver.closePreview')"
          style="width: 28px; height: 28px"
          @click="preview = null"
        >
          <X :size="16" aria-hidden="true" />
        </button>
      </div>
      <img
        v-if="preview.kind === 'image'"
        class="folder-preview-image"
        :src="preview.url"
        :alt="preview.name"
        style="cursor: zoom-in"
        @click="emit('lightbox', { url: preview.url, name: preview.name })"
      />
      <video
        v-else-if="preview.kind === 'video'"
        class="media-player media-player--video"
        :src="preview.url"
        controls
        playsinline
        preload="metadata"
      />
      <audio
        v-else-if="preview.kind === 'audio'"
        class="media-player media-player--audio"
        :src="preview.url"
        controls
        preload="metadata"
      />
      <iframe
        v-else-if="preview.kind === 'pdf'"
        class="media-pdf"
        :src="preview.url"
        :title="preview.name"
      />
      <pre v-else-if="preview.kind === 'text'">{{ preview.text }}</pre>
    </div>
  </section>
</template>
