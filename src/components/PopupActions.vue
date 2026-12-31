<script setup lang="ts">
import { Copy, Eye } from "lucide-vue-next";

defineProps<{
  busy: "copy" | "preview" | null;
  previewLabel: string;
  copyLabel: string;
}>();

const emit = defineEmits<{
  action: [action: "copy" | "preview"];
}>();
</script>

<template>
  <div class="popup-actions">
    <button
      type="button"
      class="button button--secondary"
      :disabled="Boolean(busy)"
      @click="emit('action', 'preview')"
    >
      <span
        v-if="busy === 'preview'"
        class="spinner"
        style="border-color: #cbd7d2; border-top-color: var(--ink)"
      />
      <Eye v-else :size="15" aria-hidden="true" />
      {{ previewLabel }}
    </button>
    <button
      type="button"
      class="button button--primary"
      :disabled="Boolean(busy)"
      @click="emit('action', 'copy')"
    >
      <span v-if="busy === 'copy'" class="spinner" />
      <Copy v-else :size="15" aria-hidden="true" />
      {{ copyLabel }}
    </button>
  </div>
</template>
