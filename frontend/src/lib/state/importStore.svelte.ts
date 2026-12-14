import {
  acknowledgeOutsideEnseDecisions,
  approveOutsideEnseRequest,
  batchReviewOutsideEnseRequests,
  cancelOutsideEnseRequest,
  commitImportOrders,
  enableOrderTypeByName,
  excludePreviewOrders,
  fetchLastSweep,
  fetchOutsideEnseRequests,
  fetchSweepsBySystem,
  previewImportOrders,
  rejectOutsideEnseRequest,
  requestExcludePreviewOrders,
  updateOrderType,
  logStoreLoadError,
} from '../api';
import type { TransferProgressState } from '../ThemedTransferProgress.svelte';
import { runChunkedOrderTransfer } from '../uiHelpers';
import type {
  ImportPreviewNewOrder,
  ImportPreviewResponse,
  ImportPreviewUpdatedOrder,
  ImportSummary,
  LastSweepInfo,
  OutsideEnseRequestItem,
  OutsideEnseRequestStatus,
  OutsideEnseRequestsListResponse,
  ParsedJirehOrderRaw,
  SystemSweepSummary,
} from '../types';
import { appSession } from './appSession.svelte';
import { catalogsStore } from './catalogsStore.svelte';
import { emitDomainEvent, onDomainEvent } from './domainEvents';

export type ImportModuleSubtab = 'upload' | 'outside_requests';

interface CommitOrderEntry {
  raw: ParsedJirehOrderRaw;
  key: string;
}

const FINAL_STATUSES = ['TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'CERRADO'];
export const PREVIEW_PAGE_SIZE = 50;

export class ImportStore {
  // === UPLOAD & SWEEPS ===
  isImporting = $state<boolean>(false);
  isDragOver = $state<boolean>(false);
  importSummary = $state<ImportSummary | null>(null);
  importError = $state<string | null>(null);
  fileInputRef = $state<HTMLInputElement | null>(null);
  importTargetSystemCode = $state<string>('AUTO');
  lastSweep = $state<LastSweepInfo | null>(null);
  systemSweeps = $state<SystemSweepSummary[]>([]);
  isLoadingSystemSweeps = $state<boolean>(false);

  importAnalyzeProgress = $state<{
    fileName: string;
    fileSizeMB: string;
    stage: 'uploading' | 'analyzing';
    uploadPercent: number;
    elapsedSeconds: number;
  } | null>(null);

  importCommitProgress = $state<{
    active: boolean;
    processed: number;
    total: number;
    newCount: number;
    updatedCount: number;
    percent: number;
    elapsedSeconds: number;
    estimatedRemainingSeconds: number | null;
    ratePerSecond: number;
    currentBatch: number;
    totalBatches: number;
  } | null>(null);

  importNoChanges = $state<{
    fileName: string;
    totalRows: number;
    unchangedCount: number;
    skippedNonEnse: number;
  } | null>(null);

  // === IMPORT PREVIEW MODAL ===
  isImportPreviewModalOpen = $state<boolean>(false);
  importPreviewData = $state<ImportPreviewResponse | null>(null);
  importPreviewTab = $state<'updated' | 'new' | 'validation' | 'non_ense'>('new');
  isConfirmDiscardPreviewOpen = $state<boolean>(false);
  selectedPreviewKeys = $state<Set<string>>(new Set());
  previewSearchQuery = $state<string>('');
  isCommittingImport = $state<boolean>(false);
  previewPage = $state<number>(1);

  isExcludePreviewModalOpen = $state<boolean>(false);
  previewOrdersToExclude = $state<ParsedJirehOrderRaw[]>([]);
  previewExcludeReason = $state<string>('No corresponde al área operativa');
  isExcludingPreview = $state<boolean>(false);
  previewExcludeProgress = $state<TransferProgressState | null>(null);

  // === OUTSIDE-ENSE REQUESTS ===
  activeImportSubtab = $state<ImportModuleSubtab>('upload');
  outsideEnseRequestsData = $state<OutsideEnseRequestsListResponse | null>(null);
  outsideEnseRequestsLoading = $state<boolean>(false);
  outsideEnseStatusFilter = $state<OutsideEnseRequestStatus | 'ALL'>('ALL');
  outsideEnseStatusFilterInitialized = $state<boolean>(false);
  outsideEnseSearchQuery = $state<string>('');
  selectedOutsideRequestIds = $state<Set<string>>(new Set());
  isReviewOutsideModalOpen = $state<boolean>(false);
  reviewOutsideMode = $state<'APPROVE' | 'REJECT'>('APPROVE');
  reviewOutsideTargetIds = $state<string[]>([]);
  reviewOutsideTargetLabel = $state<string>('');
  reviewOutsideNote = $state<string>('');
  reviewOutsideExpectedVersions = $state<Record<string, number>>({});
  reviewOutsideSnapshotById = $state<Record<string, { status: string; orderVersion?: number; code?: string }>>({});
  isSubmittingOutsideReview = $state<boolean>(false);
  cancellingOutsideRequestId = $state<string | null>(null);

  notifiedPendingOutsideIds = new Set<string>();
  notifiedOutsideDecisionIds = new Set<string>();

  // === DERIVED PREVIEW LISTS ===
  previewValidationOrders = $derived([
    ...(this.importPreviewData?.updated_orders || []).filter(
      (o) => this.isFinalWithoutFechaFin(o.raw_order) || o.requires_fecha_fin
    ),
    ...(this.importPreviewData?.new_orders || []).filter(
      (o) => this.isFinalWithoutFechaFin(o.raw_order) || o.requires_fecha_fin
    ),
  ]);

  previewValidUpdatedOrders = $derived(
    (this.importPreviewData?.updated_orders || []).filter(
      (o) => !this.isFinalWithoutFechaFin(o.raw_order) && !o.requires_fecha_fin
    )
  );

  previewValidNewOrders = $derived(
    (this.importPreviewData?.new_orders || []).filter(
      (o) => !this.isFinalWithoutFechaFin(o.raw_order) && !o.requires_fecha_fin
    )
  );

  filteredPreviewUpdatedOrders = $derived(
    this.previewValidUpdatedOrders.filter((o) => this.matchesPreviewSearch(o))
  );
  filteredPreviewNewOrders = $derived(
    this.previewValidNewOrders.filter((o) => this.matchesPreviewSearch(o))
  );
  filteredPreviewValidationOrders = $derived(
    this.previewValidationOrders.filter((o) => this.matchesPreviewSearch(o))
  );
  previewNonEnseOrders = $derived(this.importPreviewData?.non_ense_orders ?? []);
  filteredPreviewNonEnseOrders = $derived(
    this.previewNonEnseOrders.filter((o) => this.matchesPreviewSearch(o))
  );

  currentPreviewList = $derived(
    this.importPreviewTab === 'updated'
      ? this.filteredPreviewUpdatedOrders
      : this.importPreviewTab === 'new'
        ? this.filteredPreviewNewOrders
        : this.importPreviewTab === 'validation'
          ? this.filteredPreviewValidationOrders
          : this.filteredPreviewNonEnseOrders
  );

  totalPreviewPages = $derived(Math.max(1, Math.ceil(this.currentPreviewList.length / PREVIEW_PAGE_SIZE)));

  paginatedPreviewUpdatedOrders = $derived(
    this.filteredPreviewUpdatedOrders.slice(
      (this.previewPage - 1) * PREVIEW_PAGE_SIZE,
      this.previewPage * PREVIEW_PAGE_SIZE
    )
  );
  paginatedPreviewNewOrders = $derived(
    this.filteredPreviewNewOrders.slice(
      (this.previewPage - 1) * PREVIEW_PAGE_SIZE,
      this.previewPage * PREVIEW_PAGE_SIZE
    )
  );
  paginatedPreviewValidationOrders = $derived(
    this.filteredPreviewValidationOrders.slice(
      (this.previewPage - 1) * PREVIEW_PAGE_SIZE,
      this.previewPage * PREVIEW_PAGE_SIZE
    )
  );
  paginatedPreviewNonEnseOrders = $derived(
    this.filteredPreviewNonEnseOrders.slice(
      (this.previewPage - 1) * PREVIEW_PAGE_SIZE,
      this.previewPage * PREVIEW_PAGE_SIZE
    )
  );

  currentPreviewPageKeys = $derived(
    (this.importPreviewTab === 'updated'
      ? this.paginatedPreviewUpdatedOrders
      : this.importPreviewTab === 'new'
        ? this.paginatedPreviewNewOrders
        : this.importPreviewTab === 'validation'
          ? this.paginatedPreviewValidationOrders
          : this.paginatedPreviewNonEnseOrders
    ).map((o) => o.preview_id || `${o.customer_code}-${o.sequential}`)
  );

  areAllVisiblePreviewSelected = $derived(
    this.currentPreviewPageKeys.length > 0 &&
      this.currentPreviewPageKeys.every((k) => this.selectedPreviewKeys.has(k))
  );

  constructor() {
    appSession.registerSessionResetHook(() => this.reset());
    appSession.registerOrderVersionLookup((orderId) => {
      const match = this.outsideEnseRequestsData?.requests?.find(
        (r) => r.work_order_id === orderId
      );
      return typeof match?.work_order_version === 'number' &&
        Number.isFinite(match.work_order_version) &&
        match.work_order_version > 0
        ? match.work_order_version
        : undefined;
    });
    onDomainEvent('outsideRequests:reload', (payload) => {
      void this.loadOutsideEnseRequests(payload?.status);
    });
    onDomainEvent('nav:openOutsideRequests', (payload) => {
      this.openOutsideEnseRequestsModule(payload?.status);
    });
  }

  private matchesPreviewSearch(o: {
    customer_code?: string;
    sequential?: string;
    customer_name?: string;
    sucursal?: string;
    order_type?: string;
  }): boolean {
    if (!this.previewSearchQuery.trim()) return true;
    const q = this.previewSearchQuery.toLowerCase();
    return (
      (o.customer_code || '').toLowerCase().includes(q) ||
      (o.sequential || '').toLowerCase().includes(q) ||
      (o.customer_name || '').toLowerCase().includes(q) ||
      (o.sucursal || '').toLowerCase().includes(q) ||
      (o.order_type || '').toLowerCase().includes(q)
    );
  }

  reset(): void {
    this.lastSweep = null;
    this.systemSweeps = [];
    this.importPreviewData = null;
    this.isImportPreviewModalOpen = false;
    this.isConfirmDiscardPreviewOpen = false;
    this.isExcludePreviewModalOpen = false;
    this.previewOrdersToExclude = [];
    this.importSummary = null;
    this.importError = null;
    this.importNoChanges = null;
    this.importAnalyzeProgress = null;
    this.importCommitProgress = null;
    this.previewExcludeProgress = null;
    this.selectedPreviewKeys = new Set();
    this.outsideEnseRequestsData = null;
    this.selectedOutsideRequestIds = new Set();
    this.outsideEnseSearchQuery = '';
    this.outsideEnseStatusFilterInitialized = false;
    this.outsideEnseStatusFilter = 'ALL';
    this.activeImportSubtab = appSession.canViewImport ? 'upload' : 'outside_requests';
    this.isReviewOutsideModalOpen = false;
    this.reviewOutsideTargetIds = [];
    this.reviewOutsideNote = '';
    this.reviewOutsideExpectedVersions = {};
    this.reviewOutsideSnapshotById = {};
    this.notifiedPendingOutsideIds = new Set();
    this.notifiedOutsideDecisionIds = new Set();
  }

  isFinalWithoutFechaFin = (orderRaw: ParsedJirehOrderRaw): boolean => {
    const st = (orderRaw.estado || '').trim().toUpperCase();
    const isFinal = FINAL_STATUSES.includes(st);
    return isFinal && (!orderRaw.fecha_fin || !orderRaw.fecha_fin.trim());
  };

  setOrderFechaFinNow = (
    orderRaw: ParsedJirehOrderRaw,
    updatedOrderObj?: ImportPreviewUpdatedOrder | ImportPreviewNewOrder
  ): void => {
    const now = new Date();
    const pad = (n: number) => n.toString().padStart(2, '0');
    const formatted = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ${pad(now.getHours())}:${pad(now.getMinutes())}:00`;
    orderRaw.fecha_fin = formatted;
    if (updatedOrderObj) {
      updatedOrderObj.requires_fecha_fin = false;
      if ('changes' in updatedOrderObj) {
        const idx = updatedOrderObj.changes.findIndex((c) => c.field_key === 'fecha_fin_requerida');
        if (idx !== -1) {
          updatedOrderObj.changes[idx].new_value = formatted;
        }
      }
    }
    if (this.importPreviewData) {
      this.importPreviewData = this.importPreviewData;
    }
  };

  buildPreviewExpectedVersionsMap(slice: ParsedJirehOrderRaw[]): Record<string, number> {
    const map: Record<string, number> = {};
    if (!this.importPreviewData) return map;
    const lookup = new Map<string, number>();
    const addPreviewRows = (
      rows?: Array<{
        customer_code: string;
        sequential: string;
        source_system?: string;
        existing_order_version?: number | null;
      }>
    ) => {
      for (const r of rows || []) {
        if (typeof r.existing_order_version === 'number' && Number.isFinite(r.existing_order_version)) {
          const sys = (r.source_system || this.importPreviewData?.system_code || 'JIREH_SPS')
            .trim()
            .toUpperCase();
          const k = `${sys}|${r.customer_code.trim()}|${(r.sequential || '000000000').trim()}`;
          lookup.set(k, r.existing_order_version);
        }
      }
    };
    addPreviewRows(this.importPreviewData.updated_orders);
    addPreviewRows(this.importPreviewData.new_orders);
    addPreviewRows(this.importPreviewData.non_ense_orders);

    for (const item of slice) {
      const sys = (item.source_system || this.importPreviewData.system_code || 'JIREH_SPS')
        .trim()
        .toUpperCase();
      const k = `${sys}|${item.customer_code.trim()}|${(item.sequential || '000000000').trim()}`;
      const v = lookup.get(k);
      if (typeof v === 'number') {
        map[k] = v;
      }
    }
    return map;
  }

  loadLastSweep = async (): Promise<void> => {
    try {
      this.lastSweep = await fetchLastSweep();
    } catch (e: any) {
      logStoreLoadError('Error al cargar último barrido:', e);
    }
  };

  loadSystemSweeps = async (): Promise<void> => {
    this.isLoadingSystemSweeps = true;
    try {
      this.systemSweeps = await fetchSweepsBySystem();
    } catch (e: any) {
      logStoreLoadError('Error al cargar barridos por sistema:', e);
    } finally {
      this.isLoadingSystemSweeps = false;
    }
  };

  dismissImportResultsAndGoToMct = (): void => {
    this.importSummary = null;
    this.importNoChanges = null;
    this.importError = null;
    appSession.activeView = 'orders';
  };

  goToOrderTypes = (): void => {
    if (!appSession.canViewCatalogsMasters) return;
    this.closeImportPreviewModal();
    appSession.activeView = 'catalogs';
    appSession.adminScope = 'masters';
    appSession.adminMasterSubtab = 'order_types';
    appSession.adminCatalogSubtab = 'order_types';
    void catalogsStore.loadOrderTypes();
  };

  loadOutsideEnseRequests = async (
    overrideStatus?: OutsideEnseRequestStatus | 'ALL'
  ): Promise<void> => {
    if (!appSession.currentUser || !appSession.health?.database?.connected) return;
    if (!this.outsideEnseStatusFilterInitialized && !overrideStatus) {
      this.outsideEnseStatusFilter = appSession.canMoveOutOfEnse ? 'PENDING' : 'ALL';
      this.outsideEnseStatusFilterInitialized = true;
    }
    const statusToUse = overrideStatus ?? this.outsideEnseStatusFilter;
    this.outsideEnseRequestsLoading = true;
    try {
      const data = await fetchOutsideEnseRequests({
        status: statusToUse,
        search: this.outsideEnseSearchQuery,
      });
      this.outsideEnseRequestsData = data;
      const pendingIds = new Set(
        data.requests.filter((r) => r.status === 'PENDING').map((r) => r.id)
      );
      const nextSelected = new Set<string>();
      for (const id of this.selectedOutsideRequestIds) {
        if (pendingIds.has(id)) nextSelected.add(id);
      }
      this.selectedOutsideRequestIds = nextSelected;
    } catch (e: any) {
      appSession.showNotification(
        e?.message || 'Error al cargar solicitudes Fuera de Área',
        'error',
        'Error'
      );
    } finally {
      this.outsideEnseRequestsLoading = false;
    }
  };

  openOutsideEnseRequestsModule = (statusFilter?: OutsideEnseRequestStatus | 'ALL'): void => {
    appSession.isAlertsBellOpen = false;
    appSession.activeView = 'import';
    this.activeImportSubtab = 'outside_requests';
    if (typeof window !== 'undefined') window.location.hash = '#import';
    if (statusFilter) {
      this.outsideEnseStatusFilter = statusFilter;
      this.outsideEnseStatusFilterInitialized = true;
    } else if (!this.outsideEnseStatusFilterInitialized) {
      this.outsideEnseStatusFilter = appSession.canMoveOutOfEnse ? 'PENDING' : 'ALL';
      this.outsideEnseStatusFilterInitialized = true;
    }
    void this.loadOutsideEnseRequests(this.outsideEnseStatusFilter);
  };

  toggleOutsideRequestSelection = (requestId: string): void => {
    const next = new Set(this.selectedOutsideRequestIds);
    if (next.has(requestId)) next.delete(requestId);
    else next.add(requestId);
    this.selectedOutsideRequestIds = next;
  };

  clearOutsideRequestSelection = (): void => {
    this.selectedOutsideRequestIds = new Set();
  };

  toggleSelectAllPendingOutsideRequests = (): void => {
    const pendingRows = (this.outsideEnseRequestsData?.requests || []).filter(
      (r) => r.status === 'PENDING'
    );
    if (pendingRows.length === 0) return;
    const allSelected = pendingRows.every((r) => this.selectedOutsideRequestIds.has(r.id));
    if (allSelected) {
      this.selectedOutsideRequestIds = new Set();
    } else {
      this.selectedOutsideRequestIds = new Set(pendingRows.map((r) => r.id));
    }
  };

  openOutsideReviewModal = (
    mode: 'APPROVE' | 'REJECT',
    requestIds: string[],
    label: string,
    extraAlertsItems: readonly OutsideEnseRequestItem[] = []
  ): void => {
    if (!appSession.canMoveOutOfEnse || requestIds.length === 0) return;
    const allKnownReqs = [
      ...extraAlertsItems,
      ...(this.outsideEnseRequestsData?.requests ?? []),
    ];
    const reqById = new Map<string, OutsideEnseRequestItem>();
    for (const req of allKnownReqs) {
      reqById.set(req.id, req);
    }
    const frozenVersions: Record<string, number> = {};
    const frozenSnaps: Record<string, { status: string; orderVersion?: number; code?: string }> = {};
    for (const reqId of requestIds) {
      const req = reqById.get(reqId);
      if (req) {
        frozenSnaps[reqId] = {
          status: req.status,
          orderVersion: req.work_order_version,
          code: req.customer_code,
        };
        if (typeof req.work_order_version === 'number' && Number.isFinite(req.work_order_version)) {
          frozenVersions[reqId] = req.work_order_version;
        }
      }
    }
    this.reviewOutsideMode = mode;
    this.reviewOutsideTargetIds = requestIds;
    this.reviewOutsideTargetLabel = label;
    this.reviewOutsideNote = '';
    this.reviewOutsideExpectedVersions = frozenVersions;
    this.reviewOutsideSnapshotById = frozenSnaps;
    appSession.clearConflictReview('review_outside');
    this.isReviewOutsideModalOpen = true;
  };

  closeOutsideReviewModal = (): void => {
    appSession.clearConflictReview('review_outside');
    this.isReviewOutsideModalOpen = false;
    this.reviewOutsideTargetIds = [];
    this.reviewOutsideNote = '';
    this.reviewOutsideExpectedVersions = {};
    this.reviewOutsideSnapshotById = {};
  };

  handleSubmitOutsideReview = async (): Promise<void> => {
    if (this.reviewOutsideTargetIds.length === 0 || this.isSubmittingOutsideReview) return;
    if (this.reviewOutsideMode === 'REJECT' && !this.reviewOutsideNote.trim()) {
      appSession.showNotification(
        'Debes escribir el motivo del rechazo para que el Oficial reciba la notificación clara.',
        'warning',
        'Motivo Obligatorio'
      );
      return;
    }
    this.isSubmittingOutsideReview = true;
    try {
      if (this.reviewOutsideTargetIds.length === 1) {
        const targetId = this.reviewOutsideTargetIds[0];
        const expectedOrderVer = this.reviewOutsideExpectedVersions[targetId];
        if (this.reviewOutsideMode === 'APPROVE') {
          await approveOutsideEnseRequest(
            targetId,
            this.reviewOutsideNote.trim() || undefined,
            expectedOrderVer
          );
        } else {
          await rejectOutsideEnseRequest(targetId, this.reviewOutsideNote.trim(), expectedOrderVer);
        }
      } else {
        const expectedOrderVersions: Record<string, number> = {};
        for (const reqId of this.reviewOutsideTargetIds) {
          const ver = this.reviewOutsideExpectedVersions[reqId];
          if (typeof ver === 'number') expectedOrderVersions[reqId] = ver;
        }
        await batchReviewOutsideEnseRequests(
          this.reviewOutsideTargetIds,
          this.reviewOutsideMode,
          this.reviewOutsideNote.trim() || undefined,
          Object.keys(expectedOrderVersions).length > 0 ? expectedOrderVersions : undefined
        );
      }

      appSession.showNotification(
        this.reviewOutsideMode === 'APPROVE'
          ? `Se aprobaron ${this.reviewOutsideTargetIds.length} solicitud(es). Las órdenes ya fueron movidas a 'Fuera de Área'.`
          : `Se rechazaron ${this.reviewOutsideTargetIds.length} solicitud(es). Se notificó al Oficial y las órdenes permanecen en su cuadro.`,
        this.reviewOutsideMode === 'APPROVE' ? 'success' : 'info',
        this.reviewOutsideMode === 'APPROVE' ? 'Solicitud(es) Aprobada(s)' : 'Solicitud(es) Rechazada(s)'
      );

      appSession.clearConflictReview('review_outside');
      this.closeOutsideReviewModal();
      this.clearOutsideRequestSelection();
      await this.loadOutsideEnseRequests();
      emitDomainEvent('mctAlerts:reload');
      emitDomainEvent('orders:reload');
      if (appSession.activeView === 'dashboard') {
        emitDomainEvent('dashboard:reload');
      }
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error al procesar revisión de solicitud', 'review_outside');
    } finally {
      this.isSubmittingOutsideReview = false;
    }
  };

  handleCancelOutsideRequest = async (req: OutsideEnseRequestItem): Promise<void> => {
    if (this.cancellingOutsideRequestId) return;
    this.cancellingOutsideRequestId = req.id;
    try {
      await cancelOutsideEnseRequest(req.id);
      appSession.showNotification(
        `Solicitud de la OT #${req.customer_code} cancelada. La orden permanece en Mesa de Control.`,
        'info',
        'Solicitud Cancelada'
      );
      await this.loadOutsideEnseRequests();
      emitDomainEvent('mctAlerts:reload');
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error al cancelar solicitud');
    } finally {
      this.cancellingOutsideRequestId = null;
    }
  };

  handleAcknowledgeOutsideDecisions = async (requestIds: string[] = []): Promise<void> => {
    try {
      await acknowledgeOutsideEnseDecisions(requestIds);
      emitDomainEvent('mctAlerts:reload');
      if (appSession.activeView === 'import' && this.activeImportSubtab === 'outside_requests') {
        await this.loadOutsideEnseRequests();
      }
    } catch (e: any) {
      appSession.showNotification(e?.message || 'Error al marcar notificaciones', 'error', 'Error');
    }
  };

  openOutsideRequestOrderDetail = (req: OutsideEnseRequestItem): void => {
    appSession.isAlertsBellOpen = false;
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
    emitDomainEvent('order:openById', {
      orderId: req.work_order_id,
      customerCode: req.customer_code,
    });
  };

  // === FILE UPLOAD & PREVIEW MODAL ===
  handleFileUpload = async (e: Event): Promise<void> => {
    const target = e.target as HTMLInputElement;
    if (!target.files || target.files.length === 0) return;
    const file = target.files[0];
    await this.validateAndProcessFile(file);
    target.value = '';
  };

  handleDragOver = (e: DragEvent): void => {
    e.preventDefault();
    e.stopPropagation();
    if (!this.isImporting) this.isDragOver = true;
  };

  handleDragLeave = (e: DragEvent): void => {
    e.preventDefault();
    e.stopPropagation();
    this.isDragOver = false;
  };

  handleDrop = async (e: DragEvent): Promise<void> => {
    e.preventDefault();
    e.stopPropagation();
    this.isDragOver = false;
    if (this.isImporting) return;
    if (!e.dataTransfer || !e.dataTransfer.files || e.dataTransfer.files.length === 0) return;
    const file = e.dataTransfer.files[0];
    await this.validateAndProcessFile(file);
  };

  validateAndProcessFile = async (file: File): Promise<void> => {
    this.importError = null;
    this.importSummary = null;
    this.importNoChanges = null;

    const extension = file.name.split('.').pop()?.toLowerCase();
    if (extension !== 'xlsx' && extension !== 'xls' && extension !== 'csv') {
      this.importError = `Archivo rechazado: El archivo "${file.name}" tiene una extensión no admitida (.${extension}). Solo se admiten reportes de sistemas de origen (.xlsx, .xls, .csv).`;
      return;
    }

    this.isImporting = true;
    const startedAt = performance.now();
    this.importAnalyzeProgress = {
      fileName: file.name,
      fileSizeMB: (file.size / (1024 * 1024)).toFixed(2),
      stage: 'uploading',
      uploadPercent: 0,
      elapsedSeconds: 0,
    };
    const analyzeTimer = setInterval(() => {
      if (this.importAnalyzeProgress) {
        this.importAnalyzeProgress = {
          ...this.importAnalyzeProgress,
          elapsedSeconds: Math.floor((performance.now() - startedAt) / 1000),
        };
      }
    }, 500);

    try {
      const preview = await previewImportOrders(file, this.importTargetSystemCode, (loaded, total) => {
        const pct = Math.min(100, Math.round((loaded / Math.max(1, total)) * 100));
        if (this.importAnalyzeProgress) {
          this.importAnalyzeProgress = {
            ...this.importAnalyzeProgress,
            uploadPercent: pct,
            stage: pct >= 100 ? 'analyzing' : 'uploading',
          };
        }
      });

      preview.updated_orders = (preview.updated_orders || []).map((o, idx) => ({
        ...o,
        preview_id: `${o.customer_code}-${o.sequential || '000000000'}-${idx}`,
      }));
      preview.new_orders = (preview.new_orders || []).map((o, idx) => ({
        ...o,
        preview_id: `${o.customer_code}-${o.sequential || '000000000'}-${idx}`,
      }));
      preview.non_ense_orders = (preview.non_ense_orders || []).map((o, idx) => ({
        ...o,
        preview_id: `non-ense-${o.customer_code}-${o.sequential || '000000000'}-${idx}`,
      }));

      const hasNonEnse = (preview.non_ense_orders || []).length > 0;
      if (preview.new_orders.length === 0 && preview.updated_orders.length === 0 && !hasNonEnse) {
        this.importNoChanges = {
          fileName: preview.file_name,
          totalRows: preview.total_rows,
          unchangedCount: preview.unchanged_count,
          skippedNonEnse: preview.skipped_non_ense,
        };
        await this.loadLastSweep();
        appSession.showNotification(
          'Archivo verificado: Sin actualizaciones u OTs nuevas relevantes.',
          'info',
          'Sin Cambios'
        );
      } else {
        this.importPreviewData = preview;
        if (this.previewValidNewOrders.length > 0) {
          this.importPreviewTab = 'new';
        } else if (this.previewValidUpdatedOrders.length > 0) {
          this.importPreviewTab = 'updated';
        } else if (this.previewValidationOrders.length > 0) {
          this.importPreviewTab = 'validation';
        } else if (hasNonEnse) {
          this.importPreviewTab = 'non_ense';
        }
        this.selectedPreviewKeys = new Set();
        this.previewSearchQuery = '';
        this.previewPage = 1;
        this.isImportPreviewModalOpen = true;
      }
    } catch (e: any) {
      this.importError = e.message || 'Error al procesar archivo del sistema de origen';
    } finally {
      clearInterval(analyzeTimer);
      this.isImporting = false;
      this.importAnalyzeProgress = null;
    }
  };

  openExcludePreviewSingle = (orderRaw: ParsedJirehOrderRaw): void => {
    this.previewOrdersToExclude = [orderRaw];
    this.previewExcludeReason = 'No corresponde al área operativa';
    this.isExcludePreviewModalOpen = true;
  };

  openExcludePreviewSelected = (): void => {
    if (!this.importPreviewData || this.selectedPreviewKeys.size === 0) return;
    const orders: ParsedJirehOrderRaw[] = [];
    for (const o of this.importPreviewData.updated_orders) {
      const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
      if (this.selectedPreviewKeys.has(k)) orders.push(o.raw_order);
    }
    for (const o of this.importPreviewData.new_orders) {
      const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
      if (this.selectedPreviewKeys.has(k)) orders.push(o.raw_order);
    }
    if (appSession.canMoveOutOfEnse) {
      for (const o of this.importPreviewData.non_ense_orders || []) {
        const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
        if (this.selectedPreviewKeys.has(k)) orders.push(o.raw_order);
      }
    }
    if (orders.length === 0) return;
    this.previewOrdersToExclude = orders;
    this.previewExcludeReason = 'No corresponde al área operativa';
    this.isExcludePreviewModalOpen = true;
  };

  handleConfirmExcludePreview = async (): Promise<void> => {
    if (
      !this.importPreviewData ||
      this.previewOrdersToExclude.length === 0 ||
      this.isExcludingPreview
    ) {
      return;
    }
    const trimmedReason = this.previewExcludeReason.trim();
    if (!appSession.canMoveOutOfEnse && !trimmedReason) {
      appSession.showNotification(
        'Debes indicar el motivo de la solicitud Fuera de Área.',
        'warning',
        'Motivo Requerido'
      );
      return;
    }

    this.isExcludingPreview = true;
    try {
      const keysToExclude = new Set(
        this.previewOrdersToExclude.map((o) => `${o.customer_code}-${o.sequential || '000000000'}`)
      );
      if (appSession.canMoveOutOfEnse) {
        await runChunkedOrderTransfer(
          this.previewOrdersToExclude,
          'Trasladando a Fuera de Área',
          (v) => {
            this.previewExcludeProgress = v;
          },
          async (slice) => {
            await excludePreviewOrders(slice, trimmedReason, this.buildPreviewExpectedVersionsMap(slice));
          }
        );
        appSession.showNotification(
          `Se trasladaron ${this.previewOrdersToExclude.length} orden(es) a Fuera de Área.`,
          'success',
          'Traslado Exitoso'
        );
      } else {
        let totalCreated = 0;
        await runChunkedOrderTransfer(
          this.previewOrdersToExclude,
          'Enviando solicitud Fuera de Área',
          (v) => {
            this.previewExcludeProgress = v;
          },
          async (slice) => {
            const res = await requestExcludePreviewOrders(
              slice,
              trimmedReason,
              this.buildPreviewExpectedVersionsMap(slice)
            );
            totalCreated += res.created_count;
          }
        );
        appSession.showNotification(
          `Se enviaron ${totalCreated} solicitud(es) Fuera de Área desde importación. Permanecerán en tu cuadro hasta aprobación.`,
          'success',
          'Solicitud Enviada'
        );
      }

      this.importPreviewData.updated_orders = this.importPreviewData.updated_orders.filter(
        (o) => !keysToExclude.has(`${o.customer_code}-${o.sequential}`)
      );
      this.importPreviewData.new_orders = this.importPreviewData.new_orders.filter(
        (o) => !keysToExclude.has(`${o.customer_code}-${o.sequential}`)
      );
      if (appSession.canMoveOutOfEnse && this.importPreviewData.non_ense_orders) {
        this.importPreviewData.non_ense_orders = this.importPreviewData.non_ense_orders.filter(
          (o) => !keysToExclude.has(`${o.customer_code}-${o.sequential}`)
        );
        this.importPreviewData.skipped_non_ense = this.importPreviewData.non_ense_orders.length;
      }

      const next = new Set(this.selectedPreviewKeys);
      for (const k of keysToExclude) next.delete(k);
      this.selectedPreviewKeys = next;

      this.isExcludePreviewModalOpen = false;
      this.previewOrdersToExclude = [];
      this.previewPage = 1;
      emitDomainEvent('orders:reload');
      emitDomainEvent('mctAlerts:reload');

      if (
        this.importPreviewData.updated_orders.length === 0 &&
        this.importPreviewData.new_orders.length === 0 &&
        (!this.importPreviewData.non_ense_orders ||
          this.importPreviewData.non_ense_orders.length === 0)
      ) {
        this.closeImportPreviewModal();
        appSession.showNotification(
          'Todas las órdenes del archivo han sido procesadas.',
          'info',
          'Revisión Completa'
        );
      }
    } catch (e: any) {
      appSession.handleOrderMutationError(
        e,
        appSession.canMoveOutOfEnse ? 'Error de Traslado' : 'Error en Solicitud'
      );
    } finally {
      this.isExcludingPreview = false;
      this.previewExcludeProgress = null;
    }
  };

  handleEnableOrderTypeForEnse = async (typeSummary: {
    type_id?: string;
    name: string;
    count: number;
  }): Promise<void> => {
    try {
      if (typeSummary.type_id) {
        await updateOrderType(typeSummary.type_id, true);
      } else {
        await enableOrderTypeByName(typeSummary.name, true);
      }

      if (this.importPreviewData) {
        const movedOrders: ImportPreviewNewOrder[] = [];
        const remainingNonEnse: ImportPreviewNewOrder[] = [];
        for (const o of this.importPreviewData.non_ense_orders || []) {
          if (o.order_type.trim().toUpperCase() === typeSummary.name.trim().toUpperCase()) {
            movedOrders.push(o);
          } else {
            remainingNonEnse.push(o);
          }
        }
        this.importPreviewData.new_orders = [...this.importPreviewData.new_orders, ...movedOrders];
        this.importPreviewData.non_ense_orders = remainingNonEnse;
        this.importPreviewData.skipped_non_ense = remainingNonEnse.length;
        if (this.importPreviewData.skipped_types) {
          this.importPreviewData.skipped_types = this.importPreviewData.skipped_types.filter(
            (st) => st.name.trim().toUpperCase() !== typeSummary.name.trim().toUpperCase()
          );
        }
        const nextSelected = new Set(this.selectedPreviewKeys);
        for (const o of movedOrders) {
          const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
          nextSelected.add(k);
        }
        this.selectedPreviewKeys = nextSelected;
      }

      appSession.showNotification(
        `Tipo de orden "${typeSummary.name}" habilitado para operación. Se incorporaron ${typeSummary.count} órdenes a Órdenes Nuevas.`,
        'success',
        'Labor Habilitada'
      );
      await catalogsStore.loadOrderTypes();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al habilitar tipo de orden');
    }
  };

  togglePreviewSelectAll = (): void => {
    const next = new Set(this.selectedPreviewKeys);
    if (this.areAllVisiblePreviewSelected) {
      for (const k of this.currentPreviewPageKeys) next.delete(k);
    } else {
      for (const k of this.currentPreviewPageKeys) next.add(k);
    }
    this.selectedPreviewKeys = next;
  };

  togglePreviewOrder = (key: string): void => {
    const next = new Set(this.selectedPreviewKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    this.selectedPreviewKeys = next;
  };

  requestDiscardPreview = (): void => {
    if (
      !this.importPreviewData ||
      (this.importPreviewData.updated_orders.length === 0 &&
        this.importPreviewData.new_orders.length === 0)
    ) {
      this.closeImportPreviewModal();
      return;
    }
    this.isConfirmDiscardPreviewOpen = true;
  };

  confirmDiscardPreview = (): void => {
    this.isConfirmDiscardPreviewOpen = false;
    this.closeImportPreviewModal();
    appSession.showNotification(
      'Revisión de importación descartada. No se aplicó ningún cambio.',
      'info',
      'Importación Cancelada'
    );
  };

  closeImportPreviewModal = (): void => {
    this.isImportPreviewModalOpen = false;
    this.isConfirmDiscardPreviewOpen = false;
    this.importPreviewData = null;
    this.selectedPreviewKeys = new Set();
    this.previewSearchQuery = '';
    this.previewPage = 1;
    this.isCommittingImport = false;
    this.importCommitProgress = null;
  };

  setAllValidationOrdersFechaFinNow = (): void => {
    const now = new Date();
    const pad = (n: number) => n.toString().padStart(2, '0');
    const formatted = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ${pad(now.getHours())}:${pad(now.getMinutes())}:00`;
    for (const o of this.previewValidationOrders) {
      o.raw_order.fecha_fin = formatted;
      o.requires_fecha_fin = false;
      if ('changes' in o) {
        const idx = (o as ImportPreviewUpdatedOrder).changes.findIndex(
          (c) => c.field_key === 'fecha_fin_requerida'
        );
        if (idx !== -1) {
          (o as ImportPreviewUpdatedOrder).changes[idx].new_value = formatted;
        }
      }
    }
    if (this.importPreviewData) {
      this.importPreviewData = this.importPreviewData;
    }
    appSession.showNotification(
      `Se asignó Fecha Fin (${formatted}) a las órdenes pendientes. Ya están validadas para aprobarse.`,
      'success',
      'Validación Exitosa'
    );
  };

  reloadAllCatalogsAfterImport = async (): Promise<void> => {
    emitDomainEvent('orders:reload');
    emitDomainEvent('mctAlerts:reload');
    await Promise.allSettled([
      catalogsStore.loadBases(),
      catalogsStore.loadJirehBaseMappings(),
      catalogsStore.loadStatuses(),
      catalogsStore.loadStatusMappings(),
      catalogsStore.loadTechnicians(),
      catalogsStore.loadOrderTypes(),
      catalogsStore.loadSubcategories(),
      catalogsStore.loadSectors(),
      catalogsStore.loadJirehColonias(),
      catalogsStore.loadSystems(),
      this.loadLastSweep(),
      this.loadSystemSweeps(),
    ]);
  };

  handleApproveSingleOrder = async (
    orderRaw: ParsedJirehOrderRaw,
    orderKey: string
  ): Promise<void> => {
    if (!this.importPreviewData || this.isCommittingImport) return;
    if (this.isFinalWithoutFechaFin(orderRaw)) {
      appSession.showNotification(
        `OT #${orderRaw.customer_code} está en estado finalizado pero no tiene Fecha Fin. Ingrese una Fecha Fin antes de aprobarla.`,
        'error',
        'Fecha Fin Obligatoria'
      );
      return;
    }

    this.isCommittingImport = true;
    try {
      await commitImportOrders(this.importPreviewData.file_name, [orderRaw]);
      appSession.showNotification(
        `OT #${orderRaw.customer_code} aprobada e importada correctamente.`,
        'success',
        'OT Aprobada'
      );
      this.importPreviewData.updated_orders = this.importPreviewData.updated_orders.filter(
        (o) => (o.preview_id || `${o.customer_code}-${o.sequential}`) !== orderKey
      );
      this.importPreviewData.new_orders = this.importPreviewData.new_orders.filter(
        (o) => (o.preview_id || `${o.customer_code}-${o.sequential}`) !== orderKey
      );
      const next = new Set(this.selectedPreviewKeys);
      next.delete(orderKey);
      this.selectedPreviewKeys = next;

      await this.reloadAllCatalogsAfterImport();

      if (
        this.importPreviewData.updated_orders.length === 0 &&
        this.importPreviewData.new_orders.length === 0
      ) {
        this.closeImportPreviewModal();
        appSession.showNotification(
          'Todas las órdenes han sido aprobadas y procesadas.',
          'success',
          'Importación Completa'
        );
      }
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al aprobar OT');
    } finally {
      this.isCommittingImport = false;
    }
  };

  private async commitOrdersWithProgress(
    fileName: string,
    entries: CommitOrderEntry[]
  ): Promise<ImportSummary> {
    const total = entries.length;
    const CHUNK_SIZE = 250;
    const totalBatches = Math.max(1, Math.ceil(total / CHUNK_SIZE));
    const startedAt = performance.now();

    let processed = 0;
    let totalNew = 0;
    let totalUpdated = 0;
    const allErrors: string[] = [];

    this.importCommitProgress = {
      active: true,
      processed: 0,
      total,
      newCount: 0,
      updatedCount: 0,
      percent: 0,
      elapsedSeconds: 0,
      estimatedRemainingSeconds: null,
      ratePerSecond: 0,
      currentBatch: 1,
      totalBatches,
    };

    const timer = setInterval(() => {
      if (this.importCommitProgress && this.importCommitProgress.active) {
        const elapsed = Math.floor((performance.now() - startedAt) / 1000);
        this.importCommitProgress = {
          ...this.importCommitProgress,
          elapsedSeconds: elapsed,
        };
      }
    }, 500);

    try {
      for (let bIdx = 0; bIdx < totalBatches; bIdx++) {
        const slice = entries.slice(bIdx * CHUNK_SIZE, (bIdx + 1) * CHUNK_SIZE);
        const batchSummary = await commitImportOrders(
          fileName,
          slice.map((e) => e.raw),
          totalBatches === 1 ? { record_batch: true } : { record_batch: false }
        );

        totalNew += batchSummary.imported_new;
        totalUpdated += batchSummary.updated;
        if (batchSummary.errors && batchSummary.errors.length > 0) {
          allErrors.push(...batchSummary.errors);
        }
        processed += slice.length;

        if (this.importPreviewData) {
          const committedKeys = new Set(slice.map((s) => s.key));
          this.importPreviewData.updated_orders = this.importPreviewData.updated_orders.filter(
            (o) => !committedKeys.has(o.preview_id || `${o.customer_code}-${o.sequential}`)
          );
          this.importPreviewData.new_orders = this.importPreviewData.new_orders.filter(
            (o) => !committedKeys.has(o.preview_id || `${o.customer_code}-${o.sequential}`)
          );
          const nextSel = new Set(this.selectedPreviewKeys);
          for (const k of committedKeys) nextSel.delete(k);
          this.selectedPreviewKeys = nextSel;
        }

        const elapsedMs = Math.max(150, performance.now() - startedAt);
        const elapsedSec = elapsedMs / 1000;
        const rate = Math.round(processed / elapsedSec);
        const remaining = Math.max(0, total - processed);
        const etaSec = remaining === 0 ? 0 : Math.ceil(remaining / Math.max(1, rate));

        this.importCommitProgress = {
          active: true,
          processed,
          total,
          newCount: totalNew,
          updatedCount: totalUpdated,
          percent: Math.min(100, Math.round((processed / Math.max(1, total)) * 100)),
          elapsedSeconds: Math.floor(elapsedSec),
          estimatedRemainingSeconds: etaSec,
          ratePerSecond: rate,
          currentBatch: Math.min(totalBatches, bIdx + 2),
          totalBatches,
        };
      }

      if (totalBatches > 1 && entries.length > 0) {
        const srcSystem =
          this.importPreviewData?.system_code || entries[0].raw.source_system || 'JIREH_SPS';
        await commitImportOrders(fileName, [], {
          record_batch: true,
          batch_total_records: total,
          batch_new_records: totalNew,
          batch_updated_records: totalUpdated,
          batch_error_count: allErrors.length,
          batch_source_system: srcSystem,
        });
      }

      return {
        file_name: fileName,
        total_rows: total,
        imported_new: totalNew,
        updated: totalUpdated,
        skipped_non_ense: 0,
        errors: allErrors,
      };
    } finally {
      clearInterval(timer);
    }
  }

  handleApproveSelectedOrders = async (): Promise<void> => {
    if (!this.importPreviewData || this.selectedPreviewKeys.size === 0 || this.isCommittingImport) {
      return;
    }

    const entriesToCommit: CommitOrderEntry[] = [];
    for (const o of this.importPreviewData.updated_orders) {
      const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
      if (this.selectedPreviewKeys.has(k)) entriesToCommit.push({ raw: o.raw_order, key: k });
    }
    for (const o of this.importPreviewData.new_orders) {
      const k = o.preview_id || `${o.customer_code}-${o.sequential}`;
      if (this.selectedPreviewKeys.has(k)) entriesToCommit.push({ raw: o.raw_order, key: k });
    }

    const unfinalized = entriesToCommit.filter((e) => this.isFinalWithoutFechaFin(e.raw));
    if (unfinalized.length > 0) {
      appSession.showNotification(
        `No se puede aprobar el lote: Hay ${unfinalized.length} orden(es) finalizadas sin Fecha Fin asignada. Asigne la Fecha Fin en la pestaña "Requieren Validación" antes de aprobar.`,
        'error',
        'Fecha Fin Requerida'
      );
      return;
    }

    this.isCommittingImport = true;
    try {
      const summary = await this.commitOrdersWithProgress(
        this.importPreviewData.file_name,
        entriesToCommit
      );
      appSession.showNotification(
        `Se aprobaron ${entriesToCommit.length} órdenes (${summary.imported_new} nuevas, ${summary.updated} actualizadas).`,
        'success',
        'Lote Aprobado'
      );
      await this.reloadAllCatalogsAfterImport();
      if (
        this.importPreviewData.updated_orders.length === 0 &&
        this.importPreviewData.new_orders.length === 0
      ) {
        this.closeImportPreviewModal();
        appSession.showNotification(
          'Todas las órdenes han sido aprobadas y procesadas.',
          'success',
          'Importación Completa'
        );
      }
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al procesar lote');
    } finally {
      this.isCommittingImport = false;
      this.importCommitProgress = null;
    }
  };

  handleApproveAllOrders = async (): Promise<void> => {
    if (!this.importPreviewData || this.isCommittingImport) return;
    const entriesToCommit: CommitOrderEntry[] = [
      ...this.previewValidUpdatedOrders.map((o) => ({
        raw: o.raw_order,
        key: o.preview_id || `${o.customer_code}-${o.sequential}`,
      })),
      ...this.previewValidNewOrders.map((o) => ({
        raw: o.raw_order,
        key: o.preview_id || `${o.customer_code}-${o.sequential}`,
      })),
    ];

    if (entriesToCommit.length === 0 && this.previewValidationOrders.length > 0) {
      appSession.showNotification(
        `No se pueden aprobar órdenes: Hay ${this.previewValidationOrders.length} orden(es) en "Requieren Validación" sin Fecha Fin asignada. Asígneles Fecha Fin antes de aprobar.`,
        'error',
        'Fecha Fin Requerida'
      );
      this.importPreviewTab = 'validation';
      this.previewPage = 1;
      return;
    }

    this.isCommittingImport = true;
    try {
      const summary = await this.commitOrdersWithProgress(
        this.importPreviewData.file_name,
        entriesToCommit
      );
      await this.reloadAllCatalogsAfterImport();
      if (
        this.importPreviewData.updated_orders.length === 0 &&
        this.importPreviewData.new_orders.length === 0
      ) {
        this.importSummary = summary;
        this.closeImportPreviewModal();
        appSession.showNotification(
          `¡Lote completo aprobado! ${summary.imported_new} nuevas y ${summary.updated} actualizadas.`,
          'success',
          'Importación Completa'
        );
      } else {
        appSession.showNotification(
          `Se aprobaron e ingresaron ${entriesToCommit.length} órdenes válidas. Quedan ${this.previewValidationOrders.length} orden(es) pendientes en "Requieren Validación".`,
          'info',
          'Lote Parcial Aprobado'
        );
        this.importPreviewTab = 'validation';
        this.previewPage = 1;
      }
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al aprobar todo');
    } finally {
      this.isCommittingImport = false;
      this.importCommitProgress = null;
    }
  };
}

export const importStore = new ImportStore();
