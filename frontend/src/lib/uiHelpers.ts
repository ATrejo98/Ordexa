import { formatSweepDate } from './dateFormat';
import type { FilterOption } from './SmartFilterDropdown.svelte';
import type { TechSelectBadge, TechSelectItem } from './SearchableTechSelect.svelte';
import { sanitizeHexColor } from './filterUtils';
import type { TransferProgressState } from './ThemedTransferProgress.svelte';
import type {
  DashboardDrilldownOrder,
  LastSweepInfo,
  OperationSubcategory,
  OrderTypeConfig,
  PriorityConfig,
  SystemSweepSummary,
  Technician,
  TechnicianDayCell,
  WorkOrder,
  WorkOrderLog,
} from './types';

export type TechProdCellMode = 'meta' | 'ratio' | 'executed_only';
export type TechDayCellTone = 'empty' | 'emerald' | 'amber' | 'rose' | 'sky';

export const PRESET_STATUS_COLORS = [
  '#3B82F6',
  '#10B981',
  '#06B6D4',
  '#F59E0B',
  '#F97316',
  '#EF4444',
  '#8B5CF6',
  '#EC4899',
  '#84CC16',
  '#6366F1',
  '#14B8A6',
  '#64748B',
];

export const ORDER_TYPE_ENSE_OPTIONS: FilterOption[] = [
  { id: 'SOLO_ENSE', label: 'Activos Operación', color: '#10B981' },
  { id: 'FUERA_ENSE', label: 'Descartados (Fuera de Área)', color: '#EF4444' },
];

export const RESCHEDULE_REASON_CHIPS: string[] = [
  'Cliente ausente en vivienda',
  'Sin acceso / portón cerrado',
  'Cliente solicitó otro horario',
  'Saturación de ruta del día',
  'Falta material / NAP saturada',
  'Confirmado con cliente para ruta',
];

export function appendQuickReasonChip(currentText: string, chip: string): string {
  const trimmed = currentText.trim();
  if (!trimmed) return chip;
  if (trimmed.toLowerCase().includes(chip.toLowerCase())) return currentText;
  return `${trimmed} • ${chip}`;
}

export function formatCleanPhones(primary?: string | null, secondary?: string | null): string {
  const tokens = [primary, secondary]
    .filter((v): v is string => Boolean(v && v.trim()))
    .flatMap((v) => v.split(/[,;/|]+/))
    .map((s) => s.trim())
    .filter(Boolean);
  const unique: string[] = [];
  const seen = new Set<string>();
  for (const token of tokens) {
    const key = token.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      unique.push(token);
    }
  }
  return unique.join(' · ');
}

export function formatExactLogDateTime(iso?: string | null): string {
  if (!iso) return 'Sin fecha';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) {
    return iso.replace('T', ' ').substring(0, 19);
  }
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function classifyOrderLogCategory(log: WorkOrderLog): 'TECH' | 'IMPORT' | 'NOTES' | 'OUTSIDE' {
  const title = (log.title || '').toUpperCase();
  if (
    title.includes('FUERA DE ENSE') ||
    title.includes('FUERA DE ÁREA') ||
    title.includes('FUERA DE AREA') ||
    title.includes('REINCORPORA') ||
    title.includes('SOLICITUD FUERA') ||
    title.includes('SOLICITUD DE TRASLADO FUERA')
  ) {
    return 'OUTSIDE';
  }
  if (
    title.includes('IMPORT') ||
    title.includes('JIREH') ||
    title.includes('TERMINAD') ||
    title.includes('EJECUTAD') ||
    title.includes('ANULAD') ||
    title.includes('INGRESO')
  ) {
    return 'IMPORT';
  }
  if (
    title.includes('TÉCNICO') ||
    title.includes('TECNICO') ||
    title.includes('PROGRAM') ||
    title.includes('DESASIGNA') ||
    title.includes('REPROGRAM') ||
    title.includes('ASIGN')
  ) {
    return 'TECH';
  }
  return 'NOTES';
}

export function parseMinutesHHMM(hhmm: string | undefined | null): number {
  const parts = String(hhmm || '14:30').trim().split(':');
  const h = parseInt(parts[0] || '14', 10);
  const m = parseInt(parts[1] || '30', 10);
  if (isNaN(h) || isNaN(m)) return 14 * 60 + 30;
  return Math.min(23, Math.max(0, h)) * 60 + Math.min(59, Math.max(0, m));
}

export function getLocalTodayYYYYMMDD(): string {
  const d = new Date();
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export function playAlertChime(): void {
  try {
    const AudioCtx = window.AudioContext || (window as any).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const freqs = [880, 1174.66];
    freqs.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = 'sine';
      osc.frequency.value = freq;
      const start = ctx.currentTime + idx * 0.14;
      gain.gain.setValueAtTime(0.001, start);
      gain.gain.exponentialRampToValueAtTime(0.09, start + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.001, start + 0.34);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(start);
      osc.stop(start + 0.36);
    });
    setTimeout(() => {
      void ctx.close().catch(() => {});
    }, 900);
  } catch {
    // Silencio seguro si el navegador aun no permite audio automatico
  }
}

export function getMappingStatusFilterOptions(
  unlinkedCount: number,
  linkedCount: number
): FilterOption[] {
  return [
    { id: 'UNLINKED', label: 'Solo Pendientes', sublabel: String(unlinkedCount), color: '#F59E0B' },
    { id: 'LINKED', label: 'Solo Vinculados', sublabel: String(linkedCount), color: '#10B981' },
  ];
}

export function getCategoryLabelBySubcategories(
  cat: string | null | undefined,
  subcategories: readonly OperationSubcategory[]
): string {
  if (!cat || cat === 'SIN_CATEGORIA') return 'Sin Subclasificar';
  const found = subcategories.find((s) => s.code.toUpperCase() === cat.toUpperCase());
  if (found) return found.name;
  switch (cat.toUpperCase()) {
    case 'INSTALACION':
      return 'Instalación';
    case 'REPARACION':
      return 'Reparación';
    case 'ADICION':
      return 'Adición';
    case 'TRASLADO':
      return 'Traslado';
    case 'RETIRO':
      return 'Retiro';
    case 'OTRO':
      return 'Otro';
    default:
      return cat;
  }
}

export function getCategoryColorBySubcategories(
  cat: string | null | undefined,
  subcategories: readonly OperationSubcategory[]
): string {
  if (!cat || cat === 'SIN_CATEGORIA') return '#64748b';
  const found = subcategories.find((s) => s.code.toUpperCase() === cat.toUpperCase());
  if (found && found.color) return found.color;
  switch (cat.toUpperCase()) {
    case 'INSTALACION':
      return '#0ea5e9';
    case 'REPARACION':
      return '#f59e0b';
    case 'ADICION':
      return '#a855f7';
    case 'TRASLADO':
      return '#10b981';
    case 'RETIRO':
      return '#f43f5e';
    case 'OTRO':
      return '#6366f1';
    default:
      return '#64748b';
  }
}

export function getCategoryBadgeClass(cat: string | null | undefined, isDarkMode: boolean): string {
  switch (cat) {
    case 'INSTALACION':
      return 'bg-sky-500/15 text-sky-400';
    case 'REPARACION':
      return 'bg-amber-500/15 text-amber-400';
    case 'ADICION':
      return 'bg-blue-500/15 text-[#0080FF]';
    case 'TRASLADO':
      return 'bg-emerald-500/15 text-emerald-400';
    case 'RETIRO':
    case 'DESCONEXION_POR_RETIRO':
      return 'bg-rose-500/15 text-rose-400';
    default:
      return isDarkMode ? 'bg-white/[0.07] text-slate-300' : 'bg-slate-100 text-slate-700';
  }
}

export function getDynamicBadgeStyle(
  hex: string | null | undefined,
  isDarkMode: boolean,
  borderStrong = false
): string {
  const safeHex = sanitizeHexColor(hex, '#0080FF');
  if (isDarkMode) {
    return `background-color: ${safeHex}1f; color: ${safeHex};${borderStrong ? ` border-color: ${safeHex}88;` : ' border-color: transparent;'}`;
  }
  return `background-color: color-mix(in srgb, ${safeHex} 12%, #ffffff); color: color-mix(in srgb, ${safeHex} 72%, #0f172a);${borderStrong ? ` border-color: color-mix(in srgb, ${safeHex} 55%, #cbd5e1);` : ' border-color: transparent;'}`;
}

export function getOrderTypeBadgeStyle(
  orderTypeName: string | null | undefined,
  orderTypes: readonly OrderTypeConfig[],
  subcategories: readonly OperationSubcategory[],
  isDarkMode: boolean
): string {
  const raw = (orderTypeName || '').trim().toUpperCase();
  const matchedOt = orderTypes.find((ot) => ot.name.trim().toUpperCase() === raw);
  const catColor = matchedOt?.operation_category
    ? getCategoryColorBySubcategories(matchedOt.operation_category, subcategories)
    : raw.includes('REPARACION')
      ? getCategoryColorBySubcategories('REPARACION', subcategories)
      : raw.includes('RETIRO') || raw.includes('DESCONEXION')
        ? getCategoryColorBySubcategories('DESCONEXION_POR_RETIRO', subcategories)
        : raw.includes('TRASLADO')
          ? getCategoryColorBySubcategories('TRASLADO', subcategories)
          : getCategoryColorBySubcategories('INSTALACION', subcategories);
  return getDynamicBadgeStyle(catColor, isDarkMode);
}

export function getSystemBadgeClass(sys: string | null | undefined, isDarkMode: boolean): string {
  const code = (sys || '').trim().toUpperCase();
  if (code.includes('ISP') || code.includes('TOMATINO')) {
    return isDarkMode ? 'bg-emerald-500/14 text-emerald-300' : 'bg-emerald-50 text-emerald-700';
  }
  if (code.includes('JIREH')) {
    return isDarkMode ? 'bg-sky-500/14 text-sky-300' : 'bg-sky-50 text-sky-700';
  }
  return isDarkMode ? 'bg-white/[0.08] text-slate-300' : 'bg-slate-100 text-slate-700';
}

export function resolvePriorityMeta(
  level: number | undefined | null,
  priorityConfigs: readonly PriorityConfig[] = []
): PriorityConfig {
  const target = level && level >= 1 && level <= 4 ? level : 3;
  return (
    priorityConfigs?.find((p) => p.level === target) || {
      level: target,
      code: target === 1 ? 'URGENTE' : target === 2 ? 'ALTA' : target === 4 ? 'BAJA' : 'NORMAL',
      name: target === 1 ? 'Urgente' : target === 2 ? 'Alta' : target === 4 ? 'Baja' : 'Normal',
      color_hex:
        target === 1 ? '#EF4444' : target === 2 ? '#F59E0B' : target === 4 ? '#0EA5E9' : '#64748B',
      sort_order: target * 10,
      created_at: '',
      updated_at: '',
    }
  );
}

export function formatShortName(fullName?: string | null): string {
  if (!fullName) return '';
  const parts = fullName.trim().split(/\s+/);
  if (parts.length <= 2) return fullName.trim();
  return `${parts[0]} ${parts[1]}`;
}

export async function runChunkedOrderTransfer<T>(
  items: T[],
  actionLabel: string,
  setProgress: (val: TransferProgressState | null) => void,
  processChunk: (slice: T[]) => Promise<void>
): Promise<void> {
  const CHUNK_SIZE = 50;
  const total = items.length;
  const totalBatches = Math.max(1, Math.ceil(total / CHUNK_SIZE));
  const startedAt = performance.now();
  let processed = 0;

  setProgress({
    active: true,
    processed: 0,
    total,
    percent: 4,
    currentBatch: 1,
    totalBatches,
    elapsedSeconds: 0,
    estimatedRemainingSeconds: null,
    ratePerSecond: 0,
    actionLabel,
  });

  const timer = setInterval(() => {
    const elapsedSec = Math.max(0.2, (performance.now() - startedAt) / 1000);
    const rate = processed > 0 ? Math.round(processed / elapsedSec) : 0;
    const remaining = Math.max(0, total - processed);
    setProgress({
      active: true,
      processed,
      total,
      percent: processed === 0 ? 4 : Math.min(99, Math.round((processed / Math.max(1, total)) * 100)),
      currentBatch: Math.min(totalBatches, Math.floor(processed / CHUNK_SIZE) + 1),
      totalBatches,
      elapsedSeconds: Math.floor(elapsedSec),
      estimatedRemainingSeconds: processed > 0 ? Math.ceil(remaining / Math.max(1, rate)) : null,
      ratePerSecond: rate,
      actionLabel,
    });
  }, 300);

  try {
    for (let bIdx = 0; bIdx < totalBatches; bIdx++) {
      const slice = items.slice(bIdx * CHUNK_SIZE, (bIdx + 1) * CHUNK_SIZE);
      await processChunk(slice);
      processed += slice.length;

      const elapsedSec = Math.max(0.15, (performance.now() - startedAt) / 1000);
      const rate = Math.round(processed / elapsedSec);
      const remaining = Math.max(0, total - processed);
      const etaSec = remaining === 0 ? 0 : Math.ceil(remaining / Math.max(1, rate));

      setProgress({
        active: true,
        processed,
        total,
        percent: Math.min(100, Math.round((processed / Math.max(1, total)) * 100)),
        currentBatch: Math.min(totalBatches, bIdx + 1),
        totalBatches,
        elapsedSeconds: Math.floor(elapsedSec),
        estimatedRemainingSeconds: etaSec,
        ratePerSecond: rate,
        actionLabel,
      });
    }
    await new Promise((r) => setTimeout(r, 420));
  } finally {
    clearInterval(timer);
  }
}

export interface ActiveSweepSummary {
  systemLabel: string;
  systemName: string;
  sweepAt: string | null;
  fileName: string | null;
  totalRecords: number | null;
  breakdown: SystemSweepSummary[];
}

export function computeActiveSweepSummary(
  systemSweeps: readonly SystemSweepSummary[],
  lastSweep: LastSweepInfo | null,
  scopedSystemsFilter?: (systemCode: string) => boolean
): ActiveSweepSummary | null {
  const withSweep = systemSweeps.filter((s) => Boolean(s.last_sweep_at));
  if (scopedSystemsFilter) {
    const scopedSweeps = systemSweeps.filter((s) => scopedSystemsFilter(s.system_code));
    if (scopedSweeps.length === 1) {
      const target = scopedSweeps[0];
      return {
        systemLabel: target.system_code,
        systemName: target.system_name,
        sweepAt: target.last_sweep_at || null,
        fileName: target.file_name || null,
        totalRecords: target.total_records ?? null,
        breakdown: withSweep,
      };
    }
    const matchWithTime = scopedSweeps.find((s) => Boolean(s.last_sweep_at));
    if (matchWithTime) {
      return {
        systemLabel: matchWithTime.system_code,
        systemName: matchWithTime.system_name,
        sweepAt: matchWithTime.last_sweep_at || null,
        fileName: matchWithTime.file_name || null,
        totalRecords: matchWithTime.total_records ?? null,
        breakdown: withSweep,
      };
    }
  }
  if (lastSweep) {
    return {
      systemLabel: lastSweep.source_system,
      systemName: lastSweep.source_system,
      sweepAt: lastSweep.created_at,
      fileName: lastSweep.file_name,
      totalRecords: lastSweep.total_records,
      breakdown: withSweep,
    };
  }
  if (withSweep.length > 0) {
    const sorted = [...withSweep].sort((a, b) =>
      String(b.last_sweep_at || '').localeCompare(String(a.last_sweep_at || ''))
    );
    const top = sorted[0];
    return {
      systemLabel: top.system_code,
      systemName: top.system_name,
      sweepAt: top.last_sweep_at || null,
      fileName: top.file_name || null,
      totalRecords: top.total_records ?? null,
      breakdown: withSweep,
    };
  }
  return null;
}

export function buildActiveSweepTooltip(summary: ActiveSweepSummary | null): string {
  const header =
    'Datos generados a partir del último archivo importado (Excel/CSV de sistemas de origen), sin sincronización automática en tiempo real.';
  if (!summary) return header;
  const lines = [header];
  if (summary.sweepAt) {
    lines.push(
      `Último corte ${summary.systemLabel}: ${formatSweepDate(summary.sweepAt, true)}${
        summary.fileName ? ` • Archivo: ${summary.fileName}` : ''
      }`
    );
  } else {
    lines.push(`Sin importaciones registradas para ${summary.systemLabel}.`);
  }
  for (const s of summary.breakdown) {
    lines.push(`• ${s.system_code}: ${formatSweepDate(s.last_sweep_at, false)} (${s.orders_count} OTs)`);
  }
  return lines.join('\n');
}

/**
 * Conserva en caché las versiones (`version`) de órdenes seleccionadas en páginas previas
 * y actualiza las versiones de las órdenes visibles actualmente en la tabla.
 */
export function mergeSelectedOrderVersions(
  currentVersions: Readonly<Record<string, number>>,
  visibleOrders: readonly { id: string; version?: number | null }[],
  selectedIds: ReadonlySet<string>
): Record<string, number> {
  if (selectedIds.size === 0) return {};
  const visibleMap = new Map<string, number>();
  for (const order of visibleOrders) {
    if (typeof order.version === 'number' && Number.isFinite(order.version) && order.version > 0) {
      visibleMap.set(order.id, order.version);
    }
  }
  const next: Record<string, number> = {};
  for (const id of selectedIds) {
    const live = visibleMap.get(id);
    if (live !== undefined) {
      next[id] = live;
    } else {
      const cached = currentVersions[id];
      if (typeof cached === 'number' && Number.isFinite(cached) && cached > 0) {
        next[id] = cached;
      }
    }
  }
  return next;
}

export const OPERATIONAL_RESET_HOLD_SECONDS = 15;

/**
 * Exige que hayan transcurrido los 15 segundos de espera de seguridad y que
 * exista una contraseña ingresada antes de habilitar la confirmación del reinicio operativo.
 */
export function canConfirmOperationalReset(
  countdownSeconds: number,
  confirmPassword: string,
  isSubmitting: boolean
): boolean {
  return !isSubmitting && countdownSeconds <= 0 && confirmPassword.length > 0;
}

/**
 * Construye las opciones del selector de técnicos adaptado al modo de pestaña:
 * `'systems'` muestra el conteo de sistemas en texto plano; `'ordexa'` muestra
 * las asignaciones vigentes en ORDEXA como número dentro de una pastilla.
 */
export function buildTechnicianFilterOptions(
  technicians: readonly Technician[],
  mode: 'systems' | 'ordexa'
): FilterOption[] {
  return [
    { id: 'UNASSIGNED', label: 'Sin Asignar', sublabel: 'Pendiente' },
    {
      id: 'CON_ORIGEN_SIN_JANTRAR',
      label: 'Con técnico en sistema (Sin ORDEXA)',
      sublabel: 'Por asignar',
      color: '#F59E0B',
    },
    ...technicians.map((t) => {
      if (mode === 'ordexa') {
        const count = t.scheduled_active_orders_count ?? 0;
        return {
          id: t.id,
          label: t.full_name,
          sublabel: String(count),
          sublabelVariant: 'pill' as const,
          sublabelTone: count > 0 ? ('sky' as const) : ('muted' as const),
        };
      }
    return {
      id: t.id,
      label: t.full_name,
      sublabel: `${t.active_orders_count ?? 0} OT`,
    };
  }),
  ];
}

/**
 * Adapta una fila resumida del drilldown del Dashboard / Mapa al modelo completo
 * `WorkOrder` requerido por los diálogos de asignación, reprogramación y lote.
 */
export function drilldownOrderToWorkOrder(o: DashboardDrilldownOrder): WorkOrder {
  return {
    id: o.id,
    internal_number: o.internal_number,
    customer_code: o.customer_code,
    sequential: o.sequential,
    customer_name: o.customer_name,
    phone_primary: null,
    phone_secondary: null,
    identification: null,
    equipment_details: null,
    nap: null,
    poste: null,
    order_reason: null,
    origin_notes: null,
    base_name: o.base_name,
    base_code: null,
    sector: o.sector,
    colonia: o.colonia,
    sectorization: o.sector,
    address_detail: null,
    order_type: o.order_type,
    plan_name: null,
    origin_registered_at: o.origin_registered_at,
    origin_visit_date: null,
    jireh_completed_at: null,
    jireh_official_status: o.jireh_official_status,
    jireh_official_tech: o.jireh_official_tech,
    scheduled_date: o.scheduled_date,
    scheduled_technician_id: o.scheduled_technician_id,
    scheduled_technician_name: o.scheduled_technician_name,
    scheduled_technician_code: null,
    mct_status_id: null,
    mct_status_name: o.mct_status_name,
    mct_status_code: o.mct_status_code,
    mct_status_color: null,
    priority_level: o.priority_level,
    source_system: o.source_system,
    operational_category:
      o.operational_category === 'ABIERTA' ||
      o.operational_category === 'EJECUTADA' ||
      o.operational_category === 'ANULADA'
        ? o.operational_category
        : null,
    version: o.version,
    created_at: o.created_at,
    updated_at: o.created_at,
  };
}

/**
 * Clasifica etiqueta y tono visual de cada celda en la Matriz diaria de productividad.
 * En modo `meta` compara ejecutadas computables contra la meta diaria de la bolsa contratada
 * (ej. 15/7 o 7/5), evitando que errores o excesos de ruta distorsionen la meta contractual.
 */
export function classifyTechDayCellDisplay(
  cell: TechnicianDayCell,
  mode: TechProdCellMode
): { label: string; tone: TechDayCellTone } {
  if (cell.route_total_count === 0 && cell.executed_count === 0) {
    return { label: '·', tone: 'empty' };
  }

  const fallbackRouteTone = (): TechDayCellTone => {
    if (cell.executed_count > 0 && cell.executed_count >= cell.route_total_count) {
      return 'emerald';
    }
    if (cell.executed_count > 0 && cell.route_total_count > cell.executed_count) {
      return 'amber';
    }
    return 'rose';
  };

  if (mode === 'meta') {
    const countedExec = cell.counted_executed_count ?? cell.executed_count;
    const hasLimit = typeof cell.contract_limit === 'number' && cell.contract_limit > 0;
    const label = hasLimit ? `${countedExec}/${cell.contract_limit}` : `${countedExec}/—`;

    if (!hasLimit) {
      return { label, tone: fallbackRouteTone() };
    }

    const contractLimit = cell.contract_limit!;
    const effectiveTarget = cell.effective_target ?? contractLimit;
    if (countedExec >= contractLimit) {
      return { label, tone: 'emerald' };
    }
    if (cell.shortage_justified && countedExec >= effectiveTarget) {
      return { label, tone: 'sky' };
    }
    if (countedExec === 0 && (cell.exempt_count ?? 0) === 0) {
      return { label, tone: 'rose' };
    }
    return { label, tone: 'amber' };
  }

  if (mode === 'executed_only') {
    return { label: String(cell.executed_count), tone: fallbackRouteTone() };
  }

  return {
    label: `${cell.executed_count}/${cell.route_total_count}`,
    tone: fallbackRouteTone(),
  };
}

/**
 * Resume un nombre largo de empresa/contratista para pastillas minimalistas en selectores,
 * eliminando sufijos legales o alias tras `/` sin perder el nombre principal.
 */
export function formatCompactCompanyLabel(contractorName?: string | null): string | null {
  const raw = String(contractorName ?? '').replace(/\s+/g, ' ').trim();
  if (!raw) return null;

  let compact = raw;
  const slashIdx = compact.indexOf('/');
  if (slashIdx > 0) {
    const firstPart = compact.slice(0, slashIdx).trim();
    if (firstPart.length >= 4) {
      compact = firstPart;
    }
  }

  const strippedPersonal = compact.replace(/^Personal\s+(?=Interno\b)/i, '').trim();
  if (strippedPersonal.length >= 6) {
    compact = strippedPersonal;
  }

  const strippedSuffix = compact
    .replace(
      /\s*(?:,?\s*(?:Broadband|Telecomunicaciones|S\.?\s*A\.?(?:\s+de\s+C\.?\s*V\.?)?|S\.?\s*de\s*R\.?\s*L\.?|Ltda\.?))+\s*$/i,
      ''
    )
    .trim();
  if (strippedSuffix.length >= 4) {
    compact = strippedSuffix;
  }

  return compact;
}

/**
 * Devuelve etiqueta corta (código de base si existe o abreviatura legible) y tono para pastillas de base.
 */
export function formatCompactBaseLabel(
  baseName?: string | null,
  baseCode?: string | null
): { label: string; tone: 'sky' | 'amber'; title: string } {
  const cleanName = String(baseName ?? '').replace(/\s+/g, ' ').trim();
  const cleanCode = String(baseCode ?? '').replace(/\s+/g, ' ').trim().toUpperCase();

  if (cleanCode) {
    return {
      label: cleanCode,
      tone: 'sky',
      title: `Base: ${cleanName || cleanCode}`,
    };
  }
  if (!cleanName) {
    return {
      label: 'Sin base',
      tone: 'amber',
      title: 'Sin base operativa fija',
    };
  }

  const upper = cleanName.toUpperCase();
  if (upper.includes('SAN PEDRO SULA')) {
    return { label: 'SPS', tone: 'sky', title: `Base: ${cleanName}` };
  }
  if (upper.startsWith('COFRAD')) {
    return { label: 'COF', tone: 'sky', title: `Base: ${cleanName}` };
  }
  return {
    label: cleanName,
    tone: 'sky',
    title: `Base: ${cleanName}`,
  };
}

/**
 * Construye una opción limpia para `SearchableTechSelect` en Checklists con nombre principal
 * separado de pastillas minimalistas (rol, base y empresa) conservando búsqueda completa.
 */
export function buildChecklistTechSelectItem(
  tech: Technician,
  baseCodeById?: ReadonlyMap<string, string>
): TechSelectItem {
  const isAux = tech.crew_role === 'AUXILIAR';
  const baseCode = tech.base_id && baseCodeById ? baseCodeById.get(tech.base_id) : null;
  const baseInfo = formatCompactBaseLabel(tech.base_name, baseCode);
  const companyLabel = formatCompactCompanyLabel(tech.contractor_name);

  const badges: TechSelectBadge[] = [
    {
      label: isAux ? 'Aux.' : 'Líder',
      tone: isAux ? 'violet' : 'emerald',
      title: isAux ? 'Rol: Técnico Auxiliar' : 'Rol: Técnico Líder',
    },
    {
      label: baseInfo.label,
      tone: baseInfo.tone,
      title: baseInfo.title,
    },
  ];

  if (companyLabel) {
    badges.push({
      label: companyLabel,
      tone: 'slate',
      title: `Empresa: ${tech.contractor_name}`,
    });
  }

  return {
    id: tech.id,
    full_name: tech.full_name,
    search_text: [
      tech.code,
      isAux ? 'Auxiliar' : 'Lider',
      baseInfo.label,
      tech.base_name,
      tech.contractor_name,
    ]
      .filter(Boolean)
      .join(' '),
    badges,
  };
}

export interface EffectiveOrdersWarrantyAccess {
  canViewOrders: boolean;
  canManageOrders: boolean;
  canViewDashWarranties: boolean;
  canManageDashWarranties: boolean;
  canAuditWarranties: boolean;
}

export function resolveEffectiveOrdersAndWarrantyAccess(
  permissions: Partial<Record<string, boolean>> | null | undefined,
  hierarchyRank: number
): EffectiveOrdersWarrantyAccess {
  const raw = permissions || {};
  const rv = typeof raw.can_view_orders === 'boolean' ? Boolean(raw.can_view_orders) : undefined;
  const rm = typeof raw.can_manage_orders === 'boolean' ? Boolean(raw.can_manage_orders) : undefined;

  const canViewOrders = rv === false ? false : rm === true ? true : (rv ?? true);
  const canManageOrders = !canViewOrders
    ? false
    : rm !== undefined
      ? rm
      : rv === true
        ? false
        : true;

  const dashDefault = hierarchyRank >= 50;
  const canViewDashBase =
    typeof raw.can_view_dashboard === 'boolean' ? Boolean(raw.can_view_dashboard) : dashDefault;
  const canViewDashWarranties =
    canViewDashBase &&
    (typeof raw.can_view_dashboard_warranties === 'boolean'
      ? Boolean(raw.can_view_dashboard_warranties)
      : canViewDashBase);
  const canManageDashWarranties =
    canViewDashWarranties &&
    (typeof raw.can_manage_dashboard_warranties === 'boolean'
      ? Boolean(raw.can_manage_dashboard_warranties)
      : dashDefault);
  const canAuditWarranties = canManageOrders && canManageDashWarranties;

  return {
    canViewOrders,
    canManageOrders,
    canViewDashWarranties,
    canManageDashWarranties,
    canAuditWarranties,
  };
}

export function resolveCanExportCatalogTechnicians(
  permissions: Partial<Record<string, boolean>> | null | undefined,
  hierarchyRank: number
): boolean {
  const raw = permissions || {};
  const catMasterDefault = hierarchyRank >= 80;
  const rawCatMaster =
    typeof raw.can_view_catalogs_masters === 'boolean'
      ? Boolean(raw.can_view_catalogs_masters)
      : undefined;
  const anyCatSubSpecified =
    raw.can_view_catalog_technicians !== undefined ||
    raw.can_manage_catalog_technicians !== undefined ||
    raw.can_view_catalog_companies !== undefined ||
    raw.can_manage_catalog_companies !== undefined ||
    raw.can_view_catalog_order_types !== undefined ||
    raw.can_manage_catalog_order_types !== undefined ||
    raw.can_view_catalog_mct_statuses !== undefined ||
    raw.can_manage_catalog_mct_statuses !== undefined;

  const canViewCatalogsMaster =
    rawCatMaster === false
      ? false
      : rawCatMaster !== undefined
        ? rawCatMaster
        : anyCatSubSpecified
          ? true
          : catMasterDefault;
  if (!canViewCatalogsMaster) return false;

  const rv =
    typeof raw.can_view_catalog_technicians === 'boolean'
      ? Boolean(raw.can_view_catalog_technicians)
      : undefined;
  const rm =
    typeof raw.can_manage_catalog_technicians === 'boolean'
      ? Boolean(raw.can_manage_catalog_technicians)
      : undefined;
  const manageTechs =
    rv === false ? false : rm !== undefined ? rm : rv === true ? false : canViewCatalogsMaster;
  const viewTechs = manageTechs ? true : rv !== undefined ? rv : rm === false ? false : canViewCatalogsMaster;
  if (!viewTechs) return false;

  return typeof raw.can_export_catalog_technicians === 'boolean'
    ? Boolean(raw.can_export_catalog_technicians)
    : hierarchyRank >= 100;
}
