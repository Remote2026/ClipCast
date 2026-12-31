<script setup lang="ts">
import { onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "./lib/api";
import SettingsApp from "./components/SettingsApp.vue";
import PopupApp from "./components/PopupApp.vue";
import ReceiverApp from "./components/ReceiverApp.vue";

type AppMode = "loading" | "settings" | "popup" | "receiver";

function parseShareId(pathname: string): string | null {
  const match = pathname.match(/^\/share\/([^/]+)\/?$/);
  if (!match) return null;
  try {
    return decodeURIComponent(match[1]);
  } catch {
    return null;
  }
}

const shareId = parseShareId(window.location.pathname);
const mode = ref<AppMode>(
  shareId ? "receiver" : !isTauriRuntime() ? "settings" : "loading",
);

onMounted(() => {
  if (!isTauriRuntime() || shareId) return;
  const label = getCurrentWindow().label;
  mode.value = label === "popup" ? "popup" : "settings";
});
</script>

<template>
  <ReceiverApp v-if="mode === 'receiver' && shareId" :share-id="shareId" />
  <PopupApp v-else-if="mode === 'popup'" />
  <SettingsApp v-else-if="mode === 'settings'" />
  <main v-else class="receiver-state">
    <p>Starting ClipCast…</p>
  </main>
</template>
