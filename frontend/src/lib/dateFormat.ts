/**
 * Helpers centralizados de formato de fechas, horas y ETA para vistas JANTRAR.
 */

/** Formatea una fecha ISO (`YYYY-MM-DD[T...]`) como `DD/MM/YYYY`. */
export function formatIsoDate(
  isoStr: string | null | undefined,
  emptyLabel = '—'
): string {
  if (!isoStr) return emptyLabel;
  try {
    const parts = isoStr.split('T')[0].split('-');
    if (parts.length === 3) {
      return `${parts[2]}/${parts[1]}/${parts[0]}`;
    }
  } catch (err) {
    console.debug('Error formateando fecha ISO:', err);
  }
  return isoStr;
}

/** Formatea una fecha con nombre abreviado de mes en español (`es-HN`). */
export function formatShortEsDate(
  dStr?: string | null,
  emptyLabel = '---'
): string {
  if (!dStr) return emptyLabel;
  try {
    const trimmed = dStr.trim();
    const dateOnlyMatch = /^(\d{4})-(\d{2})-(\d{2})$/.exec(trimmed);
    const d = dateOnlyMatch
      ? new Date(Number(dateOnlyMatch[1]), Number(dateOnlyMatch[2]) - 1, Number(dateOnlyMatch[3]))
      : new Date(trimmed);
    if (isNaN(d.getTime())) return dStr;
    return d.toLocaleDateString('es-HN', {
      day: '2-digit',
      month: 'short',
      year: 'numeric',
    });
  } catch {
    return dStr;
  }
}

/** Formatea un timestamp ISO exacto separado en fecha (`DD/MM/YYYY`) y hora (`HH:MM:SS`). */
export function formatDateTimeExact(
  iso: string | null | undefined
): { date: string; time: string } {
  if (!iso) return { date: '—', time: '' };
  const dt = new Date(iso);
  if (isNaN(dt.getTime())) return { date: iso, time: '' };
  const dd = String(dt.getDate()).padStart(2, '0');
  const mm = String(dt.getMonth() + 1).padStart(2, '0');
  const yyyy = dt.getFullYear();
  const hh = String(dt.getHours()).padStart(2, '0');
  const min = String(dt.getMinutes()).padStart(2, '0');
  const sec = String(dt.getSeconds()).padStart(2, '0');
  return { date: `${dd}/${mm}/${yyyy}`, time: `${hh}:${min}:${sec}` };
}

/** Formatea la marca de último inicio de sesión para paneles administrativos. */
export function formatLastLogin(iso: string | null | undefined): string {
  if (!iso) return 'Sin ingresos aún';
  return iso.replace('T', ' ').slice(0, 16);
}

/** Formatea segundos estimados o transcurridos en `Xs` o `Xm Ys`. */
export function formatEtaSeconds(secs: number | null | undefined): string {
  if (secs === null || secs === undefined || !Number.isFinite(secs)) {
    return 'Calculando...';
  }
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}s`;
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return `${mins}m ${rem}s`;
}

/** Formatea la fecha y hora de último barrido operativo en `es-HN`. */
export function formatSweepDate(
  isoStr?: string | null,
  includeDayName = true
): string {
  if (!isoStr) return 'Sin registro';
  try {
    const d = new Date(isoStr);
    if (isNaN(d.getTime())) return isoStr;

    const dayName = d.toLocaleDateString('es-HN', { weekday: 'long' });
    const capitalizedDay = dayName.charAt(0).toUpperCase() + dayName.slice(1);

    const datePart = d.toLocaleDateString('es-HN', {
      day: '2-digit',
      month: '2-digit',
      year: 'numeric',
    });

    const timePart = d.toLocaleTimeString('es-HN', {
      hour: '2-digit',
      minute: '2-digit',
      hour12: true,
    });

    return includeDayName
      ? `${capitalizedDay}, ${datePart} • ${timePart}`
      : `${datePart} • ${timePart}`;
  } catch {
    return isoStr;
  }
}
