import type {
  ChecklistAnswerInput,
  ChecklistAnswerState,
  ChecklistAssistantAttendance,
  ChecklistCategoryScoreView,
  ChecklistCategoryView,
  ChecklistInspectionDetail,
  ChecklistItemView,
  ChecklistResultStatus,
  ChecklistTemplateView,
} from './types';

export interface AssistantAttendanceDraft {
  attendanceStatus: ChecklistAssistantAttendance;
  absenceNote: string;
}

export interface LiveAnswerDraft {
  state: ChecklistAnswerState;
  note: string;
  actualQuantity: number | null;
}

export interface LiveChecklistScoreSummary {
  earnedPoints: number;
  maxPoints: number;
  scorePct: number;
  status: ChecklistResultStatus;
  criticalFailures: string[];
  requiredPhotoCount: number;
  coveredPhotoCount: number;
  missingPhotoItemIds: string[];
  missingPhotoLabels: string[];
  missingQuantityLabels: string[];
  quantityShortageCount: number;
  categoryScores: Record<string, ChecklistCategoryScoreView>;
  categoryScoreList: ChecklistCategoryScoreView[];
  minorCount: number;
  obsCount: number;
  failCount: number;
  passCount: number;
  naCount: number;
  totalActiveItems: number;
  answeredCount: number;
}

export function isTemplateBase100Complete(tpl: ChecklistTemplateView | null | undefined): boolean {
  if (!tpl) return false;
  let activeCats = 0;
  for (const cat of tpl.categories) {
    const activeItems = cat.items.filter((i) => i.is_active);
    if (activeItems.length === 0) continue;
    activeCats += 1;
    const sum = activeItems.reduce((acc, i) => acc + i.points, 0);
    if (sum !== 100) return false;
  }
  return activeCats > 0;
}

export function countTemplateRequiredPhotoItems(
  tpl: ChecklistTemplateView | null | undefined
): number {
  if (!tpl) return 0;
  let count = 0;
  for (const cat of tpl.categories) {
    for (const item of cat.items) {
      if (item.is_active && item.require_photo) {
        count += 1;
      }
    }
  }
  return count;
}

export function buildDefaultAnswersForTemplate(
  tpl: ChecklistTemplateView | null | undefined
): Record<string, LiveAnswerDraft> {
  const next: Record<string, LiveAnswerDraft> = {};
  if (!tpl) return next;
  for (const cat of tpl.categories) {
    for (const item of cat.items) {
      if (!item.is_active) continue;
      next[item.id] = { state: 'pass', note: '', actualQuantity: null };
    }
  }
  return next;
}

/**
 * Calcula puntaje en tiempo real replicando exactamente la fórmula autoritativa del backend:
 * - Cada categoría se califica sobre base 100% según sus ítems aplicables (no N/A).
 * - El puntaje global (%) es el promedio de las categorías aplicables (redondeado a 1 decimal).
 * - pass: +100% pts | minor (Obs. leve): +80% redondeado | obs (Cumple parcial): +50% redondeado arriba | fail: 0 pts | na: excluye del denominador.
 * - Si track_quantities está activo, valida cantidades sin alterar el porcentaje.
 */
export function computeLiveChecklistScore(
  tpl: ChecklistTemplateView | null | undefined,
  answersByItem: Record<string, LiveAnswerDraft | undefined>,
  attachedItemIds?: Set<string>,
  isAbsent = false
): LiveChecklistScoreSummary {
  if (!tpl) {
    return {
      earnedPoints: 0,
      maxPoints: 0,
      scorePct: 100,
      status: 'APROBADO',
      criticalFailures: [],
      requiredPhotoCount: 0,
      coveredPhotoCount: 0,
      missingPhotoItemIds: [],
      missingPhotoLabels: [],
      missingQuantityLabels: [],
      quantityShortageCount: 0,
      categoryScores: {},
      categoryScoreList: [],
      minorCount: 0,
      obsCount: 0,
      failCount: 0,
      passCount: 0,
      naCount: 0,
      totalActiveItems: 0,
      answeredCount: 0,
    };
  }

  if (isAbsent) {
    let totalActiveItems = 0;
    let maxPoints = 0;
    const categoryScores: Record<string, ChecklistCategoryScoreView> = {};
    const categoryScoreList: ChecklistCategoryScoreView[] = [];
    for (const cat of tpl.categories) {
      let catMax = 0;
      for (const item of cat.items) {
        if (!item.is_active) continue;
        totalActiveItems += 1;
        catMax += item.points;
        maxPoints += item.points;
      }
      if (catMax > 0) {
        const entry: ChecklistCategoryScoreView = {
          category_name: cat.name,
          earned_points: 0,
          max_points: catMax,
          score_pct: 0,
        };
        categoryScores[cat.id] = entry;
        categoryScoreList.push(entry);
      }
    }
    return {
      earnedPoints: 0,
      maxPoints,
      scorePct: 0,
      status: 'AUSENTE',
      criticalFailures: [],
      requiredPhotoCount: 0,
      coveredPhotoCount: 0,
      missingPhotoItemIds: [],
      missingPhotoLabels: [],
      missingQuantityLabels: [],
      quantityShortageCount: 0,
      categoryScores,
      categoryScoreList,
      minorCount: 0,
      obsCount: 0,
      failCount: 0,
      passCount: 0,
      naCount: 0,
      totalActiveItems,
      answeredCount: totalActiveItems,
    };
  }

  let earnedPoints = 0;
  let maxPoints = 0;
  let minorCount = 0;
  let obsCount = 0;
  let failCount = 0;
  let passCount = 0;
  let naCount = 0;
  let totalActiveItems = 0;
  let answeredCount = 0;
  let quantityShortageCount = 0;
  let requiredPhotoCount = 0;
  let coveredPhotoCount = 0;
  const criticalFailures: string[] = [];
  const missingPhotoItemIds: string[] = [];
  const missingPhotoLabels: string[] = [];
  const missingQuantityLabels: string[] = [];
  const categoryScores: Record<string, ChecklistCategoryScoreView> = {};
  const categoryScoreList: ChecklistCategoryScoreView[] = [];
  let sumCategoryPcts = 0;

  for (const cat of tpl.categories) {
    let catEarned = 0;
    let catMax = 0;

    for (const item of cat.items) {
      if (!item.is_active) continue;
      totalActiveItems += 1;
      const stateRaw = answersByItem[item.id]?.state;
      const state: ChecklistAnswerState =
        stateRaw && stateRaw !== 'absent' ? stateRaw : 'pass';
      const ans = answersByItem[item.id];
      if (ans) answeredCount += 1;

      if (state === 'na') {
        naCount += 1;
        continue;
      }

      if (tpl.track_quantities) {
        const actual = ans?.actualQuantity;
        if (actual === null || actual === undefined || Number.isNaN(actual)) {
          missingQuantityLabels.push(item.label);
        } else if (actual < item.expected_quantity) {
          quantityShortageCount += 1;
        }
      }

      maxPoints += item.points;
      catMax += item.points;
      if (state === 'pass') {
        earnedPoints += item.points;
        catEarned += item.points;
        passCount += 1;
      } else if (state === 'minor') {
        const eighty = Math.floor((item.points * 4 + 2) / 5);
        earnedPoints += eighty;
        catEarned += eighty;
        minorCount += 1;
      } else if (state === 'obs') {
        const half = Math.floor((item.points + 1) / 2);
        earnedPoints += half;
        catEarned += half;
        obsCount += 1;
      } else if (state === 'fail') {
        failCount += 1;
        if (item.is_critical) {
          criticalFailures.push(item.label);
        }
      }

      if (item.require_photo) {
        requiredPhotoCount += 1;
        if (attachedItemIds?.has(item.id)) {
          coveredPhotoCount += 1;
        } else {
          missingPhotoItemIds.push(item.id);
          missingPhotoLabels.push(item.label);
        }
      }
    }

    if (catMax > 0) {
      const rawPct = (catEarned * 100) / catMax;
      sumCategoryPcts += rawPct;
      const catEntry: ChecklistCategoryScoreView = {
        category_name: cat.name,
        earned_points: catEarned,
        max_points: catMax,
        score_pct: Math.round(rawPct * 10) / 10,
      };
      categoryScores[cat.id] = catEntry;
      categoryScoreList.push(catEntry);
    }
  }

  const scorePct =
    categoryScoreList.length > 0
      ? Math.round((sumCategoryPcts / categoryScoreList.length) * 10) / 10
      : 0;

  let status: ChecklistResultStatus = 'APROBADO';
  if (criticalFailures.length > 0) {
    status = 'REPROBADO_CRITICO';
  } else if (maxPoints === 0) {
    status = 'BAJO_META';
  } else if (scorePct >= tpl.pass_score_pct && minorCount === 0 && obsCount === 0 && failCount === 0) {
    status = 'APROBADO';
  } else if (scorePct >= tpl.pass_score_pct) {
    status = 'APROBADO_OBS';
  } else {
    status = 'BAJO_META';
  }

  return {
    earnedPoints,
    maxPoints,
    scorePct,
    status,
    criticalFailures,
    requiredPhotoCount,
    coveredPhotoCount,
    missingPhotoItemIds,
    missingPhotoLabels,
    missingQuantityLabels,
    quantityShortageCount,
    categoryScores,
    categoryScoreList,
    minorCount,
    obsCount,
    failCount,
    passCount,
    naCount,
    totalActiveItems,
    answeredCount,
  };
}

export function buildAnswerPayloadList(
  tpl: ChecklistTemplateView,
  answersByItem: Record<string, LiveAnswerDraft | undefined>,
  isAbsent = false
): ChecklistAnswerInput[] {
  const out: ChecklistAnswerInput[] = [];
  for (const cat of tpl.categories) {
    for (const item of cat.items) {
      if (!item.is_active) continue;
      if (isAbsent) {
        out.push({
          item_id: item.id,
          state: 'absent',
          note: null,
          actual_quantity: null,
        });
        continue;
      }
      const entry = answersByItem[item.id];
      const cleanState: ChecklistAnswerState =
        entry?.state && entry.state !== 'absent' ? entry.state : 'pass';
      out.push({
        item_id: item.id,
        state: cleanState,
        note: entry?.note?.trim() || null,
        actual_quantity:
          tpl.track_quantities && cleanState !== 'na'
            ? (entry?.actualQuantity ?? null)
            : null,
      });
    }
  }
  return out;
}

/**
 * Reconstruye la vista de plantilla exacta desde los ítems instantáneos de una auditoría
 * abierta o reabierta para que editar/re-concluir nunca rompa si la plantilla cambió después.
 */
export function buildTemplateViewFromDetail(detail: ChecklistInspectionDetail): ChecklistTemplateView {
  const insp = detail.inspection;
  const tplId = insp.template_id || insp.id;
  const catOrder: string[] = [];
  const itemsByCat = new Map<string, ChecklistItemView[]>();

  for (const ans of detail.answers) {
    if (!itemsByCat.has(ans.category_name)) {
      catOrder.push(ans.category_name);
      itemsByCat.set(ans.category_name, []);
    }
    itemsByCat.get(ans.category_name)!.push({
      id: ans.item_id || ans.id,
      template_id: tplId,
      category_id: `${tplId}::${ans.category_name}`,
      label: ans.item_label,
      points: ans.points_possible,
      expected_quantity: ans.expected_quantity ?? 1,
      is_critical: ans.is_critical,
      require_photo: ans.require_photo,
      is_active: true,
      sort_order: ans.sort_order,
      created_at: insp.created_at,
      updated_at: insp.created_at,
    });
  }

  const categories: ChecklistCategoryView[] = catOrder.map((catName, idx) => {
    const items = itemsByCat.get(catName) ?? [];
    const totalPoints = items.reduce((acc, i) => acc + i.points, 0);
    return {
      id: `${tplId}::${catName}`,
      template_id: tplId,
      name: catName,
      sort_order: (idx + 1) * 10,
      total_points: totalPoints,
      items,
    };
  });

  const totalPoints = categories.reduce((acc, c) => acc + c.total_points, 0);
  const criticalCount = detail.answers.filter((a) => a.is_critical).length;

  return {
    id: tplId,
    code: 'SNAPSHOT',
    name: insp.template_name,
    audit_type_id: insp.audit_type_id ?? null,
    audit_type_name: insp.template_category_tag,
    audit_type_color: insp.audit_type_color ?? null,
    category_tag: insp.template_category_tag,
    description: null,
    pass_score_pct: insp.pass_score_snapshot,
    max_photos: Math.max(detail.attachments.length, 6),
    allow_na: true,
    track_quantities: insp.track_quantities,
    allow_assistants: insp.allow_assistants,
    allow_absent_zero: insp.allow_absent_zero,
    is_active: true,
    sort_order: 0,
    total_points: totalPoints,
    active_items_count: detail.answers.length,
    critical_items_count: criticalCount,
    inspections_count: 1,
    categories,
    created_at: insp.created_at,
    updated_at: insp.created_at,
  };
}

export const CHECKLIST_DRAFT_STORAGE_PREFIX = 'ordexa_chk_draft_';

export interface ChecklistLocalDraftSnapshot {
  version: 1;
  userId: string;
  inspectionId: string;
  savedAt: number;
  vehiclePlate: string;
  generalNotes: string;
  isAbsent?: boolean;
  selectedAssistantIds: string[];
  assistantAttendanceById?: Record<string, AssistantAttendanceDraft>;
  removedAttachmentIds: string[];
  existingAttachmentItemOverrides: Record<string, string>;
  answersByItem: Record<string, LiveAnswerDraft>;
}

export function isConcurrencyConflictStatus(status: number | undefined | null): boolean {
  return status === 409 || status === 428;
}

export function buildChecklistDraftStorageKey(userId: string, inspectionId: string): string {
  return `${CHECKLIST_DRAFT_STORAGE_PREFIX}${userId}_${inspectionId}`;
}

export function saveChecklistDraftToStorage(
  storage: Pick<Storage, 'setItem'> | null | undefined,
  snapshot: ChecklistLocalDraftSnapshot
): void {
  if (!storage || !snapshot.userId || !snapshot.inspectionId) return;
  try {
    storage.setItem(
      buildChecklistDraftStorageKey(snapshot.userId, snapshot.inspectionId),
      JSON.stringify(snapshot)
    );
  } catch {
    // ignorar errores de cuota/almacenamiento
  }
}

export function loadChecklistDraftFromStorage(
  storage: Pick<Storage, 'getItem'> | null | undefined,
  userId: string,
  inspectionId: string
): ChecklistLocalDraftSnapshot | null {
  if (!storage || !userId || !inspectionId) return null;
  try {
    const raw = storage.getItem(buildChecklistDraftStorageKey(userId, inspectionId));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<ChecklistLocalDraftSnapshot>;
    if (
      parsed?.version !== 1 ||
      parsed.userId !== userId ||
      parsed.inspectionId !== inspectionId ||
      typeof parsed.answersByItem !== 'object' ||
      parsed.answersByItem === null
    ) {
      return null;
    }
    return {
      version: 1,
      userId,
      inspectionId,
      savedAt: typeof parsed.savedAt === 'number' ? parsed.savedAt : 0,
      vehiclePlate: typeof parsed.vehiclePlate === 'string' ? parsed.vehiclePlate : '',
      generalNotes: typeof parsed.generalNotes === 'string' ? parsed.generalNotes : '',
      isAbsent: Boolean(parsed.isAbsent),
      selectedAssistantIds: Array.isArray(parsed.selectedAssistantIds)
        ? parsed.selectedAssistantIds.filter((x): x is string => typeof x === 'string')
        : [],
      assistantAttendanceById: sanitizeAssistantAttendanceMap(parsed.assistantAttendanceById),
      removedAttachmentIds: Array.isArray(parsed.removedAttachmentIds)
        ? parsed.removedAttachmentIds.filter((x): x is string => typeof x === 'string')
        : [],
      existingAttachmentItemOverrides:
        parsed.existingAttachmentItemOverrides &&
        typeof parsed.existingAttachmentItemOverrides === 'object'
          ? { ...parsed.existingAttachmentItemOverrides }
          : {},
      answersByItem: { ...parsed.answersByItem },
    };
  } catch {
    return null;
  }
}

export function clearChecklistDraftFromStorage(
  storage: { length: number; key: (index: number) => string | null; removeItem: (k: string) => void } | null | undefined,
  userId?: string,
  inspectionId?: string
): void {
  if (!storage) return;
  try {
    if (userId && inspectionId) {
      storage.removeItem(buildChecklistDraftStorageKey(userId, inspectionId));
      return;
    }
    const prefix = userId
      ? `${CHECKLIST_DRAFT_STORAGE_PREFIX}${userId}_`
      : CHECKLIST_DRAFT_STORAGE_PREFIX;
    const toRemove: string[] = [];
    for (let i = 0; i < storage.length; i++) {
      const k = storage.key(i);
      if (k && k.startsWith(prefix)) {
        toRemove.push(k);
      }
    }
    for (const k of toRemove) {
      storage.removeItem(k);
    }
  } catch {
    // ignorar errores de almacenamiento
  }
}

function sanitizeAssistantAttendanceMap(
  raw: unknown
): Record<string, AssistantAttendanceDraft> {
  if (!raw || typeof raw !== 'object') return {};
  const out: Record<string, AssistantAttendanceDraft> = {};
  for (const [techId, val] of Object.entries(raw as Record<string, unknown>)) {
    if (!techId || !val || typeof val !== 'object') continue;
    const obj = val as Record<string, unknown>;
    const attendanceStatus: ChecklistAssistantAttendance =
      obj.attendanceStatus === 'AUSENTE' ? 'AUSENTE' : 'PRESENTE';
    const absenceNote = typeof obj.absenceNote === 'string' ? obj.absenceNote : '';
    out[techId] = { attendanceStatus, absenceNote };
  }
  return out;
}

export function mergeDraftWithServerDetail(
  draft: ChecklistLocalDraftSnapshot,
  serverDetail: ChecklistInspectionDetail
): {
  vehiclePlate: string;
  generalNotes: string;
  isAbsent: boolean;
  selectedAssistantIds: string[];
  assistantAttendanceById: Record<string, AssistantAttendanceDraft>;
  removedAttachmentIds: string[];
  existingAttachmentItemOverrides: Record<string, string>;
  answersByItem: Record<string, LiveAnswerDraft>;
} {
  const validAttachmentIds = new Set(serverDetail.attachments.map((a) => a.id));
  const mergedAnswers: Record<string, LiveAnswerDraft> = {};
  for (const ans of serverDetail.answers) {
    const key = ans.item_id || ans.id;
    const localAns = draft.answersByItem[key];
    mergedAnswers[key] = localAns
      ? {
          state: localAns.state,
          note: typeof localAns.note === 'string' ? localAns.note : '',
          actualQuantity:
            localAns.actualQuantity === null || Number.isFinite(localAns.actualQuantity)
              ? localAns.actualQuantity
              : null,
        }
      : {
          state: ans.state,
          note: ans.note || '',
          actualQuantity: ans.actual_quantity ?? null,
        };
  }

  const cleanOverrides: Record<string, string> = {};
  for (const [attId, itemId] of Object.entries(draft.existingAttachmentItemOverrides)) {
    if (validAttachmentIds.has(attId) && typeof itemId === 'string') {
      cleanOverrides[attId] = itemId;
    }
  }

  const cleanAttendance: Record<string, AssistantAttendanceDraft> = {};
  for (const a of serverDetail.assistants) {
    if (!a.technician_id) continue;
    cleanAttendance[a.technician_id] = {
      attendanceStatus: a.attendance_status === 'AUSENTE' ? 'AUSENTE' : 'PRESENTE',
      absenceNote: a.absence_note || '',
    };
  }
  for (const [techId, entry] of Object.entries(sanitizeAssistantAttendanceMap(draft.assistantAttendanceById))) {
    if (draft.selectedAssistantIds.includes(techId)) {
      cleanAttendance[techId] = entry;
    }
  }

  return {
    vehiclePlate: draft.vehiclePlate,
    generalNotes: draft.generalNotes,
    isAbsent: draft.isAbsent ?? Boolean(serverDetail.inspection.is_absent),
    selectedAssistantIds: [...draft.selectedAssistantIds],
    assistantAttendanceById: cleanAttendance,
    removedAttachmentIds: draft.removedAttachmentIds.filter((id) => validAttachmentIds.has(id)),
    existingAttachmentItemOverrides: cleanOverrides,
    answersByItem: mergedAnswers,
  };
}

export function getChecklistResultBadgeClasses(status: string, isDarkMode: boolean): string {
  switch (status) {
    case 'APROBADO':
      return isDarkMode
        ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/35'
        : 'bg-emerald-50 text-emerald-700 border-emerald-300';
    case 'APROBADO_OBS':
      return isDarkMode
        ? 'bg-sky-500/15 text-sky-300 border-sky-500/35'
        : 'bg-sky-50 text-sky-700 border-sky-300';
    case 'BAJO_META':
      return isDarkMode
        ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
        : 'bg-amber-50 text-amber-800 border-amber-300';
    case 'REPROBADO_CRITICO':
      return isDarkMode
        ? 'bg-rose-500/15 text-rose-300 border-rose-500/35'
        : 'bg-rose-50 text-rose-700 border-rose-300';
    case 'AUSENTE':
      return isDarkMode
        ? 'bg-rose-950/60 text-rose-200 border-rose-500/55'
        : 'bg-rose-100 text-rose-800 border-rose-400';
    default:
      return isDarkMode
        ? 'bg-slate-800 text-slate-300 border-slate-700'
        : 'bg-slate-100 text-slate-700 border-slate-300';
  }
}

export function getChecklistResultLabel(status: string): string {
  switch (status) {
    case 'APROBADO':
      return 'APROBADO';
    case 'APROBADO_OBS':
      return 'APROBADO C/ OBS.';
    case 'BAJO_META':
      return 'BAJO META';
    case 'REPROBADO_CRITICO':
      return 'REPROBADO · CRÍTICO';
    case 'AUSENTE':
      return 'AUSENTE (0%)';
    default:
      return status;
  }
}
