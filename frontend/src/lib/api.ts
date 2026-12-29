import type {
  HealthResponse,
  Base,
  CreateBaseRequest,
  UpdateBaseRequest,
  JirehBaseMappingView,
  SaveJirehBaseMappingRequest,
  MctTrackingStatus,
  CreateMctStatusPayload,
  UpdateMctStatusPayload,
  OrderTypeConfig,
  OperationSubcategory,
  Technician,
  TechnicianDailyAvailability,
  TechnicianDependenciesReport,
  GovernanceDeleteTechnicianResponse,
  SyncTechJirehLinksResponse,
  ContractorCategoryLimitInput,
  ContractorQuotaGroupInput,
  Company,
  JirehTechnicianMappingView,
  Sector,
  CreateSectorRequest,
  UpdateSectorRequest,
  JirehColoniaMappingView,
  SaveJirehColoniaMappingRequest,
  BatchSaveJirehColoniaMappingRequest,
  LocateMapPointResponse,
  MapOverviewResponse,
  SaveColoniaPinRequest,
  SaveColoniaPinResponse,
  GeocodeColoniaRequest,
  GeocodeColoniaResponse,
  ImportKmlSectorsResponse,
  DocsKmlFileInfo,
  RecalculateMapSectorsResponse,
  PaginatedOrders,
  ImportSummary,
  WorkOrder,
  BatchScheduleRequest,
  BatchScheduleResponse,
  BatchUnassignRequest,
  BatchUnassignResponse,
  BatchDeleteOrdersResponse,
  WorkOrderLog,
  OrderLogsSummary,
  AddLogRequest,
  SlaThresholdSettings,
  UpdateSlaSettingsRequest,
  PriorityConfig,
  UpdatePriorityConfigRequest,
  MctAlertsResponse,
  OutsideEnseRequestsListResponse,
  CreateOutsideEnseRequestResponse,
  SystemLogsPageResponse,
  ImportPreviewResponse,
  CommitImportRequest,
  ParsedJirehOrderRaw,
  LastSweepInfo,
  BatchExcludePreviewOrdersRequest,
  OrderCategorySummary,
  TopNeighborhoodRepair,
  TopOldestOrder,
  TopSubcategoryType,
  DashboardDrilldownOrder,
  DashboardSettings,
  UpdateDashboardSettingsRequest,
  DashboardQueryParams,
  DashboardKpis,
  DashboardGeneralStats,
  DashboardCategoryItem,
  DashboardCategoriesStats,
  DashboardZonesStatsResponse,
  DashboardTechniciansProductivityResponse,
  DashboardCustomerRecurrenceResponse,
  WarrantyAuditStatus,
  WarrantyAuditUpdateResult,
  WarrantyRulesConfigResponse,
  UpdateWarrantyPolicyRequest,
  SaveWarrantySchemeRuleRequest,
  TechnicianDayOrderDetail,
  AvailableMonth,
  ExternalSystem,
  CreateExternalSystemRequest,
  UpdateExternalSystemRequest,
  SystemColumnMapping,
  SaveSystemColumnMappingsRequest,
  TargetFieldDefinition,
  DetectHeadersResponse,
  SystemSweepSummary,
  ExternalStatusMappingView,
  SaveExternalStatusMappingRequest,
  JantrarOrderStatus,
  CreateJantrarOrderStatusRequest,
  UpdateJantrarOrderStatusRequest,
  TechnicianOpsFilterParams,
  TechnicianOpsRealtimeResponse,
  TechnicianOrdersQueryParams,
  AccessLevel,
  CreateAccessLevelRequest,
  UpdateAccessLevelRequest,
  UserAccountView,
  CreateUserRequest,
  UpdateUserRequest,
  BootstrapStatusResponse,
  BootstrapGerenteRequest,
  LoginRequest,
  ChangePasswordRequest,
  UpdateUserPreferencesRequest,
  AuthUserProfile,
  LoginResponse,
  ActiveBrandingResponse,
  BrandLogosGalleryResponse,
  OrderVersionsLookupResponse,
  OperationalResetResponse,
  BackupInspectResponse,
  BackupRestoreResponse,
  FieldVisibilityFilterParams,
  FieldVisibilityResponse,
  ChecklistTemplateView,
  CreateChecklistTemplateRequest,
  UpdateChecklistTemplateRequest,
  ChecklistInspectionsFilterParams,
  ChecklistInspectionsListResponse,
  ChecklistInspectionDetail,
  ChecklistAnswerInput,
  ChecklistPhotoMetaInput,
} from './types';

const BASE_URL = '/api';
const LEGACY_AUTH_TOKEN_KEY = 'jantrar-auth-token';
const CSRF_COOKIE_NAME = 'jantrar_csrf';
export const AUTH_SYNC_STORAGE_KEY = 'jantrar-auth-sync';

/** True for expected request aborts or 401 session resets already handled by the auth layer. */
export function isIgnorableSessionOrAbortError(err: unknown): boolean {
  if (!err || typeof err !== 'object') return false;
  const candidate = err as { isAborted?: unknown; status?: unknown };
  return candidate.isAborted === true || candidate.status === 401;
}

/** Logs non-abort, non-401 API load failures so session resets stay noise-free. */
export function logStoreLoadError(message: string, err: unknown, warn = false): void {
  if (isIgnorableSessionOrAbortError(err)) return;
  if (warn) {
    console.warn(message, err);
  } else {
    console.error(message, err);
  }
}
const DEFAULT_REQUEST_TIMEOUT_MS = 25_000;
const HEAVY_REQUEST_TIMEOUT_MS = 120_000;

let unauthorizedHandler: ((reason?: string) => void) | null = null;
let activitySyncHandler: (() => void) | null = null;
let sessionAbortController = new AbortController();
const activeSessionXhrs = new Set<XMLHttpRequest>();

/** Elimina tokens heredados de versiones previas para evitar secretos en Web Storage. */
export function clearLegacyStoredAuthTokens(): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.removeItem(LEGACY_AUTH_TOKEN_KEY);
    }
    if (typeof sessionStorage !== 'undefined') {
      sessionStorage.removeItem(LEGACY_AUTH_TOKEN_KEY);
    }
  } catch {
    // ignore storage errors
  }
}

clearLegacyStoredAuthTokens();

function getCsrfTokenFromCookie(): string | null {
  if (typeof document === 'undefined') return null;
  const prefix = `${CSRF_COOKIE_NAME}=`;
  const parts = document.cookie.split(';');
  for (const rawPart of parts) {
    const part = rawPart.trim();
    if (part.startsWith(prefix)) {
      const val = part.slice(prefix.length).trim();
      if (!val) return null;
      try {
        return decodeURIComponent(val);
      } catch {
        return val;
      }
    }
  }
  return null;
}

export function hasClientSessionHint(): boolean {
  return Boolean(getCsrfTokenFromCookie());
}

export function notifyAuthSync(kind: 'login' | 'logout'): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(
        AUTH_SYNC_STORAGE_KEY,
        `${kind}:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`
      );
    }
  } catch {
    // ignore storage sync errors
  }
}

/** Cancela de inmediato todas las solicitudes API en curso al cerrar o invalidar sesión. */
export function abortPendingApiRequests(reason: string = 'session-reset'): void {
  try {
    sessionAbortController.abort(reason);
  } catch {
    sessionAbortController.abort();
  }
  sessionAbortController = new AbortController();

  for (const xhr of Array.from(activeSessionXhrs)) {
    try {
      xhr.abort();
    } catch {
      // ignore XHR abort errors
    }
  }
  activeSessionXhrs.clear();
}

export function setUnauthorizedHandler(handler: ((reason?: string) => void) | null): void {
  unauthorizedHandler = handler;
}

export function setActivitySyncHandler(handler: (() => void) | null): void {
  activitySyncHandler = handler;
}

export class ApiHttpError extends Error {
  status: number;
  isAborted: boolean;
  isNetworkError: boolean;
  constructor(
    status: number,
    message: string,
    opts?: { isAborted?: boolean; isNetworkError?: boolean }
  ) {
    super(message);
    this.name = 'ApiHttpError';
    this.status = status;
    this.isAborted = Boolean(opts?.isAborted);
    this.isNetworkError = Boolean(opts?.isNetworkError);
  }
}

function classifyApiHttpStatusMessage(status: number, rawMessage: string): string {
  const clean = rawMessage.trim();
  if (status === 401) {
    return clean || 'Tu sesión expiró o fue revocada. Inicia sesión nuevamente.';
  }
  if (status === 403) {
    return clean || 'No tienes permisos suficientes para realizar esta operación.';
  }
  if (status === 409) {
    return (
      clean ||
      'Conflicto de concurrencia o registro duplicado (409). Recarga la vista e intenta nuevamente.'
    );
  }
  if (status === 428) {
    return (
      clean ||
      'Se requiere verificación de versión (428). Recarga el registro e intenta nuevamente.'
    );
  }
  if (status === 429) {
    return (
      clean ||
      'Demasiadas solicitudes consecutivas (429). Espera unos segundos antes de reintentar.'
    );
  }
  if (status >= 500) {
    return clean || `Error interno temporal del servidor (${status}). Intenta nuevamente.`;
  }
  return clean || `Error de solicitud (${status}).`;
}

async function parseErrorMessage(res: Response, fallback: string): Promise<string> {
  const txt = (await res.text().catch(() => '')).trim();
  if (!txt) return `${fallback} (${res.status})`;
  try {
    const parsed = JSON.parse(txt);
    if (typeof parsed?.message === 'string') return parsed.message;
    if (typeof parsed?.error === 'string') return parsed.error;
  } catch {
    // plain text from Axum (StatusCode, String)
  }
  return txt;
}

async function throwApiError(res: Response, fallback: string): Promise<never> {
  const msg = classifyApiHttpStatusMessage(
    res.status,
    await parseErrorMessage(res, fallback)
  );
  throw new ApiHttpError(res.status, msg);
}

function isHeavyUploadUrl(urlStr: string): boolean {
  return (
    urlStr.includes('/orders/import') ||
    urlStr.includes('/orders/preview-import') ||
    urlStr.includes('/orders/commit-import') ||
    urlStr.includes('/sectors/import-kml') ||
    urlStr.includes('/sectors/import-docs-kml') ||
    urlStr.includes('/systems/detect-headers') ||
    urlStr.includes('/settings/backup/') ||
    urlStr.includes('/dashboard/export-excel') ||
    urlStr.includes('/checklists/inspections') ||
    urlStr.includes('/checklists/export-excel')
  );
}

async function executeResilientFetch(
  input: RequestInfo | URL,
  init?: RequestInit,
  options?: {
    skipCsrfHeader?: boolean;
    skipUnauthorizedHandler?: boolean;
    isBackgroundPoll?: boolean;
    errorFallback?: string;
  }
): Promise<Response> {
  const urlStr = typeof input === 'string' ? input : input.toString();
  const method = (init?.method || 'GET').toUpperCase();
  const headers = new Headers(init?.headers || {});
  if (options?.isBackgroundPoll && !headers.has('X-Ordexa-Background')) {
    headers.set('X-Ordexa-Background', '1');
  }
  if (
    !options?.skipCsrfHeader &&
    method !== 'GET' &&
    method !== 'HEAD' &&
    method !== 'OPTIONS'
  ) {
    const csrfToken = getCsrfTokenFromCookie();
    if (csrfToken && !headers.has('X-CSRF-Token')) {
      headers.set('X-CSRF-Token', csrfToken);
    }
  }

  const reqController = new AbortController();
  const activeSessionSignal = sessionAbortController.signal;
  let abortedBySession = activeSessionSignal.aborted;
  let abortedByTimeout = false;

  const onSessionAbort = () => {
    abortedBySession = true;
    reqController.abort();
  };
  const callerSignal = init?.signal;
  const onCallerAbort = () => {
    reqController.abort();
  };

  if (abortedBySession) {
    throw new ApiHttpError(0, 'Solicitud cancelada por cierre de sesión.', {
      isAborted: true,
    });
  }
  activeSessionSignal.addEventListener('abort', onSessionAbort, { once: true });
  if (callerSignal) {
    if (callerSignal.aborted) {
      activeSessionSignal.removeEventListener('abort', onSessionAbort);
      throw new ApiHttpError(0, 'Solicitud cancelada.', { isAborted: true });
    }
    callerSignal.addEventListener('abort', onCallerAbort, { once: true });
  }

  const timeoutMs = isHeavyUploadUrl(urlStr)
    ? HEAVY_REQUEST_TIMEOUT_MS
    : DEFAULT_REQUEST_TIMEOUT_MS;
  const timerId = window.setTimeout(() => {
    abortedByTimeout = true;
    reqController.abort();
  }, timeoutMs);

  let res: Response;
  try {
    res = await globalThis.fetch(input, {
      ...init,
      credentials: init?.credentials ?? 'include',
      headers,
      signal: reqController.signal,
    });
  } catch (err: any) {
    if (abortedBySession || (!abortedByTimeout && err?.name === 'AbortError')) {
      throw new ApiHttpError(0, 'Solicitud cancelada por cierre o cambio de sesión.', {
        isAborted: true,
      });
    }
    if (abortedByTimeout) {
      throw new ApiHttpError(
        408,
        'Tiempo de espera agotado al comunicar con el servidor. Intenta nuevamente.'
      );
    }
    const offlineMsg =
      typeof navigator !== 'undefined' && navigator.onLine === false
        ? 'Sin conexión a internet. Verifica tu red e intenta nuevamente.'
        : 'No se pudo conectar con el servidor de JANTRAR. Verifica tu conexión o intenta más tarde.';
    throw new ApiHttpError(0, offlineMsg, { isNetworkError: true });
  } finally {
    window.clearTimeout(timerId);
    activeSessionSignal.removeEventListener('abort', onSessionAbort);
    callerSignal?.removeEventListener('abort', onCallerAbort);
  }

  const isAuthAttempt =
    urlStr.includes('/auth/login') ||
    urlStr.includes('/auth/bootstrap') ||
    urlStr.includes('/health');

  if (res.status === 401 && !isAuthAttempt && !options?.skipUnauthorizedHandler) {
    const rawUnauthorizedMsg = (await res.clone().text().catch(() => '')).trim();
    let shouldInvalidateSession = true;
    if (urlStr.includes('/auth/change-password')) {
      const msg = rawUnauthorizedMsg.toLowerCase();
      // Solo cerrar sesión si el middleware rechazó la sesión; una clave actual incorrecta debe mostrarse en el formulario.
      shouldInvalidateSession =
        msg.includes('sesión') ||
        msg.includes('cookie') ||
        msg.includes('expirada') ||
        msg.includes('revocada');
    }
    if (shouldInvalidateSession) {
      clearLegacyStoredAuthTokens();
      abortPendingApiRequests('unauthorized');
      if (unauthorizedHandler) {
        unauthorizedHandler(classifyApiHttpStatusMessage(401, rawUnauthorizedMsg));
      }
    }
  }

  if (!res.ok) {
    await throwApiError(res, options?.errorFallback || 'Error al procesar la solicitud');
  }

  if (
    !options?.isBackgroundPoll &&
    !isAuthAttempt &&
    !urlStr.includes('/auth/logout') &&
    activitySyncHandler
  ) {
    activitySyncHandler();
  }

  return res;
}

async function fetch(
  input: RequestInfo | URL,
  init?: RequestInit,
  errorFallback?: string
): Promise<Response> {
  return executeResilientFetch(input, init, { errorFallback });
}

export async function checkHealth(): Promise<HealthResponse> {
  const res = await fetch(`${BASE_URL}/health`, undefined, 'Error al procesar la solicitud');
  return res.json();
}




export async function fetchBases(opts?: { signal?: AbortSignal }): Promise<Base[]> {
  const res = await fetch(
    `${BASE_URL}/bases`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error al obtener bases operativas'
  );
  return res.json();
}




export async function createBase(data: CreateBaseRequest): Promise<Base> {
  const res = await fetch(`${BASE_URL}/bases`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al crear base'
  );
  return res.json();
}




export async function updateBase(id: string, data: UpdateBaseRequest): Promise<Base> {
  const res = await fetch(`${BASE_URL}/bases/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al actualizar base'
  );
  return res.json();
}




export async function deleteBase(id: string): Promise<void> {
  await fetch(`${BASE_URL}/bases/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar base'
  );
}

export async function fetchJirehBaseMappings(): Promise<JirehBaseMappingView[]> {
  const res = await fetch(`${BASE_URL}/bases/jireh-mappings`, undefined, 'Error al obtener vinculaciones de bases de origen');
  return res.json();
}




export async function saveJirehBaseMapping(data: SaveJirehBaseMappingRequest): Promise<JirehBaseMappingView> {
  const res = await fetch(`${BASE_URL}/bases/jireh-mappings`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al vincular base de origen'
  );
  return res.json();
}




export async function unlinkJirehBaseMapping(id: string): Promise<void> {
  await fetch(`${BASE_URL}/bases/jireh-mappings/${id}/unlink`, {
    method: 'POST',
  },
    'Error al desvincular base'
  );
}

export async function deleteJirehBaseMapping(id: string): Promise<void> {
  await fetch(`${BASE_URL}/bases/jireh-mappings/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar sucursal detectada'
  );
}

export async function fetchStatuses(): Promise<MctTrackingStatus[]> {
  const res = await fetch(`${BASE_URL}/statuses`, undefined, 'Error al obtener situaciones MCT');
  return res.json();
}




export async function createStatus(data: CreateMctStatusPayload): Promise<MctTrackingStatus> {
  const res = await fetch(`${BASE_URL}/statuses`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al crear situación MCT'
  );
  return res.json();
}




export async function updateStatus(id: string, data: UpdateMctStatusPayload): Promise<MctTrackingStatus> {
  const res = await fetch(`${BASE_URL}/statuses/${id}`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al actualizar situación MCT'
  );
  return res.json();
}




export async function deleteStatus(id: string): Promise<void> {
  await fetch(`${BASE_URL}/statuses/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar situación MCT'
  );
}

export async function fetchOrderTypes(): Promise<OrderTypeConfig[]> {
  const res = await fetch(`${BASE_URL}/order-types`, undefined, 'Error al obtener tipos de orden');
  return res.json();
}




export async function updateOrderType(
  id: string,
  isEnseApplicable: boolean | { is_ense_applicable: boolean; description?: string },
  description?: string
): Promise<OrderTypeConfig> {
  const boolVal = typeof isEnseApplicable === 'boolean'
    ? isEnseApplicable
    : Boolean(isEnseApplicable?.is_ense_applicable);
  const descVal = typeof isEnseApplicable === 'object' && isEnseApplicable?.description
    ? isEnseApplicable.description
    : description;

  const res = await fetch(`${BASE_URL}/order-types/${id}`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      is_ense_applicable: boolVal,
      description: descVal || null,
    }),
  },
    'Error al actualizar tipo de orden'
  );


  return res.json();
}




export async function updateOrderTypeCategory(
  id: string,
  category: string | null
): Promise<OrderTypeConfig> {
  const res = await fetch(`${BASE_URL}/order-types/${id}/category`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      category: category && category !== 'SIN_CATEGORIA' ? category : null,
    }),
  },
    'Error al procesar la solicitud'
  );


  return res.json();
}

export async function updateOrderTypeUnifiedType(
  id: string,
  unifiedTypeName: string | null
): Promise<OrderTypeConfig> {
  const clean = unifiedTypeName?.trim() || null;
  const res = await fetch(
    `${BASE_URL}/order-types/${id}/unified-type`,
    {
      method: 'PUT',
      headers: {
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        unified_type_name: clean,
      }),
    },
    'Error al guardar el tipo unificado ORDEXA'
  );
  return res.json();
}

export async function deleteOrderType(id: string): Promise<void> {
  await fetch(`${BASE_URL}/order-types/${id}`, {
    method: 'DELETE',
  },
    'Error al procesar la solicitud'
  );
}

export async function batchDeleteOrderTypes(
  ids: string[]
): Promise<{ deleted_count: number; skipped_count: number }> {
  const res = await fetch(`${BASE_URL}/order-types/batch-delete`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ids }),
  },
    'Error al procesar la solicitud'
  );
  return res.json();
}

export async function purgeUnusedOrderTypes(): Promise<{ deleted_count: number; skipped_count: number }> {
  const res = await fetch(`${BASE_URL}/order-types/purge-unused`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
  },
    'Error al procesar la solicitud'
  );
  return res.json();
}



export async function fetchSubcategories(): Promise<OperationSubcategory[]> {
  const res = await fetch(`${BASE_URL}/order-types/subcategories`, undefined, 'Error al obtener subclasificaciones');
  return res.json();
}



export async function createSubcategory(payload: {
  code?: string;
  name: string;
  color?: string;
  description?: string;
}): Promise<OperationSubcategory> {
  const res = await fetch(`${BASE_URL}/order-types/subcategories`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al procesar la solicitud'
  );
  return res.json();
}



export async function updateSubcategory(
  id: string,
  payload: { code?: string; name?: string; color?: string; description?: string }
): Promise<OperationSubcategory> {
  const res = await fetch(`${BASE_URL}/order-types/subcategories/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al procesar la solicitud'
  );
  return res.json();
}



export async function deleteSubcategory(id: string): Promise<void> {
  await fetch(`${BASE_URL}/order-types/subcategories/${id}`, {
    method: 'DELETE',
  },
    'Error al procesar la solicitud'
  );
}


export async function fetchOrderCategoriesSummary(
  bases?: string[],
  baseMode?: string,
  base?: string,
  date_from?: string,
  date_to?: string,
  month?: string
): Promise<OrderCategorySummary[]> {
  const params = new URLSearchParams();
  if (bases && bases.length > 0) {
    params.set('bases', bases.join(','));
    if (baseMode) params.set('base_mode', baseMode);
  } else if (base && base !== 'TODAS') {
    params.set('base', base);
  }
  if (date_from) params.set('date_from', date_from);
  if (date_to) params.set('date_to', date_to);
  if (month) params.set('month', month);

  const query = params.toString();
  const url = `${BASE_URL}/orders/categories-summary${query ? `?${query}` : ''}`;
  const res = await fetch(url, undefined, 'Error al procesar la solicitud');
  return res.json();
}




function buildDashboardQuery(p: DashboardQueryParams): string {
  const params = new URLSearchParams();
  if (p.bases && p.bases.length > 0) {
    params.set('bases', p.bases.join(','));
    if (p.baseMode) params.set('base_mode', p.baseMode);
  } else if (p.base && p.base !== 'TODAS') {
    params.set('base', p.base);
  }
  if (p.limit) params.set('limit', p.limit.toString());
  if (p.category) params.set('category', p.category);
  if (p.date_from) params.set('date_from', p.date_from);
  if (p.date_to) params.set('date_to', p.date_to);
  if (p.month) params.set('month', p.month);
  return params.toString();
}

export async function fetchTopNeighborhoodsRepairs(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<TopNeighborhoodRepair[]> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/top-neighborhoods-repairs${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener top colonias en reparaciones'
  );
  return res.json();
}




export async function fetchTopOldestOrders(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<TopOldestOrder[]> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/top-oldest-orders${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener top órdenes más antiguas'
  );
  return res.json();
}




export async function fetchTopSubcategoryTypes(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<TopSubcategoryType[]> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/top-subcategory-types${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener top tipos de orden por subclasificación'
  );
  return res.json();
}



export async function fetchDashboardKpis(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<DashboardKpis> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/kpis${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener KPIs del dashboard'
  );
  return res.json();
}

export async function exportDashboardExcelFile(
  p: DashboardQueryParams
): Promise<{ blob: Blob; filename: string }> {
  const q = buildDashboardQuery(p);
  const res = await executeResilientFetch(
    `${BASE_URL}/dashboard/export-excel${q ? `?${q}` : ''}`,
    { method: 'GET' },
    { errorFallback: 'Error al generar el reporte estadístico en Excel' }
  );
  const disp = res.headers.get('content-disposition') || '';
  const match = disp.match(/filename="([^"]+)"/i);
  const filename =
    match?.[1] || `ordexa_estadistica_${new Date().toISOString().slice(0, 10)}.xlsx`;
  const blob = await res.blob();
  return { blob, filename };
}

export async function fetchDashboardGeneralStats(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<DashboardGeneralStats> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/general-stats${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener estadísticas generales del dashboard'
  );
  return res.json();
}

export async function fetchDashboardCategoriesStats(
  p: DashboardQueryParams,
  options?: { signal?: AbortSignal }
): Promise<DashboardCategoriesStats> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/categories-stats${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener estadísticas por categoría del dashboard'
  );
  return res.json();
}

export async function fetchDashboardZonesStats(
  p: DashboardQueryParams & {
    zone_mode?: 'colonia' | 'sector';
    status_scope?: 'ALL' | 'OPEN' | 'EXECUTED';
  },
  options?: { signal?: AbortSignal }
): Promise<DashboardZonesStatsResponse> {
  const qParams = new URLSearchParams(buildDashboardQuery(p));
  if (p.zone_mode) qParams.set('zone_mode', p.zone_mode);
  if (p.status_scope) qParams.set('status_scope', p.status_scope);
  const q = qParams.toString();
  const res = await fetch(
    `${BASE_URL}/dashboard/zones-stats${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener estadísticas por zonas y bases'
  );
  return res.json();
}

export async function fetchDashboardCustomerRecurrence(
  p: DashboardQueryParams & {
    include_canceled?: boolean;
    from_category?: string;
    from_categories?: string[];
    from_mode?: 'include' | 'exclude';
    to_category?: string;
    to_categories?: string[];
    to_mode?: 'include' | 'exclude';
    max_days?: number | null;
    early_addition_only?: boolean;
    early_addition_days?: number;
    search?: string;
  },
  options?: { signal?: AbortSignal }
): Promise<DashboardCustomerRecurrenceResponse> {
  const qParams = new URLSearchParams(buildDashboardQuery(p));
  if (p.include_canceled !== undefined) {
    qParams.set('include_canceled', p.include_canceled ? 'true' : 'false');
  }
  if (p.from_categories && p.from_categories.length > 0) {
    qParams.set('from_categories', p.from_categories.join(','));
    if (p.from_mode) qParams.set('from_mode', p.from_mode);
  } else if (p.from_category && p.from_category !== 'ALL') {
    qParams.set('from_category', p.from_category);
  }
  if (p.to_categories && p.to_categories.length > 0) {
    qParams.set('to_categories', p.to_categories.join(','));
    if (p.to_mode) qParams.set('to_mode', p.to_mode);
  } else if (p.to_category && p.to_category !== 'ALL') {
    qParams.set('to_category', p.to_category);
  }
  if (p.max_days !== undefined && p.max_days !== null) {
    qParams.set('max_days', String(p.max_days));
  }
  if (p.early_addition_only !== undefined) {
    qParams.set('early_addition_only', p.early_addition_only ? 'true' : 'false');
  }
  if (p.early_addition_days !== undefined) {
    qParams.set('early_addition_days', String(p.early_addition_days));
  }
  if (p.search && p.search.trim()) {
    qParams.set('search', p.search.trim());
  }
  const q = qParams.toString();
  const res = await fetch(
    `${BASE_URL}/dashboard/customer-recurrence${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener reincidencia y secuencia de clientes'
  );
  return res.json();
}

export async function updateOrderWarrantyAudit(
  orderId: string,
  auditStatus: WarrantyAuditStatus | string,
  notes?: string | null,
  expectedVersion?: number
): Promise<WarrantyAuditUpdateResult> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}/warranty-audit`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      audit_status: auditStatus,
      notes: notes?.trim() ? notes.trim() : null,
      expected_version: expectedVersion,
    }),
  },
    'Error actualizando auditoría de garantía'
  );
  return res.json();
}

export async function fetchDashboardTechniciansProductivity(
  params: {
    month?: string;
    date_from?: string;
    date_to?: string;
    bases?: string[];
    baseMode?: 'include' | 'exclude';
    base?: string;
    contractor_id?: string;
    contractors?: string[];
    contractor_mode?: 'include' | 'exclude';
    technician_id?: string;
    technicians?: string[];
    technician_mode?: 'include' | 'exclude';
    category?: string;
    categories?: string[];
    category_mode?: 'include' | 'exclude';
    only_with_activity?: boolean;
  },
  options?: { signal?: AbortSignal }
): Promise<DashboardTechniciansProductivityResponse> {
  const qParams = new URLSearchParams();
  if (params.month) qParams.set('month', params.month);
  if (params.date_from) qParams.set('date_from', params.date_from);
  if (params.date_to) qParams.set('date_to', params.date_to);
  if (params.bases && params.bases.length > 0) {
    qParams.set('bases', params.bases.join(','));
    if (params.baseMode) qParams.set('base_mode', params.baseMode);
  } else if (params.base && params.base !== 'TODAS') {
    qParams.set('base', params.base);
  }
  if (params.contractors && params.contractors.length > 0) {
    qParams.set('contractors', params.contractors.join(','));
    if (params.contractor_mode) qParams.set('contractor_mode', params.contractor_mode);
  } else if (params.contractor_id) {
    qParams.set('contractor_id', params.contractor_id);
  }
  if (params.technicians && params.technicians.length > 0) {
    qParams.set('technicians', params.technicians.join(','));
    if (params.technician_mode) qParams.set('technician_mode', params.technician_mode);
  } else if (params.technician_id) {
    qParams.set('technician_id', params.technician_id);
  }
  if (params.categories && params.categories.length > 0) {
    qParams.set('categories', params.categories.join(','));
    if (params.category_mode) qParams.set('category_mode', params.category_mode);
  } else if (params.category && params.category !== 'ALL') {
    qParams.set('category', params.category);
  }
  if (params.only_with_activity !== undefined) {
    qParams.set('only_with_activity', params.only_with_activity ? 'true' : 'false');
  }

  const q = qParams.toString();
  const res = await fetch(
    `${BASE_URL}/dashboard/technicians-productivity${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener productividad de técnicos'
  );
  return res.json();
}

export async function fetchTechnicianDayOrders(params: {
  technician_id: string;
  date_from?: string;
  date_to?: string;
  month?: string;
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  base?: string;
  category?: string;
  categories?: string[];
  category_mode?: 'include' | 'exclude';
}): Promise<TechnicianDayOrderDetail[]> {
  const qParams = new URLSearchParams();
  qParams.set('technician_id', params.technician_id);
  if (params.date_from) qParams.set('date_from', params.date_from);
  if (params.date_to) qParams.set('date_to', params.date_to);
  if (params.month) qParams.set('month', params.month);
  if (params.bases && params.bases.length > 0) {
    qParams.set('bases', params.bases.join(','));
    if (params.baseMode) qParams.set('base_mode', params.baseMode);
  } else if (params.base && params.base !== 'TODAS') {
    qParams.set('base', params.base);
  }
  if (params.categories && params.categories.length > 0) {
    qParams.set('categories', params.categories.join(','));
    if (params.category_mode) qParams.set('category_mode', params.category_mode);
  } else if (params.category && params.category !== 'ALL') {
    qParams.set('category', params.category);
  }

  const res = await fetch(`${BASE_URL}/dashboard/technician-day-orders?${qParams.toString()}`, undefined, 'Error al consultar detalle del día del técnico');
  return res.json();
}

export async function discardTechnicianRouteHistory(routeHistoryId: string): Promise<void> {
  await fetch(`${BASE_URL}/dashboard/technician-route-history/${routeHistoryId}`, {
    method: 'DELETE',
  },
    'Error al descartar registro de ruta'
  );
}

export async function justifyTechnicianDayShortage(payload: {
  technician_id: string;
  work_date: string;
  justified: boolean;
  note?: string;
}): Promise<void> {
  await fetch(`${BASE_URL}/dashboard/technician-day-shortage`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al actualizar justificación de meta'
  );
}



export async function fetchAvailableMonths(
  p: DashboardQueryParams = {},
  options?: { signal?: AbortSignal }
): Promise<AvailableMonth[]> {
  const q = buildDashboardQuery(p);
  const res = await fetch(
    `${BASE_URL}/dashboard/available-months${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener meses disponibles'
  );
  return res.json();
}




export async function fetchDashboardOrdersDrilldown(params: {
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  base?: string;
  exact_base?: string;
  colonia?: string;
  sector?: string;
  order_type?: string;
  category?: string;
  status_scope?: 'ALL' | 'OPEN' | 'PENDING' | 'SCHEDULED' | 'EXECUTED' | 'CANCELED';
  date_from?: string;
  date_to?: string;
  month?: string;
  limit?: number;
}): Promise<DashboardDrilldownOrder[]> {
  const qParams = new URLSearchParams();
  if (params.bases && params.bases.length > 0) {
    qParams.set('bases', params.bases.join(','));
    if (params.baseMode) qParams.set('base_mode', params.baseMode);
  } else if (params.base && params.base !== 'TODAS') {
    qParams.set('base', params.base);
  }
  if (params.exact_base) qParams.set('exact_base', params.exact_base);
  if (params.colonia) qParams.set('colonia', params.colonia);
  if (params.sector) qParams.set('sector', params.sector);
  if (params.order_type) qParams.set('order_type', params.order_type);
  if (params.category) qParams.set('category', params.category);
  if (params.status_scope) qParams.set('status_scope', params.status_scope);
  if (params.date_from) qParams.set('date_from', params.date_from);
  if (params.date_to) qParams.set('date_to', params.date_to);
  if (params.month) qParams.set('month', params.month);
  if (params.limit) qParams.set('limit', params.limit.toString());

  const q = qParams.toString();
  const res = await fetch(`${BASE_URL}/dashboard/orders-drilldown${q ? `?${q}` : ''}`, undefined, 'Error al consultar drilldown de órdenes');
  return res.json();
}




export async function fetchDashboardSettings(): Promise<DashboardSettings> {
  const res = await fetch(`${BASE_URL}/settings/dashboard`, undefined, 'Error al obtener configuración de dashboard');
  return res.json();
}




export async function updateDashboardSettings(payload: UpdateDashboardSettingsRequest): Promise<DashboardSettings> {
  const res = await fetch(`${BASE_URL}/settings/dashboard`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al guardar configuración de dashboard'
  );
  return res.json();
}




export async function fetchTechnicians(options?: {
  includeAssistants?: boolean;
  includeInactive?: boolean;
}): Promise<Technician[]> {
  const params = new URLSearchParams();
  if (options?.includeAssistants) params.set('include_assistants', 'true');
  if (options?.includeInactive) params.set('include_inactive', 'true');
  const qs = params.toString() ? `?${params.toString()}` : '';
  const res = await fetch(`${BASE_URL}/technicians${qs}`, undefined, 'Error al obtener técnicos');
  return res.json();
}




export async function createTechnician(data: {
  full_name: string;
  code?: string;
  base_id?: string | null;
  contractor_id?: string;
  phone?: string;
  crew_role?: import('./types').TechnicianCrewRole;
  default_category_code?: string | null;
}): Promise<Technician> {
  const res = await fetch(`${BASE_URL}/technicians`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al crear técnico'
  );

  return res.json();
}




export async function deleteTechnician(id: string): Promise<void> {
  await fetch(`${BASE_URL}/technicians/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar técnico'
  );
}

export async function fetchTechnicianDependencies(id: string): Promise<TechnicianDependenciesReport> {
  const res = await fetch(
    `${BASE_URL}/technicians/${id}/dependencies`,
    undefined,
    'Error al consultar los vínculos operativos del técnico'
  );
  return res.json();
}

export async function syncTechnicianJirehLinks(id: string): Promise<SyncTechJirehLinksResponse> {
  const res = await fetch(
    `${BASE_URL}/technicians/${id}/sync-jireh-links`,
    { method: 'POST' },
    'Error al limpiar vínculos JIREH residuales'
  );
  return res.json();
}

export async function governanceDeleteTechnician(
  id: string,
  payload: { reason: string; confirm_password: string }
): Promise<GovernanceDeleteTechnicianResponse> {
  const res = await fetch(
    `${BASE_URL}/technicians/${id}/governance-delete`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error al ejecutar eliminación definitiva por Gobernanza'
  );
  return res.json();
}

export async function updateTechnician(
  id: string,
  data: {
    full_name: string;
    code: string;
    contractor_id: string;
    base_id?: string | null;
    clear_base?: boolean;
    phone?: string;
    crew_role?: import('./types').TechnicianCrewRole;
    default_category_code?: string | null;
  }
): Promise<Technician> {
  const res = await fetch(`${BASE_URL}/technicians/${id}`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al actualizar técnico'
  );

  return res.json();
}

export async function unlinkTechnicianBase(id: string): Promise<Technician> {
  const res = await fetch(
    `${BASE_URL}/technicians/${id}/unlink-base`,
    {
      method: 'POST',
    },
    'Error al desvincular técnico de su base'
  );

  return res.json();
}

export async function setTechnicianActiveStatus(
  id: string,
  isActive: boolean,
  observation: string
): Promise<Technician> {
  const res = await fetch(
    `${BASE_URL}/technicians/${id}/status`,
    {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        is_active: isActive,
        observation,
      }),
    },
    isActive ? 'Error al activar técnico' : 'Error al desactivar técnico'
  );
  return res.json();
}

async function readXlsxDownloadResponse(
  res: Response,
  fallbackPrefix: string
): Promise<{ blob: Blob; filename: string }> {
  const disp = res.headers.get('content-disposition') || '';
  const match = disp.match(/filename="([^"]+)"/i);
  const filename =
    match?.[1] || `${fallbackPrefix}_${new Date().toISOString().slice(0, 10)}.xlsx`;
  const blob = await res.blob();
  return { blob, filename };
}

export async function exportTechniciansCatalogExcelFile(params: {
  search?: string;
  crewRole?: 'ALL' | 'LIDER' | 'AUXILIAR';
  status?: 'ALL' | 'ACTIVE' | 'INACTIVE';
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  companies?: string[];
  companyMode?: 'include' | 'exclude';
} = {}): Promise<{ blob: Blob; filename: string }> {
  const q = new URLSearchParams();
  if (params.search?.trim()) q.set('search', params.search.trim());
  if (params.crewRole && params.crewRole !== 'ALL') q.set('crew_role', params.crewRole);
  if (params.status && params.status !== 'ALL') q.set('status', params.status);
  if (params.bases && params.bases.length > 0) q.set('bases', params.bases.join(','));
  if (params.baseMode) q.set('base_mode', params.baseMode);
  if (params.companies && params.companies.length > 0) q.set('companies', params.companies.join(','));
  if (params.companyMode) q.set('company_mode', params.companyMode);
  q.set('tz_offset_minutes', String(-new Date().getTimezoneOffset()));
  const qs = q.toString();
  const res = await executeResilientFetch(
    `${BASE_URL}/technicians/export-excel${qs ? `?${qs}` : ''}`,
    { method: 'GET' },
    { errorFallback: 'Error al exportar catálogo de técnicos a Excel' }
  );
  return readXlsxDownloadResponse(res, 'ordexa_catalogo_tecnicos');
}

export async function fetchTechniciansDailyAvailability(date?: string): Promise<TechnicianDailyAvailability[]> {
  const q = date ? `?date=${encodeURIComponent(date)}` : '';
  const res = await fetch(`${BASE_URL}/technicians/daily-availability${q}`, undefined, 'Error al obtener disponibilidad diaria de técnicos');
  return res.json();
}

export async function setTechnicianDailyRole(
  technicianId: string,
  workDate: string,
  categoryCode: string | null
): Promise<TechnicianDailyAvailability> {
  const res = await fetch(`${BASE_URL}/technicians/${technicianId}/daily-role`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      work_date: workDate,
      category_code: categoryCode,
    }),
  },
    'Error al actualizar turno diario del técnico'
  );
  return res.json();
}




export async function fetchJirehTechnicianMappings(): Promise<JirehTechnicianMappingView[]> {
  const res = await fetch(`${BASE_URL}/technicians/jireh-mappings`, undefined, 'Error al obtener vinculaciones de origen');
  return res.json();
}




export async function saveJirehTechnicianMapping(data: {
  jireh_tech_name: string;
  technician_id: string;
}): Promise<void> {
  await fetch(`${BASE_URL}/technicians/jireh-mappings`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al guardar vinculación'
  );
}

export async function deleteJirehTechnicianMapping(id: string): Promise<void> {
  await fetch(`${BASE_URL}/technicians/jireh-mappings/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar vinculación'
  );
}

export async function fetchCompanies(): Promise<Company[]> {
  const res = await fetch(`${BASE_URL}/companies`, undefined, 'Error al obtener empresas');
  return res.json();
}




export async function createCompany(data: {
  name: string;
  allow_mixed_categories?: boolean;
  allow_mct_exceptions?: boolean;
  default_daily_limit?: number | null;
  warranty_category_codes?: string[];
  category_limits?: ContractorCategoryLimitInput[];
  quota_groups?: ContractorQuotaGroupInput[];
}): Promise<Company> {
  const res = await fetch(`${BASE_URL}/companies`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(data),
  },
    'Error al crear empresa'
  );

  return res.json();
}

export async function updateCompanyRules(
  id: string,
  data: {
    name?: string;
    allow_mixed_categories: boolean;
    allow_mct_exceptions: boolean;
    default_daily_limit?: number | null;
    warranty_category_codes?: string[];
    category_limits: ContractorCategoryLimitInput[];
    quota_groups?: ContractorQuotaGroupInput[];
  }
): Promise<Company> {
  const res = await fetch(`${BASE_URL}/companies/${id}/rules`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al actualizar reglas de empresa'
  );

  return res.json();
}




export async function deleteCompany(id: string): Promise<void> {
  await fetch(`${BASE_URL}/companies/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar empresa'
  );
}

export async function fetchOrders(
  params: {
    base?: string;
    bases?: string[];
    baseMode?: 'include' | 'exclude';
    status?: string;
    mctStatuses?: string[];
    mctStatusMode?: 'include' | 'exclude';
    orderType?: string;
    orderTypes?: string[];
    orderTypeMode?: 'include' | 'exclude';
    technicianId?: string;
    technicians?: string[];
    technicianMode?: 'include' | 'exclude';
    companyId?: string;
    companies?: string[];
    companyMode?: 'include' | 'exclude';
    sectorId?: string;
    sector?: string;
    sectors?: string[];
    sectorMode?: 'include' | 'exclude';
    scheduledDate?: string;
    search?: string;
    notesSearch?: string;
    hasNotes?: string;
    orderReason?: string;
    planName?: string;
    equipmentSearch?: string;
    tab?: string;
    antiquity?: string;
    antiquities?: string[];
    antiquityMode?: 'include' | 'exclude';
    sortBy?: string;
    sourceSystem?: string;
    sourceSystems?: string[];
    sourceSystemMode?: 'include' | 'exclude';
    priorities?: string[];
    priorityMode?: 'include' | 'exclude';
    techAudit?: string;
    techAudits?: string[];
    techAuditMode?: 'include' | 'exclude';
    date_from?: string;
    date_to?: string;
    month?: string;
    page?: number;
    limit?: number;
  } = {},
  options?: { signal?: AbortSignal }
): Promise<PaginatedOrders> {
  const query = new URLSearchParams();
  if (params.base && params.base !== 'TODAS') query.set('base', params.base);
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  }
  if (params.status && params.status !== 'TODAS') query.set('status', params.status);
  if (params.mctStatuses && params.mctStatuses.length > 0) {
    query.set('mct_statuses', params.mctStatuses.join(','));
    if (params.mctStatusMode) query.set('mct_status_mode', params.mctStatusMode);
  }
  if (params.orderType && params.orderType !== 'TODAS') query.set('order_type', params.orderType);
  if (params.orderTypes && params.orderTypes.length > 0) {
    query.set('order_types', params.orderTypes.join(','));
    if (params.orderTypeMode) query.set('order_type_mode', params.orderTypeMode);
  }
  if (params.technicianId && params.technicianId !== 'TODOS') query.set('technician_id', params.technicianId);
  if (params.technicians && params.technicians.length > 0) {
    query.set('technicians', params.technicians.join(','));
    if (params.technicianMode) query.set('technician_mode', params.technicianMode);
  }
  if (params.companyId && params.companyId !== 'TODAS') query.set('company_id', params.companyId);
  if (params.companies && params.companies.length > 0) {
    query.set('companies', params.companies.join(','));
    if (params.companyMode) query.set('company_mode', params.companyMode);
  }
  if (params.sectorId && params.sectorId !== 'TODOS') query.set('sector_id', params.sectorId);
  if (params.sector && params.sector !== 'TODOS') query.set('sector', params.sector);
  if (params.sectors && params.sectors.length > 0) {
    query.set('sectors', params.sectors.join(','));
    if (params.sectorMode) query.set('sector_mode', params.sectorMode);
  }
  if (params.scheduledDate) query.set('scheduled_date', params.scheduledDate);
  if (params.search) query.set('search', params.search);
  if (params.notesSearch) query.set('notes_search', params.notesSearch);
  if (params.hasNotes && params.hasNotes !== 'all') query.set('has_notes', params.hasNotes);
  if (params.orderReason) query.set('order_reason', params.orderReason);
  if (params.planName) query.set('plan_name', params.planName);
  if (params.equipmentSearch) query.set('equipment_search', params.equipmentSearch);
  if (params.tab) query.set('tab', params.tab);
  if (params.antiquity && params.antiquity !== 'TODAS') query.set('antiquity', params.antiquity);
  if (params.antiquities && params.antiquities.length > 0) {
    query.set('antiquities', params.antiquities.join(','));
    if (params.antiquityMode) query.set('antiquity_mode', params.antiquityMode);
  }
  if (params.sortBy) query.set('sort_by', params.sortBy);
  if (params.sourceSystems && params.sourceSystems.length > 0) {
    query.set('source_systems', params.sourceSystems.join(','));
    if (params.sourceSystemMode) query.set('source_system_mode', params.sourceSystemMode);
  } else if (params.sourceSystem && params.sourceSystem !== 'TODOS') {
    query.set('source_system', params.sourceSystem);
  }
  if (params.priorities && params.priorities.length > 0) {
    query.set('priorities', params.priorities.join(','));
    if (params.priorityMode) query.set('priority_mode', params.priorityMode);
  }
  if (params.techAudits && params.techAudits.length > 0) {
    query.set('tech_audits', params.techAudits.join(','));
    if (params.techAuditMode) query.set('tech_audit_mode', params.techAuditMode);
  } else if (params.techAudit && params.techAudit !== 'ALL') {
    query.set('tech_audit', params.techAudit);
  }
  if (params.date_from) query.set('date_from', params.date_from);
  if (params.date_to) query.set('date_to', params.date_to);
  if (params.month) query.set('month', params.month);
  if (params.page) query.set('page', params.page.toString());
  if (params.limit) query.set('limit', params.limit.toString());

  const res = await fetch(
    `${BASE_URL}/orders?${query.toString()}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al listar órdenes'
  );
  return res.json();
}

export function buildFieldVisibilityQuery(params: FieldVisibilityFilterParams = {}): string {
  const query = new URLSearchParams();
  if (params.base && params.base !== 'TODAS') query.set('base', params.base);
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  }
  if (params.orderTypes && params.orderTypes.length > 0) {
    query.set('order_types', params.orderTypes.join(','));
    if (params.orderTypeMode) query.set('order_type_mode', params.orderTypeMode);
  }
  if (params.technicians && params.technicians.length > 0) {
    query.set('technicians', params.technicians.join(','));
    if (params.technicianMode) query.set('technician_mode', params.technicianMode);
  }
  if (params.companies && params.companies.length > 0) {
    query.set('companies', params.companies.join(','));
    if (params.companyMode) query.set('company_mode', params.companyMode);
  }
  if (params.sectors && params.sectors.length > 0) {
    query.set('sectors', params.sectors.join(','));
    if (params.sectorMode) query.set('sector_mode', params.sectorMode);
  }
  if (params.mctStatuses && params.mctStatuses.length > 0) {
    query.set('mct_statuses', params.mctStatuses.join(','));
    if (params.mctStatusMode) query.set('mct_status_mode', params.mctStatusMode);
  }
  if (params.sourceSystems && params.sourceSystems.length > 0) {
    query.set('source_systems', params.sourceSystems.join(','));
    if (params.sourceSystemMode) query.set('source_system_mode', params.sourceSystemMode);
  }
  if (params.scheduledDate) query.set('scheduled_date', params.scheduledDate);
  if (params.schedFrom) query.set('sched_from', params.schedFrom);
  if (params.schedTo) query.set('sched_to', params.schedTo);
  if (params.search && params.search.trim()) query.set('search', params.search.trim());
  if (typeof params.tzOffsetMinutes === 'number' && Number.isFinite(params.tzOffsetMinutes)) {
    query.set('tz_offset_minutes', String(Math.trunc(params.tzOffsetMinutes)));
  }
  return query.toString();
}

export async function fetchFieldVisibility(
  params: FieldVisibilityFilterParams = {},
  options?: { signal?: AbortSignal }
): Promise<FieldVisibilityResponse> {
  const q = buildFieldVisibilityQuery(params);
  const res = await fetch(
    `${BASE_URL}/orders/field-visibility${q ? `?${q}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al consultar asignaciones de Visibilidad en Campo'
  );
  return res.json();
}

export async function exportFieldVisibilityExcelFile(
  params: FieldVisibilityFilterParams = {},
  options?: { signal?: AbortSignal }
): Promise<{ blob: Blob; filename: string }> {
  const q = buildFieldVisibilityQuery(params);
  const res = await executeResilientFetch(
    `${BASE_URL}/orders/field-visibility/export-excel${q ? `?${q}` : ''}`,
    { method: 'GET', signal: options?.signal },
    { errorFallback: 'Error al exportar Visibilidad en Campo a Excel' }
  );
  return readXlsxDownloadResponse(res, 'ordexa_visibilidad_campo');
}




export async function batchScheduleOrders(payload: BatchScheduleRequest): Promise<BatchScheduleResponse> {
  const res = await fetch(`${BASE_URL}/orders/batch-schedule`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
  },
    'Error al programar lote'
  );


  return res.json();
}




export async function batchUnassignOrders(payload: BatchUnassignRequest): Promise<BatchUnassignResponse> {
  const res = await fetch(`${BASE_URL}/orders/batch-unassign`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
  },
    'Error al desasignar lote'
  );


  return res.json();
}




export async function batchExcludeFromEnse(
  orderIds: string[],
  reason: string,
  exclude: boolean,
  expectedVersions?: Record<string, number>
): Promise<{ success: boolean; updated_count: number; exclude: boolean }> {
  const res = await fetch(`${BASE_URL}/orders/batch-exclude-ense`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      order_ids: orderIds,
      reason,
      exclude,
      ...(expectedVersions ? { expected_versions: expectedVersions } : {}),
    }),
  },
    'Error al trasladar órdenes'
  );


  return res.json();
}




export async function deleteOrder(
  orderId: string,
  expectedVersion?: number
): Promise<{ success: boolean; deleted_count: number }> {
  const params = new URLSearchParams();
  if (expectedVersion !== undefined) {
    params.set('expected_version', String(expectedVersion));
  }
  const qs = params.toString();
  const res = await fetch(`${BASE_URL}/orders/${orderId}${qs ? `?${qs}` : ''}`, {
    method: 'DELETE',
  },
    'Error al eliminar orden'
  );


  return res.json();
}



export async function batchDeleteOrders(
  orderIds: string[],
  expectedVersions?: Record<string, number>
): Promise<BatchDeleteOrdersResponse> {
  const res = await fetch(`${BASE_URL}/orders/batch-delete`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      order_ids: orderIds,
      expected_versions: expectedVersions,
    }),
  },
    'Error al eliminar órdenes por lote'
  );


  return res.json();
}



export async function deleteAllExcludedOrders(
  expectedCount: number,
  expectedSnapshotHash: string
): Promise<BatchDeleteOrdersResponse> {
  const res = await fetch(`${BASE_URL}/orders/delete-all-excluded`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      expected_count: expectedCount,
      expected_snapshot_hash: expectedSnapshotHash,
    }),
  },
    'Error al eliminar órdenes en Fuera de Área'
  );


  return res.json();
}



export async function fetchOrderById(orderId: string): Promise<WorkOrder> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}`, undefined, 'Error al consultar la ficha de la orden');
  return res.json();
}



export async function fetchOrderLogs(orderId: string): Promise<WorkOrderLog[]> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}/logs`, undefined, 'Error al consultar historial de la orden');
  return res.json();
}

export async function fetchOrderLogsSummary(orderId: string): Promise<OrderLogsSummary> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}/summary`, undefined, 'Error al consultar resumen operativo de la orden');
  return res.json();
}




export async function addOrderLog(orderId: string, payload: AddLogRequest): Promise<WorkOrderLog> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}/logs`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
  },
    'Error al registrar gestión'
  );


  return res.json();
}




export async function uploadJirehExcel(file: File, systemCode?: string): Promise<ImportSummary> {
  const formData = new FormData();
  formData.append('file', file);
  if (systemCode && systemCode !== 'AUTO') {
    formData.append('system_code', systemCode);
  }

  const res = await fetch(`${BASE_URL}/orders/import`, {
    method: 'POST',
    body: formData,
  },
    'Error al subir archivo'
  );


  return res.json();
}




export async function previewImportOrders(
  file: File,
  systemCode?: string,
  onUploadProgress?: (loaded: number, total: number) => void
): Promise<ImportPreviewResponse> {
  const formData = new FormData();
  formData.append('file', file);
  if (systemCode && systemCode !== 'AUTO') {
    formData.append('system_code', systemCode);
  }

  if (!onUploadProgress) {
    const res = await fetch(`${BASE_URL}/orders/preview-import`, {
      method: 'POST',
      body: formData,
    },
      'Error al analizar archivo'
    );
    return res.json();
  }

  return new Promise<ImportPreviewResponse>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    activeSessionXhrs.add(xhr);
    xhr.timeout = HEAVY_REQUEST_TIMEOUT_MS;
    xhr.withCredentials = true;
    xhr.open('POST', `${BASE_URL}/orders/preview-import`);
    const csrfToken = getCsrfTokenFromCookie();
    if (csrfToken) {
      xhr.setRequestHeader('X-CSRF-Token', csrfToken);
    }
    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable) {
        onUploadProgress(ev.loaded, ev.total);
      }
    };
    xhr.onload = () => {
      activeSessionXhrs.delete(xhr);
      if (xhr.status === 401) {
        clearLegacyStoredAuthTokens();
        abortPendingApiRequests('unauthorized');
        unauthorizedHandler?.();
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          resolve(JSON.parse(xhr.responseText));
        } catch {
          reject(new ApiHttpError(500, 'Respuesta inválida del servidor al analizar el archivo'));
        }
      } else {
        let msg = xhr.responseText || `Error al analizar archivo (${xhr.status})`;
        try {
          const parsed = JSON.parse(msg);
          if (typeof parsed?.message === 'string') msg = parsed.message;
          else if (typeof parsed?.error === 'string') msg = parsed.error;
        } catch {
          // plain text error response
        }
        reject(new ApiHttpError(xhr.status, classifyApiHttpStatusMessage(xhr.status, msg)));
      }
    };
    xhr.onerror = () => {
      activeSessionXhrs.delete(xhr);
      reject(
        new ApiHttpError(0, 'Error de red al subir el archivo al servidor.', {
          isNetworkError: true,
        })
      );
    };
    xhr.ontimeout = () => {
      activeSessionXhrs.delete(xhr);
      reject(
        new ApiHttpError(
          408,
          'Tiempo de espera agotado analizando el archivo Excel. Intenta nuevamente.'
        )
      );
    };
    xhr.onabort = () => {
      activeSessionXhrs.delete(xhr);
      reject(
        new ApiHttpError(0, 'Análisis de archivo cancelado.', {
          isAborted: true,
        })
      );
    };
    xhr.send(formData);
  });
}

export interface CommitBatchMetadata {
  record_batch?: boolean;
  batch_total_records?: number;
  batch_new_records?: number;
  batch_updated_records?: number;
  batch_error_count?: number;
  batch_source_system?: string;
}

export async function commitImportOrders(
  fileName: string,
  orders: ParsedJirehOrderRaw[],
  batchMeta?: CommitBatchMetadata
): Promise<ImportSummary> {
  const res = await fetch(`${BASE_URL}/orders/commit-import`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      file_name: fileName,
      orders,
      ...(batchMeta ?? {}),
    }),
  },
    'Error al confirmar importación'
  );


  return res.json();
}




export async function fetchLastSweep(): Promise<LastSweepInfo | null> {
  const res = await fetch(`${BASE_URL}/orders/last-sweep`, undefined, 'Error al obtener último barrido');
  return res.json();
}




export async function excludePreviewOrders(
  orders: ParsedJirehOrderRaw[],
  reason: string,
  expectedVersions: Record<string, number> = {}
): Promise<{ success: boolean; moved_count: number }> {
  const res = await fetch(`${BASE_URL}/orders/exclude-preview`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      orders,
      reason,
      expected_versions: expectedVersions,
    }),
  },
    'Error al trasladar órdenes a Fuera de Área'
  );


  return res.json();
}

export async function requestExcludePreviewOrders(
  orders: ParsedJirehOrderRaw[],
  reason: string,
  expectedVersions: Record<string, number> = {}
): Promise<CreateOutsideEnseRequestResponse> {
  const res = await fetch(`${BASE_URL}/orders/request-exclude-preview`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      orders,
      reason,
      expected_versions: expectedVersions,
    }),
  },
    'Error al enviar solicitud Fuera de Área'
  );


  return res.json();
}

export async function fetchOutsideEnseRequests(params: {
  status?: string;
  search?: string;
  mineOnly?: boolean;
  limit?: number;
} = {}): Promise<OutsideEnseRequestsListResponse> {
  const query = new URLSearchParams();
  if (params.status) query.set('status', params.status);
  if (params.search && params.search.trim()) query.set('search', params.search.trim());
  if (params.mineOnly) query.set('mine_only', 'true');
  if (params.limit) query.set('limit', String(params.limit));

  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests?${query.toString()}`, undefined, 'Error al consultar solicitudes Fuera de Área');
  return res.json();
}

export async function createOutsideEnseRequests(
  orderIds: string[],
  reason: string,
  expectedVersions?: Record<string, number>
): Promise<CreateOutsideEnseRequestResponse> {
  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      order_ids: orderIds,
      reason,
      expected_versions: expectedVersions,
    }),
  },
    'Error al enviar solicitud Fuera de Área'
  );
  return res.json();
}

async function reviewOutsideEnseRequest(
  requestId: string,
  action: 'approve' | 'reject',
  note?: string,
  expectedOrderVersion?: number
): Promise<{ success: boolean; processed_count: number; decision: string }> {
  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests/${requestId}/${action}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      note: note || null,
      expected_order_version: expectedOrderVersion,
    }),
  },
    'Error al procesar solicitud Fuera de Área'
  );
  return res.json();
}

export async function approveOutsideEnseRequest(
  requestId: string,
  note?: string,
  expectedOrderVersion?: number
): Promise<{ success: boolean; processed_count: number; decision: string }> {
  return reviewOutsideEnseRequest(requestId, 'approve', note, expectedOrderVersion);
}

export async function rejectOutsideEnseRequest(
  requestId: string,
  note: string,
  expectedOrderVersion?: number
): Promise<{ success: boolean; processed_count: number; decision: string }> {
  return reviewOutsideEnseRequest(requestId, 'reject', note, expectedOrderVersion);
}

export async function batchReviewOutsideEnseRequests(
  requestIds: string[],
  decision: 'APPROVE' | 'REJECT',
  note?: string,
  expectedOrderVersions?: Record<string, number>
): Promise<{ success: boolean; processed_count: number; decision: string }> {
  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests/batch-review`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      request_ids: requestIds,
      decision,
      note: note || null,
      expected_order_versions: expectedOrderVersions,
    }),
  },
    'Error al revisar lote de solicitudes'
  );
  return res.json();
}

export async function cancelOutsideEnseRequest(requestId: string): Promise<{ success: boolean }> {
  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests/${requestId}/cancel`, {
    method: 'POST',
  },
    'Error al cancelar solicitud'
  );
  return res.json();
}

export async function acknowledgeOutsideEnseDecisions(
  requestIds: string[] = []
): Promise<{ success: boolean; updated_count: number }> {
  const res = await fetch(`${BASE_URL}/orders/outside-ense-requests/acknowledge`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ request_ids: requestIds }),
  },
    'Error al marcar notificaciones como leídas'
  );
  return res.json();
}

export async function updateOrderMctStatus(
  orderId: string,
  statusCode: string,
  scheduledDate?: string | null,
  scheduledTechnicianId?: string | null,
  notes?: string,
  clearTechnician: boolean = false,
  clearDate: boolean = false,
  routeOptions?: {
    was_in_route?: boolean;
    route_mct_status_id?: string | null;
    is_reschedule?: boolean;
    allow_exception?: boolean;
    exception_reason?: string | null;
    counts_toward_quota?: boolean;
    quota_exempt_reason?: string | null;
    expected_version?: number;
  }
): Promise<WorkOrder> {
  const res = await fetch(`${BASE_URL}/orders/${orderId}/mct-status`, {
    method: 'PUT',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      mct_status_code: statusCode,
      scheduled_date: clearDate ? null : (scheduledDate || null),
      scheduled_technician_id: clearTechnician ? null : (scheduledTechnicianId || null),
      clear_technician: clearTechnician,
      clear_date: clearDate,
      notes: notes || null,
      was_in_route: routeOptions?.was_in_route,
      route_mct_status_id: routeOptions?.route_mct_status_id || null,
      is_reschedule: routeOptions?.is_reschedule,
      allow_exception: routeOptions?.allow_exception,
      exception_reason: routeOptions?.exception_reason || null,
      counts_toward_quota: routeOptions?.counts_toward_quota,
      quota_exempt_reason: routeOptions?.quota_exempt_reason || null,
      ...(typeof routeOptions?.expected_version === 'number'
        ? { expected_version: routeOptions.expected_version }
        : {}),
    }),
  },
    'Error al actualizar estado'
  );


  return res.json();
}




// SECTORES Y VINCULACIÓN DE COLONIAS JIREH

export async function fetchSectors(): Promise<Sector[]> {
  const res = await fetch(`${BASE_URL}/sectors`, undefined, 'Error al obtener sectores');
  return res.json();
}




export async function createSector(data: CreateSectorRequest): Promise<Sector> {
  const res = await fetch(`${BASE_URL}/sectors`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al crear sector'
  );
  return res.json();
}




export async function updateSector(id: string, data: UpdateSectorRequest): Promise<Sector> {
  const res = await fetch(`${BASE_URL}/sectors/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al actualizar sector'
  );
  return res.json();
}




export async function deleteSector(id: string): Promise<void> {
  await fetch(`${BASE_URL}/sectors/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar sector'
  );
}

export async function fetchJirehColoniaMappings(): Promise<JirehColoniaMappingView[]> {
  const res = await fetch(`${BASE_URL}/sectors/jireh-mappings`, undefined, 'Error al obtener colonias de sistemas de origen');
  return res.json();
}




export async function saveJirehColoniaMapping(data: SaveJirehColoniaMappingRequest): Promise<JirehColoniaMappingView> {
  const res = await fetch(`${BASE_URL}/sectors/jireh-mappings`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al vincular colonia'
  );
  return res.json();
}




export async function batchSaveJirehColoniaMappings(data: BatchSaveJirehColoniaMappingRequest): Promise<number> {
  const res = await fetch(`${BASE_URL}/sectors/jireh-mappings/batch`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al vincular colonias en lote'
  );
  return res.json();
}




export async function deleteJirehColoniaMapping(id: string): Promise<void> {
  await fetch(`${BASE_URL}/sectors/jireh-mappings/${id}`, {
    method: 'DELETE',
  },
    'Error al desvincular colonia'
  );
}

// MÓDULO LATERAL: MAPA DE COBERTURA Y SECTORIZACIÓN (KML / KMZ / GEOMAN)

export async function fetchMapOverview(
  params: {
    base_id?: string;
    bases?: string[];
    baseMode?: 'include' | 'exclude';
    status_scope?: 'ALL' | 'OPEN' | 'EXECUTED';
    order_types?: string[];
    operation_categories?: string[];
    date_from?: string;
    date_to?: string;
    month?: string;
  } = {},
  options?: { signal?: AbortSignal }
): Promise<MapOverviewResponse> {
  const q = new URLSearchParams();
  if (params.base_id) q.set('base_id', params.base_id);
  if (params.bases && params.bases.length > 0) q.set('bases', params.bases.join(','));
  if (params.baseMode) q.set('base_mode', params.baseMode);
  if (params.status_scope) q.set('status_scope', params.status_scope);
  if (params.order_types && params.order_types.length > 0) q.set('order_types', params.order_types.join(','));
  if (params.operation_categories && params.operation_categories.length > 0) {
    q.set('operation_categories', params.operation_categories.join(','));
  }
  if (params.date_from) q.set('date_from', params.date_from);
  if (params.date_to) q.set('date_to', params.date_to);
  if (params.month) q.set('month', params.month);
  const qs = q.toString();
  const res = await fetch(
    `${BASE_URL}/map/overview${qs ? `?${qs}` : ''}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al obtener mapa de cobertura'
  );
  return res.json();
}

export async function locateMapPoint(
  params: {
    lat: number;
    lng: number;
    status_scope?: 'ALL' | 'OPEN' | 'EXECUTED';
    order_types?: string[];
    operation_categories?: string[];
    base_id?: string;
    bases?: string[];
    baseMode?: 'include' | 'exclude';
    limit?: number;
  },
  options?: { signal?: AbortSignal }
): Promise<LocateMapPointResponse> {
  const q = new URLSearchParams();
  q.set('lat', String(params.lat));
  q.set('lng', String(params.lng));
  if (params.status_scope) q.set('status_scope', params.status_scope);
  if (params.order_types && params.order_types.length > 0) q.set('order_types', params.order_types.join(','));
  if (params.operation_categories && params.operation_categories.length > 0) {
    q.set('operation_categories', params.operation_categories.join(','));
  }
  if (params.base_id) q.set('base_id', params.base_id);
  if (params.bases && params.bases.length > 0) q.set('bases', params.bases.join(','));
  if (params.baseMode) q.set('base_mode', params.baseMode);
  if (params.limit != null) q.set('limit', String(params.limit));
  const res = await fetch(
    `${BASE_URL}/map/locate-point?${q.toString()}`,
    options?.signal ? { signal: options.signal } : undefined,
    'Error al ubicar coordenada en el mapa'
  );
  return res.json();
}

export async function updateSectorGeometry(
  id: string,
  payload: {
    color_hex?: string;
    fill_opacity?: number;
    polygon_geojson?: any | null;
    auto_assign_pins?: boolean;
  }
): Promise<Sector> {
  const res = await fetch(`${BASE_URL}/sectors/${id}/geometry`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al guardar geometría del sector'
  );
  return res.json();
}

export async function importKmlSectors(
  file: File,
  options: {
    default_base_id?: string;
    overwrite_existing?: boolean;
    auto_match_base_prefix?: boolean;
    auto_assign_pins?: boolean;
  } = {}
): Promise<ImportKmlSectorsResponse> {
  const formData = new FormData();
  formData.append('file', file);
  if (options.default_base_id) formData.append('default_base_id', options.default_base_id);
  formData.append('overwrite_existing', options.overwrite_existing === false ? 'false' : 'true');
  formData.append('auto_match_base_prefix', options.auto_match_base_prefix === false ? 'false' : 'true');
  formData.append('auto_assign_pins', options.auto_assign_pins === false ? 'false' : 'true');

  const res = await fetch(`${BASE_URL}/sectors/import-kml`, {
    method: 'POST',
    body: formData,
  },
    'Error importando archivo KML/KMZ'
  );
  return res.json();
}

export async function fetchDocsKmlFiles(): Promise<DocsKmlFileInfo[]> {
  const res = await fetch(`${BASE_URL}/sectors/docs-kml-files`, undefined, 'Error listando archivos KML/KMZ en docs');
  return res.json();
}

export async function importDocsKml(payload: {
  filename: string;
  default_base_id?: string;
  overwrite_existing?: boolean;
  auto_match_base_prefix?: boolean;
  auto_assign_pins?: boolean;
}): Promise<ImportKmlSectorsResponse> {
  const res = await fetch(`${BASE_URL}/sectors/import-docs-kml`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error importando KML desde docs/'
  );
  return res.json();
}

export async function saveColoniaPin(data: SaveColoniaPinRequest): Promise<SaveColoniaPinResponse> {
  const res = await fetch(`${BASE_URL}/map/colonias/pin`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error guardando ubicación de colonia'
  );
  return res.json();
}

export async function geocodeColonia(data: GeocodeColoniaRequest): Promise<GeocodeColoniaResponse> {
  const res = await fetch(`${BASE_URL}/map/geocode`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  });
  return res.json();
}

export async function deleteColoniaPin(coloniaName: string): Promise<void> {
  await fetch(`${BASE_URL}/map/colonias/pin/${encodeURIComponent(coloniaName)}`, {
    method: 'DELETE',
  },
    'Error eliminando pin de colonia'
  );
}

export async function recalculateMapSectors(): Promise<RecalculateMapSectorsResponse> {
  const res = await fetch(`${BASE_URL}/map/recalculate-sectors`, {
    method: 'POST',
  },
    'Error auto-sectorizando pines'
  );
  return res.json();
}

// CONFIGURACIÓN DE UMBRALES SLA Y ALERTAS

export async function fetchSlaSettings(): Promise<SlaThresholdSettings> {
  const res = await fetch(`${BASE_URL}/settings/sla`, undefined, 'Error al obtener configuración SLA');
  return res.json();
}




export async function updateSlaSettings(data: UpdateSlaSettingsRequest): Promise<SlaThresholdSettings> {
  const res = await fetch(`${BASE_URL}/settings/sla`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al guardar configuración SLA'
  );
  return res.json();
}

export async function fetchWarrantyRulesConfig(): Promise<WarrantyRulesConfigResponse> {
  const res = await fetch(`${BASE_URL}/settings/warranty-rules`, undefined, 'Error al consultar reglas de garantía');
  return res.json();
}

export async function updateWarrantyPolicy(
  payload: UpdateWarrantyPolicyRequest
): Promise<WarrantyRulesConfigResponse> {
  const res = await fetch(`${BASE_URL}/settings/warranty-rules/policy`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al actualizar política de garantías'
  );
  return res.json();
}

export async function createWarrantySchemeRule(
  payload: SaveWarrantySchemeRuleRequest
): Promise<WarrantyRulesConfigResponse> {
  const res = await fetch(`${BASE_URL}/settings/warranty-rules/schemes`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al crear esquema de garantía'
  );
  return res.json();
}

export async function updateWarrantySchemeRule(
  id: string,
  payload: SaveWarrantySchemeRuleRequest
): Promise<WarrantyRulesConfigResponse> {
  const res = await fetch(`${BASE_URL}/settings/warranty-rules/schemes/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al actualizar esquema de garantía'
  );
  return res.json();
}

export async function deleteWarrantySchemeRule(id: string): Promise<WarrantyRulesConfigResponse> {
  const res = await fetch(`${BASE_URL}/settings/warranty-rules/schemes/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar esquema de garantía'
  );
  return res.json();
}

export async function fetchPriorities(): Promise<PriorityConfig[]> {
  const res = await fetch(`${BASE_URL}/priorities`, undefined, 'Error al obtener prioridades');
  return res.json();
}

export async function updatePriorityConfig(level: number, payload: UpdatePriorityConfigRequest): Promise<PriorityConfig> {
  const res = await fetch(`${BASE_URL}/priorities/${level}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error al actualizar prioridad'
  );
  return res.json();
}

export async function fetchMctAlerts(
  params: {
    bases?: string[];
    baseMode?: 'include' | 'exclude';
    referenceDate?: string;
  } = {},
  options?: { signal?: AbortSignal; isBackgroundPoll?: boolean }
): Promise<MctAlertsResponse> {
  const query = new URLSearchParams();
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  }
  if (params.referenceDate) query.set('reference_date', params.referenceDate);
  const res = await executeResilientFetch(
    `${BASE_URL}/orders/mct-alerts?${query.toString()}`,
    options?.signal ? { signal: options.signal } : undefined,
    {
      isBackgroundPoll: Boolean(options?.isBackgroundPoll),
      errorFallback: 'Error al consultar alertas MCT',
    }
  );
  return res.json();
}

export async function updateOrderPriority(
  orderId: string,
  priorityLevel: number,
  notes?: string,
  expectedVersion?: number
): Promise<void> {
  await fetch(`${BASE_URL}/orders/${orderId}/priority`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      priority_level: priorityLevel,
      notes,
      ...(typeof expectedVersion === 'number' ? { expected_version: expectedVersion } : {}),
    }),
  },
    'Error al cambiar prioridad'
  );
}

export async function batchUpdateOrdersPriority(
  orderIds: string[],
  priorityLevel: number,
  notes?: string,
  expectedVersions?: Record<string, number>
): Promise<{ updated_count: number }> {
  const res = await fetch(`${BASE_URL}/orders/batch-priority`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      order_ids: orderIds,
      priority_level: priorityLevel,
      notes,
      ...(expectedVersions ? { expected_versions: expectedVersions } : {}),
    }),
  },
    'Error al actualizar prioridades en lote'
  );
  return res.json();
}



// ==========================================
// SISTEMAS EXTERNOS Y MAPEO DINÁMICO DE COLUMNAS
// ==========================================

export async function fetchSystems(opts?: { signal?: AbortSignal }): Promise<ExternalSystem[]> {
  const res = await fetch(
    `${BASE_URL}/systems`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error al obtener sistemas de origen'
  );
  return res.json();
}



export async function createSystem(data: CreateExternalSystemRequest): Promise<ExternalSystem> {
  const res = await fetch(`${BASE_URL}/systems`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al crear sistema'
  );
  return res.json();
}



export async function updateSystem(id: string, data: UpdateExternalSystemRequest): Promise<ExternalSystem> {
  const res = await fetch(`${BASE_URL}/systems/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al actualizar sistema'
  );
  return res.json();
}



export async function deleteSystem(id: string): Promise<void> {
  await fetch(`${BASE_URL}/systems/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar sistema'
  );
}

export async function fetchSystemMappings(systemId: string): Promise<SystemColumnMapping[]> {
  const res = await fetch(`${BASE_URL}/systems/${systemId}/mappings`, undefined, 'Error al obtener mapeo de columnas');
  return res.json();
}



export async function saveSystemMappings(systemId: string, data: SaveSystemColumnMappingsRequest): Promise<SystemColumnMapping[]> {
  const res = await fetch(`${BASE_URL}/systems/${systemId}/mappings`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al guardar mapeo de columnas'
  );
  return res.json();
}



export async function fetchTargetFields(): Promise<TargetFieldDefinition[]> {
  const res = await fetch(`${BASE_URL}/systems/target-fields`, undefined, 'Error al obtener campos estándar');
  return res.json();
}



export async function detectExcelHeaders(file: File): Promise<DetectHeadersResponse> {
  const formData = new FormData();
  formData.append('file', file);
  const res = await fetch(`${BASE_URL}/systems/detect-headers`, {
    method: 'POST',
    body: formData,
  },
    'Error al detectar encabezados del archivo'
  );
  return res.json();
}

export async function enableOrderTypeByName(
  name: string,
  is_ense_applicable: boolean = true
): Promise<OrderTypeConfig> {
  const res = await fetch(`${BASE_URL}/order-types/enable-by-name`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name, is_ense_applicable }),
  },
    'Error al habilitar tipo de orden'
  );
  return res.json();
}

export async function fetchSweepsBySystem(): Promise<SystemSweepSummary[]> {
  const res = await fetch(`${BASE_URL}/orders/sweeps-by-system`, undefined, 'Error al obtener barridos por sistema');
  return res.json();
}

export async function fetchStatusMappings(): Promise<ExternalStatusMappingView[]> {
  const res = await fetch(`${BASE_URL}/status-mappings`, undefined, 'Error al obtener homologación de estados');
  return res.json();
}

export async function saveStatusMapping(data: SaveExternalStatusMappingRequest): Promise<void> {
  await fetch(`${BASE_URL}/status-mappings`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al guardar homologación de estado'
  );
}

export async function deleteStatusMapping(id: string): Promise<void> {
  await fetch(`${BASE_URL}/status-mappings/${id}`, {
    method: 'DELETE',
  },
    'Error al desvincular estado'
  );
}

export async function purgeUnusedStatusMappings(): Promise<void> {
  await fetch(`${BASE_URL}/status-mappings/purge-unused`, {
    method: 'POST',
  },
    'Error al depurar estados no utilizados'
  );
}

export async function fetchJantrarStatuses(): Promise<JantrarOrderStatus[]> {
  const res = await fetch(`${BASE_URL}/jantrar-statuses`, undefined, 'Error al obtener estados JANTRAR');
  return res.json();
}

export async function createJantrarStatus(data: CreateJantrarOrderStatusRequest): Promise<JantrarOrderStatus> {
  const res = await fetch(`${BASE_URL}/jantrar-statuses`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al crear estado JANTRAR'
  );
  return res.json();
}

export async function updateJantrarStatus(id: string, data: UpdateJantrarOrderStatusRequest): Promise<void> {
  await fetch(`${BASE_URL}/jantrar-statuses/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  },
    'Error al actualizar estado JANTRAR'
  );
}

export async function deleteJantrarStatus(id: string): Promise<void> {
  await fetch(`${BASE_URL}/jantrar-statuses/${id}`, {
    method: 'DELETE',
  },
    'Error al eliminar estado JANTRAR'
  );
}

export async function fetchTechniciansRealtimeTracking(
  params: TechnicianOpsFilterParams
): Promise<TechnicianOpsRealtimeResponse> {
  const query = new URLSearchParams();
  if (params.date_from) query.set('date_from', params.date_from);
  if (params.date_to) query.set('date_to', params.date_to);
  if (params.month) query.set('month', params.month);
  if (params.contractors && params.contractors.length > 0) {
    query.set('contractors', params.contractors.join(','));
    if (params.contractorMode) query.set('contractor_mode', params.contractorMode);
  } else if (params.contractor_id) {
    query.set('contractor_id', params.contractor_id);
  }
  if (params.base_id) query.set('base_id', params.base_id);
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  }
  if (params.filter_bases && params.filter_bases.length > 0) {
    query.set('filter_bases', params.filter_bases.join(','));
    if (params.filterBaseMode) query.set('filter_base_mode', params.filterBaseMode);
  }
  if (params.technicians && params.technicians.length > 0) {
    query.set('technicians', params.technicians.join(','));
    if (params.technicianMode) query.set('technician_mode', params.technicianMode);
  } else if (params.technician_id) {
    query.set('technician_id', params.technician_id);
  }
  if (params.search) query.set('search', params.search);
  if (params.only_with_orders !== undefined) query.set('only_with_orders', String(params.only_with_orders));
  if (params.only_mapped !== undefined) query.set('only_mapped', String(params.only_mapped));
  if (params.date_field) query.set('date_field', params.date_field);
  if (params.carryover_open !== undefined) query.set('carryover_open', String(params.carryover_open));

  const qs = query.toString();
  const res = await fetch(`${BASE_URL}/technicians/realtime-tracking${qs ? `?${qs}` : ''}`, undefined, 'Error al obtener monitoreo de técnicos');
  return res.json();
}

export async function fetchTechnicianOrders(
  technicianId: string,
  params: TechnicianOrdersQueryParams
): Promise<WorkOrder[]> {
  const query = new URLSearchParams();
  if (params.date_from) query.set('date_from', params.date_from);
  if (params.date_to) query.set('date_to', params.date_to);
  if (params.month) query.set('month', params.month);
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  }
  if (params.status_filter) query.set('status_filter', params.status_filter);
  if (params.search) query.set('search', params.search);
  if (params.date_field) query.set('date_field', params.date_field);
  if (params.carryover_open !== undefined) query.set('carryover_open', String(params.carryover_open));
  if (params.limit) query.set('limit', String(params.limit));
  if (params.offset) query.set('offset', String(params.offset));

  const qs = query.toString();
  const res = await fetch(`${BASE_URL}/technicians/${technicianId}/orders${qs ? `?${qs}` : ''}`, undefined, 'Error al obtener órdenes del técnico');
  return res.json();
}

// === AUTENTICACIÓN, NIVELES DE ACCESO MODULARES Y USUARIOS ===

export async function fetchBootstrapStatus(): Promise<BootstrapStatusResponse> {
  const res = await executeResilientFetch(`${BASE_URL}/auth/bootstrap-status`, undefined, {
    skipCsrfHeader: true,
    skipUnauthorizedHandler: true,
  });
  return res.json();
}

export async function bootstrapGerenteAccount(
  payload: BootstrapGerenteRequest
): Promise<LoginResponse> {
  const res = await executeResilientFetch(
    `${BASE_URL}/auth/bootstrap`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    { skipCsrfHeader: true }
  );
  const data: LoginResponse = await res.json();
  clearLegacyStoredAuthTokens();
  notifyAuthSync('login');
  return data;
}

export async function loginUser(payload: LoginRequest): Promise<LoginResponse> {
  const res = await executeResilientFetch(
    `${BASE_URL}/auth/login`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    { skipCsrfHeader: true }
  );
  const data: LoginResponse = await res.json();
  clearLegacyStoredAuthTokens();
  notifyAuthSync('login');
  return data;
}

export async function fetchCurrentUser(opts?: {
  silentAuthProbe?: boolean;
  isBackgroundPoll?: boolean;
}): Promise<AuthUserProfile> {
  const res = await executeResilientFetch(`${BASE_URL}/auth/me`, undefined, {
    skipUnauthorizedHandler: Boolean(opts?.silentAuthProbe),
    isBackgroundPoll: Boolean(opts?.isBackgroundPoll),
  });
  return res.json();
}

export async function touchSessionActivity(): Promise<void> {
  await executeResilientFetch(
    `${BASE_URL}/auth/activity`,
    { method: 'POST' },
    { errorFallback: 'Error al renovar actividad de sesión' }
  );
}

export async function logoutUser(): Promise<void> {
  try {
    await executeResilientFetch(`${BASE_URL}/auth/logout`, { method: 'POST' }, {
      skipUnauthorizedHandler: true,
    });
  } catch {
    // Asegura limpieza local incluso sin red o con sesión expirada
  } finally {
    clearLegacyStoredAuthTokens();
    notifyAuthSync('logout');
    abortPendingApiRequests('logout');
  }
}

export async function changeOwnPassword(
  payload: ChangePasswordRequest
): Promise<import('./types').ChangePasswordResponse> {
  const res = await fetch(`${BASE_URL}/auth/change-password`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'No se pudo cambiar la contraseña'
  );
  return res.json();
}

export async function updateMyThemePreferences(
  payload: UpdateUserPreferencesRequest
): Promise<AuthUserProfile> {
  const res = await fetch(`${BASE_URL}/auth/preferences`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'No se pudieron guardar las preferencias del usuario'
  );
  return res.json();
}

export async function fetchAccessLevels(opts?: { signal?: AbortSignal }): Promise<AccessLevel[]> {
  const res = await fetch(
    `${BASE_URL}/roles`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando niveles de acceso'
  );
  return res.json();
}

export async function createAccessLevel(payload: CreateAccessLevelRequest): Promise<AccessLevel> {
  const res = await fetch(`${BASE_URL}/roles`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error creando nivel de acceso'
  );
  return res.json();
}

export async function updateAccessLevel(
  id: string,
  payload: UpdateAccessLevelRequest
): Promise<AccessLevel> {
  const res = await fetch(`${BASE_URL}/roles/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error actualizando nivel de acceso'
  );
  return res.json();
}

export async function deleteAccessLevel(id: string): Promise<void> {
  await fetch(`${BASE_URL}/roles/${id}`, {
    method: 'DELETE',
  },
    'Error eliminando nivel de acceso'
  );
}

export async function fetchUsers(opts?: { signal?: AbortSignal }): Promise<UserAccountView[]> {
  const res = await fetch(
    `${BASE_URL}/users`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando usuarios'
  );
  return res.json();
}

export async function createUser(payload: CreateUserRequest): Promise<UserAccountView> {
  const res = await fetch(`${BASE_URL}/users`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error creando usuario'
  );
  return res.json();
}

export async function updateUser(
  id: string,
  payload: UpdateUserRequest
): Promise<UserAccountView> {
  const res = await fetch(`${BASE_URL}/users/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  },
    'Error actualizando usuario'
  );
  return res.json();
}

export async function deleteUser(id: string): Promise<void> {
  await fetch(`${BASE_URL}/users/${id}`, {
    method: 'DELETE',
  },
    'Error eliminando usuario'
  );
}

export async function fetchSystemLogs(params: {
  module?: string;
  userId?: string;
  userIds?: string[];
  userMode?: 'include' | 'exclude';
  actionType?: string;
  baseId?: string;
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  dateFrom?: string;
  dateTo?: string;
  search?: string;
  page?: number;
  limit?: number;
} = {}): Promise<SystemLogsPageResponse> {
  const query = new URLSearchParams();
  if (params.module && params.module !== 'ALL') query.set('module', params.module);
  if (params.userIds && params.userIds.length > 0) {
    query.set('user_ids', params.userIds.join(','));
    if (params.userMode) query.set('user_mode', params.userMode);
  } else if (params.userId && params.userId !== 'ALL') {
    query.set('user_id', params.userId);
  }
  if (params.actionType && params.actionType !== 'ALL') query.set('action_type', params.actionType);
  if (params.bases && params.bases.length > 0) {
    query.set('bases', params.bases.join(','));
    if (params.baseMode) query.set('base_mode', params.baseMode);
  } else if (params.baseId && params.baseId !== 'ALL') {
    query.set('base_id', params.baseId);
  }
  if (params.dateFrom) query.set('date_from', params.dateFrom);
  if (params.dateTo) query.set('date_to', params.dateTo);
  if (params.search && params.search.trim()) query.set('search', params.search.trim());
  if (params.page) query.set('page', String(params.page));
  if (params.limit) query.set('limit', String(params.limit));

  const res = await fetch(`${BASE_URL}/logs?${query.toString()}`, undefined, 'Error consultando logs de actividad');
  return res.json();
}

export async function fetchActiveBranding(): Promise<ActiveBrandingResponse> {
  const res = await fetch(`${BASE_URL}/branding/active`, undefined, 'Error consultando branding activo');
  return res.json();
}

export async function fetchBrandLogos(): Promise<BrandLogosGalleryResponse> {
  const res = await fetch(`${BASE_URL}/branding/logos`, undefined, 'Error al cargar la galería de logos');
  return res.json();
}

export async function uploadBrandLogo(payload: {
  name: string;
  activateNow: boolean;
  file: File;
  icon192Blob?: Blob | null;
  iconMaskable512Blob?: Blob | null;
}): Promise<BrandLogosGalleryResponse> {
  const formData = new FormData();
  formData.append('name', payload.name);
  formData.append('activate_now', payload.activateNow ? 'true' : 'false');
  formData.append('file', payload.file);
  if (payload.icon192Blob) {
    formData.append('icon_192', payload.icon192Blob, 'icon-192.png');
  }
  if (payload.iconMaskable512Blob) {
    formData.append('icon_maskable_512', payload.iconMaskable512Blob, 'icon-maskable-512.png');
  }

  const res = await fetch(
    `${BASE_URL}/branding/logos`,
    {
      method: 'POST',
      body: formData,
    },
    'Error subiendo el logo personalizado'
  );
  return res.json();
}

export async function activateBrandLogo(id: string): Promise<BrandLogosGalleryResponse> {
  const res = await fetch(
    `${BASE_URL}/branding/logos/${id}/activate`,
    { method: 'PUT' },
    'Error activando logo seleccionado'
  );
  return res.json();
}

export async function deactivateBrandLogos(): Promise<BrandLogosGalleryResponse> {
  const res = await fetch(
    `${BASE_URL}/branding/logos/deactivate`,
    { method: 'POST' },
    'Error restaurando logo predeterminado de ORDEXA'
  );
  return res.json();
}

export async function deleteBrandLogo(id: string): Promise<BrandLogosGalleryResponse> {
  const res = await fetch(
    `${BASE_URL}/branding/logos/${id}`,
    { method: 'DELETE' },
    'Error eliminando logo seleccionado'
  );
  return res.json();
}

export async function fetchOrderVersions(orderIds: string[]): Promise<Record<string, number>> {
  const uniqueIds = Array.from(new Set(orderIds.filter((id) => Boolean(id))));
  if (uniqueIds.length === 0) return {};

  const merged: Record<string, number> = {};
  const BATCH_LIMIT = 500;
  for (let i = 0; i < uniqueIds.length; i += BATCH_LIMIT) {
    const slice = uniqueIds.slice(i, i + BATCH_LIMIT);
    const res = await fetch(
      `${BASE_URL}/orders/versions`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ order_ids: slice }),
      },
      'Error consultando versiones vigentes de las órdenes seleccionadas'
    );
    const payload = (await res.json()) as OrderVersionsLookupResponse;
    if (payload?.versions) {
      for (const [id, ver] of Object.entries(payload.versions)) {
        if (typeof ver === 'number' && Number.isFinite(ver) && ver > 0) {
          merged[id] = ver;
        }
      }
    }
  }
  return merged;
}

export async function executeOperationalReset(
  confirmPassword: string
): Promise<OperationalResetResponse> {
  const res = await executeResilientFetch(
    `${BASE_URL}/settings/operational-reset`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ confirm_password: confirmPassword }),
    },
    {
      errorFallback: 'Error ejecutando el reinicio operativo del sistema',
      skipUnauthorizedHandler: true,
    }
  );
  return res.json();
}

export async function exportStateBackupFile(
  payload: {
    includeUsers: boolean;
    includeOrders: boolean;
    includeChecklists?: boolean;
    confirmPassword: string;
  },
  opts?: { signal?: AbortSignal }
): Promise<{ blob: Blob; filename: string }> {
  const res = await executeResilientFetch(
    `${BASE_URL}/settings/backup/export`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      signal: opts?.signal,
      body: JSON.stringify({
        include_users: payload.includeUsers,
        include_orders: payload.includeOrders,
        include_checklists: payload.includeChecklists ?? false,
        confirm_password: payload.confirmPassword,
      }),
    },
    {
      errorFallback: 'Error generando el respaldo portátil de estado',
      skipUnauthorizedHandler: true,
    }
  );

  const disp = res.headers.get('content-disposition') || '';
  const match = disp.match(/filename="([^"]+)"/i);
  const filename = match?.[1] || `ordexa-backup-${new Date().toISOString().slice(0, 10)}.ordexa.zip`;
  const blob = await res.blob();
  return { blob, filename };
}

export async function inspectStateBackupFile(
  file: File,
  opts?: { signal?: AbortSignal }
): Promise<BackupInspectResponse> {
  const formData = new FormData();
  formData.append('file', file);
  const res = await executeResilientFetch(
    `${BASE_URL}/settings/backup/inspect`,
    {
      method: 'POST',
      signal: opts?.signal,
      body: formData,
    },
    {
      errorFallback: 'Error validando el archivo de respaldo',
    }
  );
  return res.json();
}

export async function restoreStateBackupFile(
  payload: {
    file: File;
    restoreConfig: boolean;
    restoreUsers: boolean;
    restoreOrders: boolean;
    restoreChecklists?: boolean;
    replaceExistingOrders: boolean;
    replaceExistingChecklists?: boolean;
    confirmPassword: string;
  },
  opts?: { signal?: AbortSignal }
): Promise<BackupRestoreResponse> {
  const formData = new FormData();
  formData.append('file', payload.file);
  formData.append('restore_config', payload.restoreConfig ? 'true' : 'false');
  formData.append('restore_users', payload.restoreUsers ? 'true' : 'false');
  formData.append('restore_orders', payload.restoreOrders ? 'true' : 'false');
  formData.append('restore_checklists', payload.restoreChecklists ? 'true' : 'false');
  formData.append(
    'replace_existing_orders',
    payload.replaceExistingOrders ? 'true' : 'false'
  );
  formData.append(
    'replace_existing_checklists',
    payload.replaceExistingChecklists ? 'true' : 'false'
  );
  formData.append('confirm_password', payload.confirmPassword);

  const res = await executeResilientFetch(
    `${BASE_URL}/settings/backup/restore`,
    {
      method: 'POST',
      signal: opts?.signal,
      body: formData,
    },
    {
      errorFallback: 'Error restaurando el respaldo de estado',
      skipUnauthorizedHandler: true,
    }
  );
  return res.json();
}

// === MÓDULO DE CHECKLISTS E INSPECCIONES DE TÉCNICOS ===

export async function fetchChecklistAuditTypes(
  includeInactive = false,
  opts?: { signal?: AbortSignal }
): Promise<import('./types').ChecklistAuditType[]> {
  const qs = includeInactive ? '?include_inactive=true' : '';
  const res = await fetch(
    `${BASE_URL}/checklists/audit-types${qs}`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando tipos de auditoría de checklists'
  );
  return res.json();
}

export async function createChecklistAuditType(
  payload: import('./types').CreateChecklistAuditTypeRequest
): Promise<import('./types').ChecklistAuditType> {
  const res = await fetch(
    `${BASE_URL}/checklists/audit-types`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error creando tipo de auditoría'
  );
  return res.json();
}

export async function updateChecklistAuditType(
  id: string,
  payload: import('./types').UpdateChecklistAuditTypeRequest
): Promise<import('./types').ChecklistAuditType> {
  const res = await fetch(
    `${BASE_URL}/checklists/audit-types/${id}`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error actualizando tipo de auditoría'
  );
  return res.json();
}

export async function deleteChecklistAuditType(
  id: string
): Promise<{ deleted: boolean; id: string }> {
  const res = await fetch(
    `${BASE_URL}/checklists/audit-types/${id}`,
    { method: 'DELETE' },
    'Error eliminando tipo de auditoría'
  );
  return res.json();
}

export async function fetchChecklistTemplates(
  includeInactive = false,
  opts?: { signal?: AbortSignal }
): Promise<ChecklistTemplateView[]> {
  const qs = includeInactive ? '?include_inactive=true' : '';
  const res = await fetch(
    `${BASE_URL}/checklists/templates${qs}`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando plantillas de checklists'
  );
  return res.json();
}

export async function createChecklistTemplate(
  payload: CreateChecklistTemplateRequest
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/templates`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error creando plantilla de checklist'
  );
  return res.json();
}

export async function updateChecklistTemplate(
  id: string,
  payload: UpdateChecklistTemplateRequest
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/templates/${id}`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error actualizando plantilla de checklist'
  );
  return res.json();
}

export async function deleteChecklistTemplate(id: string): Promise<{ deleted: boolean; id: string }> {
  const res = await fetch(
    `${BASE_URL}/checklists/templates/${id}`,
    { method: 'DELETE' },
    'Error eliminando plantilla de checklist'
  );
  return res.json();
}

export async function createChecklistCategory(
  templateId: string,
  payload: { name: string; sort_order?: number }
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/templates/${templateId}/categories`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error agregando categoría al checklist'
  );
  return res.json();
}

export async function updateChecklistCategory(
  id: string,
  payload: { name: string; sort_order?: number }
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/categories/${id}`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error actualizando categoría del checklist'
  );
  return res.json();
}

export async function deleteChecklistCategory(id: string): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/categories/${id}`,
    { method: 'DELETE' },
    'Error eliminando categoría del checklist'
  );
  return res.json();
}

export async function createChecklistItem(
  categoryId: string,
  payload: {
    label: string;
    points?: number;
    expected_quantity?: number;
    is_critical?: boolean;
    require_photo?: boolean;
    is_active?: boolean;
    sort_order?: number;
  }
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/categories/${categoryId}/items`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error agregando ítem al checklist'
  );
  return res.json();
}

export async function updateChecklistItem(
  id: string,
  payload: {
    label: string;
    points?: number;
    expected_quantity?: number;
    is_critical?: boolean;
    require_photo?: boolean;
    is_active?: boolean;
    sort_order?: number;
  }
): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/items/${id}`,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error actualizando ítem del checklist'
  );
  return res.json();
}

export async function deleteChecklistItem(id: string): Promise<ChecklistTemplateView> {
  const res = await fetch(
    `${BASE_URL}/checklists/items/${id}`,
    { method: 'DELETE' },
    'Error eliminando ítem del checklist'
  );
  return res.json();
}

function buildChecklistQueryString(params?: ChecklistInspectionsFilterParams): string {
  const q = new URLSearchParams();
  if (!params) return '';
  if (params.page) q.set('page', String(params.page));
  if (params.page_size) q.set('page_size', String(params.page_size));
  if (params.search?.trim()) q.set('search', params.search.trim());
  if (params.bases && params.bases.length > 0) {
    q.set('bases', params.bases.join(','));
    if (params.base_mode) q.set('base_mode', params.base_mode);
  }
  if (params.technician_id) q.set('technician_id', params.technician_id);
  if (params.contractor_id) q.set('contractor_id', params.contractor_id);
  if (params.audit_type_id) q.set('audit_type_id', params.audit_type_id);
  if (params.template_id) q.set('template_id', params.template_id);
  if (params.result_status) q.set('result_status', params.result_status);
  if (params.workflow_status) q.set('workflow_status', params.workflow_status);
  if (params.date_from) q.set('date_from', params.date_from);
  if (params.date_to) q.set('date_to', params.date_to);
  const str = q.toString();
  return str ? `?${str}` : '';
}

export async function fetchChecklistInspections(
  params?: ChecklistInspectionsFilterParams,
  opts?: { signal?: AbortSignal }
): Promise<ChecklistInspectionsListResponse> {
  const qs = buildChecklistQueryString(params);
  const res = await fetch(
    `${BASE_URL}/checklists/inspections${qs}`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando historial de checklists'
  );
  return res.json();
}

export async function checkExistingChecklistInspection(
  params: {
    template_id: string;
    technician_id: string;
    inspection_date?: string;
  },
  opts?: { signal?: AbortSignal }
): Promise<import('./types').CheckExistingInspectionResponse> {
  const q = new URLSearchParams();
  q.set('template_id', params.template_id);
  q.set('technician_id', params.technician_id);
  if (params.inspection_date) q.set('inspection_date', params.inspection_date);
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/check-existing?${q.toString()}`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error verificando auditoría existente'
  );
  return res.json();
}

export async function startChecklistInspection(
  payload: import('./types').StartChecklistInspectionRequest
): Promise<ChecklistInspectionDetail> {
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/start`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error iniciando auditoría de checklist'
  );
  return res.json();
}

export async function saveChecklistInspection(
  id: string,
  payload: {
    vehicle_plate?: string;
    general_notes?: string;
    assistant_ids?: string[];
    assistants?: import('./types').ChecklistInspectionAssistantInput[];
    is_absent?: boolean;
    answers: ChecklistAnswerInput[];
    photos: Array<{ blob: Blob; filename: string; meta: ChecklistPhotoMetaInput }>;
    removed_attachment_ids?: string[];
    attachment_item_updates?: Array<{ attachment_id: string; item_id: string | null }>;
    conclude: boolean;
    expected_version: number;
  }
): Promise<ChecklistInspectionDetail> {
  const formData = new FormData();
  formData.append(
    'payload',
    JSON.stringify({
      vehicle_plate: payload.vehicle_plate !== undefined ? payload.vehicle_plate : undefined,
      general_notes: payload.general_notes || undefined,
      assistant_ids: payload.assistant_ids,
      assistants: payload.assistants,
      is_absent: payload.is_absent,
      answers: payload.answers,
      photo_meta: payload.photos.map((p) => p.meta),
      removed_attachment_ids: payload.removed_attachment_ids || [],
      attachment_item_updates: payload.attachment_item_updates || [],
      conclude: payload.conclude,
      expected_version: payload.expected_version,
    })
  );
  for (const p of payload.photos) {
    formData.append('photos', p.blob, p.filename);
  }
  const res = await executeResilientFetch(
    `${BASE_URL}/checklists/inspections/${id}/save`,
    {
      method: 'POST',
      body: formData,
    },
    { errorFallback: 'Error guardando auditoría de checklist' }
  );
  return res.json();
}

export async function requestChecklistReopen(
  id: string,
  reason: string,
  expectedVersion: number
): Promise<ChecklistInspectionDetail> {
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/${id}/request-reopen`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ reason, expected_version: expectedVersion }),
    },
    'Error enviando solicitud de reapertura'
  );
  return res.json();
}

export async function reviewChecklistReopen(
  id: string,
  payload: { decision: 'APPROVE' | 'REJECT'; note?: string; expected_version: number }
): Promise<ChecklistInspectionDetail> {
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/${id}/review-reopen`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    },
    'Error procesando autorización de reapertura'
  );
  return res.json();
}

export async function acknowledgeChecklistReopenDecisions(
  requestIds?: string[]
): Promise<{ success: boolean; updated_count: number }> {
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/reopen-acknowledge`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ request_ids: requestIds ?? [] }),
    },
    'Error marcando notificaciones de reapertura como leídas'
  );
  return res.json();
}

export async function createChecklistInspection(payload: {
  template_id: string;
  technician_id: string;
  base_id?: string | null;
  inspection_date?: string;
  general_notes?: string;
  assistants?: import('./types').ChecklistInspectionAssistantInput[];
  is_absent?: boolean;
  answers: ChecklistAnswerInput[];
  photos: Array<{ blob: Blob; filename: string; meta: ChecklistPhotoMetaInput }>;
}): Promise<ChecklistInspectionDetail> {
  const formData = new FormData();
  formData.append(
    'payload',
    JSON.stringify({
      template_id: payload.template_id,
      technician_id: payload.technician_id,
      base_id: payload.base_id || undefined,
      inspection_date: payload.inspection_date || undefined,
      general_notes: payload.general_notes || undefined,
      assistants: payload.assistants,
      is_absent: payload.is_absent,
      answers: payload.answers,
      photo_meta: payload.photos.map((p) => p.meta),
    })
  );
  for (const p of payload.photos) {
    formData.append('photos', p.blob, p.filename);
  }
  const res = await executeResilientFetch(
    `${BASE_URL}/checklists/inspections`,
    {
      method: 'POST',
      body: formData,
    },
    { errorFallback: 'Error guardando inspección de checklist' }
  );
  return res.json();
}

export async function fetchChecklistInspectionDetail(
  id: string,
  opts?: { signal?: AbortSignal }
): Promise<ChecklistInspectionDetail> {
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/${id}`,
    opts?.signal ? { signal: opts.signal } : undefined,
    'Error cargando detalle de inspección'
  );
  return res.json();
}

export async function deleteChecklistInspection(
  id: string,
  expectedVersion: number
): Promise<{ deleted: boolean; id: string }> {
  const q = new URLSearchParams({ expected_version: String(expectedVersion) });
  const res = await fetch(
    `${BASE_URL}/checklists/inspections/${id}?${q.toString()}`,
    { method: 'DELETE' },
    'Error eliminando inspección de checklist'
  );
  return res.json();
}

async function downloadChecklistExcelUrl(
  url: string,
  fallbackFilename: string,
  errorFallback: string,
  opts?: { signal?: AbortSignal }
): Promise<{ blob: Blob; filename: string }> {
  const res = await executeResilientFetch(
    url,
    opts?.signal ? { method: 'GET', signal: opts.signal } : { method: 'GET' },
    { errorFallback }
  );
  const disp = res.headers.get('content-disposition') || '';
  const match = disp.match(/filename="([^"]+)"/i);
  const filename = match?.[1] || fallbackFilename;
  const blob = await res.blob();
  return { blob, filename };
}

export async function exportChecklistsExcel(
  params?: ChecklistInspectionsFilterParams,
  opts?: { signal?: AbortSignal }
): Promise<{ blob: Blob; filename: string }> {
  const qs = buildChecklistQueryString(params);
  return downloadChecklistExcelUrl(
    `${BASE_URL}/checklists/export-excel${qs}`,
    `ORDEXA_Checklists_${new Date().toISOString().slice(0, 10)}.xlsx`,
    'Error generando reporte Excel de Checklists',
    opts
  );
}

export async function exportIndividualChecklistExcel(
  id: string,
  opts?: { signal?: AbortSignal }
): Promise<{ blob: Blob; filename: string }> {
  return downloadChecklistExcelUrl(
    `${BASE_URL}/checklists/inspections/${id}/export-excel`,
    `ORDEXA_Ficha_${new Date().toISOString().slice(0, 10)}.xlsx`,
    'Error generando Ficha Excel de Auditoría',
    opts
  );
}










