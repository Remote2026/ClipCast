<script setup lang="ts">
import { computed } from "vue";
import { Copy } from "lucide-vue-next";
import { looksLikeCode } from "../lib/format";
import { copyText as copyToClipboard } from "../lib/clipboard";
import { t, type LanguageCode, type TranslationKey } from "../lib/i18n";
import type { SharePublic } from "../types";

const props = defineProps<{
  share: SharePublic;
  language: LanguageCode;
}>();

const emit = defineEmits<{
  toast: [message: string];
}>();

const tr = (key: TranslationKey, params?: Record<string, string | number>) =>
  t(props.language, key, params);
const text = computed(() => props.share.text || "");
const isCode = computed(() => looksLikeCode(text.value));
const textLines = computed(() => text.value.split("\n"));

async function copyText() {
  try {
    await copyToClipboard(text.value);
    emit("toast", tr("receiver.copied"));
  } catch {
    emit("toast", tr("receiver.copyFailed"));
  }
}
</script>

<template>
  <section class="text-share">
    <div class="text-share-toolbar">
      <span>{{ tr("receiver.textHint") }}</span>
      <button type="button" class="button button--primary" @click="copyText">
        <Copy :size="17" aria-hidden="true" />
        {{ tr("action.copy") }}
      </button>
    </div>
    <pre v-if="isCode" class="code-panel" :aria-label="tr('receiver.codeLabel')">
      <span v-for="(line, index) in textLines" :key="`${index}-${line.slice(0, 12)}`" class="code-line">
        <span class="code-line-number">{{ index + 1 }}</span>
        <span class="code-line-content">{{ line || " " }}</span>
      </span>
    </pre>
    <pre v-else class="plain-text-panel" :aria-label="tr('receiver.textLabel')">{{ share.text }}</pre>
  </section>
</template>
