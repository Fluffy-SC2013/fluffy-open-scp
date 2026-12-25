<script setup lang="ts">
import { OFFICE_FIELDS, officeBudget, validOffice, type OfficeTier } from "./officeBehavior";
import type { BuildingInfoParams } from "./logicGraph";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { Switch } from "@/components/ui/switch";
import FIcon from "@/components/extensions/FIcon.vue";
import LogicNodeCard from "./LogicNodeCard.vue";
import { validCommercial } from "./commercialBehavior";
import { groundResidence, residenceCapacityError } from "./residenceBehavior";
import {
  cloneLogicParams,
  TOURISM_TEMPLATE_DEFAULTS,
  type LeafParams,
  type LogicNode,
  type TourismParams,
  validHotelRooms,
  validHotelWealth,
  validControlNet,
  FUSION_FIELDS,
  FUSION_DEFAULTS,
  validFusionPower,
  validCasino,
} from "./logicGraph";

const props = defineProps<{
  node: LogicNode;
  params: LeafParams;
  buildingInfo?: BuildingInfoParams | null;
  labelKey: string;
  trigger: HTMLElement | null;
}>();
const emit = defineEmits<{
  apply: [patch: Record<string, unknown>];
  close: [];
}>();
const { t } = useI18n();
const keys = "studio.assetWorkbench.behaviorSheet";
const draft = ref<LeafParams>(cloneLogicParams(props.params));
const tourism = computed(() =>
  draft.value.type === "tourism" ? draft.value : null,
);
const office = computed(() => draft.value.type === "office" ? draft.value : null);
const budget = computed(() => officeBudget(props.buildingInfo));
function setOffice(field: OfficeTier, event: Event) {
  const input = event.target as HTMLInputElement;
  const allocation = { ...office.value?.allocation };
  if (!input.value && !input.validity.badInput) delete allocation[field];
  else allocation[field] = input.valueAsNumber;
  patchDraft({ allocation });
}
const fusion = computed(() => draft.value.type === "fusion-power" ? draft.value : null);
const description = computed(() => {
  if (tourism.value) return "tourismTemplate";
  if (fusion.value) return "fusionTemplate";
  if (draft.value.type === "commercial") return "commercialTemplate";
  if (draft.value.type === "hotel") return "hotelTemplate";
  if (draft.value.type === "controlnet") return "controlnetTemplate";
  if (draft.value.type === "casino") return "casinoTemplate";
  if (draft.value.type === "office") return "officeTemplate";
  if (draft.value.type === "park") return "parkTemplate";
  if (draft.value.type === "residence") {
    if (groundResidence(draft.value)) return "residenceGroundTemplate";
    return draft.value.residenceProfile === "megatower-residence-v1"
      ? "residenceFillTemplate"
      : "residenceTemplate";
  }
  if (draft.value.type === "landvalue" && draft.value.landValueProfile) return "landTemplate";
  return "description";
});
const invalidTemplateValue = computed(() => {
  const current = draft.value;
  if (current.type === "office" && !validOffice(current, props.buildingInfo)) return "officeInvalid";
  if (current.type === "park") return [current.residentCapacity, current.childrenCapacity, current.visitBudget].some(
    value => value != null && (!Number.isInteger(value) || value < 1 || value > 100_000),
  ) ? "parkInvalid" : null;
  if (current.type === "commercial") return validCommercial(current) ? null : "commercialInvalid";
  if (current.type === "hotel") {
    if (!validHotelWealth(current.wealth)) return "hotelWealthInvalid";
    return validHotelRooms(current.rooms) ? null : "hotelRooms";
  }
  if (current.type === "fusion-power") return validFusionPower(current) ? null : "fusionInvalid";
  if (current.type === "controlnet") return validControlNet(current) ? null : "controlnetInvalid";
  if (current.type === "casino") return validCasino(current) ? null : "casinoInvalid";
  if (current.type === "residence") return residenceCapacityError(current);
  if (current.type === "landvalue" && current.landValueProfile) {
    return [current.value, current.value2].some(
      (value) => value != null && (!Number.isFinite(value) || Math.abs(value) > 100_000),
    ) ? "landInvalid" : null;
  }
  return null;
});
const fields = [
  "attraction",
  "shoppers",
  "quotaW1",
  "quotaW2",
  "quotaW3",
  "incomeW1",
  "incomeW2",
  "incomeW3",
] as const;
const quotas = ["quotaW1", "quotaW2", "quotaW3"] as const;
type TourismField = (typeof fields)[number];
const wholeNumber = (field: TourismField) => field === "shoppers" || field.startsWith("quota");

function patchDraft(patch: Record<string, unknown>): void {
  draft.value = { ...draft.value, ...patch };
}

function setNumber(field: TourismField | (typeof FUSION_FIELDS)[number], event: Event): void {
  const input = event.target as HTMLInputElement;
  patchDraft({
    [field]:
      input.value === "" && !input.validity.badInput
        ? null
        : input.valueAsNumber,
  });
}

const invalidField = computed(() => {
  if (!tourism.value) return undefined;
  const current = tourism.value;
  return fields.find((field) => {
    const value = current[field];
    return (
      value != null &&
      (!Number.isFinite(value) ||
        value < (field === "shoppers" ? 1 : 0) ||
        value > 100_000 ||
        (wholeNumber(field) && !Number.isInteger(value)))
    );
  });
});
const emptyQuota = computed(() => {
  const current = tourism.value;
  return (
    current != null &&
    quotas.every(
      (field) => (current[field] ?? TOURISM_TEMPLATE_DEFAULTS[field]) === 0,
    )
  );
});

function apply(): void {
  if (invalidField.value || emptyQuota.value || invalidTemplateValue.value) return;
  const patch = tourism.value
    ? ({
        ...tourism.value,
        tourismProfile: "native-tourism-v1",
      } satisfies TourismParams)
    : draft.value;
  emit("apply", { ...patch });
}

function restoreFocus(event: Event): void {
  event.preventDefault();
  props.trigger?.focus();
}
</script>

<template>
  <DialogRoot :open="true" @update:open="!$event && emit('close')">
    <DialogPortal>
      <DialogOverlay class="behavior-sheet-overlay" />
      <DialogContent class="behavior-sheet" @close-auto-focus="restoreFocus">
        <form class="behavior-sheet-form" @submit.prevent="apply">
          <header class="behavior-sheet-header">
            <DialogTitle class="behavior-sheet-title">
              {{ t(`${keys}.title`, { behavior: t(labelKey) }) }}
            </DialogTitle>
            <DialogClose
              as="button"
              type="button"
              class="behavior-sheet-close"
              :aria-label="t(`${keys}.close`)"
            >
              <FIcon name="X" :size="17" aria-label="" />
            </DialogClose>
          </header>

          <div class="behavior-sheet-body">
            <DialogDescription class="behavior-sheet-hint">
              {{
                t(`${keys}.${description}`)
              }}
            </DialogDescription>
            <div v-if="office" class="behavior-sheet-fields">
              <label v-for="field in OFFICE_FIELDS" :key="field" class="behavior-sheet-field">
                <span>{{ t("studio.assetWorkbench.labor." + field) }}</span>
                <input
                  type="number" min="0" step="1" :max="budget[field]"
                  :placeholder="String(budget[field])"
                  :value="office.allocation?.[field] ?? ''"
                  :aria-invalid="!!invalidTemplateValue"
                  @input="setOffice(field, $event)"
                />
                <small>{{ t(`${keys}.officeRemaining`, {
                  total: budget[field],
                  remaining: budget[field] - (office.allocation?.[field] ?? budget[field]),
                }) }}</small>
              </label>
            </div>
            <template v-else-if="tourism">
              <div class="behavior-sheet-fields">
                <label
                  v-for="field in fields"
                  :key="field"
                  class="behavior-sheet-field"
                >
                  <span>{{ t(`${keys}.${field}`) }}</span>
                  <input
                    type="number"
                    :min="field === 'shoppers' ? 1 : 0"
                    max="100000"
                    :step="wholeNumber(field) ? '1' : 'any'"
                    :placeholder="String(TOURISM_TEMPLATE_DEFAULTS[field])"
                    :value="tourism[field] ?? ''"
                    :aria-invalid="
                      invalidField === field ||
                      (emptyQuota && quotas.some((quota) => quota === field))
                    "
                    @input="setNumber(field, $event)"
                  />
                </label>
              </div>
              <p v-if="invalidField" class="behavior-sheet-error" role="alert">
                {{
                  t(`${keys}.invalidNumber`, {
                    field: t(`${keys}.${invalidField}`),
                  })
                }}
              </p>
              <p
                v-else-if="emptyQuota"
                class="behavior-sheet-error"
                role="alert"
              >
                {{ t(`${keys}.quotaRequired`) }}
              </p>
              <div v-if="tourism.lodging" class="behavior-sheet-lodging">
                <p class="behavior-sheet-hint">{{ t(`${keys}.legacyLodging`) }}</p>
                <button type="button" @click="patchDraft({ lodging: false })">
                  {{ t(`${keys}.removeLegacyLodging`) }}
                </button>
              </div>
            </template>
            <template v-else-if="fusion">
              <div class="behavior-sheet-fields">
                <label v-for="field in FUSION_FIELDS" :key="field" class="behavior-sheet-field">
                  <span>{{ t(`${keys}.${field}`) }}</span>
                  <input
                    type="number"
                    min="1"
                    max="10000000"
                    step="1"
                    :placeholder="String(FUSION_DEFAULTS[field])"
                    :value="fusion[field] ?? ''"
                    @input="setNumber(field, $event)"
                  />
                </label>
              </div>
              <label class="behavior-sheet-fusion-switch">
                <span>{{ t(`${keys}.requiresControlNet`) }}</span>
                <Switch
                  :model-value="fusion.requiresControlNet ?? true"
                  :aria-label="t(`${keys}.requiresControlNet`)"
                  @update:model-value="patchDraft({ requiresControlNet: $event })"
                />
              </label>
              <p class="behavior-sheet-hint">
                {{ t(`${keys}.${(fusion.requiresControlNet ?? true) ? 'fusionNetwork' : 'fusionIndependent'}`) }}
              </p>
            </template>
            <LogicNodeCard
              v-else
              :node="node"
              :params="draft"
              :issues="[]"
              :disabled="false"
              embedded
              @update-params="patchDraft"
            />
            <p v-if="invalidTemplateValue" class="behavior-sheet-error" role="alert">
              {{ t(`${keys}.${invalidTemplateValue}`) }}
            </p>
          </div>

          <footer class="behavior-sheet-footer">
            <DialogClose as="button" type="button">{{
              t(`${keys}.cancel`)
            }}</DialogClose>
            <button type="submit" :disabled="!!invalidField || emptyQuota || !!invalidTemplateValue">
              {{ t(`${keys}.apply`) }}
            </button>
          </footer>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.behavior-sheet-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  background: rgb(0 0 0 / 38%);
}
.behavior-sheet {
  position: fixed;
  inset-block: 0;
  inset-inline-end: 0;
  z-index: 1001;
  width: min(100%, 420px);
  background: var(--surface);
  color: var(--foreground);
  border-inline-start: 1px solid var(--border);
  box-shadow: 0 8px 36px rgb(0 0 0 / 28%);
  animation: behavior-sheet-enter 180ms ease-out;
}
.behavior-sheet-form {
  height: 100%;
  display: flex;
  flex-direction: column;
}
.behavior-sheet-header,
.behavior-sheet-footer {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-lg) var(--space-xl);
}
.behavior-sheet-header {
  justify-content: space-between;
  border-block-end: 1px solid var(--border);
}
.behavior-sheet-title {
  margin: 0;
  font-size: var(--text-section);
  font-weight: 600;
}
.behavior-sheet-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: var(--space-xl);
}
.behavior-sheet-hint {
  margin: 0 0 14px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  line-height: 1.5;
}
.behavior-sheet-fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr));
  gap: var(--space-lg);
}
.behavior-sheet-field {
  display: grid;
  gap: var(--space-xs);
  font-size: var(--text-caption);
}
.behavior-sheet-field input,
.behavior-sheet-footer button,
.behavior-sheet-close {
  min-height: var(--control-height);
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background: var(--surface-elevated);
  color: inherit;
  padding: var(--space-xs) 9px;
}
.behavior-sheet-close {
  display: inline-grid;
  place-items: center;
  padding: var(--space-xs);
  min-width: 32px;
}
.behavior-sheet-field input {
  width: 100%;
}
.behavior-sheet-fusion-switch {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-lg);
  margin-block: 18px 8px;
  font-size: var(--text-body);
}
.behavior-sheet-error {
  color: var(--destructive);
  font-size: var(--text-caption);
}
.behavior-sheet-lodging {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  margin-block: 20px 8px;
  font-size: var(--text-body);
}
.behavior-sheet-footer {
  justify-content: flex-end;
  border-block-start: 1px solid var(--border);
}
.behavior-sheet-footer button[type="submit"] {
  background: var(--primary);
  color: var(--primary-foreground);
}
.behavior-sheet-footer button:disabled {
  opacity: 0.55;
}
@keyframes behavior-sheet-enter {
  from {
    transform: translateX(100%);
  }
  to {
    transform: translateX(0);
  }
}
@media (prefers-reduced-motion: reduce) {
  .behavior-sheet {
    animation: none;
  }
}
</style>
