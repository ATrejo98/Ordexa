import type { FieldVisibilityOrderRow } from './types';

export type FieldVisibilityViewMode = 'flat' | 'grouped';
export type FieldVisibilityDatePreset = 'all' | 'today' | 'tomorrow' | 'range';
export type FieldVisibilitySortKey =
  | 'company_tech'
  | 'scheduled_date'
  | 'days_desc'
  | 'order_type'
  | 'base_sector';

export interface FieldVisibilityTechGroup {
  technicianId: string;
  technicianName: string;
  technicianCode: string | null;
  orders: FieldVisibilityOrderRow[];
}

export interface FieldVisibilityCompanyGroup {
  companyKey: string;
  contractorId: string | null;
  contractorName: string;
  totalOrders: number;
  technicians: FieldVisibilityTechGroup[];
}

export function getLocalIsoDateOffset(daysOffset = 0, refDate = new Date()): string {
  const d = new Date(refDate.getTime());
  d.setDate(d.getDate() + daysOffset);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export function getLocalDateSlug(refDate = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${refDate.getFullYear()}${pad(refDate.getMonth() + 1)}${pad(refDate.getDate())}`;
}

export function formatLocalDownloadTimestamp(refDate = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(refDate.getDate())}/${pad(refDate.getMonth() + 1)}/${refDate.getFullYear()} ${pad(refDate.getHours())}:${pad(refDate.getMinutes())}`;
}

export function sanitizeSlugForFilename(raw: string, fallback = 'reporte'): string {
  const cleaned = raw
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '');
  return cleaned || fallback;
}

export function formatFieldVisibilityPlan(
  planName: string | null | undefined,
  fallback = 'Sin plan'
): string {
  const trimmed = (planName ?? '').trim();
  if (!trimmed || trimmed.toLowerCase() === 'sin plan reportado') {
    return fallback;
  }
  return trimmed;
}

export function sortFieldVisibilityOrders(
  rows: readonly FieldVisibilityOrderRow[],
  sortKey: FieldVisibilitySortKey
): FieldVisibilityOrderRow[] {
  const copy = [...rows];
  copy.sort((a, b) => {
    switch (sortKey) {
      case 'scheduled_date': {
        const da = a.scheduled_date ?? '9999-12-31';
        const db = b.scheduled_date ?? '9999-12-31';
        if (da !== db) return da.localeCompare(db);
        break;
      }
      case 'days_desc': {
        if (a.days_elapsed !== b.days_elapsed) return b.days_elapsed - a.days_elapsed;
        break;
      }
      case 'order_type': {
        const c = a.order_type.localeCompare(b.order_type, 'es');
        if (c !== 0) return c;
        break;
      }
      case 'base_sector': {
        const ba = `${a.base_name || ''} ${a.sector_name || ''} ${a.colonia || ''}`;
        const bb = `${b.base_name || ''} ${b.sector_name || ''} ${b.colonia || ''}`;
        const c = ba.localeCompare(bb, 'es');
        if (c !== 0) return c;
        break;
      }
      case 'company_tech':
      default:
        break;
    }
    const compCmp = a.contractor_name.localeCompare(b.contractor_name, 'es');
    if (compCmp !== 0) return compCmp;
    const techCmp = a.scheduled_technician_name.localeCompare(b.scheduled_technician_name, 'es');
    if (techCmp !== 0) return techCmp;
    const dateCmp = (a.scheduled_date ?? '9999-12-31').localeCompare(
      b.scheduled_date ?? '9999-12-31'
    );
    if (dateCmp !== 0) return dateCmp;
    return (a.sequential || a.customer_code).localeCompare(b.sequential || b.customer_code);
  });
  return copy;
}

export function groupFieldVisibilityByCompanyAndTech(
  rows: readonly FieldVisibilityOrderRow[]
): FieldVisibilityCompanyGroup[] {
  const companyMap = new Map<
    string,
    {
      companyKey: string;
      contractorId: string | null;
      contractorName: string;
      totalOrders: number;
      techMap: Map<string, FieldVisibilityTechGroup>;
    }
  >();

  for (const row of rows) {
    const companyKey = `${row.contractor_id || 'PROPIA'}::${row.contractor_name.toUpperCase()}`;
    let comp = companyMap.get(companyKey);
    if (!comp) {
      comp = {
        companyKey,
        contractorId: row.contractor_id,
        contractorName: row.contractor_name || 'Empresa Propia',
        totalOrders: 0,
        techMap: new Map(),
      };
      companyMap.set(companyKey, comp);
    }
    comp.totalOrders += 1;

    let tech = comp.techMap.get(row.scheduled_technician_id);
    if (!tech) {
      tech = {
        technicianId: row.scheduled_technician_id,
        technicianName: row.scheduled_technician_name,
        technicianCode: row.scheduled_technician_code,
        orders: [],
      };
      comp.techMap.set(row.scheduled_technician_id, tech);
    }
    tech.orders.push(row);
  }

  return Array.from(companyMap.values())
    .sort((a, b) => b.totalOrders - a.totalOrders || a.contractorName.localeCompare(b.contractorName, 'es'))
    .map((c) => ({
      companyKey: c.companyKey,
      contractorId: c.contractorId,
      contractorName: c.contractorName,
      totalOrders: c.totalOrders,
      technicians: Array.from(c.techMap.values()).sort(
        (a, b) =>
          b.orders.length - a.orders.length || a.technicianName.localeCompare(b.technicianName, 'es')
      ),
    }));
}

export function wrapTextToLines(
  text: string,
  maxWidthPx: number,
  measureWidth: (s: string) => number,
  maxLines = 2
): string[] {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (!clean) return ['—'];
  if (measureWidth(clean) <= maxWidthPx) return [clean];

  const words = clean.split(' ');
  const lines: string[] = [];
  let current = '';

  for (const word of words) {
    const candidate = current ? `${current} ${word}` : word;
    if (measureWidth(candidate) <= maxWidthPx) {
      current = candidate;
    } else if (current) {
      lines.push(current);
      if (lines.length >= maxLines) {
        let last = lines[maxLines - 1];
        while (last.length > 3 && measureWidth(`${last}…`) > maxWidthPx) {
          last = last.slice(0, -1);
        }
        lines[maxLines - 1] = `${last.trimEnd()}…`;
        return lines;
      }
      current = word;
    } else {
      let clipped = word;
      while (clipped.length > 1 && measureWidth(`${clipped}…`) > maxWidthPx) {
        clipped = clipped.slice(0, -1);
      }
      lines.push(`${clipped}…`);
      if (lines.length >= maxLines) return lines;
      current = '';
    }
  }

  if (current) {
    if (measureWidth(current) > maxWidthPx) {
      let clipped = current;
      while (clipped.length > 1 && measureWidth(`${clipped}…`) > maxWidthPx) {
        clipped = clipped.slice(0, -1);
      }
      lines.push(`${clipped}…`);
    } else {
      lines.push(current);
    }
  }

  return lines.length > 0 ? lines.slice(0, maxLines) : ['—'];
}
