import type {
  ChecklistAnswerInput,
  ChecklistAnswerState,
  ChecklistCategoryScoreView,
  ChecklistCategoryView,
  ChecklistInspectionDetail,
  ChecklistItemView,
  ChecklistResultStatus,
  ChecklistTemplateView,
} from './types';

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
  attachedItemIds?: Set<string>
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
      const ans = answersByItem[item.id];
      const state: ChecklistAnswerState = ans?.state ?? 'pass';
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
  answersByItem: Record<string, LiveAnswerDraft | undefined>
): ChecklistAnswerInput[] {
  const out: ChecklistAnswerInput[] = [];
  for (const cat of tpl.categories) {
    for (const item of cat.items) {
      if (!item.is_active) continue;
      const entry = answersByItem[item.id];
      out.push({
        item_id: item.id,
        state: entry?.state ?? 'pass',
        note: entry?.note?.trim() || null,
        actual_quantity:
          tpl.track_quantities && (entry?.state ?? 'pass') !== 'na'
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
