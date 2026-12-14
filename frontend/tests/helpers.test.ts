import test from 'node:test';
import assert from 'node:assert/strict';

import {
  classifyLazyLoadError,
  getCachedLazyComponent,
  loadLazyComponent,
  resetLazyComponentCache,
} from '../src/lib/lazyLoader.ts';
import { matchesSmartFilter, sanitizeHexColor } from '../src/lib/filterUtils.ts';
import {
  DEFAULT_DASHBOARD_TAB_ORDER,
  DEFAULT_ORDERS_TAB_ORDER,
  normalizeTabOrder,
  reorderTabArray,
} from '../src/lib/tabOrderUtils.ts';
import {
  formatDateTimeExact,
  formatEtaSeconds,
  formatIsoDate,
  formatLastLogin,
} from '../src/lib/dateFormat.ts';
import { isValidUsernameFormat, sanitizeUsernameInput } from '../src/lib/username.ts';
import {
  ALL_THEME_OPTIONS,
  getLogoutThemeConfig,
  isValidAccentTheme,
} from '../src/lib/themeConfig.ts';
import {
  buildActiveSweepTooltip,
  computeActiveSweepSummary,
  formatCleanPhones,
  formatShortName,
  parseMinutesHHMM,
  resolvePriorityMeta,
} from '../src/lib/uiHelpers.ts';
import {
  BRAND_LOGO_MAX_BYTES,
  REQUIRED_BRAND_LOGO_DIM,
  buildHeadBrandingHrefs,
  formatLogoBytes,
  isAllowedPngMeta,
} from '../src/lib/brandingUtils.ts';
import {
  computeTechProgress,
  sortTechniciansForMonitoring,
} from '../src/lib/techMonitoringUtils.ts';

test('lazyLoader deduplicates inflight loads, caches resolved components, and allows retry after error', async () => {
  resetLazyComponentCache();
  const fakeComponent = (() => {}) as any;
  let calls = 0;

  const p1 = loadLazyComponent('demo-view', async () => {
    calls += 1;
    await new Promise((r) => setTimeout(r, 15));
    return { default: fakeComponent };
  });
  const p2 = loadLazyComponent('demo-view', async () => {
    calls += 1;
    return { default: fakeComponent };
  });

  const [c1, c2] = await Promise.all([p1, p2]);
  assert.equal(calls, 1);
  assert.equal(c1, fakeComponent);
  assert.equal(c2, fakeComponent);
  assert.equal(getCachedLazyComponent('demo-view'), fakeComponent);

  let flakyCalls = 0;
  await assert.rejects(
    loadLazyComponent('flaky-view', async () => {
      flakyCalls += 1;
      throw new Error('Failed to fetch dynamically imported module: 404');
    }),
    /dynamically imported module/
  );
  assert.equal(getCachedLazyComponent('flaky-view'), null);

  const recovered = await loadLazyComponent('flaky-view', async () => {
    flakyCalls += 1;
    return { default: fakeComponent };
  });
  assert.equal(flakyCalls, 2);
  assert.equal(recovered, fakeComponent);
  resetLazyComponentCache();
});

test('classifyLazyLoadError detects version skew and preserves clear fallback message', () => {
  const skew = classifyLazyLoadError(new Error('Importing a module script failed (404)'));
  assert.equal(skew.isVersionSkew, true);
  assert.equal(skew.isNetworkOffline, false);
  assert.match(skew.message, /versión actualizada/i);

  const generic = classifyLazyLoadError('Unexpected syntax');
  assert.equal(generic.isVersionSkew, false);
  assert.match(generic.message, /No se pudo cargar este módulo/i);
});

test('filterUtils handles smart include/exclude filters and strips unsafe hex color inputs', () => {
  const selected = new Set(['SPS', 'TGU']);
  assert.equal(matchesSmartFilter(selected, 'include', 'sps'), true);
  assert.equal(matchesSmartFilter(selected, 'exclude', 'sps'), false);
  assert.equal(matchesSmartFilter(selected, 'include', ['CEB', 'TGU']), true);
  assert.equal(matchesSmartFilter(new Set(), 'exclude', 'ANY'), true);

  assert.equal(sanitizeHexColor('#abc'), '#aabbcc');
  assert.equal(sanitizeHexColor('#11223380'), '#112233');
  assert.equal(sanitizeHexColor('#000;background:url(x)', '#123456'), '#123456');
  assert.equal(sanitizeHexColor(null), '#0080FF');
});

test('tabOrderUtils normalizes custom orders and prevents invalid or no-op reorders', () => {
  const normalized = normalizeTabOrder(
    ['finalizadas', 'invalid_tab', 'finalizadas', 'pendientes'],
    DEFAULT_ORDERS_TAB_ORDER
  );
  assert.deepEqual(normalized, [
    'finalizadas',
    'pendientes',
    'todas',
    'programadas',
    'anuladas',
    'fuera_ense',
  ]);

  const moved = reorderTabArray(DEFAULT_DASHBOARD_TAB_ORDER, 'warranties', 'general', 'before');
  assert.equal(moved?.[0], 'warranties');
  assert.equal(moved?.[1], 'general');
  assert.equal(reorderTabArray(DEFAULT_DASHBOARD_TAB_ORDER, 'general', 'general', 'after'), null);
});

test('dateFormat & username helpers normalize dates and strict uppercase usernames', () => {
  assert.equal(formatIsoDate('2026-12-08T14:30:00Z'), '08/12/2026');
  assert.equal(formatIsoDate(null, 'N/A'), 'N/A');
  assert.equal(formatEtaSeconds(45), '45s');
  assert.equal(formatEtaSeconds(125), '2m 5s');
  assert.equal(formatEtaSeconds(undefined), 'Calculando...');
  assert.equal(formatLastLogin(null), 'Sin ingresos aún');
  assert.equal(formatLastLogin('2026-12-08T09:15:33Z'), '2026-12-08 09:15');
  assert.match(formatDateTimeExact('2026-12-08T09:15:05').date, /^\d{2}\/\d{2}\/2026$/);

  assert.equal(sanitizeUsernameInput('José_Trejo 123!'), 'JOSETREJO');
  assert.equal(isValidUsernameFormat('EADMINA'), true);
  assert.equal(isValidUsernameFormat('AB'), false);
  assert.equal(isValidUsernameFormat('USER1'), false);
});

test('themeConfig provides logout styling across all 15 themes cleanly', () => {
  assert.equal(ALL_THEME_OPTIONS.length, 15);
  assert.equal(isValidAccentTheme('win98'), true);
  assert.equal(isValidAccentTheme('smart-olt'), true);
  assert.equal(isValidAccentTheme('unknown-theme'), false);

  for (const meta of ALL_THEME_OPTIONS) {
    const lightCfg = getLogoutThemeConfig(meta.id, meta, false);
    const darkCfg = getLogoutThemeConfig(meta.id, meta, true);
    assert.ok(lightCfg.title.length > 0 && lightCfg.panelStyle.length > 0);
    assert.ok(darkCfg.confirmStyle.length > 0 && darkCfg.cancelStyle.length > 0);
  }
});

test('uiHelpers compute active sweep summaries, clean phone lists, short names, and priorities', () => {
  assert.equal(formatCleanPhones('9988-7766 / 9988-7766', '3344-5566'), '9988-7766 · 3344-5566');
  assert.equal(formatCleanPhones(null, ''), '');
  assert.equal(formatShortName('Juan Carlos Pérez Gómez'), 'Juan Carlos');
  assert.equal(parseMinutesHHMM('16:30'), 16 * 60 + 30);
  assert.equal(resolvePriorityMeta(3, []).color_hex, '#64748B');
  assert.equal(
    resolvePriorityMeta(1, [
      {
        level: 1,
        code: 'URGENTE',
        name: 'Crítica',
        color_hex: '#FF0000',
        sort_order: 10,
        created_at: '',
        updated_at: '',
      },
    ]).name,
    'Crítica'
  );

  const summary = computeActiveSweepSummary(
    [
      {
        system_code: 'JIREH',
        system_name: 'JIREH',
        last_sweep_at: '2026-12-08T10:00:00Z',
        file_name: 'jireh.xlsx',
        total_records: 50,
        orders_count: 45,
      },
      {
        system_code: 'ALT',
        system_name: 'Sistema Alterno',
        last_sweep_at: '2026-12-08T08:00:00Z',
        file_name: 'alt.xlsx',
        total_records: 10,
        orders_count: 8,
      },
    ],
    null,
    (code) => code === 'ALT'
  );
  assert.equal(summary?.systemLabel, 'ALT');
  assert.equal(summary?.breakdown.length, 2);
  const tip = buildActiveSweepTooltip(summary);
  assert.match(tip, /ALT/);
  assert.match(tip, /45 OTs/);
});

test('brandingUtils validates strict 512x512 PNG spec, formats byte sizes, and builds cache-busted head URLs', () => {
  const valid = isAllowedPngMeta('logo-ordexa.PNG', 'image/png', 48_120, 512, 512);
  assert.equal(valid.ok, true);

  const wrongFormat = isAllowedPngMeta('logo.jpg', 'image/jpeg', 48_120, 512, 512);
  assert.equal(wrongFormat.ok, false);
  assert.match(wrongFormat.error ?? '', /PNG/);

  const wrongSizeDims = isAllowedPngMeta('logo.png', 'image/png', 10_000, 256, 256);
  assert.equal(wrongSizeDims.ok, false);
  assert.match(
    wrongSizeDims.error ?? '',
    new RegExp(`${REQUIRED_BRAND_LOGO_DIM} × ${REQUIRED_BRAND_LOGO_DIM} px`)
  );

  const nonSquare = isAllowedPngMeta('logo.png', 'image/png', 10_000, 512, 500);
  assert.equal(nonSquare.ok, false);

  const tooHeavy = isAllowedPngMeta('logo.png', 'image/png', BRAND_LOGO_MAX_BYTES + 1, 512, 512);
  assert.equal(tooHeavy.ok, false);
  assert.match(tooHeavy.error ?? '', /2\.00 MB/);

  const emptyFile = isAllowedPngMeta('logo.png', 'image/png', 0, 512, 512);
  assert.equal(emptyFile.ok, false);

  assert.equal(formatLogoBytes(512), '512 B');
  assert.equal(formatLogoBytes(2048), '2.0 KB');
  assert.equal(formatLogoBytes(1024 * 1024), '1.00 MB');

  const hrefs = buildHeadBrandingHrefs('abc123def456', true);
  assert.equal(hrefs.tabIconHref, '/api/branding/icon/tab.png?v=abc123def456');
  assert.equal(hrefs.appleTouchHref, '/api/branding/icon/192.png?v=abc123def456');
  assert.equal(hrefs.manifestHref, '/manifest.webmanifest?v=abc123def456');

  const defaultHrefs = buildHeadBrandingHrefs(null, false);
  assert.equal(defaultHrefs.tabIconHref, '/ordexa-icon-192.png?v=ordexa-default-v1');
  assert.equal(defaultHrefs.appleTouchHref, '/ordexa-icon-192.png?v=ordexa-default-v1');
  assert.equal(defaultHrefs.manifestHref, '/manifest.webmanifest?v=ordexa-default-v1');
});

test('techMonitoringUtils computes segmented progress and prioritizes risk/active technicians first', () => {
  const mkTech = (
    id: string,
    full_name: string,
    total_orders: number,
    open_orders: number,
    completed_orders: number,
    canceled_orders = 0
  ) => ({
    id,
    code: null,
    full_name,
    phone: null,
    is_active: true,
    base_id: 'b1',
    base_name: 'SPS',
    base_code: 'SPS',
    contractor_id: null,
    contractor_name: 'Propia',
    mapped_system_names: [],
    total_orders,
    open_orders,
    completed_orders,
    canceled_orders,
    completion_rate: total_orders > 0 ? Math.round((completed_orders / total_orders) * 100) : 0,
  });

  const idleTech = mkTech('1', 'ABRAHAM', 0, 0, 0);
  const doneTech = mkTech('2', 'CARLOS', 4, 0, 4);
  const activeTech = mkTech('3', 'BRUNO', 5, 2, 3);
  const riskTech = mkTech('4', 'DAVID', 8, 6, 2);

  assert.equal(computeTechProgress(idleTech, 0).statusKind, 'idle');
  assert.equal(computeTechProgress(doneTech, 0).completedPct, 100);
  const activeProg = computeTechProgress(activeTech, 0);
  assert.equal(activeProg.statusKind, 'active');
  assert.equal(activeProg.completedPct, 60);
  assert.equal(activeProg.openPct, 40);
  assert.equal(computeTechProgress(riskTech, 2).statusKind, 'risk');

  const priorityOrder = sortTechniciansForMonitoring(
    [idleTech, doneTech, activeTech, riskTech],
    'priority',
    (t) => (t.id === '4' ? 2 : 0)
  ).map((t) => t.id);
  assert.deepEqual(priorityOrder, ['4', '3', '2', '1']);

  const alphaOrder = sortTechniciansForMonitoring(
    [riskTech, idleTech, doneTech, activeTech],
    'name_asc',
    () => 0
  ).map((t) => t.id);
  assert.deepEqual(alphaOrder, ['1', '3', '2', '4']);
});
