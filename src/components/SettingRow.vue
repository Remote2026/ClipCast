<script setup lang="ts">
import type { Component } from "vue";

defineProps<{
  icon: Component;
  title: string;
  hint: string;
}>();
</script>

<template>
  <div class="settings-row">
    <div class="row-label">
      <component :is="icon" class="row-icon" :stroke-width="1.8" aria-hidden="true" />
      <div>
        <strong>{{ title }}</strong>
        <span>{{ hint }}</span>
      </div>
    </div>
    <div class="row-control">
      <slot />
    </div>
  </div>
</template>
