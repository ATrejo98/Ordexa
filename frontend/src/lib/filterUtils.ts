export type SmartFilterMode = 'include' | 'exclude';

/**
 * Evalúa si un registro cumple un filtro SmartOLT (Incluir / Excluir) sobre uno o más valores candidatos.
 */
export function matchesSmartFilter(
  selected: Set<string>,
  mode: SmartFilterMode,
  candidates: string | string[] | null | undefined,
  caseInsensitive = true
): boolean {
  if (!selected || selected.size === 0) return true;
  const values = Array.isArray(candidates) ? candidates : [candidates ?? ''];
  const normalizedSelected = caseInsensitive
    ? new Set(Array.from(selected).map((s) => s.trim().toUpperCase()))
    : selected;

  const hasMatch = values.some((raw) => {
    const val = String(raw ?? '').trim();
    if (!val) return false;
    return caseInsensitive
      ? normalizedSelected.has(val.toUpperCase())
      : normalizedSelected.has(val);
  });

  return mode === 'exclude' ? !hasMatch : hasMatch;
}

/**
 * Valida y normaliza un color hexadecimal proveniente de base de datos o tema
 * hacia `#RRGGBB` estricto para prevenir inyección CSS al interpolar en `style=`.
 */
export function sanitizeHexColor(raw: string | null | undefined, fallback = '#0080FF'): string {
  const cleanFallback = /^#[0-9a-fA-F]{6}$/.test(fallback.trim())
    ? fallback.trim()
    : '#0080FF';
  if (typeof raw !== 'string') return cleanFallback;
  const trimmed = raw.trim();
  if (/^#[0-9a-fA-F]{6}$/.test(trimmed)) return trimmed;
  if (/^#[0-9a-fA-F]{8}$/.test(trimmed)) return trimmed.slice(0, 7);
  if (/^#[0-9a-fA-F]{3}$/.test(trimmed)) {
    return `#${trimmed[1]}${trimmed[1]}${trimmed[2]}${trimmed[2]}${trimmed[3]}${trimmed[3]}`;
  }
  return cleanFallback;
}
