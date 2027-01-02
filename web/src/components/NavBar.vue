<script setup lang="ts">
import { Icon } from "@iconify/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute } from "vue-router";
import { errorMessage } from "@/api/http";
import { useSession } from "@/stores/session";
import { metadata } from "@/utils/metadata";
import Button from "@/components/basic/Button.vue";
import Dropdown from "@/components/basic/Dropdown.vue";
import Notice from "@/components/basic/Notice.vue";
import ThemePicker from "@/components/ThemePicker.vue";

const { t } = useI18n();
const route = useRoute();
const session = useSession();
const open = ref(false);
const signingOut = ref(false);
const logoutError = ref("");
const initials = computed(() => {
    const source = session.user?.name?.trim() || session.user?.email || "";
    const letters = source
        .split(/\s+/)
        .slice(0, 2)
        .map((part) => part[0]?.toUpperCase())
        .join("");
    return letters || "?";
});

async function logout() {
    signingOut.value = true;
    logoutError.value = "";
    try {
        await session.logout();
        open.value = false;
    } catch (error) {
        logoutError.value = errorMessage(error);
    } finally {
        signingOut.value = false;
    }
}

watch(
    [() => route.fullPath, () => session.signedIn],
    () => (open.value = false),
);
watch(open, () => (logoutError.value = ""));
</script>

<template>
    <header
        class="h-16 px-2 flex items-center justify-between flex-wrap gap-4 rounded-xl"
    >
        <RouterLink
            :to="{ name: session.signedIn ? 'organizations' : 'login' }"
            class="px-2"
        >
            <span class="font-display text-xl font-bold italic">{{
                metadata.name
            }}</span>
        </RouterLink>
        <Dropdown v-if="session.signedIn" v-model="open">
            <template #trigger="{ open }">
                <span
                    class="grid size-7 place-items-center rounded-full bg-accent-surface text-xs font-semibold text-accent"
                    aria-hidden="true"
                >
                    {{ initials }}
                </span>
                <span class="max-w-40 truncate">
                    {{ session.user?.name || t("common.account") }}
                </span>
                <Icon
                    :icon="open ? 'mdi:chevron-up' : 'mdi:chevron-down'"
                    class="size-4 text-muted"
                    aria-hidden="true"
                />
            </template>
            <div class="grid min-w-64 gap-3 p-3">
                <div v-if="session.user" class="min-w-0">
                    <p class="truncate text-sm font-semibold">
                        {{ session.user.name }}
                    </p>
                    <p class="truncate text-sm text-muted">
                        {{ session.user.email }}
                    </p>
                </div>
                <ThemePicker raised />
                <Notice v-if="logoutError" error role="alert">
                    {{ logoutError }}
                </Notice>
                <Button
                    class="bg-surface-1 hover:bg-surface-2"
                    :disabled="signingOut"
                    @click="logout"
                >
                    {{
                        signingOut
                            ? t("actions.signingOut")
                            : t("actions.signOut")
                    }}
                </Button>
            </div>
        </Dropdown>
        <ThemePicker v-else />
    </header>
</template>
