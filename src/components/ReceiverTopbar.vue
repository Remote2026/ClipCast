<script setup lang="ts">
import { computed } from "vue";
import { Link2 } from "lucide-vue-next";
import type { LanguageCode } from "../lib/i18n";
import { t } from "../lib/i18n";
import type { SharePublic } from "../types";

const props = defineProps<{
  share: SharePublic;
  language: LanguageCode;
}>();

const tr = (key: Parameters<typeof t>[1]) => t(props.language, key);
const avatarSrc = computed(
  () => props.share.senderAvatar || `/api/share/${encodeURIComponent(props.share.id)}/avatar`,
);

function onAvatarError(event: Event) {
  (event.target as HTMLImageElement).src = "/default-avatar.png";
}

</script>

<template>
  <header class="receiver-topbar" :class="`theme-${share.topbarStyle}`">
    <div class="receiver-topbar-inner">
      <span class="receiver-brand">
        <Link2 aria-hidden="true" />
        ClipCast
      </span>
      <div class="receiver-topbar-right">
        <div class="receiver-sender">
          <div class="receiver-sender-copy">
            <strong>{{ share.senderName || "ClipCast" }}</strong>
            <span>{{ share.senderSignature || tr("brand.defaultSignature") }}</span>
          </div>
          <img
            class="receiver-avatar"
            :src="avatarSrc"
            :alt="`${share.senderName || 'ClipCast'} avatar`"
            @error="onAvatarError"
          />
        </div>
      </div>
    </div>
  </header>
</template>
