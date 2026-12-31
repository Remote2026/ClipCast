<script setup lang="ts">
import { computed } from "vue";
import { Copy, FileText, Link2 } from "lucide-vue-next";
import type { AppConfig } from "../types";
import { normalizeLanguage, t } from "../lib/i18n";
import { themeOptions } from "../lib/themes";

const props = defineProps<{
  config: AppConfig;
  avatarData: string | null;
}>();

const language = computed(() => normalizeLanguage(props.config.language));
const theme = computed(
  () => themeOptions.find((item) => item.value === props.config.topbarStyle) ?? themeOptions[0],
);
const tr = (key: Parameters<typeof t>[1]) => t(language.value, key);
</script>

<template>
  <aside class="preview-panel" :aria-label="tr('preview.title')">
    <h2>{{ tr("preview.title") }}</h2>
    <div class="preview-frame">
      <div class="preview-browser-bar" :style="{ '--preview-topbar': theme.swatch }">
        <span>
          <Link2 aria-hidden="true" />
          {{ tr("preview.receiver") }}
        </span>
      </div>
      <div class="preview-body">
        <div class="preview-sender">
          <img :src="avatarData || '/default-avatar.png'" alt="" />
          <div>
            <strong>{{ config.nickname || "ClipCast" }}</strong>
            <span>{{ config.signature || tr("brand.defaultSignature") }}</span>
          </div>
        </div>
        <div class="preview-file">
          <div class="preview-file-icon">
            <FileText aria-hidden="true" />
          </div>
          <div class="preview-file-copy">
            <strong>{{ tr("preview.file") }}</strong>
            <span>{{ tr("preview.fileMeta") }}</span>
          </div>
          <button class="preview-copy-button" type="button" tabindex="-1">
            <Copy aria-hidden="true" />
            {{ tr("action.copy") }}
          </button>
        </div>
      </div>
    </div>
    <p class="preview-note">{{ tr("preview.note") }}</p>
  </aside>
</template>
