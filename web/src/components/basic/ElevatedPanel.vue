<script setup lang="ts">
withDefaults(defineProps<{ as?: keyof HTMLElementTagNameMap }>(), {
    as: "div",
});
</script>

<template>
    <component :is="as" class="panel">
        <slot />
    </component>
</template>

<style scoped>
@reference "../../style.css";

@layer components {
    .panel {
        @apply rounded-xl bg-background-elevated;
    }

    dialog.panel {
        @apply m-auto text-content backdrop:bg-black/55;
    }
}
</style>
