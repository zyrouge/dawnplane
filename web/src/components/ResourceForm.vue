<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute } from "vue-router";
import { errorMessage } from "@/api/http";
import type { Role } from "@/api/models";
import type { Translate } from "@/i18n";
import {
    formFields,
    formPayload,
    initialValues,
    uuidPattern,
    type FieldChoice,
    type FormChoices,
} from "@/resource-forms";
import {
    organizationPath,
    resources,
    type ResourceKind,
    type ResourceRecord,
} from "@/resources";
import { useSession } from "@/stores/session";
import Button from "@/components/basic/Button.vue";
import ElevatedPanel from "@/components/basic/ElevatedPanel.vue";
import InputText from "@/components/basic/InputText.vue";
import Notice from "@/components/basic/Notice.vue";
import TextLink from "@/components/basic/TextLink.vue";

const props = defineProps<{
    kind: ResourceKind;
    record?: ResourceRecord;
    endpoint: string;
    cancel?: string;
    role?: Role;
    choices: FormChoices;
}>();
const emit = defineEmits<{ saved: [record: ResourceRecord]; cancel: [] }>();
const { t } = useI18n();
const translate: Translate = (key, params) =>
    params ? t(key, params) : t(key);
const session = useSession();
const route = useRoute();
const fields = formFields(props.kind, props.record, props.role, props.choices);
const baseline = initialValues(props.kind, fields, props.record);
const values = reactive({ ...baseline });
const advancedOpen = ref(false);
const failure = ref("");
const pending = ref(false);
defineExpose({ pending });
const hasAdvanced = fields.some((field) => field.advanced);
const noRuntimes = computed(
    () => props.kind === "agents" && props.choices.runtimes.length === 0,
);
const runtimeCreatePath = `${organizationPath(String(route.params.organizationId ?? ""))}/agent-runtimes/new`;
const submitLabel = computed(() =>
    props.record
        ? t("actions.saveChanges")
        : props.kind === "members"
          ? t("actions.addMemberRecord")
          : t("actions.createResource", {
                resource: t(resources[props.kind].singularKey),
            }),
);

function choiceLabel(choice: FieldChoice) {
    return choice.labelKey
        ? t(choice.labelKey)
        : (choice.label ?? String(choice.value));
}

async function submit() {
    if (pending.value) {
        return;
    }
    failure.value = "";
    let body;
    try {
        body = formPayload(
            props.kind,
            fields,
            values,
            translate,
            props.record ? baseline : undefined,
        );
    } catch (error) {
        failure.value =
            error instanceof Error ? error.message : t("forms.invalid");
        advancedOpen.value = hasAdvanced;
        return;
    }
    if (props.record && Object.keys(body).length === 0) {
        emit("saved", props.record);
        return;
    }
    pending.value = true;
    try {
        const record = await session.api<ResourceRecord>(props.endpoint, {
            method: props.record ? "PATCH" : "POST",
            body,
        });
        emit("saved", record);
    } catch (error) {
        failure.value = errorMessage(error);
    } finally {
        pending.value = false;
    }
}
</script>

<template>
    <ElevatedPanel
        as="form"
        class="max-w-2xl space-y-5 p-5 sm:p-7"
        @submit.prevent="submit"
    >
        <Notice v-if="kind === 'members' && !record">
            {{ t("forms.memberRecordNotice") }}
        </Notice>
        <Notice v-if="noRuntimes" role="status">
            <i18n-t keypath="forms.createRuntimeFirst">
                <template #link>
                    <TextLink :to="runtimeCreatePath">
                        {{ t("resources.agentRuntimes.singular") }}
                    </TextLink>
                </template>
            </i18n-t>
        </Notice>
        <fieldset :disabled="pending" class="grid gap-5">
            <template v-for="(field, index) in fields" :key="field.key">
                <TextLink
                    v-if="field.advanced && !fields[index - 1]?.advanced"
                    class="justify-self-start text-sm"
                    :aria-expanded="advancedOpen"
                    @click="advancedOpen = !advancedOpen"
                >
                    {{
                        advancedOpen
                            ? t("actions.hideAdvancedFields")
                            : t("actions.showAdvancedFields")
                    }}
                </TextLink>
                <label
                    v-show="!field.advanced || advancedOpen"
                    class="text-sm font-medium"
                    :class="
                        field.type === 'checkbox'
                            ? 'flex items-center gap-2'
                            : 'grid gap-2'
                    "
                >
                    <span
                        v-if="field.type !== 'checkbox'"
                        :id="`label-${field.key}`"
                        >{{ t(field.labelKey) }}</span
                    >
                    <input
                        v-if="field.type === 'checkbox'"
                        v-model="values[field.key]"
                        class="size-4 accent-primary-700"
                        type="checkbox"
                    />
                    <select
                        v-else-if="field.type === 'select'"
                        v-model="values[field.key]"
                        class="form-field"
                        :aria-labelledby="`label-${field.key}`"
                        :required="field.required"
                    >
                        <option
                            v-for="choice in field.choices"
                            :key="choice.value"
                            :value="choice.value"
                        >
                            {{ choiceLabel(choice) }}
                        </option>
                    </select>
                    <textarea
                        v-else-if="
                            field.type === 'textarea' || field.type === 'json'
                        "
                        :value="String(values[field.key] ?? '')"
                        class="form-field"
                        :class="{ 'font-mono': field.mono }"
                        :rows="field.type === 'json' ? 5 : 4"
                        :aria-describedby="
                            field.hintKey ? `hint-${field.key}` : undefined
                        "
                        @input="
                            values[field.key] = (
                                $event.target as HTMLTextAreaElement
                            ).value
                        "
                    />
                    <InputText
                        v-else
                        :model-value="String(values[field.key] ?? '')"
                        :class="{ 'font-mono': field.mono }"
                        :type="
                            field.type === 'email' || field.type === 'url'
                                ? field.type
                                : 'text'
                        "
                        :pattern="
                            field.type === 'uuid' && advancedOpen
                                ? uuidPattern
                                : undefined
                        "
                        :list="
                            field.type === 'uuid' && field.choices
                                ? `choices-${field.key}`
                                : undefined
                        "
                        :required="field.required"
                        :aria-describedby="
                            field.hintKey ? `hint-${field.key}` : undefined
                        "
                        @update:model-value="values[field.key] = $event"
                    />
                    <span v-if="field.type === 'checkbox'">{{
                        t(field.labelKey)
                    }}</span>
                    <datalist
                        v-if="field.type === 'uuid' && field.choices"
                        :id="`choices-${field.key}`"
                    >
                        <option
                            v-for="choice in field.choices"
                            :key="choice.value"
                            :value="choice.value"
                        >
                            {{ choiceLabel(choice) }}
                        </option>
                    </datalist>
                    <span
                        v-if="field.hintKey"
                        :id="`hint-${field.key}`"
                        class="font-normal text-muted"
                        >{{ t(field.hintKey) }}</span
                    >
                </label>
            </template>
        </fieldset>
        <Notice v-if="failure" error role="alert">
            {{ failure }}
        </Notice>
        <div class="flex flex-wrap gap-2 pt-2">
            <Button
                variant="primary"
                type="submit"
                :disabled="pending || noRuntimes"
            >
                {{ pending ? t("actions.saving") : submitLabel }}
            </Button>
            <Button v-if="cancel" :to="cancel">
                {{ t("actions.cancel") }}
            </Button>
            <Button v-else :disabled="pending" @click="emit('cancel')">
                {{ t("actions.cancel") }}
            </Button>
        </div>
    </ElevatedPanel>
</template>
