<script setup lang="ts">
import { RouterLink, type RouteLocationRaw } from "vue-router";

withDefaults(
    defineProps<{
        to?: RouteLocationRaw;
        type?: "button" | "submit" | "reset";
        variant?: "primary" | "danger";
    }>(),
    { type: "button" },
);
</script>

<template>
    <component
        :is="to === undefined ? 'button' : RouterLink"
        :type="to === undefined ? type : undefined"
        :to="to"
        class="button"
        :class="{
            'button-primary': variant === 'primary',
            'button-danger': variant === 'danger',
        }"
    >
        <slot />
    </component>
</template>

<style scoped>
@reference "../../style.css";

@layer components {
    .button {
        @apply inline-flex min-h-10 items-center justify-center gap-2 rounded-lg bg-button px-4 py-2 text-sm transition-colors duration-200 hover:bg-button-hover forced-colors:border;
    }

    .button-primary {
        @apply bg-primary-700 text-white hover:bg-primary-800;
    }

    .button-danger {
        @apply bg-danger-surface text-danger hover:bg-danger/15;
    }
}
</style>
