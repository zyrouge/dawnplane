<script setup lang="ts">
import { nextTick, ref, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { ResourceRecord } from "@/resources";
import ResourceForm from "@/components/ResourceForm.vue";
import ElevatedPanel from "@/components/basic/ElevatedPanel.vue";

const emit = defineEmits<{ saved: [record: ResourceRecord] }>();
const { t } = useI18n();
const titleId = useId();
const dialog = ref<{ $el: HTMLDialogElement }>();
const form = ref<InstanceType<typeof ResourceForm>>();
const open = ref(false);
const choices = { agents: [], runtimes: [], tasks: [] };

async function show() {
    if (open.value) {
        return;
    }
    open.value = true;
    await nextTick();
    dialog.value?.$el.showModal();
}

function close() {
    dialog.value?.$el.close();
}

function saved(record: ResourceRecord) {
    close();
    emit("saved", record);
}

defineExpose({ show });
</script>

<template>
    <ElevatedPanel
        ref="dialog"
        as="dialog"
        class="max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] max-w-lg overflow-auto"
        :aria-labelledby="titleId"
        @cancel="form?.pending && $event.preventDefault()"
        @close="open = false"
    >
        <h2
            :id="titleId"
            class="px-5 pt-5 font-display text-2xl font-semibold sm:px-7 sm:pt-7"
        >
            {{ t("workspace.createOrganization") }}
        </h2>
        <ResourceForm
            v-if="open"
            ref="form"
            kind="organizations"
            endpoint="/organizations"
            :choices="choices"
            @cancel="close"
            @saved="saved"
        />
    </ElevatedPanel>
</template>
