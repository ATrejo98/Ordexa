import type { TechnicianOpsCard } from './types';

export type TechSortMode =
  | 'priority'
  | 'open_desc'
  | 'completion_desc'
  | 'total_desc'
  | 'name_asc';

export interface TechProgressMetrics {
  completedPct: number;
  openPct: number;
  canceledPct: number;
  statusKind: 'risk' | 'active' | 'done' | 'idle';
  statusLabel: string;
}

export function computeTechProgress(
  tech: Pick<
    TechnicianOpsCard,
    'total_orders' | 'open_orders' | 'completed_orders' | 'canceled_orders' | 'completion_rate'
  >,
  riskCount: number
): TechProgressMetrics {
  const total = Math.max(0, tech.total_orders || 0);
  const completed = Math.max(0, tech.completed_orders || 0);
  const open = Math.max(0, tech.open_orders || 0);
  const canceled = Math.max(0, tech.canceled_orders || 0);

  if (total === 0) {
    return {
      completedPct: 0,
      openPct: 0,
      canceledPct: 0,
      statusKind: 'idle',
      statusLabel: 'Sin OTs',
    };
  }

  const completedPct = Math.min(100, Math.round((completed / total) * 1000) / 10);
  const openPct = Math.min(Math.max(0, 100 - completedPct), Math.round((open / total) * 1000) / 10);
  const canceledPct = Math.min(
    Math.max(0, 100 - completedPct - openPct),
    Math.round((canceled / total) * 1000) / 10
  );

  if (riskCount > 0) {
    return {
      completedPct,
      openPct,
      canceledPct,
      statusKind: 'risk',
      statusLabel: `${riskCount} en riesgo`,
    };
  }
  if (open > 0) {
    return {
      completedPct,
      openPct,
      canceledPct,
      statusKind: 'active',
      statusLabel: 'En campo',
    };
  }
  return {
    completedPct,
    openPct,
    canceledPct,
    statusKind: 'done',
    statusLabel: 'Ruta al día',
  };
}

export function sortTechniciansForMonitoring(
  list: TechnicianOpsCard[],
  mode: TechSortMode,
  getRiskCount: (tech: TechnicianOpsCard) => number
): TechnicianOpsCard[] {
  const copy = [...list];
  copy.sort((a, b) => {
    const byName = () => a.full_name.localeCompare(b.full_name, 'es', { sensitivity: 'base' });

    if (mode === 'name_asc') {
      return byName();
    }

    if (mode === 'open_desc') {
      if (b.open_orders !== a.open_orders) return b.open_orders - a.open_orders;
      if (b.total_orders !== a.total_orders) return b.total_orders - a.total_orders;
      return byName();
    }

    if (mode === 'total_desc') {
      if (b.total_orders !== a.total_orders) return b.total_orders - a.total_orders;
      if (b.open_orders !== a.open_orders) return b.open_orders - a.open_orders;
      return byName();
    }

    if (mode === 'completion_desc') {
      const aHas = a.total_orders > 0 ? 1 : 0;
      const bHas = b.total_orders > 0 ? 1 : 0;
      if (bHas !== aHas) return bHas - aHas;
      if (b.completion_rate !== a.completion_rate) return b.completion_rate - a.completion_rate;
      if (b.completed_orders !== a.completed_orders) return b.completed_orders - a.completed_orders;
      return byName();
    }

    // 'priority': en riesgo > abiertas en calle > con actividad > sin carga (A-Z)
    const riskA = getRiskCount(a);
    const riskB = getRiskCount(b);
    if ((riskB > 0 ? 1 : 0) !== (riskA > 0 ? 1 : 0)) {
      return riskB > 0 ? 1 : -1;
    }
    if (riskB !== riskA) return riskB - riskA;

    const openA = a.open_orders > 0 ? 1 : 0;
    const openB = b.open_orders > 0 ? 1 : 0;
    if (openB !== openA) return openB - openA;
    if (b.open_orders !== a.open_orders) return b.open_orders - a.open_orders;

    const activeA = a.total_orders > 0 ? 1 : 0;
    const activeB = b.total_orders > 0 ? 1 : 0;
    if (activeB !== activeA) return activeB - activeA;
    if (b.total_orders !== a.total_orders) return b.total_orders - a.total_orders;
    if (b.completed_orders !== a.completed_orders) return b.completed_orders - a.completed_orders;

    return byName();
  });
  return copy;
}
