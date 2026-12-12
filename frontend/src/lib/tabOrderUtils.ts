export type OrderTab = 'todas' | 'pendientes' | 'programadas' | 'finalizadas' | 'anuladas' | 'fuera_ense';
export type DashboardTabKey =
  | 'general'
  | 'order_types'
  | 'zones'
  | 'technicians'
  | 'recurrence'
  | 'warranties';

export const DEFAULT_ORDERS_TAB_ORDER: OrderTab[] = [
  'todas',
  'pendientes',
  'programadas',
  'finalizadas',
  'anuladas',
  'fuera_ense',
];

export const DEFAULT_DASHBOARD_TAB_ORDER: DashboardTabKey[] = [
  'general',
  'order_types',
  'zones',
  'technicians',
  'recurrence',
  'warranties',
];

export function normalizeTabOrder<T extends string>(
  raw: readonly string[] | null | undefined,
  defaults: readonly T[]
): T[] {
  const out: T[] = [];
  if (Array.isArray(raw)) {
    for (const candidate of raw) {
      const match = defaults.find((d) => d === candidate);
      if (match && !out.includes(match)) {
        out.push(match);
      }
    }
  }
  for (const fallback of defaults) {
    if (!out.includes(fallback)) {
      out.push(fallback);
    }
  }
  return out;
}

export function reorderTabArray<T extends string>(
  current: readonly T[],
  draggedKey: T,
  targetKey: T,
  side: 'before' | 'after'
): T[] | null {
  if (draggedKey === targetKey) return null;
  const filtered = current.filter((k) => k !== draggedKey);
  const targetIdx = filtered.indexOf(targetKey);
  if (targetIdx === -1) return null;
  const insertIdx = side === 'after' ? targetIdx + 1 : targetIdx;
  filtered.splice(insertIdx, 0, draggedKey);
  if (filtered.length === current.length && filtered.every((k, i) => k === current[i])) {
    return null;
  }
  return filtered;
}
