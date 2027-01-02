<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import Button from "@/components/basic/Button.vue";
import ElevatedPanel from "@/components/basic/ElevatedPanel.vue";
import Notice from "@/components/basic/Notice.vue";

defineProps<{
    title: string;
    confirmLabel: string;
    pending?: boolean;
    error?: string;
}>();

const emit = defineEmits<{ confirm: [] }>();
const { t } = useI18n();
const dialog = ref<{ $el: HTMLDialogElement }>();

function showModal() {
    dialog.value?.$el.showModal();
}

function close() {
    dialog.value?.$el.close();
}

defineExpose({ showModal, close });
</script>

<template>
    <ElevatedPanel
        ref="dialog"
        as="dialog"
        class="max-w-md p-6"
        aria-labelledby="confirm-title"
        @cancel="pending && $event.preventDefault()"
    >
        <h2 id="confirm-title" class="font-display text-2xl font-semibold">
            {{ title }}
        </h2>
        <slot />
        <Notice v-if="error" error class="mt-4" role="alert">
            {{ error }}
        </Notice>
        <div class="mt-5 flex flex-wrap justify-end gap-2">
            <Button autofocus :disabled="pending" @click="close">
                {{ t("actions.cancel") }}
            </Button>
            <Button
                variant="danger"
                :disabled="pending"
                @click="emit('confirm')"
            >
                {{ pending ? t("actions.working") : confirmLabel }}
            </Button>
        </div>
    </ElevatedPanel>
</template>
