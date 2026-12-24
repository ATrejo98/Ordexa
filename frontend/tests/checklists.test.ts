import test from 'node:test';
import assert from 'node:assert/strict';

import {
  buildAnswerPayloadList,
  buildDefaultAnswersForTemplate,
  computeLiveChecklistScore,
  isTemplateBase100Complete,
} from '../src/lib/checklistScoring.ts';
import {
  computeScaledDimensions,
  encodeWithQualityLadder,
  formatBytesCompact,
  WEBP_COMPRESSION_SPEC,
} from '../src/lib/imageCompression.ts';
import type { ChecklistTemplateView } from '../src/lib/types.ts';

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
