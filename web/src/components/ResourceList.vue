<script setup lang="ts">
import { Icon } from "@iconify/vue";
import { computed, onMounted, onUnmounted, ref, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { errorMessage } from "@/api/http";
import { taskStatuses } from "@/api/models";
import type { Translate } from "@/i18n";
import {
    collectionPaths,
    isArchived,
    recordName,
    recordStatus,
    recordSummary,
    resources,
    type ResourceKind,
    type ResourceRecord,
} from "@/resources";
import { useSession } from "@/stores/session";
import Button from "@/components/basic/Button.vue";
import ElevatedPanel from "@/components/basic/ElevatedPanel.vue";
import Notice from "@/components/basic/Notice.vue";
import PageTitle from "@/components/basic/PageTitle.vue";
import TabSwitcher from "@/components/basic/TabSwitcher.vue";

const props = defineProps<{
    kind: Exclude<ResourceKind, "organizations">;
    organizationId?: string;
    projectId?: string;
    canCreate: boolean;
}>();
const { t } = useI18n();
const translate: Translate = (key, params) =>
    params ? t(key, params) : t(key);
const session = useSession();
const definition = resources[props.kind];
const paths = collectionPaths(
    props.kind,
    props.organizationId,
    props.projectId,
);
const controller = new AbortController();
const records = shallowRef<ResourceRecord[]>([]);
const failure = ref("");
const loading = ref(true);
const archived = ref(false);
const status = ref("");
const title = computed(() => t(definition.titleKey));
const singular = computed(() => t(definition.singularKey));
const description = computed(() => t(definition.descriptionKey));
const visible = computed(() =>
    records.value.filter(
        (record) =>
            isArchived(record) === archived.value &&
            (status.value === "" ||
                ("status" in record && String(record.status) === status.value)),
    ),
);
const rows = computed(() =>
    visible.value.map((record) => ({
        id: record.id,
        name: recordName(record),
        summary: recordSummary(record, translate),
        status: recordStatus(record, translate),
    })),
);
const archivedCount = computed(() => records.value.filter(isArchived).length);
const archiveTabs = computed(() => [
    { value: false, label: t("common.active") },
    {
        value: true,
        label: t("common.archivedCount", { count: archivedCount.value }),
    },
]);
const createLabel = computed(() =>
    props.kind === "members"
        ? t("actions.addMemberRecord")
        : t("actions.createResource", { resource: singular.value }),
);
const emptyIcons: Record<typeof props.kind, string> = {
    projects: "mdi:folder-outline",
    tasks: "mdi:format-list-checks",
    agents: "mdi:robot-outline",
    "agent-runtimes": "mdi:server-outline",
    members: "mdi:account-group-outline",
};
const emptyIcon = computed(() => emptyIcons[props.kind]);
const showEmptyCreate = computed(
    () =>
        props.canCreate &&
        !archived.value &&
        status.value === "" &&
        !loading.value &&
        !failure.value &&
        visible.value.length === 0,
);
const loadingMessage = computed(() =>
    t("common.loadingResource", { resource: title.value.toLowerCase() }),
);
const emptyMessage = computed(() => {
    const resource = title.value.toLowerCase();
    const key = archived.value
        ? status.value !== ""
            ? "list.emptyArchivedFiltered"
            : "list.emptyArchived"
        : status.value !== ""
          ? "list.emptyFiltered"
          : "list.empty";
    return t(key, { resource });
});

async function load() {
    loading.value = true;
    failure.value = "";
    try {
        records.value = await session.api<ResourceRecord[]>(paths.api, {
            signal: controller.signal,
        });
    } catch (error) {
        if (!controller.signal.aborted) {
            failure.value = errorMessage(error);
        }
    } finally {
        loading.value = false;
    }
}

onMounted(load);
onUnmounted(() => controller.abort());
</script>

<template>
    <section class="space-y-5" :aria-label="title">
        <div class="flex flex-wrap items-end justify-between gap-4">
            <div class="min-w-0 space-y-2">
                <PageTitle v-if="kind !== 'tasks'">{{ title }}</PageTitle>
                <h2 v-else class="font-display text-2xl font-semibold">
                    {{ title }}
                </h2>
                <p class="text-sm text-muted">{{ description }}</p>
            </div>
            <Button
                v-if="canCreate"
                variant="primary"
                :to="`${paths.page}/new`"
            >
                {{ createLabel }}
            </Button>
        </div>
        <Notice v-if="loading" role="status">
            {{ loadingMessage }}
        </Notice>
        <Notice v-else-if="failure" as="div" error role="alert">
            <p>{{ failure }}</p>
            <Button class="mt-3" @click="load">
                {{ t("actions.tryAgain") }}
            </Button>
        </Notice>
        <template v-else>
            <div
                v-if="definition.archive"
                class="flex flex-wrap items-center justify-between gap-3"
            >
                <TabSwitcher
                    v-model="archived"
                    mode="selection"
                    :label="t('list.archiveFilter')"
                    :tabs="archiveTabs"
                />
                <label
                    v-if="kind === 'tasks'"
                    class="flex items-center gap-2 text-sm text-muted"
                >
                    <span id="task-status-label">{{ t("fields.status") }}</span>
                    <select
                        v-model="status"
                        class="form-field w-auto py-1.5"
                        aria-labelledby="task-status-label"
                    >
                        <option value="">
                            {{ t("common.allStatuses") }}
                        </option>
                        <option
                            v-for="value in taskStatuses"
                            :key="value"
                            :value="String(value)"
                        >
                            {{ t(`taskStatus.${value}`) }}
                        </option>
                    </select>
                </label>
            </div>
            <div
                v-if="!visible.length"
                class="flex flex-col items-center gap-3 px-4 py-10 text-center"
            >
                <Icon
                    :icon="emptyIcon"
                    class="size-10 text-muted-icon"
                    aria-hidden="true"
                />
                <div class="space-y-1">
                    <p class="font-semibold">{{ emptyMessage }}</p>
                    <p v-if="showEmptyCreate" class="text-sm text-muted">
                        {{
                            t("list.getStarted", {
                                action: createLabel,
                            })
                        }}
                    </p>
                </div>
            </div>
            <ElevatedPanel v-else as="ul" class="grid gap-1 p-1">
                <li v-for="row in rows" :key="row.id">
                    <RouterLink
                        :to="`${paths.page}/${row.id}`"
                        class="group flex items-center justify-between gap-3 rounded-lg px-4 py-3.5 hover:bg-surface-1 sm:px-5"
                    >
                        <div class="min-w-0">
                            <p class="font-semibold break-words">
                                {{ row.name }}
                            </p>
                            <p
                                v-if="row.summary"
                                class="mt-1 truncate text-sm text-muted group-hover:text-content"
                            >
                                {{ row.summary }}
                            </p>
                        </div>
                        <span
                            v-if="row.status"
                            class="shrink-0 rounded-full bg-surface-1 px-2.5 py-1 text-xs font-medium text-content"
                        >
                            {{ row.status }}
                        </span>
                        <span v-else class="text-muted" aria-hidden="true"
                            >→</span
                        >
                    </RouterLink>
                </li>
            </ElevatedPanel>
        </template>
    </section>
</template>
