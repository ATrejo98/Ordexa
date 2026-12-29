import {
  ApiHttpError,
  checkExistingChecklistInspection,
  createChecklistAuditType,
  createChecklistCategory,
  createChecklistItem,
  createChecklistTemplate,
  deleteChecklistAuditType,
  deleteChecklistCategory,
  deleteChecklistInspection,
  deleteChecklistItem,
  deleteChecklistTemplate,
  exportChecklistsExcel,
  exportIndividualChecklistExcel,
  fetchChecklistAuditTypes,
  fetchChecklistInspectionDetail,
  fetchChecklistInspections,
  fetchChecklistTemplates,
  isIgnorableSessionOrAbortError,
  logStoreLoadError,
  requestChecklistReopen,
  reviewChecklistReopen,
  saveChecklistInspection,
  startChecklistInspection,
  updateChecklistAuditType,
  updateChecklistCategory,
  updateChecklistItem,
  updateChecklistTemplate,
} from '../api';
import {
  buildAnswerPayloadList,
  buildDefaultAnswersForTemplate,
  buildTemplateViewFromDetail,
  clearChecklistDraftFromStorage,
  computeLiveChecklistScore,
  isConcurrencyConflictStatus,
  loadChecklistDraftFromStorage,
  mergeDraftWithServerDetail,
  saveChecklistDraftToStorage,
  type AssistantAttendanceDraft,
  type LiveAnswerDraft,
} from '../checklistScoring';
import {
  compressFieldImage,
  isImageProcessingAbortError,
  revokeCompressedPreviewUrls,
} from '../imageCompression';
import type {
  CheckExistingInspectionResponse,
  ChecklistAnswerState,
  ChecklistAssistantAttendance,
  ChecklistAttachmentMeta,
  ChecklistAuditType,
  ChecklistInspectionAssistantInput,
  ChecklistInspectionDetail,
  ChecklistInspectionsFilterParams,
  ChecklistInspectionsListResponse,
  ChecklistTemplateView,
  ChecklistWorkflowStatus,
  CreateChecklistAuditTypeRequest,
  CreateChecklistTemplateRequest,
  UpdateChecklistAuditTypeRequest,
  UpdateChecklistTemplateRequest,
} from '../types';
import { appSession } from './appSession.svelte';
import { broadcastCrossTabDomainEvent, emitDomainEvent, onDomainEvent } from './domainEvents';

export interface PendingChecklistPhoto {
  id: string;
  blob: Blob;
  previewUrl: string;
  filename: string;
  mimeType: string;
  width: number;
  height: number;
  originalSizeBytes: number;
  compressedSizeBytes: number;
  savedPct: number;
  caption: string;
  itemId: string;
}

function localTodayIso(): string {
  const d = new Date();
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export class ChecklistsStore {
  auditTypes = $state<ChecklistAuditType[]>([]);
  loadingAuditTypes = $state<boolean>(false);

  templates = $state<ChecklistTemplateView[]>([]);
  loadingTemplates = $state<boolean>(false);

  // Draft / sesión activa para aplicar inspección en campo
  selectedTechId = $state<string>('');
  selectedBaseId = $state<string>('');
  selectedTemplateId = $state<string>('');
  inspectionDate = $state<string>(localTodayIso());
  vehiclePlate = $state<string>('');
  isInspectionAbsent = $state<boolean>(false);
  selectedAssistantIds = $state<string[]>([]);
  assistantAttendanceById = $state<Record<string, AssistantAttendanceDraft>>({});
  generalNotes = $state<string>('');
  answersByItem = $state<Record<string, LiveAnswerDraft>>({});
  pendingPhotos = $state<PendingChecklistPhoto[]>([]);
  compressingPhotos = $state<boolean>(false);
  submittingInspection = $state<boolean>(false);

  // Candado previo / sesión en curso / reapertura
  activeInspectionId = $state<string | null>(null);
  activeInspectionVersion = $state<number | null>(null);
  activeWorkflowStatus = $state<ChecklistWorkflowStatus | null>(null);
  activeReopenReason = $state<string | null>(null);
  activeSessionTemplateSnapshot = $state<ChecklistTemplateView | null>(null);
  existingAttachments = $state<ChecklistAttachmentMeta[]>([]);
  removedAttachmentIds = $state<string[]>([]);
  existingAttachmentItemOverrides = $state<Record<string, string>>({});
  existingConflict = $state<CheckExistingInspectionResponse | null>(null);
  checkingExisting = $state<boolean>(false);
  startingInspection = $state<boolean>(false);
  startConfirmModalOpen = $state<boolean>(false);
  reopenActionLoading = $state<boolean>(false);

  // Historial, ranking y filtros
  inspectionsData = $state<ChecklistInspectionsListResponse | null>(null);
  loadingInspections = $state<boolean>(false);
  exportingExcel = $state<boolean>(false);
  exportingInspectionId = $state<string | null>(null);
  historyPage = $state<number>(1);
  historyPageSize = $state<number>(25);
  historySearch = $state<string>('');
  historyTechId = $state<string>('');
  historyAuditTypeId = $state<string>('');
  historyTemplateId = $state<string>('');
  historyResultStatus = $state<string>('');
  historyWorkflowStatus = $state<string>('');
  historyDateFrom = $state<string>('');
  historyDateTo = $state<string>('');

  // Detalle y lightbox fotográfico
  selectedDetail = $state<ChecklistInspectionDetail | null>(null);
  loadingDetail = $state<boolean>(false);
  lightboxAttachment = $state<ChecklistAttachmentMeta | null>(null);

  // Configurador de plantillas
  configTemplateId = $state<string>('');
  savingConfig = $state<boolean>(false);

  private templatesAbortCtrl: AbortController | null = null;
  private auditTypesAbortCtrl: AbortController | null = null;
  private inspectionsAbortCtrl: AbortController | null = null;
  private checkExistingAbortCtrl: AbortController | null = null;
  private detailAbortCtrl: AbortController | null = null;
  private exportExcelAbortCtrl: AbortController | null = null;
  private exportIndivAbortCtrl: AbortController | null = null;
  private photoCompressAbortCtrl: AbortController | null = null;

  private templatesSeq = 0;
  private auditTypesSeq = 0;
  private inspectionsSeq = 0;
  private detailSeq = 0;
  private activeDownloadUrls = new Map<string, number>();

  activeTemplates = $derived(this.templates.filter((t) => t.is_active));
  isSessionUnlocked = $derived(
    Boolean(this.activeInspectionId) &&
      (this.activeWorkflowStatus === 'EN_CURSO' || this.activeWorkflowStatus === 'REABIERTA')
  );
  selectedApplyTemplate = $derived(
    this.isSessionUnlocked && this.activeSessionTemplateSnapshot
      ? this.activeSessionTemplateSnapshot
      : this.activeTemplates.find((t) => t.id === this.selectedTemplateId) ??
          this.activeTemplates[0] ??
          null
  );
  selectedConfigTemplate = $derived(
    this.templates.find((t) => t.id === this.configTemplateId) ?? this.templates[0] ?? null
  );
  attachedPhotoItemIds = $derived.by(() => {
    const set = new Set<string>();
    const removed = new Set(this.removedAttachmentIds);
    for (const att of this.existingAttachments) {
      if (removed.has(att.id)) continue;
      const effectiveItemId =
        att.id in this.existingAttachmentItemOverrides
          ? this.existingAttachmentItemOverrides[att.id]
          : att.item_id || '';
      if (effectiveItemId) {
        set.add(effectiveItemId);
      }
    }
    for (const p of this.pendingPhotos) {
      if (p.itemId) {
        set.add(p.itemId);
      }
    }
    return set;
  });

  liveScore = $derived(
    computeLiveChecklistScore(
      this.selectedApplyTemplate,
      this.answersByItem,
      this.attachedPhotoItemIds,
      Boolean(
        this.isInspectionAbsent &&
          (this.selectedApplyTemplate?.allow_absent_zero || this.activeWorkflowStatus === 'REABIERTA')
      )
    )
  );

  constructor() {
    appSession.registerSessionResetHook((clearStorage) => this.reset(clearStorage));
    onDomainEvent('checklists:reload', () => {
      if (appSession.activeView === 'checklists' && appSession.canViewChecklists) {
        void this.loadInspections();
        if (appSession.checklistSubtab === 'config') {
          void this.loadAuditTypes(true);
          void this.loadTemplates(true);
        }
      }
    });
    onDomainEvent('checklist:openInspection', (payload) => {
      if (!appSession.canViewChecklists) return;
      appSession.pendingOpenChecklistInspectionId = null;
      void this.openInspectionDetail(payload.inspectionId);
      void this.loadInspections();
    });
    onDomainEvent('checklist:filterPendingReopen', () => {
      if (!appSession.canViewChecklists) return;
      appSession.pendingChecklistWorkflowFilter = null;
      this.historyWorkflowStatus = 'PENDIENTE_REAPERTURA';
      void this.loadInspections(true);
    });
    onDomainEvent('backup:restored', () => {
      clearChecklistDraftFromStorage(this.getDraftStorage());
      this.reset(true);
      if (appSession.activeView === 'checklists' && appSession.canViewChecklists) {
        void this.loadAuditTypes();
        void this.loadTemplates();
        void this.loadInspections(true);
      }
    });
  }

  private getDraftStorage(): Storage | null {
    return typeof sessionStorage !== 'undefined' ? sessionStorage : null;
  }

  persistActiveDraft = (): void => {
    if (!this.isSessionUnlocked || !this.activeInspectionId) return;
    const userId = appSession.currentUser?.id;
    if (!userId) return;
    saveChecklistDraftToStorage(this.getDraftStorage(), {
      version: 1,
      userId,
      inspectionId: this.activeInspectionId,
      savedAt: Date.now(),
      vehiclePlate: this.vehiclePlate,
      generalNotes: this.generalNotes,
      isAbsent: this.isInspectionAbsent,
      selectedAssistantIds: [...this.selectedAssistantIds],
      assistantAttendanceById: { ...this.assistantAttendanceById },
      removedAttachmentIds: [...this.removedAttachmentIds],
      existingAttachmentItemOverrides: { ...this.existingAttachmentItemOverrides },
      answersByItem: { ...this.answersByItem },
    });
  };

  private clearPersistedDraftFor(inspectionId: string | null | undefined): void {
    if (!inspectionId) return;
    clearChecklistDraftFromStorage(
      this.getDraftStorage(),
      appSession.currentUser?.id,
      inspectionId
    );
  }

  private abortAllPendingRequests(reason: string): void {
    const controllers = [
      this.templatesAbortCtrl,
      this.auditTypesAbortCtrl,
      this.inspectionsAbortCtrl,
      this.checkExistingAbortCtrl,
      this.detailAbortCtrl,
      this.exportExcelAbortCtrl,
      this.exportIndivAbortCtrl,
    ];
    for (const c of controllers) {
      if (c) {
        c.abort(reason);
      }
    }
    this.templatesAbortCtrl = null;
    this.auditTypesAbortCtrl = null;
    this.inspectionsAbortCtrl = null;
    this.checkExistingAbortCtrl = null;
    this.detailAbortCtrl = null;
    this.exportExcelAbortCtrl = null;
    this.exportIndivAbortCtrl = null;
  }

  private revokeActiveDownloadUrls(): void {
    for (const [url, timerId] of this.activeDownloadUrls.entries()) {
      window.clearTimeout(timerId);
      try {
        URL.revokeObjectURL(url);
      } catch {
        // ignore
      }
    }
    this.activeDownloadUrls.clear();
  }

  private revokePendingPhotoUrls(): void {
    for (const p of this.pendingPhotos) {
      try {
        URL.revokeObjectURL(p.previewUrl);
      } catch {
        // ignore
      }
    }
  }

  private cancelPhotoCompression(): void {
    if (this.photoCompressAbortCtrl) {
      this.photoCompressAbortCtrl.abort('cancelled');
      this.photoCompressAbortCtrl = null;
    }
    this.compressingPhotos = false;
  }

  private clearActiveSessionState(clearPersistedDraft = true): void {
    const closingInspectionId = this.activeInspectionId;
    if (clearPersistedDraft && closingInspectionId) {
      this.clearPersistedDraftFor(closingInspectionId);
    }
    this.cancelPhotoCompression();
    this.revokePendingPhotoUrls();
    this.pendingPhotos = [];
    this.vehiclePlate = '';
    this.isInspectionAbsent = false;
    this.generalNotes = '';
    this.selectedAssistantIds = [];
    this.assistantAttendanceById = {};
    this.activeInspectionId = null;
    this.activeInspectionVersion = null;
    this.activeWorkflowStatus = null;
    this.activeReopenReason = null;
    this.activeSessionTemplateSnapshot = null;
    this.existingAttachments = [];
    this.removedAttachmentIds = [];
    this.existingAttachmentItemOverrides = {};
    this.startConfirmModalOpen = false;
    const tpl = this.activeTemplates.find((t) => t.id === this.selectedTemplateId) ?? this.activeTemplates[0] ?? null;
    this.answersByItem = buildDefaultAnswersForTemplate(tpl);
  }

  reset(clearStorage = false): void {
    this.templatesSeq += 1;
    this.auditTypesSeq += 1;
    this.inspectionsSeq += 1;
    this.detailSeq += 1;
    this.cancelPhotoCompression();
    this.revokePendingPhotoUrls();
    this.revokeActiveDownloadUrls();
    this.abortAllPendingRequests('reset');
    if (clearStorage) {
      clearChecklistDraftFromStorage(this.getDraftStorage());
    }
    this.auditTypes = [];
    this.loadingAuditTypes = false;
    this.templates = [];
    this.loadingTemplates = false;
    this.selectedTechId = '';
    this.selectedBaseId = '';
    this.selectedTemplateId = '';
    this.inspectionDate = localTodayIso();
    this.vehiclePlate = '';
    this.isInspectionAbsent = false;
    this.selectedAssistantIds = [];
    this.assistantAttendanceById = {};
    this.generalNotes = '';
    this.answersByItem = {};
    this.pendingPhotos = [];
    this.compressingPhotos = false;
    this.submittingInspection = false;
    this.activeInspectionId = null;
    this.activeInspectionVersion = null;
    this.activeWorkflowStatus = null;
    this.activeReopenReason = null;
    this.activeSessionTemplateSnapshot = null;
    this.existingAttachments = [];
    this.removedAttachmentIds = [];
    this.existingAttachmentItemOverrides = {};
    this.existingConflict = null;
    this.checkingExisting = false;
    this.startingInspection = false;
    this.startConfirmModalOpen = false;
    this.reopenActionLoading = false;
    this.inspectionsData = null;
    this.loadingInspections = false;
    this.exportingExcel = false;
    this.exportingInspectionId = null;
    this.historyPage = 1;
    this.historySearch = '';
    this.historyTechId = '';
    this.historyAuditTypeId = '';
    this.historyTemplateId = '';
    this.historyResultStatus = '';
    this.historyWorkflowStatus = '';
    this.historyDateFrom = '';
    this.historyDateTo = '';
    this.selectedDetail = null;
    this.loadingDetail = false;
    this.lightboxAttachment = null;
    this.configTemplateId = '';
    this.savingConfig = false;
  }

  selectApplyTemplate(templateId: string): void {
    if (this.isSessionUnlocked) return;
    this.selectedTemplateId = templateId;
    const tpl = this.activeTemplates.find((t) => t.id === templateId) ?? null;
    if (!tpl?.allow_assistants) {
      this.selectedAssistantIds = [];
      this.assistantAttendanceById = {};
    }
    if (!tpl?.allow_absent_zero) {
      this.isInspectionAbsent = false;
    }
    this.answersByItem = buildDefaultAnswersForTemplate(tpl);
  }

  setInspectionAbsent(absent: boolean): void {
    const tpl = this.selectedApplyTemplate;
    if (absent && !tpl?.allow_absent_zero) return;
    this.isInspectionAbsent = absent;
    if (!absent) {
      const next: Record<string, LiveAnswerDraft> = { ...this.answersByItem };
      for (const [itemId, draft] of Object.entries(next)) {
        if (draft.state === 'absent') {
          next[itemId] = { ...draft, state: 'pass' };
        }
      }
      this.answersByItem = next;
    }
    this.persistActiveDraft();
  }

  addAssistant = (techId: string): void => {
    if (!techId || techId === this.selectedTechId) return;
    if (!this.selectedAssistantIds.includes(techId)) {
      this.selectedAssistantIds = [...this.selectedAssistantIds, techId];
      if (!this.assistantAttendanceById[techId]) {
        this.assistantAttendanceById = {
          ...this.assistantAttendanceById,
          [techId]: { attendanceStatus: 'PRESENTE', absenceNote: '' },
        };
      }
      this.persistActiveDraft();
    }
  };

  removeAssistant = (techId: string): void => {
    this.selectedAssistantIds = this.selectedAssistantIds.filter((id) => id !== techId);
    if (techId in this.assistantAttendanceById) {
      const next = { ...this.assistantAttendanceById };
      delete next[techId];
      this.assistantAttendanceById = next;
    }
    this.persistActiveDraft();
  };

  setAssistantAttendance(techId: string, attendanceStatus: ChecklistAssistantAttendance): void {
    const prev = this.assistantAttendanceById[techId] ?? {
      attendanceStatus: 'PRESENTE' as ChecklistAssistantAttendance,
      absenceNote: '',
    };
    this.assistantAttendanceById = {
      ...this.assistantAttendanceById,
      [techId]: {
        attendanceStatus,
        absenceNote: attendanceStatus === 'AUSENTE' ? prev.absenceNote : '',
      },
    };
    this.persistActiveDraft();
  }

  setAssistantAbsenceNote(techId: string, note: string): void {
    const prev = this.assistantAttendanceById[techId] ?? {
      attendanceStatus: 'AUSENTE' as ChecklistAssistantAttendance,
      absenceNote: '',
    };
    this.assistantAttendanceById = {
      ...this.assistantAttendanceById,
      [techId]: {
        attendanceStatus: prev.attendanceStatus,
        absenceNote: note.slice(0, 250),
      },
    };
    this.persistActiveDraft();
  }

  private buildStructuredAssistantsPayload(): ChecklistInspectionAssistantInput[] {
    return this.selectedAssistantIds
      .filter((id) => id !== this.selectedTechId)
      .map((id) => {
        const meta = this.assistantAttendanceById[id];
        const status: ChecklistAssistantAttendance =
          meta?.attendanceStatus === 'AUSENTE' ? 'AUSENTE' : 'PRESENTE';
        return {
          technician_id: id,
          attendance_status: status,
          absence_note: status === 'AUSENTE' ? meta?.absenceNote?.trim() || null : null,
        };
      });
  }

  setItemState(itemId: string, state: ChecklistAnswerState): void {
    if (!this.isSessionUnlocked) return;
    const prev = this.answersByItem[itemId] ?? {
      state: 'pass' as ChecklistAnswerState,
      note: '',
      actualQuantity: null,
    };
    this.answersByItem = {
      ...this.answersByItem,
      [itemId]: { ...prev, state },
    };
    this.persistActiveDraft();
  }

  setItemNote(itemId: string, note: string): void {
    if (!this.isSessionUnlocked) return;
    const prev = this.answersByItem[itemId] ?? {
      state: 'pass' as ChecklistAnswerState,
      note: '',
      actualQuantity: null,
    };
    this.answersByItem = {
      ...this.answersByItem,
      [itemId]: { ...prev, note },
    };
    this.persistActiveDraft();
  }

  setItemQuantity(itemId: string, actualQuantity: number | null): void {
    if (!this.isSessionUnlocked) return;
    const prev = this.answersByItem[itemId] ?? {
      state: 'pass' as ChecklistAnswerState,
      note: '',
      actualQuantity: null,
    };
    const sanitized =
      actualQuantity === null || Number.isNaN(actualQuantity)
        ? null
        : Math.max(0, Math.min(9999, Math.trunc(actualQuantity)));
    this.answersByItem = {
      ...this.answersByItem,
      [itemId]: { ...prev, actualQuantity: sanitized },
    };
    this.persistActiveDraft();
  }

  loadTemplates = async (forceIncludeInactive = false): Promise<void> => {
    if (!appSession.canViewChecklists || !appSession.currentUser) return;
    if (this.templatesAbortCtrl) {
      this.templatesAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.templatesAbortCtrl = ctrl;
    const seq = ++this.templatesSeq;
    const startGen = appSession.sessionGeneration;

    this.loadingTemplates = true;
    try {
      const includeInactive = forceIncludeInactive || appSession.canManageChecklistTemplates;
      const list = await fetchChecklistTemplates(includeInactive, { signal: ctrl.signal });
      if (
        ctrl.signal.aborted ||
        seq !== this.templatesSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      this.templates = list;

      if (!this.isSessionUnlocked) {
        const applyList = list.filter((t) => t.is_active);
        if (applyList.length > 0 && !applyList.some((t) => t.id === this.selectedTemplateId)) {
          this.selectApplyTemplate(applyList[0].id);
        } else if (applyList.length > 0 && Object.keys(this.answersByItem).length === 0) {
          const currentTpl = applyList.find((t) => t.id === this.selectedTemplateId) ?? applyList[0];
          this.answersByItem = buildDefaultAnswersForTemplate(currentTpl);
        }
      }

      if (list.length > 0 && !list.some((t) => t.id === this.configTemplateId)) {
        this.configTemplateId = list[0].id;
      }
    } catch (err) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== this.templatesSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      logStoreLoadError('Error cargando plantillas de checklists:', err);
    } finally {
      if (this.templatesAbortCtrl === ctrl) {
        this.templatesAbortCtrl = null;
        this.loadingTemplates = false;
      }
    }
  };

  buildCurrentHistoryParams(): ChecklistInspectionsFilterParams {
    const bases = Array.from(appSession.selectedBases);
    return {
      page: this.historyPage,
      page_size: this.historyPageSize,
      search: this.historySearch.trim() || undefined,
      bases: bases.length > 0 ? bases : undefined,
      base_mode: bases.length > 0 ? appSession.baseFilterMode : undefined,
      technician_id: this.historyTechId || undefined,
      audit_type_id: this.historyAuditTypeId || undefined,
      template_id: this.historyTemplateId || undefined,
      result_status: this.historyResultStatus || undefined,
      workflow_status: this.historyWorkflowStatus || undefined,
      date_from: this.historyDateFrom || undefined,
      date_to: this.historyDateTo || undefined,
    };
  }

  loadInspections = async (resetPage = false): Promise<void> => {
    if (!appSession.canViewChecklists) return;
    if (resetPage) this.historyPage = 1;
    if (this.inspectionsAbortCtrl) {
      this.inspectionsAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.inspectionsAbortCtrl = ctrl;
    const seq = ++this.inspectionsSeq;
    const gen = appSession.sessionGeneration;

    this.loadingInspections = true;
    try {
      const data = await fetchChecklistInspections(this.buildCurrentHistoryParams(), {
        signal: ctrl.signal,
      });
      if (
        gen !== appSession.sessionGeneration ||
        ctrl.signal.aborted ||
        seq !== this.inspectionsSeq
      ) {
        return;
      }
      this.inspectionsData = data;
    } catch (err) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        gen !== appSession.sessionGeneration ||
        seq !== this.inspectionsSeq
      ) {
        return;
      }
      logStoreLoadError('Error cargando inspecciones de checklists:', err);
    } finally {
      if (this.inspectionsAbortCtrl === ctrl) {
        this.inspectionsAbortCtrl = null;
        this.loadingInspections = false;
      }
    }
  };

  addFieldPhotos = async (
    files: FileList | File[],
    targetItemId = ''
  ): Promise<void> => {
    const tpl = this.selectedApplyTemplate;
    const maxPhotos = tpl ? tpl.max_photos : 6;
    if (maxPhotos <= 0) {
      appSession.showNotification(
        'Esta plantilla está configurada sin anexos fotográficos.',
        'warning',
        'Sin Anexos'
      );
      return;
    }
    const list = Array.from(files);
    if (list.length === 0) return;

    const remaining =
      maxPhotos -
      this.pendingPhotos.length -
      this.existingAttachments.filter((a) => !this.removedAttachmentIds.includes(a.id)).length;
    if (remaining <= 0) {
      appSession.showNotification(
        `Ya alcanzaste el límite máximo de ${maxPhotos} fotos para esta plantilla.`,
        'warning',
        'Límite de Evidencias'
      );
      return;
    }

    let targetLabel = '';
    if (targetItemId && tpl) {
      for (const cat of tpl.categories) {
        const hit = cat.items.find((i) => i.id === targetItemId);
        if (hit) {
          targetLabel = hit.label;
          break;
        }
      }
    }

    if (this.compressingPhotos) {
      appSession.showNotification(
        'Espera un momento a que termine la compresión actual antes de agregar más fotos.',
        'info',
        'Procesando Evidencias'
      );
      return;
    }

    const toProcess = list.slice(0, remaining);
    if (list.length > remaining) {
      appSession.showNotification(
        `Solo se procesaron ${remaining} foto(s) porque el máximo permitido es ${maxPhotos}.`,
        'info',
        'Cupo de Evidencias'
      );
    }

    if (this.photoCompressAbortCtrl) {
      this.photoCompressAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.photoCompressAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;
    const startInspId = this.activeInspectionId;
    const startTechId = this.selectedTechId;
    const startTplId = this.selectedTemplateId;
    const startDate = this.inspectionDate;

    this.compressingPhotos = true;
    const next: PendingChecklistPhoto[] = [];
    try {
      for (const file of toProcess) {
        if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) {
          revokeCompressedPreviewUrls(next);
          return;
        }
        const res = await compressFieldImage(file, { signal: ctrl.signal });
        if (
          ctrl.signal.aborted ||
          appSession.sessionGeneration !== startGen ||
          this.activeInspectionId !== startInspId ||
          this.selectedTechId !== startTechId ||
          this.selectedTemplateId !== startTplId ||
          this.inspectionDate !== startDate
        ) {
          revokeCompressedPreviewUrls([res, ...next]);
          return;
        }
        next.push({
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
          blob: res.blob,
          previewUrl: res.previewUrl,
          filename: res.filename,
          mimeType: res.mimeType,
          width: res.width,
          height: res.height,
          originalSizeBytes: res.originalSizeBytes,
          compressedSizeBytes: res.compressedSizeBytes,
          savedPct: res.savedPct,
          caption: targetLabel
            ? targetLabel.slice(0, 120)
            : file.name.replace(/\.[^.]+$/, '').slice(0, 80),
          itemId: targetItemId,
        });
      }
      this.pendingPhotos = [...this.pendingPhotos, ...next];
    } catch (err: any) {
      revokeCompressedPreviewUrls(next);
      if (isImageProcessingAbortError(err) || ctrl.signal.aborted || appSession.sessionGeneration !== startGen) {
        return;
      }
      appSession.showNotification(
        err?.message || 'No se pudo comprimir la fotografía seleccionada.',
        'error',
        'Error en Evidencia'
      );
    } finally {
      if (this.photoCompressAbortCtrl === ctrl) {
        this.photoCompressAbortCtrl = null;
        this.compressingPhotos = false;
      }
    }
  };

  setExistingAttachmentItem = (attachmentId: string, itemId: string): void => {
    if (!this.isSessionUnlocked) return;
    this.existingAttachmentItemOverrides = {
      ...this.existingAttachmentItemOverrides,
      [attachmentId]: itemId,
    };
    this.persistActiveDraft();
  };

  removePendingPhoto(id: string): void {
    const target = this.pendingPhotos.find((p) => p.id === id);
    if (target) {
      try {
        URL.revokeObjectURL(target.previewUrl);
      } catch {
        // ignore
      }
    }
    this.pendingPhotos = this.pendingPhotos.filter((p) => p.id !== id);
  }

  checkExistingForSelection = async (): Promise<void> => {
    if (this.isSessionUnlocked || !appSession.canViewChecklists) {
      if (this.checkExistingAbortCtrl) {
        this.checkExistingAbortCtrl.abort('session_unlocked');
        this.checkExistingAbortCtrl = null;
      }
      this.existingConflict = null;
      return;
    }
    const tpl = this.selectedApplyTemplate;
    if (!tpl || !this.selectedTechId || !this.inspectionDate) {
      this.existingConflict = null;
      return;
    }
    if (this.checkExistingAbortCtrl) {
      this.checkExistingAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.checkExistingAbortCtrl = ctrl;
    const gen = appSession.sessionGeneration;

    this.checkingExisting = true;
    try {
      const res = await checkExistingChecklistInspection(
        {
          template_id: tpl.id,
          technician_id: this.selectedTechId,
          inspection_date: this.inspectionDate,
        },
        { signal: ctrl.signal }
      );
      if (gen !== appSession.sessionGeneration || ctrl.signal.aborted) return;
      this.existingConflict = res;
    } catch (err) {
      if (isIgnorableSessionOrAbortError(err)) return;
      this.existingConflict = null;
    } finally {
      if (this.checkExistingAbortCtrl === ctrl) {
        this.checkExistingAbortCtrl = null;
        this.checkingExisting = false;
      }
    }
  };

  hydrateFromInspectionDetail(detail: ChecklistInspectionDetail): void {
    this.revokePendingPhotoUrls();
    this.pendingPhotos = [];
    this.removedAttachmentIds = [];
    this.existingAttachmentItemOverrides = {};
    const insp = detail.inspection;
    this.activeInspectionId = insp.id;
    this.activeInspectionVersion = insp.version ?? 1;
    this.activeWorkflowStatus = insp.workflow_status;
    this.activeReopenReason = insp.reopen_request_reason || insp.reopen_review_note || null;
    this.selectedTechId = insp.technician_id;
    this.selectedBaseId = insp.base_id || '';
    this.inspectionDate = insp.inspection_date;
    this.vehiclePlate = insp.vehicle_plate || '';
    this.isInspectionAbsent = Boolean(insp.is_absent || insp.result_status === 'AUSENTE');
    this.generalNotes = insp.general_notes || '';
    this.selectedAssistantIds = (detail.assistants || [])
      .map((a) => a.technician_id)
      .filter((x): x is string => Boolean(x));
    const nextAttMap: Record<string, AssistantAttendanceDraft> = {};
    for (const a of detail.assistants || []) {
      if (!a.technician_id) continue;
      nextAttMap[a.technician_id] = {
        attendanceStatus: a.attendance_status === 'AUSENTE' ? 'AUSENTE' : 'PRESENTE',
        absenceNote: a.absence_note || '',
      };
    }
    this.assistantAttendanceById = nextAttMap;
    if (insp.template_id) {
      this.selectedTemplateId = insp.template_id;
    }

    const snapshotTpl = buildTemplateViewFromDetail(detail);
    // Conserva max_photos / meta actual si la plantilla original existe, manteniendo los ítems del snapshot
    const liveTpl = insp.template_id
      ? this.templates.find((t) => t.id === insp.template_id)
      : undefined;
    if (liveTpl) {
      snapshotTpl.max_photos = liveTpl.max_photos;
      snapshotTpl.allow_na = liveTpl.allow_na;
      snapshotTpl.allow_absent_zero = liveTpl.allow_absent_zero;
      snapshotTpl.description = liveTpl.description;
      snapshotTpl.audit_type_color = liveTpl.audit_type_color;
      snapshotTpl.audit_type_name = liveTpl.audit_type_name;
    }
    this.activeSessionTemplateSnapshot = snapshotTpl;

    const draftAnswers: Record<string, LiveAnswerDraft> = {};
    for (const ans of detail.answers) {
      const key = ans.item_id || ans.id;
      draftAnswers[key] = {
        state: ans.state,
        note: ans.note || '',
        actualQuantity: ans.actual_quantity ?? null,
      };
    }
    this.answersByItem = draftAnswers;
    this.existingAttachments = [...detail.attachments];
    this.existingConflict = null;
    this.selectedDetail = null;
  }

  openResumeInApplyTab = async (id: string): Promise<void> => {
    if (this.detailAbortCtrl) {
      this.detailAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.detailAbortCtrl = ctrl;
    const seq = ++this.detailSeq;
    const startGen = appSession.sessionGeneration;

    this.loadingDetail = true;
    try {
      const detail = await fetchChecklistInspectionDetail(id, { signal: ctrl.signal });
      if (
        ctrl.signal.aborted ||
        seq !== this.detailSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      if (detail.inspection.workflow_status === 'FINALIZADA') {
        this.selectedDetail = detail;
        appSession.showNotification(
          'Esta auditoría ya está finalizada. Solicita reapertura para poder editarla.',
          'info',
          'Auditoría Finalizada'
        );
        return;
      }
      this.hydrateFromInspectionDetail(detail);
      const userId = appSession.currentUser?.id;
      const savedDraft = userId
        ? loadChecklistDraftFromStorage(this.getDraftStorage(), userId, detail.inspection.id)
        : null;
      if (savedDraft) {
        const merged = mergeDraftWithServerDetail(savedDraft, detail);
        this.vehiclePlate = merged.vehiclePlate;
        this.generalNotes = merged.generalNotes;
        this.isInspectionAbsent = merged.isAbsent;
        this.selectedAssistantIds = merged.selectedAssistantIds;
        this.assistantAttendanceById = merged.assistantAttendanceById;
        this.removedAttachmentIds = merged.removedAttachmentIds;
        this.existingAttachmentItemOverrides = merged.existingAttachmentItemOverrides;
        this.answersByItem = merged.answersByItem;
      }
      appSession.checklistSubtab = 'apply';
      appSession.showNotification(
        savedDraft
          ? 'Auditoría retomada junto con tu borrador local no guardado.'
          : detail.inspection.workflow_status === 'REABIERTA'
            ? 'Auditoría reabierta lista para editar y volver a concluir.'
            : 'Auditoría en curso retomada.',
        'info',
        'Sesión Desbloqueada'
      );
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== this.detailSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      appSession.showNotification(
        err?.message || 'No se pudo cargar la auditoría.',
        'error',
        'Error'
      );
    } finally {
      if (this.detailAbortCtrl === ctrl) {
        this.detailAbortCtrl = null;
        this.loadingDetail = false;
      }
    }
  };

  beginInspection = async (technicianHasBase: boolean): Promise<boolean> => {
    if (!appSession.canApplyChecklists) return false;
    const tpl = this.selectedApplyTemplate;
    if (!tpl) {
      appSession.showNotification('Selecciona una plantilla de checklist.', 'warning', 'Validación');
      return false;
    }
    if (!this.selectedTechId) {
      appSession.showNotification('Selecciona un técnico registrado.', 'warning', 'Validación');
      return false;
    }
    if (!technicianHasBase && !this.selectedBaseId && !appSession.currentUser?.all_bases) {
      appSession.showNotification(
        'Selecciona la base operativa donde se realiza la auditoría.',
        'warning',
        'Base Requerida'
      );
      return false;
    }

    const startGen = appSession.sessionGeneration;
    this.startingInspection = true;
    try {
      const structuredAssistants = tpl.allow_assistants
        ? this.buildStructuredAssistantsPayload()
        : [];
      const detail = await startChecklistInspection({
        template_id: tpl.id,
        technician_id: this.selectedTechId,
        base_id: this.selectedBaseId || null,
        inspection_date: this.inspectionDate || undefined,
        vehicle_plate: this.vehiclePlate.trim() || undefined,
        assistant_ids: structuredAssistants.map((a) => a.technician_id),
        assistants: structuredAssistants,
        is_absent: tpl.allow_absent_zero ? this.isInspectionAbsent : false,
      });
      if (startGen !== appSession.sessionGeneration) return false;

      this.startConfirmModalOpen = false;
      this.hydrateFromInspectionDetail(detail);
      this.persistActiveDraft();
      appSession.showNotification(
        'Auditoría iniciada y desbloqueada. Al terminar presiona "Concluir Auditoría".',
        'success',
        'Auditoría Iniciada'
      );
      void this.loadInspections(true);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) {
        return false;
      }
      this.startConfirmModalOpen = false;
      appSession.showNotification(
        err?.message || 'No se pudo iniciar la auditoría.',
        'error',
        'Bloqueo / Validación'
      );
      void this.checkExistingForSelection();
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void this.loadInspections();
      }
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.startingInspection = false;
      }
    }
  };

  toggleRemoveExistingAttachment(attId: string): void {
    if (!this.isSessionUnlocked) return;
    if (this.removedAttachmentIds.includes(attId)) {
      this.removedAttachmentIds = this.removedAttachmentIds.filter((x) => x !== attId);
    } else {
      this.removedAttachmentIds = [...this.removedAttachmentIds, attId];
    }
    this.persistActiveDraft();
  }

  saveOrConcludeInspection = async (conclude: boolean): Promise<boolean> => {
    if (!appSession.canApplyChecklists || !this.activeInspectionId) return false;
    const tpl = this.selectedApplyTemplate;
    if (!tpl) return false;

    const isAbsentSubmission = Boolean(
      this.isInspectionAbsent &&
        (tpl.allow_absent_zero || this.activeWorkflowStatus === 'REABIERTA')
    );
    const score = this.liveScore;
    if (conclude && !isAbsentSubmission) {
      if (score.maxPoints <= 0) {
        appSession.showNotification(
          'Debes evaluar al menos un ítem aplicable (no todos pueden quedar en N/A).',
          'warning',
          'Validación'
        );
        return false;
      }
      if (tpl.track_quantities && score.missingQuantityLabels.length > 0) {
        appSession.showNotification(
          `Ingresa la cantidad encontrada en campo para "${score.missingQuantityLabels[0]}".`,
          'warning',
          'Cantidad Requerida'
        );
        return false;
      }
      if (score.requiredPhotoCount > 0 && (tpl.max_photos <= 0 || score.requiredPhotoCount > tpl.max_photos)) {
        appSession.showNotification(
          `Esta plantilla tiene ${score.requiredPhotoCount} ítem(s) con foto obligatoria pero Máx. Fotos es ${tpl.max_photos}. Ajusta Máx. Fotos en Plantillas o marca N/A donde aplique.`,
          'warning',
          'Configuración de Fotos'
        );
        return false;
      }
      if (score.missingPhotoLabels.length > 0) {
        appSession.showNotification(
          `Falta(n) ${score.missingPhotoLabels.length} fotografía(s) obligatoria(s) por ítem (ej. "${score.missingPhotoLabels[0]}"). Sube la foto desde la tarjeta del ítem o vincúlala.`,
          'warning',
          'Fotografía Obligatoria por Ítem'
        );
        return false;
      }
    }

    const attachmentItemUpdates = Object.entries(this.existingAttachmentItemOverrides)
      .filter(([attId]) => !this.removedAttachmentIds.includes(attId))
      .map(([attachment_id, rawItemId]) => ({
        attachment_id,
        item_id: rawItemId || null,
      }));

    const startGen = appSession.sessionGeneration;
    const targetInspectionId = this.activeInspectionId;
    this.persistActiveDraft();

    this.submittingInspection = true;
    try {
      const structuredAssistants = tpl.allow_assistants
        ? this.buildStructuredAssistantsPayload()
        : [];
      const detail = await saveChecklistInspection(targetInspectionId, {
        vehicle_plate: this.vehiclePlate.trim(),
        general_notes: this.generalNotes.trim() || undefined,
        assistant_ids: structuredAssistants.map((a) => a.technician_id),
        assistants: structuredAssistants,
        is_absent: isAbsentSubmission,
        answers: buildAnswerPayloadList(tpl, this.answersByItem, isAbsentSubmission),
        photos: this.pendingPhotos.map((p) => ({
          blob: p.blob,
          filename: p.filename,
          meta: {
            caption: p.caption.trim() || null,
            item_id: p.itemId || null,
            original_size_bytes: p.originalSizeBytes,
          },
        })),
        removed_attachment_ids: this.removedAttachmentIds,
        attachment_item_updates: attachmentItemUpdates,
        conclude,
        expected_version: this.activeInspectionVersion ?? 1,
      });
      if (startGen !== appSession.sessionGeneration) return false;

      if (conclude) {
        this.clearActiveSessionState(true);
        this.selectedDetail = detail;
        appSession.showNotification(
          detail.inspection.is_absent || detail.inspection.result_status === 'AUSENTE'
            ? 'Auditoría concluida como AUSENTE (0% global).'
            : `Auditoría concluida y cerrada: ${detail.inspection.score_pct}% global.`,
          detail.inspection.is_absent || detail.inspection.result_status === 'AUSENTE'
            ? 'warning'
            : 'success',
          'Auditoría Finalizada'
        );
        await Promise.all([this.loadInspections(true), this.loadTemplates()]);
        if (startGen !== appSession.sessionGeneration) return false;
        void this.checkExistingForSelection();
        emitDomainEvent('mctAlerts:reload');
        broadcastCrossTabDomainEvent('mctAlerts:reload', undefined, appSession.currentUser?.id);
      } else {
        this.clearPersistedDraftFor(targetInspectionId);
        this.hydrateFromInspectionDetail(detail);
        appSession.showNotification(
          'Avance y evidencias guardadas en la auditoría abierta.',
          'success',
          'Avance Guardado'
        );
        void this.loadInspections();
      }
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) {
        return false;
      }
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        try {
          const latest = await fetchChecklistInspectionDetail(targetInspectionId);
          if (startGen !== appSession.sessionGeneration) return false;
          void this.loadInspections();

          if (latest.inspection.workflow_status === 'FINALIZADA') {
            this.clearActiveSessionState(true);
            this.selectedDetail = latest;
            appSession.showNotification(
              `Esta auditoría ya fue finalizada en otra pestaña o sesión (v${latest.inspection.version ?? 1}). Se mostró el detalle actualizado.`,
              'warning',
              'Auditoría Ya Finalizada'
            );
          } else {
            const validAttachmentIds = new Set(latest.attachments.map((a) => a.id));
            this.activeInspectionVersion = latest.inspection.version ?? 1;
            this.activeWorkflowStatus = latest.inspection.workflow_status;
            this.existingAttachments = [...latest.attachments];
            this.removedAttachmentIds = this.removedAttachmentIds.filter((id) =>
              validAttachmentIds.has(id)
            );
            const cleanOverrides: Record<string, string> = {};
            for (const [attId, itemId] of Object.entries(this.existingAttachmentItemOverrides)) {
              if (validAttachmentIds.has(attId)) {
                cleanOverrides[attId] = itemId;
              }
            }
            this.existingAttachmentItemOverrides = cleanOverrides;
            this.persistActiveDraft();
            appSession.showNotification(
              `Otro usuario o pestaña guardó cambios (ahora v${this.activeInspectionVersion}). Conservamos tus respuestas y fotos; revisa y presiona Guardar o Concluir nuevamente.`,
              'warning',
              'Conflicto de Concurrencia Resuelto'
            );
          }
        } catch {
          appSession.showNotification(
            err?.message || 'Conflicto de versión (409/428). Recarga el historial e intenta de nuevo.',
            'warning',
            'Conflicto de Concurrencia'
          );
        }
        return false;
      }
      appSession.showNotification(
        err?.message || 'Error guardando la auditoría.',
        'error',
        'Error'
      );
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.submittingInspection = false;
      }
    }
  };

  private resolveInspectionVersion(id: string, explicitVersion?: number): number {
    if (typeof explicitVersion === 'number' && Number.isFinite(explicitVersion)) {
      return explicitVersion;
    }
    if (this.selectedDetail?.inspection.id === id) {
      return this.selectedDetail.inspection.version ?? 1;
    }
    if (this.activeInspectionId === id && this.activeInspectionVersion !== null) {
      return this.activeInspectionVersion;
    }
    const listed = this.inspectionsData?.items.find((row) => row.id === id);
    return listed?.version ?? 1;
  }

  exitUnlockedSession = (): void => {
    if (!this.activeInspectionId) return;
    const inspId = this.activeInspectionId;
    const expectedVersion = this.resolveInspectionVersion(inspId, this.activeInspectionVersion ?? undefined);
    const isDraft = this.activeWorkflowStatus === 'EN_CURSO';
    if (!isDraft) {
      this.clearActiveSessionState(true);
      void this.checkExistingForSelection();
      return;
    }
    const startGen = appSession.sessionGeneration;
    appSession.requestDeleteConfirmation(
      'Cancelar Auditoría en Curso',
      'Se descartará esta auditoría en curso (aún no concluida) para liberar al técnico y la fecha seleccionada.',
      async () => {
        try {
          await deleteChecklistInspection(inspId, expectedVersion);
          if (startGen !== appSession.sessionGeneration) return;
          this.clearActiveSessionState(true);
          appSession.showNotification('Auditoría en curso cancelada.', 'info', 'Cancelada');
          await Promise.all([this.loadInspections(), this.loadTemplates()]);
          void this.checkExistingForSelection();
          emitDomainEvent('mctAlerts:reload');
          broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
          broadcastCrossTabDomainEvent('mctAlerts:reload', undefined, appSession.currentUser?.id);
        } catch (err: any) {
          if (
            startGen === appSession.sessionGeneration &&
            err instanceof ApiHttpError &&
            isConcurrencyConflictStatus(err.status)
          ) {
            void this.loadInspections();
            void fetchChecklistInspectionDetail(inspId)
              .then((latest) => {
                if (startGen !== appSession.sessionGeneration) return;
                this.activeInspectionVersion = latest.inspection.version ?? expectedVersion;
                this.activeWorkflowStatus = latest.inspection.workflow_status;
              })
              .catch(() => {});
          }
          throw err;
        }
      },
      {
        actionLabel: 'Descartar Borrador',
        busyLabel: 'Cancelando...',
        countdownLabel: 'Confirmar cancelación',
      }
    );
  };

  sendReopenRequest = async (id: string, reason: string, expectedVersion?: number): Promise<boolean> => {
    if (!appSession.canApplyChecklists) return false;
    const startGen = appSession.sessionGeneration;
    this.reopenActionLoading = true;
    try {
      const ver = this.resolveInspectionVersion(id, expectedVersion);
      const detail = await requestChecklistReopen(id, reason.trim(), ver);
      if (startGen !== appSession.sessionGeneration) return false;
      this.selectedDetail = detail;
      appSession.showNotification(
        'Solicitud enviada a Jefatura / Gerencia para autorizar la reapertura.',
        'success',
        'Solicitud Enviada'
      );
      await this.loadInspections();
      emitDomainEvent('mctAlerts:reload');
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      broadcastCrossTabDomainEvent('mctAlerts:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) {
        return false;
      }
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        try {
          const latest = await fetchChecklistInspectionDetail(id);
          if (startGen === appSession.sessionGeneration) {
            this.selectedDetail = latest;
          }
        } catch {
          // ignorar
        }
        void this.loadInspections();
        appSession.showNotification(
          'La auditoría cambió de versión recientemente. Se actualizó su ficha; intenta enviar la solicitud nuevamente.',
          'warning',
          'Versión Actualizada'
        );
        return false;
      }
      appSession.showNotification(
        err?.message || 'No se pudo enviar la solicitud de reapertura.',
        'error',
        'Error'
      );
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.reopenActionLoading = false;
      }
    }
  };

  submitReviewReopen = async (
    id: string,
    decision: 'APPROVE' | 'REJECT',
    note?: string,
    expectedVersion?: number
  ): Promise<boolean> => {
    if (!appSession.canApproveChecklistReopen) return false;
    const startGen = appSession.sessionGeneration;
    this.reopenActionLoading = true;
    try {
      const ver = this.resolveInspectionVersion(id, expectedVersion);
      const detail = await reviewChecklistReopen(id, {
        decision,
        note: note?.trim() || undefined,
        expected_version: ver,
      });
      if (startGen !== appSession.sessionGeneration) return false;
      this.selectedDetail = detail;
      appSession.showNotification(
        decision === 'APPROVE'
          ? 'Auditoría reabierta. Ya puede editarse o adjuntar fotos faltantes y volver a concluir.'
          : 'Solicitud de reapertura rechazada.',
        decision === 'APPROVE' ? 'success' : 'info',
        decision === 'APPROVE' ? 'Reapertura Autorizada' : 'Solicitud Rechazada'
      );
      await this.loadInspections();
      emitDomainEvent('mctAlerts:reload');
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      broadcastCrossTabDomainEvent('mctAlerts:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) {
        return false;
      }
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        try {
          const latest = await fetchChecklistInspectionDetail(id);
          if (startGen === appSession.sessionGeneration) {
            this.selectedDetail = latest;
          }
        } catch {
          // ignorar
        }
        void this.loadInspections();
        appSession.showNotification(
          'El estado de esta auditoría cambió en otra sesión. Se recargó la ficha actual; puedes reintentar ahora.',
          'warning',
          'Conflicto de Concurrencia'
        );
        return false;
      }
      appSession.showNotification(
        err?.message || 'No se pudo procesar la autorización.',
        'error',
        'Error'
      );
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.reopenActionLoading = false;
      }
    }
  };

  submitInspection = async (technicianHasBase: boolean): Promise<boolean> => {
    return this.beginInspection(technicianHasBase);
  };

  openInspectionDetail = async (id: string): Promise<void> => {
    if (this.detailAbortCtrl) {
      this.detailAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.detailAbortCtrl = ctrl;
    const seq = ++this.detailSeq;
    const startGen = appSession.sessionGeneration;

    this.loadingDetail = true;
    try {
      const detail = await fetchChecklistInspectionDetail(id, { signal: ctrl.signal });
      if (
        ctrl.signal.aborted ||
        seq !== this.detailSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      this.selectedDetail = detail;
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== this.detailSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      appSession.showNotification(
        err?.message || 'No se pudo cargar el detalle de la inspección.',
        'error',
        'Error'
      );
    } finally {
      if (this.detailAbortCtrl === ctrl) {
        this.detailAbortCtrl = null;
        this.loadingDetail = false;
      }
    }
  };

  requestDeleteInspection = (
    id: string,
    techName: string,
    isDraft = false,
    expectedVersion?: number
  ): void => {
    if (!appSession.canManageChecklistTemplates && !(isDraft && appSession.canApplyChecklists)) return;
    const resolvedVersion = this.resolveInspectionVersion(id, expectedVersion);
    const startGen = appSession.sessionGeneration;
    appSession.requestDeleteConfirmation(
      'Eliminar Inspección de Checklist',
      `Se eliminará permanentemente la inspección de "${techName}" junto con sus fotografías adjuntas. Esta acción quedará registrada en auditoría.`,
      async () => {
        try {
          await deleteChecklistInspection(id, resolvedVersion);
          if (startGen !== appSession.sessionGeneration) return;
          this.clearPersistedDraftFor(id);
          if (this.selectedDetail?.inspection.id === id) {
            this.selectedDetail = null;
          }
          if (this.activeInspectionId === id) {
            this.clearActiveSessionState(true);
          }
          appSession.showNotification('Inspección eliminada correctamente.', 'success', 'Eliminada');
          await Promise.all([this.loadInspections(), this.loadTemplates()]);
          void this.checkExistingForSelection();
          emitDomainEvent('mctAlerts:reload');
          broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
          broadcastCrossTabDomainEvent('mctAlerts:reload', undefined, appSession.currentUser?.id);
        } catch (err: any) {
          if (
            startGen === appSession.sessionGeneration &&
            err instanceof ApiHttpError &&
            isConcurrencyConflictStatus(err.status)
          ) {
            void this.loadInspections();
            if (this.selectedDetail?.inspection.id === id) {
              void fetchChecklistInspectionDetail(id)
                .then((latest) => {
                  if (startGen === appSession.sessionGeneration) {
                    this.selectedDetail = latest;
                  }
                })
                .catch(() => {});
            }
          }
          throw err;
        }
      },
      {
        actionLabel: 'Eliminar Inspección',
        busyLabel: 'Eliminando...',
        countdownLabel: 'Confirmación de seguridad',
      }
    );
  };

  private triggerExcelDownload(blob: Blob, filename: string): void {
    const url = URL.createObjectURL(blob);
    const timerId = window.setTimeout(() => {
      this.activeDownloadUrls.delete(url);
      try {
        URL.revokeObjectURL(url);
      } catch {
        // ignore
      }
    }, 4000);
    this.activeDownloadUrls.set(url, timerId);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  }

  handleExportExcel = async (): Promise<void> => {
    if (!appSession.canExportChecklists || this.exportingExcel) return;
    if (this.exportExcelAbortCtrl) {
      this.exportExcelAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.exportExcelAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;

    this.exportingExcel = true;
    try {
      const { blob, filename } = await exportChecklistsExcel(
        this.buildCurrentHistoryParams(),
        { signal: ctrl.signal }
      );
      if (ctrl.signal.aborted || startGen !== appSession.sessionGeneration) return;
      this.triggerExcelDownload(blob, filename);
      appSession.showNotification('Reporte Excel descargado correctamente.', 'success', 'Excel Listo');
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      appSession.showNotification(
        err?.message || 'No se pudo generar el archivo Excel.',
        'error',
        'Error de Exportación'
      );
    } finally {
      if (this.exportExcelAbortCtrl === ctrl) {
        this.exportExcelAbortCtrl = null;
        this.exportingExcel = false;
      }
    }
  };

  handleExportIndividualExcel = async (inspectionId: string): Promise<void> => {
    if (!appSession.canExportChecklists || !inspectionId || this.exportingInspectionId) return;
    if (this.exportIndivAbortCtrl) {
      this.exportIndivAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.exportIndivAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;

    this.exportingInspectionId = inspectionId;
    try {
      const { blob, filename } = await exportIndividualChecklistExcel(inspectionId, {
        signal: ctrl.signal,
      });
      if (ctrl.signal.aborted || startGen !== appSession.sessionGeneration) return;
      this.triggerExcelDownload(blob, filename);
      appSession.showNotification(
        'Ficha Excel imprimible con fotografías descargada.',
        'success',
        'Ficha Lista'
      );
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      appSession.showNotification(
        err?.message || 'No se pudo generar la ficha Excel de auditoría.',
        'error',
        'Error de Exportación'
      );
    } finally {
      if (this.exportIndivAbortCtrl === ctrl) {
        this.exportIndivAbortCtrl = null;
        this.exportingInspectionId = null;
      }
    }
  };

  private mergeUpdatedTemplate(updated: ChecklistTemplateView): void {
    const idx = this.templates.findIndex((t) => t.id === updated.id);
    if (idx === -1) {
      this.templates = [...this.templates, updated];
    } else {
      const copy = [...this.templates];
      copy[idx] = updated;
      this.templates = copy;
    }
    if (this.selectedTemplateId === updated.id) {
      const prevAnswers = this.answersByItem;
      const rebuilt = buildDefaultAnswersForTemplate(updated);
      for (const k of Object.keys(rebuilt)) {
        if (prevAnswers[k]) rebuilt[k] = prevAnswers[k];
      }
      this.answersByItem = rebuilt;
    }
  }

  createTemplate = async (payload: CreateChecklistTemplateRequest): Promise<ChecklistTemplateView | null> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const created = await createChecklistTemplate(payload);
      if (startGen !== appSession.sessionGeneration) return null;
      this.mergeUpdatedTemplate(created);
      this.configTemplateId = created.id;
      void this.loadAuditTypes(true);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification(`Plantilla "${created.name}" creada.`, 'success', 'Plantilla Creada');
      return created;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return null;
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void this.loadTemplates(true);
      }
      appSession.showNotification(err?.message || 'No se pudo crear la plantilla.', 'error', 'Error');
      return null;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  updateTemplate = async (id: string, payload: UpdateChecklistTemplateRequest): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await updateChecklistTemplate(id, payload);
      if (startGen !== appSession.sessionGeneration) return false;
      this.mergeUpdatedTemplate(updated);
      void this.loadAuditTypes(true);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification('Configuración de plantilla guardada.', 'success', 'Guardado');
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void this.loadTemplates(true);
      }
      appSession.showNotification(err?.message || 'No se pudo guardar la plantilla.', 'error', 'Error');
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  requestDeleteTemplate = (tpl: ChecklistTemplateView): void => {
    const startGen = appSession.sessionGeneration;
    appSession.requestDeleteConfirmation(
      'Eliminar Plantilla de Checklist',
      `Se eliminará la plantilla "${tpl.name}". Las inspecciones históricas ya aplicadas conservarán su puntaje y respuestas originales.`,
      async () => {
        await deleteChecklistTemplate(tpl.id);
        if (startGen !== appSession.sessionGeneration) return;
        this.templates = this.templates.filter((t) => t.id !== tpl.id);
        if (this.configTemplateId === tpl.id) {
          this.configTemplateId = this.templates[0]?.id ?? '';
        }
        if (this.selectedTemplateId === tpl.id && !this.isSessionUnlocked) {
          const nextApply = this.activeTemplates[0] ?? null;
          this.selectApplyTemplate(nextApply?.id ?? '');
        }
        void this.loadAuditTypes(true);
        broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
        appSession.showNotification('Plantilla eliminada.', 'success', 'Eliminada');
      },
      {
        actionLabel: 'Eliminar Plantilla',
        busyLabel: 'Eliminando...',
        countdownLabel: 'Confirmar eliminación',
      }
    );
  };

  loadAuditTypes = async (forceIncludeInactive = false): Promise<void> => {
    if (!appSession.canViewChecklists || !appSession.currentUser) return;
    if (this.auditTypesAbortCtrl) {
      this.auditTypesAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    this.auditTypesAbortCtrl = ctrl;
    const seq = ++this.auditTypesSeq;
    const startGen = appSession.sessionGeneration;

    this.loadingAuditTypes = true;
    try {
      const includeInactive = forceIncludeInactive && appSession.canManageChecklistTemplates;
      const list = await fetchChecklistAuditTypes(includeInactive, { signal: ctrl.signal });
      if (
        ctrl.signal.aborted ||
        seq !== this.auditTypesSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      this.auditTypes = list;
    } catch (err) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== this.auditTypesSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      logStoreLoadError('checklist-audit-types', err);
    } finally {
      if (this.auditTypesAbortCtrl === ctrl) {
        this.auditTypesAbortCtrl = null;
        this.loadingAuditTypes = false;
      }
    }
  };

  createAuditType = async (
    payload: CreateChecklistAuditTypeRequest
  ): Promise<ChecklistAuditType | null> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const created = await createChecklistAuditType(payload);
      if (startGen !== appSession.sessionGeneration) return null;
      await this.loadAuditTypes(true);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification(
        `Tipo de auditoría "${created.name}" creado.`,
        'success',
        'Tipo Creado'
      );
      return created;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return null;
      appSession.showNotification(
        err?.message || 'No se pudo crear el tipo de auditoría.',
        'error',
        'Error'
      );
      return null;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  updateAuditType = async (
    id: string,
    payload: UpdateChecklistAuditTypeRequest
  ): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      await updateChecklistAuditType(id, payload);
      if (startGen !== appSession.sessionGeneration) return false;
      await Promise.all([this.loadAuditTypes(true), this.loadTemplates(true)]);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification(
        'Tipo de auditoría actualizado correctamente.',
        'success',
        'Actualizado'
      );
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      appSession.showNotification(
        err?.message || 'No se pudo actualizar el tipo de auditoría.',
        'error',
        'Error'
      );
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  requestDeleteAuditType = (auditType: ChecklistAuditType): void => {
    const startGen = appSession.sessionGeneration;
    const linkedWarn =
      auditType.templates_count > 0
        ? ` Tiene ${auditType.templates_count} plantilla(s) vinculada(s) que pasarán a "Sin clasificar".`
        : '';
    appSession.requestDeleteConfirmation(
      'Eliminar Tipo de Auditoría',
      `Se eliminará el tipo "${auditType.name}".${linkedWarn} Las inspecciones históricas ya aplicadas conservarán su etiqueta original.`,
      async () => {
        await deleteChecklistAuditType(auditType.id);
        if (startGen !== appSession.sessionGeneration) return;
        if (this.historyAuditTypeId === auditType.id) {
          this.historyAuditTypeId = '';
        }
        await Promise.all([this.loadAuditTypes(true), this.loadTemplates(true)]);
        broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
        appSession.showNotification('Tipo de auditoría eliminado.', 'success', 'Eliminado');
      },
      {
        actionLabel: 'Eliminar Tipo',
        busyLabel: 'Eliminando...',
        countdownLabel: 'Confirmar eliminación',
      }
    );
  };

  addCategory = async (templateId: string, name: string): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await createChecklistCategory(templateId, { name });
      if (startGen !== appSession.sessionGeneration) return false;
      this.mergeUpdatedTemplate(updated);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification(`Categoría "${name}" agregada.`, 'success', 'Categoría Agregada');
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      appSession.showNotification(err?.message || 'Error creando categoría.', 'error', 'Error');
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  renameCategory = async (categoryId: string, name: string, sortOrder?: number): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await updateChecklistCategory(categoryId, { name, sort_order: sortOrder });
      if (startGen !== appSession.sessionGeneration) return false;
      this.mergeUpdatedTemplate(updated);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      appSession.showNotification(err?.message || 'Error actualizando categoría.', 'error', 'Error');
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  removeCategory = async (categoryId: string, catName: string): Promise<void> => {
    const startGen = appSession.sessionGeneration;
    appSession.requestDeleteConfirmation(
      'Eliminar Categoría',
      `Se eliminará la categoría "${catName}" y sus ítems configurados.`,
      async () => {
        const updated = await deleteChecklistCategory(categoryId);
        if (startGen !== appSession.sessionGeneration) return;
        this.mergeUpdatedTemplate(updated);
        broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
        appSession.showNotification('Categoría eliminada.', 'success', 'Eliminada');
      },
      {
        actionLabel: 'Eliminar Categoría',
        busyLabel: 'Eliminando...',
        countdownLabel: 'Confirmar eliminación',
      }
    );
  };

  addItem = async (
    categoryId: string,
    payload: {
      label: string;
      points: number;
      expected_quantity?: number;
      is_critical: boolean;
      require_photo: boolean;
    }
  ): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await createChecklistItem(categoryId, payload);
      if (startGen !== appSession.sessionGeneration) return false;
      this.mergeUpdatedTemplate(updated);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification('Ítem agregado correctamente.', 'success', 'Ítem Agregado');
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      appSession.showNotification(err?.message || 'Error creando ítem.', 'error', 'Error');
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  patchItem = async (
    itemId: string,
    payload: {
      label: string;
      points?: number;
      expected_quantity?: number;
      is_critical?: boolean;
      require_photo?: boolean;
      is_active?: boolean;
      sort_order?: number;
    }
  ): Promise<boolean> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await updateChecklistItem(itemId, payload);
      if (startGen !== appSession.sessionGeneration) return false;
      this.mergeUpdatedTemplate(updated);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      return true;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return false;
      appSession.showNotification(err?.message || 'Error actualizando ítem.', 'error', 'Error');
      return false;
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };

  removeItem = async (itemId: string): Promise<void> => {
    const startGen = appSession.sessionGeneration;
    this.savingConfig = true;
    try {
      const updated = await deleteChecklistItem(itemId);
      if (startGen !== appSession.sessionGeneration) return;
      this.mergeUpdatedTemplate(updated);
      broadcastCrossTabDomainEvent('checklists:reload', undefined, appSession.currentUser?.id);
      appSession.showNotification('Ítem eliminado.', 'success', 'Eliminado');
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return;
      appSession.showNotification(err?.message || 'Error eliminando ítem.', 'error', 'Error');
    } finally {
      if (startGen === appSession.sessionGeneration) {
        this.savingConfig = false;
      }
    }
  };
}

export const checklistsStore = new ChecklistsStore();
