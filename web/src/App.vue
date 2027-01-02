<script setup lang="ts">
import {
    computed,
    onUnmounted,
    provide,
    ref,
    shallowRef,
    useId,
    watch,
} from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";
import { ApiError, errorMessage } from "@/api/http";
import type { Member, Organization } from "@/api/models";
import NavBar from "@/components/NavBar.vue";
import OrganizationCreateDialog from "@/components/OrganizationCreateDialog.vue";
import Button from "@/components/basic/Button.vue";
import Select from "@/components/basic/Select.vue";
import Loading from "@/pages/Loading.vue";
import { organizationPath, type ResourceRecord } from "@/resources";
import { useSession } from "@/stores/session";
import { workspaceKey } from "@/stores/workspace";

const route = useRoute();
const router = useRouter();
const { t } = useI18n();
const session = useSession();
const navigationId = useId();
const navigationOpen = ref(false);
const createDialog = ref<InstanceType<typeof OrganizationCreateDialog>>();
const organizations = shallowRef<Organization[]>([]);
const organization = shallowRef<Organization>();
const role = ref<Member["role"]>();
const failure = ref<{ title: string; message: string }>();
const loading = ref(false);
let controller: AbortController | undefined;

const workspaceRoute = computed(() => Boolean(route.meta.workspace));
const organizationId = computed(() =>
    workspaceRoute.value ? String(route.params.organizationId ?? "") : "",
);
const showSidebar = computed(
    () =>
        workspaceRoute.value &&
        (!organizationId.value || (!loading.value && !failure.value)),
);
const organizationOptions = computed(() => [
    ...organizations.value.map((item) => ({
        value: item.id,
        label: item.name + (item.is_archived ? t("common.archivedSuffix") : ""),
    })),
    { value: "create", label: t("workspace.createOrganization") },
]);
const navigation = computed(() => {
    if (!organizationId.value) {
        return [];
    }
    const path = organizationPath(organizationId.value);
    return [
        { path: `${path}/projects`, label: t("workspace.nav.projects") },
        { path: `${path}/agents`, label: t("workspace.nav.agents") },
        ...(role.value !== undefined
            ? [
                  {
                      path: `${path}/agent-runtimes`,
                      label: t("workspace.nav.agentRuntimes"),
                  },
              ]
            : []),
        { path: `${path}/members`, label: t("workspace.nav.members") },
        { path: `${path}/settings`, label: t("workspace.nav.settings") },
    ];
});

function updateOrganization(updated: Organization) {
    organization.value = updated;
    organizations.value = organizations.value.map((item) =>
        item.id === updated.id ? updated : item,
    );
}

async function refresh() {
    if (!workspaceRoute.value) {
        return;
    }
    controller?.abort();
    const current = new AbortController();
    controller = current;
    const { signal } = current;
    const organizationIdValue = organizationId.value;
    failure.value = undefined;
    loading.value = true;
    try {
        const path = organizationIdValue
            ? organizationPath(organizationIdValue)
            : "";
        const [available, workspace] = await Promise.all([
            session.api<Organization[]>("/organizations", { signal }),
            path
                ? Promise.all([
                      session.api<Organization>(path, { signal }),
                      session.api<Member[]>(`${path}/members`, { signal }),
                  ])
                : undefined,
        ]);
        if (signal.aborted) {
            return;
        }
        organizations.value = available;
        if (workspace) {
            const [currentOrganization, members] = workspace;
            organization.value = currentOrganization;
            role.value = members.find(
                (member) => member.id === session.user?.id,
            )?.role;
        } else {
            organization.value = undefined;
            role.value = undefined;
            if (route.query.create !== "1") {
                const first = available[0];
                await router.replace(
                    first
                        ? `${organizationPath(first.id)}/projects`
                        : {
                              name: "organizations",
                              query: { create: "1" },
                          },
                );
            }
        }
    } catch (error) {
        if (signal.aborted) {
            return;
        }
        const status = error instanceof ApiError ? error.status : undefined;
        failure.value = {
            title: !organizationIdValue
                ? t("pageErrors.loadFailed")
                : status === 403
                  ? t("pageErrors.accessDenied")
                  : status === 404
                    ? t("workspace.organizationNotFound")
                    : t("workspace.workspaceLoadFailed"),
            message: errorMessage(error),
        };
    } finally {
        if (!signal.aborted) {
            loading.value = false;
        }
    }
}

function switchOrganization(next: string) {
    if (next === "create") {
        createDialog.value?.show();
    } else {
        router.push(organizationPath(next));
    }
}

function openCreatedOrganization(record: ResourceRecord) {
    router.push(organizationPath(record.id));
}

provide(workspaceKey, {
    organizationId,
    organizations,
    organization,
    role,
    loading,
    failure,
    refresh,
    updateOrganization,
});

watch(
    () => session.signedIn,
    (signedIn) => {
        if (signedIn) {
            session.restore().catch(() => undefined);
        } else if (route.meta.authenticated) {
            router.replace({
                name: "login",
                query: { next: route.fullPath },
            });
        }
    },
    { immediate: true },
);

watch(
    [workspaceRoute, organizationId, () => session.user?.id] as const,
    ([workspace, , userId]) => {
        controller?.abort();
        controller = undefined;
        if (!workspace || !userId) {
            organizations.value = [];
            organization.value = undefined;
            role.value = undefined;
            failure.value = undefined;
            loading.value = false;
            return;
        }
        organization.value = undefined;
        role.value = undefined;
        failure.value = undefined;
        loading.value = true;
        void refresh();
    },
    { immediate: true },
);

watch(
    [
        createDialog,
        () => route.name === "organizations" && route.query.create === "1",
    ],
    ([dialog, create]) => {
        if (!dialog || !create) {
            return;
        }
        dialog.show();
        const query = { ...route.query };
        delete query.create;
        router.replace({ query });
    },
);

onUnmounted(() => controller?.abort());
</script>

<template>
    <NavBar v-if="route.meta.authenticated" />
    <div :class="{ 'md:grid md:grid-cols-[15rem_minmax(0,1fr)]': showSidebar }">
        <aside v-if="showSidebar">
            <div class="pl-2 pb-2">
                <Select
                    :label="t('workspace.organization')"
                    :placeholder="t('workspace.selectOrganization')"
                    :model-value="organizationId"
                    :options="organizationOptions"
                    @update:model-value="switchOrganization"
                />
                <Button
                    v-if="organizationId"
                    class="md:hidden"
                    :aria-expanded="navigationOpen"
                    :aria-controls="navigationId"
                    @click="navigationOpen = !navigationOpen"
                >
                    {{
                        t(navigationOpen ? "workspace.close" : "workspace.menu")
                    }}
                </Button>
            </div>
            <nav
                v-if="organizationId"
                :id="navigationId"
                :aria-label="t('workspace.navLabel')"
                class="mt-5 md:block"
                :class="{ hidden: !navigationOpen }"
            >
                <p
                    v-if="role !== undefined"
                    class="mb-2 px-3 text-xs text-muted"
                >
                    {{ t(`roles.${role}`) }}
                </p>
                <ul class="grid gap-1">
                    <li v-for="item in navigation" :key="item.path">
                        <RouterLink
                            :to="item.path"
                            class="block rounded-lg px-3 py-2 text-sm transition-colors duration-200"
                            :class="
                                route.path === item.path ||
                                route.path.startsWith(`${item.path}/`)
                                    ? 'bg-accent-surface text-accent forced-colors:outline'
                                    : 'text-muted hover:bg-surface-1 hover:text-content'
                            "
                            :aria-current="
                                route.path === item.path || undefined
                            "
                            @click="navigationOpen = false"
                        >
                            {{ item.label }}
                        </RouterLink>
                    </li>
                </ul>
            </nav>
            <OrganizationCreateDialog
                ref="createDialog"
                @saved="openCreatedOrganization"
            />
        </aside>
        <RouterView
            v-if="!route.meta.authenticated || session.user"
            v-slot="{ Component }"
        >
            <component
                :is="Component"
                :key="`${route.matched[0]?.path}:${route.params.organizationId ?? ''}`"
            />
        </RouterView>
        <Loading v-else />
    </div>
</template>
