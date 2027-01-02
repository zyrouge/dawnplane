<script setup lang="ts">
import { computed, inject, onMounted, onUnmounted, ref, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";
import { ApiError, errorMessage } from "@/api/http";
import type {
    Agent,
    AgentRuntime,
    Organization,
    Project,
    Task,
} from "@/api/models";
import ConfirmDialog from "@/components/ConfirmDialog.vue";
import RequestState from "@/components/RequestState.vue";
import ResourceDetails from "@/components/ResourceDetails.vue";
import ResourceForm from "@/components/ResourceForm.vue";
import ResourceList from "@/components/ResourceList.vue";
import ResourcePageHeader from "@/components/ResourcePageHeader.vue";
import type { FormChoices } from "@/resource-forms";
import {
    collectionPaths,
    isArchived,
    organizationPath,
    recordName,
    resources,
    type ResourceKind,
    type ResourceMode,
    type ResourceRecord,
} from "@/resources";
import { useSession } from "@/stores/session";
import { workspaceKey } from "@/stores/workspace";

const props = defineProps<{ kind: ResourceKind; mode: ResourceMode }>();
const { t } = useI18n();
const route = useRoute();
const router = useRouter();
const session = useSession();
const workspace = inject(workspaceKey, undefined);
let controller: AbortController | undefined;
const definition = resources[props.kind];
const title = computed(() => t(definition.titleKey));
const singular = computed(() => t(definition.singularKey));
const organizationId = String(route.params.organizationId ?? "");
const projectId = String(route.params.projectId ?? "");
const recordId =
    props.kind === "organizations"
        ? organizationId
        : props.kind === "projects"
          ? projectId
          : String(route.params.recordId ?? "");
const paths = collectionPaths(props.kind, organizationId, projectId);
const endpoint =
    props.mode === "create"
        ? paths.api
        : `${paths.api}/${encodeURIComponent(recordId)}`;
const listPath =
    props.kind === "tasks"
        ? `${organizationPath(organizationId)}/projects/${projectId}`
        : paths.page;
const detailPath =
    props.kind === "organizations"
        ? `${organizationPath(organizationId)}/settings`
        : `${paths.page}/${encodeURIComponent(recordId)}`;
const form = props.mode === "create" || props.mode === "edit";
const record = shallowRef<ResourceRecord>();
const project = shallowRef<Project>();
const choices = shallowRef<FormChoices>({
    agents: [],
    runtimes: [],
    tasks: [],
});
const loading = ref(props.mode !== "list");
const failure = ref<{ title: string; message: string }>();
const confirm = ref<InstanceType<typeof ConfirmDialog>>();
const mutationError = ref("");
const deleting = ref(false);
const role = computed(() => workspace?.role.value);
const admin = computed(() => role.value === 1 || role.value === 2);
const canCreate = computed(() => {
    if (props.kind === "organizations") {
        return true;
    }
    if (props.kind === "tasks") {
        return role.value !== undefined && !project.value?.is_archived;
    }
    if (props.kind === "projects") {
        return role.value !== undefined;
    }
    return admin.value;
});
const canEdit = computed(() => {
    if (props.kind === "projects" || props.kind === "tasks") {
        return role.value !== undefined;
    }
    if (props.kind === "members" && record.value && "role" in record.value) {
        return admin.value && (role.value === 2 || record.value.role !== 2);
    }
    return admin.value;
});
const deleteLabel = computed(() =>
    props.kind === "members"
        ? t("actions.removeMember")
        : definition.archive
          ? t("actions.archiveResource", { resource: singular.value })
          : t("actions.deleteResource", { resource: singular.value }),
);
const backTo = computed(() =>
    props.mode === "list" ? organizationPath(organizationId) : listPath,
);
const backLabel = computed(() =>
    props.mode === "list"
        ? t("common.backToWorkspace")
        : t("common.backToResource", {
              resource:
                  props.kind === "tasks"
                      ? t("resources.projects.singular")
                      : title.value.toLowerCase(),
          }),
);

async function load() {
    controller?.abort();
    controller = new AbortController();
    const { signal } = controller;
    loading.value = true;
    failure.value = undefined;
    try {
        if (props.kind === "agent-runtimes" && !admin.value) {
            throw new ApiError(403, t("errors.runtimeAdminOnly"));
        }
        const [loadedProject, loadedRecord] = await Promise.allSettled([
            props.kind === "tasks"
                ? session.api<Project>(listPath, { signal })
                : undefined,
            props.mode === "detail" || props.mode === "edit"
                ? session.api<ResourceRecord>(endpoint, { signal })
                : undefined,
        ]);
        if (signal.aborted) {
            return;
        }
        if (loadedProject.status === "rejected") {
            throw loadedProject.reason;
        }
        project.value = loadedProject.value;
        if (loadedRecord.status === "rejected") {
            throw loadedRecord.reason;
        }
        record.value = loadedRecord.value;
        if (
            (props.mode === "create" && !canCreate.value) ||
            (props.mode === "edit" && !canEdit.value)
        ) {
            throw new ApiError(
                403,
                project.value?.is_archived && props.mode === "create"
                    ? t("errors.archivedProjectTask")
                    : t("errors.noPermission"),
            );
        }
        if (form && props.kind === "tasks") {
            const [agents, tasks] = await Promise.all([
                session.api<Agent[]>(
                    `${organizationPath(organizationId)}/agents`,
                    { signal },
                ),
                session.api<Task[]>(paths.api, { signal }),
            ]);
            if (!signal.aborted) {
                choices.value = { ...choices.value, agents, tasks };
            }
        }
        if (form && props.kind === "agents") {
            const runtimes = await session.api<AgentRuntime[]>(
                `${organizationPath(organizationId)}/agent-runtimes`,
                { signal },
            );
            if (!signal.aborted) {
                choices.value = { ...choices.value, runtimes };
            }
        }
    } catch (error) {
        if (signal.aborted) {
            return;
        }
        const status = error instanceof ApiError ? error.status : undefined;
        failure.value = {
            title:
                status === 403
                    ? t("pageErrors.accessDenied")
                    : status === 404
                      ? t("pageErrors.resourceNotFound")
                      : t("pageErrors.loadFailed"),
            message: errorMessage(error),
        };
    } finally {
        if (!signal.aborted) {
            loading.value = false;
        }
    }
}

async function saved(updated: ResourceRecord) {
    if (props.kind === "organizations") {
        workspace?.updateOrganization(updated as Organization);
        await router.push(`${organizationPath(updated.id)}/settings`);
        return;
    }
    if (props.kind === "members" && updated.id === session.user?.id) {
        await workspace?.refresh();
    }
    await router.push(`${paths.page}/${updated.id}`);
}

function requestRemove() {
    mutationError.value = "";
    confirm.value?.showModal();
}

async function remove() {
    if (deleting.value) {
        return;
    }
    mutationError.value = "";
    deleting.value = true;
    try {
        await session.api<void>(endpoint, { method: "DELETE" });
        confirm.value?.close();
        if (definition.archive && record.value) {
            record.value = { ...record.value, is_archived: true };
            if (props.kind === "organizations") {
                workspace?.updateOrganization(record.value as Organization);
            }
        } else if (props.kind === "members" && recordId === session.user?.id) {
            await router.push({ name: "organizations" });
        } else {
            await router.push(listPath);
        }
    } catch (error) {
        mutationError.value = errorMessage(error);
    } finally {
        deleting.value = false;
    }
}

onMounted(() => {
    if (
        props.mode !== "list" ||
        (props.kind === "agent-runtimes" && !admin.value)
    ) {
        void load();
    }
});
onUnmounted(() => controller?.abort());
</script>

<template>
    <div class="space-y-6">
        <RequestState
            :loading="loading"
            :loading-message="
                t('common.loadingResource', { resource: singular })
            "
            :failure="failure"
            :back-to="backTo"
            :back-label="backLabel"
            @retry="load"
        />
        <ResourceList
            v-if="
                mode === 'list' &&
                kind !== 'organizations' &&
                !loading &&
                !failure
            "
            :kind="kind"
            :organization-id="organizationId"
            :project-id="projectId"
            :can-create="canCreate"
        />
        <template v-if="mode !== 'list' && !loading && !failure">
            <ResourcePageHeader
                :kind="kind"
                :mode="mode"
                :title="title"
                :singular="singular"
                :record="record"
                :project="project"
                :list-path="listPath"
                :detail-path="detailPath"
                :can-edit="canEdit"
                :delete-label="deleteLabel"
                @delete="requestRemove"
            />
            <ResourceForm
                v-if="form"
                :kind="kind"
                :record="record"
                :endpoint="endpoint"
                :cancel="mode === 'edit' ? detailPath : listPath"
                :role="role"
                :choices="choices"
                @saved="saved"
            />
            <template v-else-if="record">
                <ResourceDetails :record="record" />
                <ResourceList
                    v-if="kind === 'projects'"
                    kind="tasks"
                    :organization-id="organizationId"
                    :project-id="projectId"
                    :can-create="role !== undefined && !isArchived(record)"
                />
                <ConfirmDialog
                    ref="confirm"
                    :title="t('view.confirmTitle', { action: deleteLabel })"
                    :confirm-label="deleteLabel"
                    :pending="deleting"
                    :error="mutationError"
                    @confirm="remove"
                >
                    <i18n-t
                        :keypath="
                            definition.archive
                                ? 'view.confirmArchive'
                                : kind === 'members'
                                  ? 'view.confirmRemoveMember'
                                  : 'view.confirmDelete'
                        "
                        tag="p"
                        class="mt-3 text-sm text-muted"
                    >
                        <template #name>
                            <strong class="text-content">{{
                                recordName(record)
                            }}</strong>
                        </template>
                    </i18n-t>
                </ConfirmDialog>
            </template>
        </template>
    </div>
</template>
