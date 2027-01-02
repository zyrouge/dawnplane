<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";
import { errorMessage } from "@/api/http";
import Button from "@/components/basic/Button.vue";
import InputText from "@/components/basic/InputText.vue";
import Notice from "@/components/basic/Notice.vue";
import { useSession } from "@/stores/session";

const props = defineProps<{ mode: "login" | "signup" }>();
const { t } = useI18n();
const session = useSession();
const route = useRoute();
const router = useRouter();
const name = ref("");
const email = ref("");
const password = ref("");
const failure = ref("");
const pending = ref(false);

async function submit() {
    if (pending.value) {
        return;
    }
    pending.value = true;
    failure.value = "";
    try {
        await session.authenticate(props.mode, {
            email: email.value.trim(),
            password: password.value,
            ...(props.mode === "signup" ? { name: name.value.trim() } : {}),
        });
        const next = route.query.next;
        await router.replace(
            typeof next === "string" &&
                next.startsWith("/") &&
                !next.startsWith("//") &&
                router.resolve(next).meta.authenticated
                ? next
                : { name: "organizations" },
        );
    } catch (error) {
        failure.value = errorMessage(error);
    } finally {
        pending.value = false;
    }
}
</script>

<template>
    <form class="grid gap-5" @submit.prevent="submit">
        <label v-if="mode === 'signup'" class="grid gap-2 text-sm font-medium">
            {{ t("fields.name") }}
            <InputText v-model="name" autocomplete="name" required />
        </label>
        <label class="grid gap-2 text-sm font-medium">
            {{ t("fields.email") }}
            <InputText
                v-model="email"
                type="email"
                autocomplete="email"
                required
            />
        </label>
        <label class="grid gap-2 text-sm font-medium">
            {{ t("fields.password") }}
            <InputText
                v-model="password"
                type="password"
                :autocomplete="
                    mode === 'signup' ? 'new-password' : 'current-password'
                "
                :minlength="mode === 'signup' ? 8 : undefined"
                :maxlength="mode === 'signup' ? 128 : undefined"
                required
            />
        </label>
        <Notice v-if="failure" error role="alert">
            {{ failure }}
        </Notice>
        <Button variant="primary" type="submit" :disabled="pending">
            {{
                pending
                    ? t("auth.waiting")
                    : mode === "login"
                      ? t("auth.loginAction")
                      : t("auth.createAccountAction")
            }}
        </Button>
    </form>
</template>
