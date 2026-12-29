import test from 'node:test';
import assert from 'node:assert/strict';

import {
  buildAnswerPayloadList,
  buildChecklistDraftStorageKey,
  buildDefaultAnswersForTemplate,
  clearChecklistDraftFromStorage,
  computeLiveChecklistScore,
  getChecklistResultBadgeClasses,
  getChecklistResultLabel,
  isConcurrencyConflictStatus,
  isTemplateBase100Complete,
  loadChecklistDraftFromStorage,
  mergeDraftWithServerDetail,
  saveChecklistDraftToStorage,
} from '../src/lib/checklistScoring.ts';
import { ApiHttpError, isIgnorableSessionOrAbortError } from '../src/lib/api.ts';
import {
  compressFieldImage,
  computeScaledDimensions,
  encodeWithQualityLadder,
  formatBytesCompact,
  isImageProcessingAbortError,
  revokeCompressedPreviewUrls,
  WEBP_COMPRESSION_SPEC,
} from '../src/lib/imageCompression.ts';
import {
  generateFieldVisibilityPngFiles,
  isPngGenerationAbortError,
  MAX_FIELD_VISIBILITY_PNG_PAGES,
} from '../src/lib/fieldVisibilityPng.ts';
import type { ChecklistInspectionDetail, ChecklistTemplateView } from '../src/lib/types.ts';

function sampleTemplate(trackQuantities = false): ChecklistTemplateView {
  const now = '2026-12-23T00:00:00Z';
  return {
    id: 'tpl-1',
    code: 'EPP_TEST',
    name: 'Supervisión EPP',
    audit_type_id: 'audit-epp',
    audit_type_name: 'EPP y Seguridad',
    audit_type_color: '#10b981',
    category_tag: 'EPP',
    description: null,
    pass_score_pct: 85,
    max_photos: 6,
    allow_na: true,
    track_quantities: trackQuantities,
    allow_assistants: true,
    allow_absent_zero: false,
    is_active: true,
    sort_order: 10,
    total_points: 200,
    active_items_count: 3,
    critical_items_count: 1,
    inspections_count: 0,
    created_at: now,
    updated_at: now,
    categories: [
      {
        id: 'cat-1',
        template_id: 'tpl-1',
        name: 'EPP',
        sort_order: 10,
        total_points: 100,
        items: [
          {
            id: 'item-1',
            template_id: 'tpl-1',
            category_id: 'cat-1',
            label: 'Casco dieléctrico',
            points: 60,
            expected_quantity: 1,
            is_critical: true,
            require_photo: true,
            is_active: true,
            sort_order: 10,
            created_at: now,
            updated_at: now,
          },
          {
            id: 'item-2',
            template_id: 'tpl-1',
            category_id: 'cat-1',
            label: 'Guantes aislados',
            points: 40,
            expected_quantity: 2,
            is_critical: false,
            require_photo: false,
            is_active: true,
            sort_order: 20,
            created_at: now,
            updated_at: now,
          },
        ],
      },
      {
        id: 'cat-2',
        template_id: 'tpl-1',
        name: 'Herramienta',
        sort_order: 20,
        total_points: 100,
        items: [
          {
            id: 'item-3',
            template_id: 'tpl-1',
            category_id: 'cat-2',
            label: 'Cleaver',
            points: 100,
            expected_quantity: 1,
            is_critical: false,
            require_photo: false,
            is_active: true,
            sort_order: 10,
            created_at: now,
            updated_at: now,
          },
          {
            id: 'item-inactive',
            template_id: 'tpl-1',
            category_id: 'cat-2',
            label: 'Ítem archivado',
            points: 10,
            expected_quantity: 1,
            is_critical: false,
            require_photo: false,
            is_active: false,
            sort_order: 20,
            created_at: now,
            updated_at: now,
          },
        ],
      },
    ],
  };
}

test('computeLiveChecklistScore computes base-100 category average, critical rules, N/A, and strict quantities', () => {
  const tpl = sampleTemplate(true);
  assert.equal(isTemplateBase100Complete(tpl), true);

  const incomplete = sampleTemplate(false);
  incomplete.categories[0].items[0].points = 50;
  assert.equal(isTemplateBase100Complete(incomplete), false);

  const defaults = buildDefaultAnswersForTemplate(tpl);
  assert.equal(Object.keys(defaults).length, 3);
  assert.equal(defaults['item-inactive'], undefined);

  const allPass = computeLiveChecklistScore(tpl, {
    'item-1': { ...defaults['item-1'], actualQuantity: 1 },
    'item-2': { ...defaults['item-2'], actualQuantity: 2 },
    'item-3': { ...defaults['item-3'], actualQuantity: 1 },
  });
  assert.equal(allPass.scorePct, 100);
  assert.equal(allPass.status, 'APROBADO');
  assert.equal(allPass.requiredPhotoCount, 1);
  assert.equal(allPass.coveredPhotoCount, 0);
  assert.deepEqual(allPass.missingPhotoLabels, ['Casco dieléctrico']);
  assert.equal(allPass.missingQuantityLabels.length, 0);
  assert.equal(allPass.quantityShortageCount, 0);

  const coveredPass = computeLiveChecklistScore(
    tpl,
    {
      'item-1': { ...defaults['item-1'], actualQuantity: 1 },
      'item-2': { ...defaults['item-2'], actualQuantity: 2 },
      'item-3': { ...defaults['item-3'], actualQuantity: 1 },
    },
    new Set(['item-1'])
  );
  assert.equal(coveredPass.coveredPhotoCount, 1);
  assert.deepEqual(coveredPass.missingPhotoLabels, []);

  // Guantes Cumple parcial (40 -> 20 pts => Cat EPP 80%, Cat Herramienta 100% => global (80+100)/2 = 90%)
  // Falta 1 guante => quantityShortageCount = 1 sin afectar el 90%
  const obsPartial = computeLiveChecklistScore(tpl, {
    'item-1': { state: 'pass', note: '', actualQuantity: 1 },
    'item-2': { state: 'obs', note: '  Un guante dañado  ', actualQuantity: 1 },
    'item-3': { state: 'pass', note: '', actualQuantity: 1 },
  });
  assert.equal(obsPartial.categoryScores['cat-1'].score_pct, 80);
  assert.equal(obsPartial.categoryScores['cat-2'].score_pct, 100);
  assert.equal(obsPartial.scorePct, 90);
  assert.equal(obsPartial.status, 'APROBADO_OBS');
  assert.equal(obsPartial.quantityShortageCount, 1);

  // Nivel intermedio 'minor' (Obs. leve = 80%): Guantes (40 -> 32 => Cat EPP 92%), Cleaver (100 -> 80 => 80%) => global (92+80)/2 = 86%
  const minorObs = computeLiveChecklistScore(tpl, {
    'item-1': { state: 'pass', note: '', actualQuantity: 1 },
    'item-2': { state: 'minor', note: 'Sin bolsa de protección', actualQuantity: 2 },
    'item-3': { state: 'minor', note: 'Sin tapón', actualQuantity: 1 },
  });
  assert.equal(minorObs.minorCount, 2);
  assert.equal(minorObs.categoryScores['cat-1'].score_pct, 92);
  assert.equal(minorObs.categoryScores['cat-2'].score_pct, 80);
  assert.equal(minorObs.scorePct, 86);
  assert.equal(minorObs.status, 'APROBADO_OBS');

  // Falla crítica en item-1 fuerza REPROBADO_CRITICO aunque meta sea 50%
  const critTpl = { ...tpl, pass_score_pct: 50 };
  const critFail = computeLiveChecklistScore(critTpl, {
    'item-1': { state: 'fail', note: 'Sin barbiquejo', actualQuantity: 0 },
    'item-2': { state: 'pass', note: '', actualQuantity: 2 },
    'item-3': { state: 'pass', note: '', actualQuantity: 1 },
  });
  assert.equal(critFail.scorePct, 70);
  assert.equal(critFail.status, 'REPROBADO_CRITICO');
  assert.deepEqual(critFail.criticalFailures, ['Casco dieléctrico']);

  // Categoría completa en N/A se excluye del promedio global (EPP sigue 100%)
  const naScore = computeLiveChecklistScore(tpl, {
    'item-1': { state: 'pass', note: '', actualQuantity: 1 },
    'item-2': { state: 'pass', note: '', actualQuantity: 2 },
    'item-3': { state: 'na', note: '', actualQuantity: null },
  });
  assert.equal(naScore.categoryScoreList.length, 1);
  assert.equal(naScore.scorePct, 100);
  assert.equal(naScore.status, 'APROBADO');

  const payloadList = buildAnswerPayloadList(tpl, {
    'item-1': { state: 'pass', note: '', actualQuantity: 1 },
    'item-2': { state: 'obs', note: '  Desgaste leve  ', actualQuantity: 1 },
    'item-3': { state: 'na', note: '', actualQuantity: 99 },
  });
  assert.equal(payloadList.length, 3);
  assert.equal(payloadList[1].note, 'Desgaste leve');
  assert.equal(payloadList[1].actual_quantity, 1);
  assert.equal(payloadList[2].actual_quantity, null);
});

test('computeScaledDimensions preserves aspect ratio without upscaling and formats compact byte labels', () => {
  assert.deepEqual(computeScaledDimensions(4032, 3024, 1280), { width: 1280, height: 960 });
  assert.deepEqual(computeScaledDimensions(3024, 4032, 1280), { width: 960, height: 1280 });
  assert.deepEqual(computeScaledDimensions(800, 600, 1280), { width: 800, height: 600 });

  assert.equal(formatBytesCompact(512), '512 B');
  assert.equal(formatBytesCompact(185_344), '181 KB');
  assert.equal(formatBytesCompact(4_718_592), '4.50 MB');
});

test('encodeWithQualityLadder prioritizes WebP, stops when within targetBytes, and falls back when browser returns PNG for webp', async () => {
  const calls: Array<{ mime: string; q: number }> = [];
  const webpResult = await encodeWithQualityLadder(async (mime, q) => {
    calls.push({ mime, q });
    const size = q >= 0.8 ? 220 * 1024 : 150 * 1024;
    return new Blob([new Uint8Array(size)], { type: mime });
  });
  assert.equal(webpResult.mimeType, 'image/webp');
  assert.equal(webpResult.ext, 'webp');
  assert.equal(webpResult.blob.size, 150 * 1024);
  assert.deepEqual(
    calls.map((c) => [c.mime, c.q]),
    [
      ['image/webp', WEBP_COMPRESSION_SPEC.qualities[0]],
      ['image/webp', WEBP_COMPRESSION_SPEC.qualities[1]],
    ]
  );

  // Simula navegador que ignora 'image/webp' devolviendo 'image/png' sin compresión -> debe caer a JPEG
  const fallbackCalls: Array<{ mime: string; q: number }> = [];
  const jpegFallback = await encodeWithQualityLadder(async (mime, q) => {
    fallbackCalls.push({ mime, q });
    if (mime === 'image/webp') {
      return new Blob([new Uint8Array(2_100_000)], { type: 'image/png' });
    }
    return new Blob([new Uint8Array(180 * 1024)], { type: 'image/jpeg' });
  });
  assert.equal(jpegFallback.mimeType, 'image/jpeg');
  assert.equal(jpegFallback.ext, 'jpg');
  assert.equal(jpegFallback.blob.size, 180 * 1024);
  assert.deepEqual(
    fallbackCalls.map((c) => c.mime),
    ['image/webp', 'image/jpeg']
  );
});

test('imageCompression enforces input limits, cancellation signals, and URL cleanup', async () => {
  const aborted = new AbortController();
  aborted.abort('session_reset');

  await assert.rejects(
    () =>
      encodeWithQualityLadder(
        async () => new Blob([new Uint8Array(1024)], { type: 'image/webp' }),
        { signal: aborted.signal }
      ),
    (err) => isImageProcessingAbortError(err)
  );

  // Aborta exactamente tras el primer intento sin continuar la escalera
  const midCtrl = new AbortController();
  let midCalls = 0;
  await assert.rejects(
    () =>
      encodeWithQualityLadder(
        async (mime) => {
          midCalls += 1;
          midCtrl.abort('cancelled');
          return new Blob([new Uint8Array(500 * 1024)], { type: mime });
        },
        { signal: midCtrl.signal }
      ),
    (err) => isImageProcessingAbortError(err)
  );
  assert.equal(midCalls, 1);

  const emptyFile = new File([], 'vacia.jpg', { type: 'image/jpeg' });
  await assert.rejects(() => compressFieldImage(emptyFile), /está vacío/i);

  const hugeMockFile = new File([new Uint8Array(1024)], 'giant.jpg', { type: 'image/jpeg' });
  Object.defineProperty(hugeMockFile, 'size', { value: 30 * 1024 * 1024 });
  await assert.rejects(() => compressFieldImage(hugeMockFile), /excede el máximo/i);

  revokeCompressedPreviewUrls([{ previewUrl: null }, { previewUrl: '' }]);
});

test('fieldVisibilityPng respects AbortSignal cleanly before allocating canvases', async () => {
  assert.equal(MAX_FIELD_VISIBILITY_PNG_PAGES, 25);
  const ctrl = new AbortController();
  ctrl.abort('logout');
  await assert.rejects(
    () =>
      generateFieldVisibilityPngFiles({
        appName: 'ORDEXA',
        brandSubtitle: 'Test',
        filtersLabel: 'Todas',
        generatedAtLabel: '2026-12-26',
        mode: 'flat',
        orders: [],
        totalOrders: 0,
        totalTechnicians: 0,
        totalCompanies: 0,
        signal: ctrl.signal,
      }),
    (err) => isPngGenerationAbortError(err)
  );
});

test('checklist draft storage isolates users, recovers unsaved edits across 409/428 conflicts, and clears after restore/logout', () => {
  assert.equal(isConcurrencyConflictStatus(409), true);
  assert.equal(isConcurrencyConflictStatus(428), true);
  assert.equal(isConcurrencyConflictStatus(400), false);
  assert.equal(isIgnorableSessionOrAbortError(new ApiHttpError(0, 'aborted', { isAborted: true })), true);
  assert.equal(isIgnorableSessionOrAbortError(new ApiHttpError(409, 'conflict')), false);

  const mem = new Map<string, string>();
  const mockStorage: Storage = {
    get length() {
      return mem.size;
    },
    clear() {
      mem.clear();
    },
    getItem(k: string) {
      return mem.get(k) ?? null;
    },
    key(i: number) {
      return Array.from(mem.keys())[i] ?? null;
    },
    removeItem(k: string) {
      mem.delete(k);
    },
    setItem(k: string, v: string) {
      mem.set(k, v);
    },
  };
  mockStorage.setItem('unrelated_ui_pref', 'preserve-me');

  const tpl = sampleTemplate(true);
  saveChecklistDraftToStorage(mockStorage, {
    version: 1,
    userId: 'user-a',
    inspectionId: 'insp-1',
    savedAt: 1000,
    vehiclePlate: 'HAA-9090',
    generalNotes: 'Nota local no guardada aún',
    selectedAssistantIds: ['aux-1'],
    removedAttachmentIds: ['att-keep', 'att-deleted-remotely'],
    existingAttachmentItemOverrides: {
      'att-keep': 'item-1',
      'att-deleted-remotely': 'item-2',
    },
    answersByItem: {
      'item-1': { state: 'fail', note: 'Casco rajado', actualQuantity: 0 },
      'item-2': { state: 'minor', note: 'Leve desgaste', actualQuantity: 2 },
      'item-3': { state: 'pass', note: '', actualQuantity: 1 },
    },
  });

  // User B must never read User A's draft
  assert.equal(loadChecklistDraftFromStorage(mockStorage, 'user-b', 'insp-1'), null);
  const loadedA = loadChecklistDraftFromStorage(mockStorage, 'user-a', 'insp-1');
  assert.ok(loadedA);
  assert.equal(loadedA?.vehiclePlate, 'HAA-9090');

  // Simulate 409 server detail update: att-deleted-remotely already deleted on server
  const serverDetail: ChecklistInspectionDetail = {
    inspection: {
      id: 'insp-1',
      version: 3,
      template_id: tpl.id,
      audit_type_id: tpl.audit_type_id,
      template_name: tpl.name,
      template_category_tag: tpl.category_tag,
      audit_type_color: tpl.audit_type_color,
      technician_id: 'tech-1',
      technician_name: 'Técnico Demo',
      technician_crew_role: 'LIDER',
      contractor_name: null,
      base_id: 'base-1',
      base_name: 'SPS',
      inspector_id: 'user-a',
      inspector_name: 'Auditor A',
      inspection_date: '2026-12-26',
      vehicle_plate: 'OLD-PLATE',
      general_notes: 'Vieja nota',
      score_pct: 100,
      earned_points: 200,
      max_points: 200,
      pass_score_snapshot: 85,
      track_quantities: true,
      allow_assistants: true,
      allow_absent_zero: false,
      is_absent: false,
      result_status: 'APROBADO',
      workflow_status: 'REABIERTA',
      started_at: '2026-12-26T10:00:00Z',
      concluded_at: null,
      critical_failures_count: 0,
      attachments_count: 1,
      required_photos_count: 1,
      covered_required_photos_count: 1,
      reopen_request_status: null,
      reopen_requested_by_name: null,
      reopen_requested_at: null,
      reopen_request_reason: null,
      reopen_reviewed_by_name: null,
      reopen_reviewed_at: null,
      reopen_review_note: null,
      assistants_count: 0,
      absent_assistants_count: 0,
      created_at: '2026-12-26T10:00:00Z',
      updated_at: '2026-12-26T10:05:00Z',
    },
    answers: [
      {
        id: 'ans-1',
        inspection_id: 'insp-1',
        item_id: 'item-1',
        category_name: 'EPP',
        item_label: 'Casco dieléctrico',
        points_possible: 60,
        expected_quantity: 1,
        actual_quantity: 1,
        is_critical: true,
        require_photo: true,
        state: 'pass',
        points_earned: 60,
        note: null,
        sort_order: 10,
      },
      {
        id: 'ans-2',
        inspection_id: 'insp-1',
        item_id: 'item-2',
        category_name: 'EPP',
        item_label: 'Guantes',
        points_possible: 40,
        expected_quantity: 2,
        actual_quantity: 2,
        is_critical: false,
        require_photo: false,
        state: 'pass',
        points_earned: 40,
        note: null,
        sort_order: 20,
      },
    ],
    attachments: [
      {
        id: 'att-keep',
        inspection_id: 'insp-1',
        item_id: 'item-1',
        caption: null,
        mime_type: 'image/webp',
        file_size_bytes: 1200,
        original_size_bytes: 9000,
        width: 800,
        height: 600,
        created_at: '2026-12-26T10:01:00Z',
        preview_url: '/api/checklists/attachments/att-keep',
      },
    ],
    assistants: [],
    category_scores: [],
    logs: [],
  };

  const merged = mergeDraftWithServerDetail(loadedA!, serverDetail);
  assert.equal(merged.vehiclePlate, 'HAA-9090');
  assert.equal(merged.generalNotes, 'Nota local no guardada aún');
  assert.deepEqual(merged.selectedAssistantIds, ['aux-1']);
  assert.deepEqual(merged.removedAttachmentIds, ['att-keep']);
  assert.deepEqual(merged.existingAttachmentItemOverrides, { 'att-keep': 'item-1' });
  assert.equal(merged.answersByItem['item-1'].state, 'fail');
  assert.equal(merged.answersByItem['item-2'].state, 'minor');

  // Targeted clear removes one inspection, full clear wipes all drafts post-restore
  saveChecklistDraftToStorage(mockStorage, {
    ...loadedA!,
    inspectionId: 'insp-2',
  });
  clearChecklistDraftFromStorage(mockStorage, 'user-a', 'insp-1');
  assert.equal(mockStorage.getItem(buildChecklistDraftStorageKey('user-a', 'insp-1')), null);
  assert.ok(loadChecklistDraftFromStorage(mockStorage, 'user-a', 'insp-2'));

  clearChecklistDraftFromStorage(mockStorage);
  assert.equal(loadChecklistDraftFromStorage(mockStorage, 'user-a', 'insp-2'), null);
  assert.equal(mockStorage.getItem('unrelated_ui_pref'), 'preserve-me');

  assert.equal(getChecklistResultLabel('APROBADO_OBS'), 'APROBADO C/ OBS.');
  assert.equal(getChecklistResultLabel('REPROBADO_CRITICO'), 'REPROBADO · CRÍTICO');
  assert.equal(getChecklistResultLabel('AUSENTE'), 'AUSENTE (0%)');
  assert.match(getChecklistResultBadgeClasses('APROBADO', true), /emerald-300/);
  assert.match(getChecklistResultBadgeClasses('BAJO_META', false), /amber-800/);
  assert.match(getChecklistResultBadgeClasses('AUSENTE', true), /rose-200/);
});

test('absence mode scores 0% without requiring photos/quantities and preserves assistant attendance drafts', () => {
  const tpl = { ...sampleTemplate(true), allow_absent_zero: true };

  // Cuando isAbsent=true, puntaje 0%, categorías en 0% y sin fotos/cantidades faltantes
  const absScore = computeLiveChecklistScore(tpl, {}, new Set(), true);
  assert.equal(absScore.scorePct, 0);
  assert.equal(absScore.earnedPoints, 0);
  assert.equal(absScore.maxPoints, 200);
  assert.equal(absScore.status, 'AUSENTE');
  assert.equal(absScore.requiredPhotoCount, 0);
  assert.deepEqual(absScore.missingPhotoLabels, []);
  assert.deepEqual(absScore.missingQuantityLabels, []);
  assert.equal(absScore.categoryScoreList.length, 2);
  assert.equal(absScore.categoryScoreList[0].score_pct, 0);
  assert.equal(absScore.categoryScoreList[1].score_pct, 0);

  // buildAnswerPayloadList emite estado 'absent' y limpia cantidades
  const absPayload = buildAnswerPayloadList(tpl, { 'item-1': { state: 'pass', note: 'x', actualQuantity: 1 } }, true);
  assert.equal(absPayload.length, 3);
  assert.ok(absPayload.every((a) => a.state === 'absent' && a.actual_quantity === null && a.note === null));

  // Al regresar a presente tras una auditoría previamente ausente, 'absent' vuelve a 'pass' en vivo y payload
  const recoveredScore = computeLiveChecklistScore(
    tpl,
    {
      'item-1': { state: 'absent', note: '', actualQuantity: 1 },
      'item-2': { state: 'absent', note: '', actualQuantity: 2 },
      'item-3': { state: 'absent', note: '', actualQuantity: 1 },
    },
    new Set(['item-1']),
    false
  );
  assert.equal(recoveredScore.scorePct, 100);
  assert.equal(recoveredScore.status, 'APROBADO');

  // Borrador conserva isAbsent y asistencia de auxiliares (PRESENTE / AUSENTE + nota)
  const mem = new Map<string, string>();
  const mockStorage = {
    get length() { return mem.size; },
    key(idx: number) { return Array.from(mem.keys())[idx] ?? null; },
    getItem(k: string) { return mem.get(k) ?? null; },
    removeItem(k: string) { mem.delete(k); },
    setItem(k: string, v: string) { mem.set(k, v); },
  };
  saveChecklistDraftToStorage(mockStorage, {
    version: 1,
    userId: 'u-abs',
    inspectionId: 'insp-abs',
    savedAt: 500,
    vehiclePlate: '',
    generalNotes: 'Faltó hoy',
    isAbsent: true,
    selectedAssistantIds: ['aux-1', 'aux-2'],
    assistantAttendanceById: {
      'aux-1': { attendanceStatus: 'AUSENTE', absenceNote: 'Incapacidad' },
      'aux-2': { attendanceStatus: 'PRESENTE', absenceNote: '' },
    },
    removedAttachmentIds: [],
    existingAttachmentItemOverrides: {},
    answersByItem: {},
  });
  const loaded = loadChecklistDraftFromStorage(mockStorage, 'u-abs', 'insp-abs');
  assert.equal(loaded?.isAbsent, true);
  assert.equal(loaded?.assistantAttendanceById?.['aux-1'].attendanceStatus, 'AUSENTE');
  assert.equal(loaded?.assistantAttendanceById?.['aux-1'].absenceNote, 'Incapacidad');

  const merged = mergeDraftWithServerDetail(loaded!, {
    inspection: {
      id: 'insp-abs',
      version: 1,
      template_id: tpl.id,
      audit_type_id: tpl.audit_type_id,
      template_name: tpl.name,
      template_category_tag: tpl.category_tag,
      audit_type_color: tpl.audit_type_color,
      technician_id: 'tech-1',
      technician_name: 'Técnico Demo',
      technician_crew_role: 'LIDER',
      contractor_id: null,
      contractor_name: null,
      base_id: 'base-1',
      base_name: 'SPS',
      inspector_user_id: 'u-abs',
      inspector_name: 'Auditor',
      inspection_date: '2026-12-28',
      vehicle_plate: null,
      general_notes: null,
      score_pct: 0,
      earned_points: 0,
      max_points: 200,
      pass_score_snapshot: 85,
      track_quantities: true,
      allow_assistants: true,
      allow_absent_zero: true,
      is_absent: true,
      result_status: 'AUSENTE',
      workflow_status: 'REABIERTA',
      started_at: '2026-12-28T08:00:00Z',
      concluded_at: null,
      concluded_by_name: null,
      reopen_request_status: null,
      reopen_requested_by_name: null,
      reopen_requested_at: null,
      reopen_request_reason: null,
      reopen_reviewed_by_name: null,
      reopen_reviewed_at: null,
      reopen_review_note: null,
      critical_failed_count: 0,
      minor_count: 0,
      obs_count: 0,
      fail_count: 0,
      pass_count: 0,
      na_count: 0,
      assistants_count: 2,
      absent_assistants_count: 1,
      attachments_count: 0,
      created_at: '2026-12-28T08:00:00Z',
    },
    answers: [],
    attachments: [],
    assistants: [
      { id: 'r1', technician_id: 'aux-1', technician_name: 'Aux Uno', crew_role: 'AUXILIAR', attendance_status: 'PRESENTE', absence_note: null },
      { id: 'r2', technician_id: 'aux-2', technician_name: 'Aux Dos', crew_role: 'AUXILIAR', attendance_status: 'PRESENTE', absence_note: null },
    ],
    category_scores: [],
    logs: [],
  });
  assert.equal(merged.isAbsent, true);
  assert.equal(merged.assistantAttendanceById['aux-1'].attendanceStatus, 'AUSENTE');
  assert.equal(merged.assistantAttendanceById['aux-1'].absenceNote, 'Incapacidad');
  assert.equal(merged.assistantAttendanceById['aux-2'].attendanceStatus, 'PRESENTE');
});
