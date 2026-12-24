import {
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
  computeLiveChecklistScore,
  type LiveAnswerDraft,
} from '../checklistScoring';
import { compressFieldImage } from '../imageCompression';
import type {
  CheckExistingInspectionResponse,
  ChecklistAnswerState,
  ChecklistAttachmentMeta,
  ChecklistAuditType,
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
import { onDomainEvent } from './domainEvents';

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
  selectedAssistantIds = $state<string[]>([]);
  generalNotes = $state<string>('');
  answersByItem = $state<Record<string, LiveAnswerDraft>>({});
  pendingPhotos = $state<PendingChecklistPhoto[]>([]);
  compressingPhotos = $state<boolean>(false);
  submittingInspection = $state<boolean>(false);

  // Candado previo / sesión en curso / reapertura
  activeInspectionId = $state<string | null>(null);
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
      this.attachedPhotoItemIds
    )
  );

  constructor() {
    appSession.registerSessionResetHook(() => this.reset());
    onDomainEvent('checklists:reload', () => {
      if (appSession.activeView === 'checklists' && appSession.canViewChecklists) {
        void this.loadInspections();
      }
    });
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

  private clearActiveSessionState(): void {
    this.revokePendingPhotoUrls();
    this.pendingPhotos = [];
    this.vehiclePlate = '';
    this.generalNotes = '';
    this.selectedAssistantIds = [];
    this.activeInspectionId = null;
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

  reset(): void {
    this.revokePendingPhotoUrls();
    this.auditTypes = [];
    this.loadingAuditTypes = false;
    this.templates = [];
    this.loadingTemplates = false;
    this.selectedTechId = '';
    this.selectedBaseId = '';
    this.selectedTemplateId = '';
    this.inspectionDate = localTodayIso();
    this.vehiclePlate = '';
    this.selectedAssistantIds = [];
    this.generalNotes = '';
    this.answersByItem = {};
    this.pendingPhotos = [];
    this.compressingPhotos = false;
    this.submittingInspection = false;
    this.activeInspectionId = null;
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
    }
    this.answersByItem = buildDefaultAnswersForTemplate(tpl);
  }

  addAssistant = (techId: string): void => {
    if (!techId || techId === this.selectedTechId) return;
    if (!this.selectedAssistantIds.includes(techId)) {
      this.selectedAssistantIds = [...this.selectedAssistantIds, techId];
    }
  };

  removeAssistant = (techId: string): void => {
    this.selectedAssistantIds = this.selectedAssistantIds.filter((id) => id !== techId);
  };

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
  }

  loadTemplates = async (forceIncludeInactive = false): Promise<void> => {
    if (!appSession.canViewChecklists) return;
    this.loadingTemplates = true;
    try {
      const includeInactive = forceIncludeInactive || appSession.canManageChecklistTemplates;
      const list = await fetchChecklistTemplates(includeInactive);
      this.templates = list;

      const applyList = list.filter((t) => t.is_active);
      if (applyList.length > 0 && !applyList.some((t) => t.id === this.selectedTemplateId)) {
        this.selectApplyTemplate(applyList[0].id);
      } else if (applyList.length > 0 && Object.keys(this.answersByItem).length === 0) {
        const currentTpl = applyList.find((t) => t.id === this.selectedTemplateId) ?? applyList[0];
        this.answersByItem = buildDefaultAnswersForTemplate(currentTpl);
      }

      if (list.length > 0 && !list.some((t) => t.id === this.configTemplateId)) {
        this.configTemplateId = list[0].id;
      }
    } catch (err) {
      logStoreLoadError('Error cargando plantillas de checklists:', err);
    } finally {
      this.loadingTemplates = false;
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
    this.loadingInspections = true;
    try {
      this.inspectionsData = await fetchChecklistInspections(this.buildCurrentHistoryParams());
    } catch (err) {
      logStoreLoadError('Error cargando inspecciones de checklists:', err);
    } finally {
      this.loadingInspections = false;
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

    const toProcess = list.slice(0, remaining);
    if (list.length > remaining) {
      appSession.showNotification(
        `Solo se procesaron ${remaining} foto(s) porque el máximo permitido es ${maxPhotos}.`,
        'info',
        'Cupo de Evidencias'
      );
    }

    this.compressingPhotos = true;
    try {
      const next: PendingChecklistPhoto[] = [];
      for (const file of toProcess) {
        const res = await compressFieldImage(file);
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
      appSession.showNotification(
        err?.message || 'No se pudo comprimir la fotografía seleccionada.',
        'error',
        'Error en Evidencia'
      );
    } finally {
      this.compressingPhotos = false;
    }
  };

  setExistingAttachmentItem = (attachmentId: string, itemId: string): void => {
    if (!this.isSessionUnlocked) return;
    this.existingAttachmentItemOverrides = {
      ...this.existingAttachmentItemOverrides,
      [attachmentId]: itemId,
    };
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
      this.existingConflict = null;
      return;
    }
    const tpl = this.selectedApplyTemplate;
    if (!tpl || !this.selectedTechId || !this.inspectionDate) {
      this.existingConflict = null;
      return;
    }
    this.checkingExisting = true;
    try {
      this.existingConflict = await checkExistingChecklistInspection({
        template_id: tpl.id,
        technician_id: this.selectedTechId,
        inspection_date: this.inspectionDate,
      });
    } catch {
      this.existingConflict = null;
    } finally {
      this.checkingExisting = false;
    }
  };

  hydrateFromInspectionDetail(detail: ChecklistInspectionDetail): void {
    this.revokePendingPhotoUrls();
    this.pendingPhotos = [];
    this.removedAttachmentIds = [];
    this.existingAttachmentItemOverrides = {};
    const insp = detail.inspection;
    this.activeInspectionId = insp.id;
    this.activeWorkflowStatus = insp.workflow_status;
    this.activeReopenReason = insp.reopen_request_reason || insp.reopen_review_note || null;
    this.selectedTechId = insp.technician_id;
    this.selectedBaseId = insp.base_id || '';
    this.inspectionDate = insp.inspection_date;
    this.vehiclePlate = insp.vehicle_plate || '';
    this.generalNotes = insp.general_notes || '';
    this.selectedAssistantIds = (detail.assistants || [])
      .map((a) => a.technician_id)
      .filter((x): x is string => Boolean(x));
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
    this.loadingDetail = true;
    try {
      const detail = await fetchChecklistInspectionDetail(id);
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
      appSession.checklistSubtab = 'apply';
      appSession.showNotification(
        detail.inspection.workflow_status === 'REABIERTA'
          ? 'Auditoría reabierta lista para editar y volver a concluir.'
          : 'Auditoría en curso retomada.',
        'info',
        'Sesión Desbloqueada'
      );
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo cargar la auditoría.',
        'error',
        'Error'
      );
    } finally {
      this.loadingDetail = false;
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

    this.startingInspection = true;
    try {
      const detail = await startChecklistInspection({
        template_id: tpl.id,
        technician_id: this.selectedTechId,
        base_id: this.selectedBaseId || null,
        inspection_date: this.inspectionDate || undefined,
        vehicle_plate: this.vehiclePlate.trim() || undefined,
        assistant_ids: tpl.allow_assistants
          ? this.selectedAssistantIds.filter((id) => id !== this.selectedTechId)
          : [],
      });
      this.startConfirmModalOpen = false;
      this.hydrateFromInspectionDetail(detail);
      appSession.showNotification(
        'Auditoría iniciada y desbloqueada. Al terminar presiona "Concluir Auditoría".',
        'success',
        'Auditoría Iniciada'
      );
      void this.loadInspections(true);
      return true;
    } catch (err: any) {
      this.startConfirmModalOpen = false;
      appSession.showNotification(
        err?.message || 'No se pudo iniciar la auditoría.',
        'error',
        'Bloqueo / Validación'
      );
      void this.checkExistingForSelection();
      return false;
    } finally {
      this.startingInspection = false;
    }
  };

  toggleRemoveExistingAttachment(attId: string): void {
    if (!this.isSessionUnlocked) return;
    if (this.removedAttachmentIds.includes(attId)) {
      this.removedAttachmentIds = this.removedAttachmentIds.filter((x) => x !== attId);
    } else {
      this.removedAttachmentIds = [...this.removedAttachmentIds, attId];
    }
  }

  saveOrConcludeInspection = async (conclude: boolean): Promise<boolean> => {
    if (!appSession.canApplyChecklists || !this.activeInspectionId) return false;
    const tpl = this.selectedApplyTemplate;
    if (!tpl) return false;

    const score = this.liveScore;
    if (conclude) {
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

    this.submittingInspection = true;
    try {
      const detail = await saveChecklistInspection(this.activeInspectionId, {
        vehicle_plate: this.vehiclePlate.trim(),
        general_notes: this.generalNotes.trim() || undefined,
        assistant_ids: tpl.allow_assistants
          ? this.selectedAssistantIds.filter((id) => id !== this.selectedTechId)
          : [],
        answers: buildAnswerPayloadList(tpl, this.answersByItem),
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
      });

      if (conclude) {
        this.clearActiveSessionState();
        this.selectedDetail = detail;
        appSession.showNotification(
          `Auditoría concluida y cerrada: ${detail.inspection.score_pct}% global.`,
          'success',
          'Auditoría Finalizada'
        );
        await Promise.all([this.loadInspections(true), this.loadTemplates()]);
        void this.checkExistingForSelection();
      } else {
        this.hydrateFromInspectionDetail(detail);
        appSession.showNotification(
          'Avance y evidencias guardadas en la auditoría abierta.',
          'success',
          'Avance Guardado'
        );
        void this.loadInspections();
      }
      return true;
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'Error guardando la auditoría.',
        'error',
        'Error'
      );
      return false;
    } finally {
      this.submittingInspection = false;
    }
  };

  exitUnlockedSession = (): void => {
    if (!this.activeInspectionId) return;
    const inspId = this.activeInspectionId;
    const isDraft = this.activeWorkflowStatus === 'EN_CURSO';
    if (!isDraft) {
      this.clearActiveSessionState();
      void this.checkExistingForSelection();
      return;
    }
    appSession.requestDeleteConfirmation(
      'Cancelar Auditoría en Curso',
      'Se descartará esta auditoría en curso (aún no concluida) para liberar al técnico y la fecha seleccionada.',
      async () => {
        await deleteChecklistInspection(inspId);
        this.clearActiveSessionState();
        appSession.showNotification('Auditoría en curso cancelada.', 'info', 'Cancelada');
        await Promise.all([this.loadInspections(), this.loadTemplates()]);
        void this.checkExistingForSelection();
      },
      {
        actionLabel: 'Descartar Borrador',
        busyLabel: 'Cancelando...',
        countdownLabel: 'Confirmar cancelación',
      }
    );
  };

  sendReopenRequest = async (id: string, reason: string): Promise<boolean> => {
    if (!appSession.canApplyChecklists) return false;
    this.reopenActionLoading = true;
    try {
      const detail = await requestChecklistReopen(id, reason.trim());
      this.selectedDetail = detail;
      appSession.showNotification(
        'Solicitud enviada a Jefatura / Gerencia para autorizar la reapertura.',
        'success',
        'Solicitud Enviada'
      );
      await this.loadInspections();
      return true;
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo enviar la solicitud de reapertura.',
        'error',
        'Error'
      );
      return false;
    } finally {
      this.reopenActionLoading = false;
    }
  };

  submitReviewReopen = async (
    id: string,
    decision: 'APPROVE' | 'REJECT',
    note?: string
  ): Promise<boolean> => {
    if (!appSession.canApproveChecklistReopen) return false;
    this.reopenActionLoading = true;
    try {
      const detail = await reviewChecklistReopen(id, {
        decision,
        note: note?.trim() || undefined,
      });
      this.selectedDetail = detail;
      appSession.showNotification(
        decision === 'APPROVE'
          ? 'Auditoría reabierta. Ya puede editarse o adjuntar fotos faltantes y volver a concluir.'
          : 'Solicitud de reapertura rechazada.',
        decision === 'APPROVE' ? 'success' : 'info',
        decision === 'APPROVE' ? 'Reapertura Autorizada' : 'Solicitud Rechazada'
      );
      await this.loadInspections();
      return true;
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo procesar la autorización.',
        'error',
        'Error'
      );
      return false;
    } finally {
      this.reopenActionLoading = false;
    }
  };

  submitInspection = async (technicianHasBase: boolean): Promise<boolean> => {
    return this.beginInspection(technicianHasBase);
  };

  openInspectionDetail = async (id: string): Promise<void> => {
    this.loadingDetail = true;
    try {
      this.selectedDetail = await fetchChecklistInspectionDetail(id);
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo cargar el detalle de la inspección.',
        'error',
        'Error'
      );
    } finally {
      this.loadingDetail = false;
    }
  };

  requestDeleteInspection = (id: string, techName: string, isDraft = false): void => {
    if (!appSession.canManageChecklistTemplates && !(isDraft && appSession.canApplyChecklists)) return;
    appSession.requestDeleteConfirmation(
      'Eliminar Inspección de Checklist',
      `Se eliminará permanentemente la inspección de "${techName}" junto con sus fotografías adjuntas. Esta acción quedará registrada en auditoría.`,
      async () => {
        await deleteChecklistInspection(id);
        if (this.selectedDetail?.inspection.id === id) {
          this.selectedDetail = null;
        }
        if (this.activeInspectionId === id) {
          this.clearActiveSessionState();
        }
        appSession.showNotification('Inspección eliminada correctamente.', 'success', 'Eliminada');
        await Promise.all([this.loadInspections(), this.loadTemplates()]);
        void this.checkExistingForSelection();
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
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  }

  handleExportExcel = async (): Promise<void> => {
    if (!appSession.canExportChecklists) return;
    this.exportingExcel = true;
    try {
      const { blob, filename } = await exportChecklistsExcel(this.buildCurrentHistoryParams());
      this.triggerExcelDownload(blob, filename);
      appSession.showNotification('Reporte Excel descargado correctamente.', 'success', 'Excel Listo');
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo generar el archivo Excel.',
        'error',
        'Error de Exportación'
      );
    } finally {
      this.exportingExcel = false;
    }
  };

  handleExportIndividualExcel = async (inspectionId: string): Promise<void> => {
    if (!appSession.canExportChecklists || !inspectionId) return;
    this.exportingInspectionId = inspectionId;
    try {
      const { blob, filename } = await exportIndividualChecklistExcel(inspectionId);
      this.triggerExcelDownload(blob, filename);
      appSession.showNotification(
        'Ficha Excel imprimible con fotografías descargada.',
        'success',
        'Ficha Lista'
      );
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo generar la ficha Excel de auditoría.',
        'error',
        'Error de Exportación'
      );
    } finally {
      this.exportingInspectionId = null;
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
    this.savingConfig = true;
    try {
      const created = await createChecklistTemplate(payload);
      this.mergeUpdatedTemplate(created);
      this.configTemplateId = created.id;
      void this.loadAuditTypes(true);
      appSession.showNotification(`Plantilla "${created.name}" creada.`, 'success', 'Plantilla Creada');
      return created;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'No se pudo crear la plantilla.', 'error', 'Error');
      return null;
    } finally {
      this.savingConfig = false;
    }
  };

  updateTemplate = async (id: string, payload: UpdateChecklistTemplateRequest): Promise<boolean> => {
    this.savingConfig = true;
    try {
      const updated = await updateChecklistTemplate(id, payload);
      this.mergeUpdatedTemplate(updated);
      void this.loadAuditTypes(true);
      appSession.showNotification('Configuración de plantilla guardada.', 'success', 'Guardado');
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'No se pudo guardar la plantilla.', 'error', 'Error');
      return false;
    } finally {
      this.savingConfig = false;
    }
  };

  requestDeleteTemplate = (tpl: ChecklistTemplateView): void => {
    appSession.requestDeleteConfirmation(
      'Eliminar Plantilla de Checklist',
      `Se eliminará la plantilla "${tpl.name}". Las inspecciones históricas ya aplicadas conservarán su puntaje y respuestas originales.`,
      async () => {
        await deleteChecklistTemplate(tpl.id);
        this.templates = this.templates.filter((t) => t.id !== tpl.id);
        if (this.configTemplateId === tpl.id) {
          this.configTemplateId = this.templates[0]?.id ?? '';
        }
        if (this.selectedTemplateId === tpl.id) {
          const nextApply = this.activeTemplates[0] ?? null;
          this.selectApplyTemplate(nextApply?.id ?? '');
        }
        void this.loadAuditTypes(true);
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
    this.loadingAuditTypes = true;
    try {
      const includeInactive = forceIncludeInactive && appSession.canManageChecklistTemplates;
      this.auditTypes = await fetchChecklistAuditTypes(includeInactive);
    } catch (err) {
      logStoreLoadError('checklist-audit-types', err);
    } finally {
      this.loadingAuditTypes = false;
    }
  };

  createAuditType = async (
    payload: CreateChecklistAuditTypeRequest
  ): Promise<ChecklistAuditType | null> => {
    this.savingConfig = true;
    try {
      const created = await createChecklistAuditType(payload);
      await this.loadAuditTypes(true);
      appSession.showNotification(
        `Tipo de auditoría "${created.name}" creado.`,
        'success',
        'Tipo Creado'
      );
      return created;
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo crear el tipo de auditoría.',
        'error',
        'Error'
      );
      return null;
    } finally {
      this.savingConfig = false;
    }
  };

  updateAuditType = async (
    id: string,
    payload: UpdateChecklistAuditTypeRequest
  ): Promise<boolean> => {
    this.savingConfig = true;
    try {
      await updateChecklistAuditType(id, payload);
      await Promise.all([this.loadAuditTypes(true), this.loadTemplates(true)]);
      appSession.showNotification(
        'Tipo de auditoría actualizado correctamente.',
        'success',
        'Actualizado'
      );
      return true;
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo actualizar el tipo de auditoría.',
        'error',
        'Error'
      );
      return false;
    } finally {
      this.savingConfig = false;
    }
  };

  requestDeleteAuditType = (auditType: ChecklistAuditType): void => {
    const linkedWarn =
      auditType.templates_count > 0
        ? ` Tiene ${auditType.templates_count} plantilla(s) vinculada(s) que pasarán a "Sin clasificar".`
        : '';
    appSession.requestDeleteConfirmation(
      'Eliminar Tipo de Auditoría',
      `Se eliminará el tipo "${auditType.name}".${linkedWarn} Las inspecciones históricas ya aplicadas conservarán su etiqueta original.`,
      async () => {
        await deleteChecklistAuditType(auditType.id);
        if (this.historyAuditTypeId === auditType.id) {
          this.historyAuditTypeId = '';
        }
        await Promise.all([this.loadAuditTypes(true), this.loadTemplates(true)]);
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
    this.savingConfig = true;
    try {
      const updated = await createChecklistCategory(templateId, { name });
      this.mergeUpdatedTemplate(updated);
      appSession.showNotification(`Categoría "${name}" agregada.`, 'success', 'Categoría Agregada');
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error creando categoría.', 'error', 'Error');
      return false;
    } finally {
      this.savingConfig = false;
    }
  };

  renameCategory = async (categoryId: string, name: string, sortOrder?: number): Promise<boolean> => {
    this.savingConfig = true;
    try {
      const updated = await updateChecklistCategory(categoryId, { name, sort_order: sortOrder });
      this.mergeUpdatedTemplate(updated);
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error actualizando categoría.', 'error', 'Error');
      return false;
    } finally {
      this.savingConfig = false;
    }
  };

  removeCategory = async (categoryId: string, catName: string): Promise<void> => {
    appSession.requestDeleteConfirmation(
      'Eliminar Categoría',
      `Se eliminará la categoría "${catName}" y sus ítems configurados.`,
      async () => {
        const updated = await deleteChecklistCategory(categoryId);
        this.mergeUpdatedTemplate(updated);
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
    this.savingConfig = true;
    try {
      const updated = await createChecklistItem(categoryId, payload);
      this.mergeUpdatedTemplate(updated);
      appSession.showNotification('Ítem agregado correctamente.', 'success', 'Ítem Agregado');
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error creando ítem.', 'error', 'Error');
      return false;
    } finally {
      this.savingConfig = false;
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
    this.savingConfig = true;
    try {
      const updated = await updateChecklistItem(itemId, payload);
      this.mergeUpdatedTemplate(updated);
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error actualizando ítem.', 'error', 'Error');
      return false;
    } finally {
      this.savingConfig = false;
    }
  };

  removeItem = async (itemId: string): Promise<void> => {
    this.savingConfig = true;
    try {
      const updated = await deleteChecklistItem(itemId);
      this.mergeUpdatedTemplate(updated);
      appSession.showNotification('Ítem eliminado.', 'success', 'Eliminado');
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error eliminando ítem.', 'error', 'Error');
    } finally {
      this.savingConfig = false;
    }
  };
}

export const checklistsStore = new ChecklistsStore();
