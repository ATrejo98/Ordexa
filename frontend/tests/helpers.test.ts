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
  formatShortEsDate,
} from '../src/lib/dateFormat.ts';
import { isValidUsernameFormat, sanitizeUsernameInput } from '../src/lib/username.ts';
import {
  ALL_THEME_OPTIONS,
  getLogoutThemeConfig,
  isValidAccentTheme,
} from '../src/lib/themeConfig.ts';
import {
  OPERATIONAL_RESET_HOLD_SECONDS,
  buildActiveSweepTooltip,
  buildChecklistTechSelectItem,
  buildTechnicianFilterOptions,
  resolveCanExportCatalogTechnicians,
  resolveEffectiveOrdersAndWarrantyAccess,
  canConfirmOperationalReset,
  classifyOrderLogCategory,
  classifyTechDayCellDisplay,
  computeActiveSweepSummary,
  drilldownOrderToWorkOrder,
  formatCleanPhones,
  formatCompactBaseLabel,
  formatCompactCompanyLabel,
  formatShortName,
  mergeSelectedOrderVersions,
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
import {
  formatFieldVisibilityPlan,
  formatLocalDownloadTimestamp,
  getLocalDateSlug,
  getLocalIsoDateOffset,
  groupFieldVisibilityByCompanyAndTech,
  sanitizeSlugForFilename,
  sortFieldVisibilityOrders,
  wrapTextToLines,
} from '../src/lib/fieldVisibilityUtils.ts';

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
  assert.match(formatShortEsDate('2026-12-17'), /17.*dic.*2026/i);
  assert.doesNotMatch(formatShortEsDate('2026-12-17'), /16/);
  assert.equal(formatShortEsDate(null), '---');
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

test('mergeSelectedOrderVersions retains prior page versions for multi-page batch operations and refreshes visible rows', () => {
  // Simula página 1 (200 órdenes) -> seleccionadas 'o1' y 'o2'; luego usuario navega a página 2 ('o3')
  const page1Selected = new Set(['o1', 'o2']);
  const cacheAfterPage1 = mergeSelectedOrderVersions(
    {},
    [
      { id: 'o1', version: 3 },
      { id: 'o2', version: 5 },
    ],
    page1Selected
  );
  assert.deepEqual(cacheAfterPage1, { o1: 3, o2: 5 });

  // Al cargar página 2, 'o1' y 'o2' ya no vienen en visibleOrders, pero siguen seleccionados junto con 'o3'
  const page2Selected = new Set(['o1', 'o2', 'o3']);
  const cacheAfterPage2 = mergeSelectedOrderVersions(
    cacheAfterPage1,
    [{ id: 'o3', version: 2 }],
    page2Selected
  );
  assert.deepEqual(cacheAfterPage2, { o1: 3, o2: 5, o3: 2 });

  // Al deseleccionar 'o1' y actualizar 'o3' en recarga, conserva solo IDs activos con versión más reciente
  const afterDeselect = mergeSelectedOrderVersions(
    cacheAfterPage2,
    [{ id: 'o3', version: 4 }],
    new Set(['o2', 'o3'])
  );
  assert.deepEqual(afterDeselect, { o2: 5, o3: 4 });
  assert.deepEqual(mergeSelectedOrderVersions(afterDeselect, [], new Set()), {});
});

test('classifyOrderLogCategory classifies both Fuera de Área and legacy Fuera de ENSE titles under OUTSIDE', () => {
  const mkLog = (title: string) =>
    ({
      id: 'l1',
      work_order_id: 'w1',
      user_id: null,
      action_type: 'X',
      title,
      notes: '',
      created_at: '2026-12-14T00:00:00Z',
    }) as any;

  assert.equal(classifyOrderLogCategory(mkLog('Traslado a Fuera de Área')), 'OUTSIDE');
  assert.equal(classifyOrderLogCategory(mkLog('Solicitud de Traslado Fuera de Área')), 'OUTSIDE');
  assert.equal(classifyOrderLogCategory(mkLog('Traslado a Fuera de Área ENSE')), 'OUTSIDE');
  assert.equal(classifyOrderLogCategory(mkLog('Reincorporación a Mesa de Control')), 'OUTSIDE');
});

test('canConfirmOperationalReset enforces 15-second security wait and non-empty password', () => {
  assert.equal(OPERATIONAL_RESET_HOLD_SECONDS, 15);
  assert.equal(canConfirmOperationalReset(15, 'ClaveSegura#1', false), false);
  assert.equal(canConfirmOperationalReset(1, 'ClaveSegura#1', false), false);
  assert.equal(canConfirmOperationalReset(0, '', false), false);
  assert.equal(canConfirmOperationalReset(0, 'ClaveSegura#1', true), false);
  assert.equal(canConfirmOperationalReset(0, 'ClaveSegura#1', false), true);
});

test('fieldVisibilityUtils sorts, groups by company/technician, and wraps labels cleanly', () => {
  const baseRow = {
    sequential: '001',
    customer_name: 'Cliente Demo',
    operation_category: 'INSTALACION',
    unified_type_name: 'Instalación',
    order_reason: null,
    origin_notes: null,
    base_id: null,
    base_code: 'SN',
    base_name: 'Sede Norte',
    colonia: 'Centro',
    sector_name: 'Sector 1',
    address_detail: null,
    source_system: 'CRM',
    jireh_official_status: 'ABIERTA',
    jantrar_status_name: 'ABIERTA',
    jantrar_status_color: null,
    order_date: '2026-12-15',
    scheduled_date: '2026-12-16',
    scheduled_technician_code: null,
    mct_status_code: null,
    mct_status_name: null,
    mct_status_color: null,
    priority_level: 3,
  };

  const r1: any = {
    ...baseRow,
    id: 'o1',
    customer_code: 'C001',
    order_type: 'REPARACION',
    scheduled_technician_id: 't2',
    scheduled_technician_name: 'Luis Soto',
    contractor_id: 'c2',
    contractor_name: 'Beta Telecom',
    days_elapsed: 5,
  };
  const r2: any = {
    ...baseRow,
    id: 'o2',
    customer_code: 'C002',
    order_type: 'INSTALACION',
    scheduled_technician_id: 't1',
    scheduled_technician_name: 'Ana Ruiz',
    contractor_id: null,
    contractor_name: 'Empresa Propia',
    days_elapsed: 1,
  };
  const r3: any = {
    ...baseRow,
    id: 'o3',
    customer_code: 'C003',
    order_type: 'INSTALACION',
    scheduled_technician_id: 't1',
    scheduled_technician_name: 'Ana Ruiz',
    contractor_id: null,
    contractor_name: 'Empresa Propia',
    days_elapsed: 2,
  };

  const sortedByComp = sortFieldVisibilityOrders([r2, r1, r3], 'company_tech');
  assert.deepEqual(
    sortedByComp.map((o) => o.id),
    ['o1', 'o2', 'o3']
  );

  const sortedByDays = sortFieldVisibilityOrders([r2, r1, r3], 'days_desc');
  assert.deepEqual(
    sortedByDays.map((o) => o.id),
    ['o1', 'o3', 'o2']
  );

  const groups = groupFieldVisibilityByCompanyAndTech([r1, r2, r3]);
  assert.equal(groups.length, 2);
  assert.equal(groups[0].contractorName, 'Empresa Propia');
  assert.equal(groups[0].totalOrders, 2);
  assert.equal(groups[0].technicians[0].orders.length, 2);

  assert.equal(sanitizeSlugForFilename('Empresa S.A. #1 (Norte)!'), 'empresa_s_a_1_norte');
  assert.equal(getLocalIsoDateOffset(1, new Date(2026, 11, 16, 10, 0, 0)), '2026-12-17');
  assert.equal(getLocalDateSlug(new Date(2026, 11, 16, 21, 30, 0)), '20261216');
  assert.equal(formatLocalDownloadTimestamp(new Date(2026, 11, 16, 8, 5, 0)), '16/12/2026 08:05');

  const lines = wrapTextToLines(
    'Instalación Residencial Fibra Óptica Zona Norte Sector Dos',
    120,
    (s) => s.length * 7,
    2
  );
  assert.equal(lines.length, 2);
  assert.ok(lines[1].endsWith('…'));
});

test('svelte.config enforces runes mode and CatalogsAdminView compiles without legacy invalidation bugs', async () => {
  const fs = await import('node:fs');
  const svelteConfig = (await import('../svelte.config.js')).default as {
    compilerOptions?: { runes?: boolean };
  };
  assert.equal(svelteConfig.compilerOptions?.runes, true);

  const { compile } = await import('svelte/compiler');
  const cavSrc = fs.readFileSync(
    new URL('../src/lib/views/CatalogsAdminView.svelte', import.meta.url),
    'utf8'
  );
  const compiled = compile(cavSrc, {
    generate: 'client',
    runes: svelteConfig.compilerOptions?.runes,
  });
  assert.equal(compiled.js.code.includes('svelte/internal/flags/legacy'), false);
  assert.equal(compiled.js.code.includes('invalidate_inner_signals'), false);

  assert.equal(
    matchesSmartFilter(new Set(['SIN_BASE']), 'include', 'SIN_BASE', false),
    true
  );
  assert.equal(
    matchesSmartFilter(new Set(['SIN_BASE']), 'exclude', 'SIN_BASE', false),
    false
  );
});

test('buildTechnicianFilterOptions separa conteo de sistemas en Abiertas vs pastilla ORDEXA en OT con técnicos', () => {
  const sampleTechs = [
    {
      id: 'tech-1',
      code: '001',
      full_name: 'AUGUSTO RENE ARAUZ BRIONES',
      base_id: 'b1',
      base_name: 'SPS',
      contractor_id: 'c1',
      contractor_name: 'EMP',
      phone: null,
      is_active: true,
      default_category_code: null,
      active_orders_count: 9,
      scheduled_active_orders_count: 7,
      completed_orders_count: 10,
      total_orders_count: 19,
      created_at: '',
      updated_at: '',
    },
    {
      id: 'tech-2',
      code: '002',
      full_name: 'ABRAHAM CORTES TORRES',
      base_id: 'b1',
      base_name: 'SPS',
      contractor_id: 'c1',
      contractor_name: 'EMP',
      phone: null,
      is_active: true,
      default_category_code: null,
      active_orders_count: 3,
      scheduled_active_orders_count: 0,
      completed_orders_count: 2,
      total_orders_count: 5,
      created_at: '',
      updated_at: '',
    },
  ];

  const openOptions = buildTechnicianFilterOptions(sampleTechs, 'systems');
  assert.deepEqual(
    openOptions.find((o) => o.id === 'tech-1'),
    {
      id: 'tech-1',
      label: 'AUGUSTO RENE ARAUZ BRIONES',
      sublabel: '9 OT',
    }
  );
  assert.deepEqual(
    openOptions.find((o) => o.id === 'tech-2'),
    {
      id: 'tech-2',
      label: 'ABRAHAM CORTES TORRES',
      sublabel: '3 OT',
    }
  );

  const scheduledOptions = buildTechnicianFilterOptions(sampleTechs, 'ordexa');
  assert.deepEqual(
    scheduledOptions.find((o) => o.id === 'tech-1'),
    {
      id: 'tech-1',
      label: 'AUGUSTO RENE ARAUZ BRIONES',
      sublabel: '7',
      sublabelVariant: 'pill',
      sublabelTone: 'sky',
    }
  );
  assert.deepEqual(
    scheduledOptions.find((o) => o.id === 'tech-2'),
    {
      id: 'tech-2',
      label: 'ABRAHAM CORTES TORRES',
      sublabel: '0',
      sublabelVariant: 'pill',
      sublabelTone: 'muted',
    }
  );
});

test('drilldownOrderToWorkOrder maps drilldown rows to valid WorkOrder objects for scheduling modals', () => {
  const mapped = drilldownOrderToWorkOrder({
    id: 'wo-1',
    internal_number: 402,
    customer_code: '15539',
    sequential: '000000375',
    customer_name: 'CELSO OMAR MARTINEZ',
    order_type: 'REPARACION CAJA DIGITAL',
    operation_category: 'REPARACION',
    colonia: 'CIUDAD PLANETA #1',
    sector: 'LIMA-S01',
    base_name: 'SAN PEDRO SULA',
    origin_registered_at: '2026-12-16T14:00:00Z',
    created_at: '2026-12-16T14:05:00Z',
    scheduled_date: '2026-12-17',
    scheduled_technician_id: 'tech-1',
    scheduled_technician_name: 'DAUBRIN YEXEL PAZ BUESO',
    jireh_official_tech: 'PAZ BUESO DAUBRIN YEXEL',
    source_system: 'JIREH_SPS',
    mct_status_code: 'PROGRAMADA',
    mct_status_name: 'Programada',
    jireh_official_status: 'PENDIENTE',
    operational_category: 'ABIERTA',
    priority_level: 3,
    version: 5,
    antiquity_days: 1,
  });

  assert.equal(mapped.id, 'wo-1');
  assert.equal(mapped.internal_number, 402);
  assert.equal(mapped.scheduled_technician_id, 'tech-1');
  assert.equal(mapped.scheduled_date, '2026-12-17');
  assert.equal(mapped.version, 5);
  assert.equal(mapped.operational_category, 'ABIERTA');
  assert.equal(mapped.jireh_official_tech, 'PAZ BUESO DAUBRIN YEXEL');
  assert.equal(mapped.priority_level, 3);
  assert.equal(mapped.sectorization, 'LIMA-S01');
});

test('classifyTechDayCellDisplay separates Ejec / Meta bolsa compliance from Ejec / Ruta', () => {
  const baseCell = {
    date: '2026-12-17',
    day: 17,
    executed_count: 7,
    counted_executed_count: 7,
    route_total_count: 13,
    counted_route_count: 13,
    exempt_count: 1,
    unassigned_route_count: 6,
    rescheduled_count: 0,
    active_or_other_count: 0,
    effectiveness_pct: 53.8,
    contract_limit: 7,
    effective_target: 7,
    can_justify_shortage: false,
    shortage_justified: false,
  };

  assert.deepEqual(classifyTechDayCellDisplay(baseCell, 'meta'), {
    label: '7/7',
    tone: 'emerald',
  });
  assert.deepEqual(classifyTechDayCellDisplay(baseCell, 'ratio'), {
    label: '7/13',
    tone: 'amber',
  });
  assert.deepEqual(classifyTechDayCellDisplay(baseCell, 'executed_only'), {
    label: '7',
    tone: 'amber',
  });

  // Supera bolsa diaria (ej. 15/7 reparaciones y 7/5 instalaciones)
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 16, counted_executed_count: 15, route_total_count: 15, contract_limit: 7 },
      'meta'
    ),
    { label: '15/7', tone: 'emerald' }
  );
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 7, counted_executed_count: 7, route_total_count: 7, contract_limit: 5, effective_target: 5 },
      'meta'
    ),
    { label: '7/5', tone: 'emerald' }
  );

  // Baja carga justificada vs bajo meta sin justificar vs 0 ejecutadas
  assert.deepEqual(
    classifyTechDayCellDisplay(
      {
        ...baseCell,
        executed_count: 3,
        counted_executed_count: 3,
        route_total_count: 3,
        counted_route_count: 3,
        exempt_count: 0,
        can_justify_shortage: true,
        shortage_justified: true,
        effective_target: 3,
      },
      'meta'
    ),
    { label: '3/7', tone: 'sky' }
  );
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 3, counted_executed_count: 3, route_total_count: 7, exempt_count: 0 },
      'meta'
    ),
    { label: '3/7', tone: 'amber' }
  );
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 0, counted_executed_count: 0, route_total_count: 8, exempt_count: 0 },
      'meta'
    ),
    { label: '0/7', tone: 'rose' }
  );
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 1, counted_executed_count: 0, route_total_count: 8, exempt_count: 1 },
      'meta'
    ),
    { label: '0/7', tone: 'amber' }
  );

  // Sin límite configurado en bolsa -> muestra —
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 4, counted_executed_count: 4, route_total_count: 4, contract_limit: null, effective_target: null },
      'meta'
    ),
    { label: '4/—', tone: 'emerald' }
  );

  // Día sin actividad
  assert.deepEqual(
    classifyTechDayCellDisplay(
      { ...baseCell, executed_count: 0, counted_executed_count: 0, route_total_count: 0 },
      'meta'
    ),
    { label: '·', tone: 'empty' }
  );
});

test('checklist tech selector formatters emit clean minimalist pills while keeping full search_text', () => {
  assert.equal(formatCompactCompanyLabel('Cable net Broadband / Grupo Multicables'), 'Cable net');
  assert.equal(formatCompactCompanyLabel('Optical Prescision'), 'Optical Prescision');
  assert.equal(formatCompactCompanyLabel('Personal Interno Cablenet/Multicables'), 'Interno Cablenet');
  assert.equal(formatCompactCompanyLabel('Redes Norte S.A. de C.V.'), 'Redes Norte');
  assert.equal(formatCompactCompanyLabel('  '), null);

  assert.deepEqual(formatCompactBaseLabel('SAN PEDRO SULA', 'sps'), {
    label: 'SPS',
    tone: 'sky',
    title: 'Base: SAN PEDRO SULA',
  });
  assert.deepEqual(formatCompactBaseLabel('SAN PEDRO SULA', null), {
    label: 'SPS',
    tone: 'sky',
    title: 'Base: SAN PEDRO SULA',
  });
  assert.deepEqual(formatCompactBaseLabel(null, null), {
    label: 'Sin base',
    tone: 'amber',
    title: 'Sin base operativa fija',
  });

  const baseCodeById = new Map([['b-sps', 'SPS']]);
  const leaderItem = buildChecklistTechSelectItem(
    {
      id: 't-1',
      code: '0501',
      full_name: 'ALLAN JOSE NARVAEZ GUARDADO',
      base_id: 'b-sps',
      base_name: 'SAN PEDRO SULA',
      contractor_id: 'c-1',
      contractor_name: 'Cable net Broadband / Grupo Multicables',
      phone: null,
      is_active: true,
      crew_role: 'LIDER',
      active_orders_count: 0,
      completed_orders_count: 0,
      total_orders_count: 0,
      created_at: '',
      updated_at: '',
    },
    baseCodeById
  );

  assert.equal(leaderItem.full_name, 'ALLAN JOSE NARVAEZ GUARDADO');
  assert.deepEqual(leaderItem.badges, [
    { label: 'Líder', tone: 'emerald', title: 'Rol: Técnico Líder' },
    { label: 'SPS', tone: 'sky', title: 'Base: SAN PEDRO SULA' },
    {
      label: 'Cable net',
      tone: 'slate',
      title: 'Empresa: Cable net Broadband / Grupo Multicables',
    },
  ]);
  assert.match(leaderItem.search_text || '', /SAN PEDRO SULA/);
  assert.match(leaderItem.search_text || '', /Grupo Multicables/);

  const auxNoBase = buildChecklistTechSelectItem({
    id: 't-2',
    code: null,
    full_name: 'USUARIO DE PRUEBA',
    base_id: null,
    base_name: null,
    contractor_id: null,
    contractor_name: null,
    phone: null,
    is_active: true,
    crew_role: 'AUXILIAR',
    active_orders_count: 0,
    completed_orders_count: 0,
    total_orders_count: 0,
    created_at: '',
    updated_at: '',
  });

  assert.deepEqual(auxNoBase.badges, [
    { label: 'Aux.', tone: 'violet', title: 'Rol: Técnico Auxiliar' },
    { label: 'Sin base', tone: 'amber', title: 'Sin base operativa fija' },
  ]);
});

test('sanitizeHexColor neutralizes CSS injection vectors while preserving valid hex tokens', () => {
  assert.equal(sanitizeHexColor('#0080FF'), '#0080FF');
  assert.equal(sanitizeHexColor('  #abc  '), '#aabbcc');
  assert.equal(sanitizeHexColor('#FF00AA; background-image: url(https://evil.test)'), '#0080FF');
  assert.equal(sanitizeHexColor('expression(alert(1))', '#64748b'), '#64748b');
  assert.equal(sanitizeHexColor(null, '#10B981'), '#10B981');
});

test('resolveEffectiveOrdersAndWarrantyAccess separates read-only warranties from orders-managed audit mutations', () => {
  const noOrders = resolveEffectiveOrdersAndWarrantyAccess(
    {
      can_view_orders: false,
      can_manage_orders: false,
      can_view_dashboard: true,
      can_view_dashboard_warranties: true,
      can_manage_dashboard_warranties: true,
    },
    80
  );
  assert.equal(noOrders.canViewOrders, false);
  assert.equal(noOrders.canManageOrders, false);
  assert.equal(noOrders.canViewDashWarranties, true);
  assert.equal(noOrders.canAuditWarranties, false);

  const viewOrdersOnly = resolveEffectiveOrdersAndWarrantyAccess(
    {
      can_view_orders: true,
      can_manage_orders: false,
      can_view_dashboard: true,
      can_view_dashboard_warranties: true,
      can_manage_dashboard_warranties: true,
    },
    80
  );
  assert.equal(viewOrdersOnly.canViewOrders, true);
  assert.equal(viewOrdersOnly.canManageOrders, false);
  assert.equal(viewOrdersOnly.canViewDashWarranties, true);
  assert.equal(viewOrdersOnly.canAuditWarranties, false);

  const mgrOrdersViewWarrOnly = resolveEffectiveOrdersAndWarrantyAccess(
    {
      can_view_orders: true,
      can_manage_orders: true,
      can_view_dashboard: true,
      can_view_dashboard_warranties: true,
      can_manage_dashboard_warranties: false,
    },
    80
  );
  assert.equal(mgrOrdersViewWarrOnly.canManageOrders, true);
  assert.equal(mgrOrdersViewWarrOnly.canViewDashWarranties, true);
  assert.equal(mgrOrdersViewWarrOnly.canManageDashWarranties, false);
  assert.equal(mgrOrdersViewWarrOnly.canAuditWarranties, false);

  const fullAccess = resolveEffectiveOrdersAndWarrantyAccess(
    {
      can_view_orders: true,
      can_manage_orders: true,
      can_view_dashboard: true,
      can_view_dashboard_warranties: true,
      can_manage_dashboard_warranties: true,
    },
    80
  );
  assert.equal(fullAccess.canAuditWarranties, true);
});

test('formatFieldVisibilityPlan trims plan names and normalizes empty or placeholder values', () => {
  assert.equal(formatFieldVisibilityPlan('  Fibra 100 Mbps  '), 'Fibra 100 Mbps');
  assert.equal(formatFieldVisibilityPlan(null), 'Sin plan');
  assert.equal(formatFieldVisibilityPlan('   '), 'Sin plan');
  assert.equal(formatFieldVisibilityPlan('Sin plan reportado'), 'Sin plan');
  assert.equal(formatFieldVisibilityPlan('sin plan reportado', ''), '');
});

test('resolveCanExportCatalogTechnicians enforces Option A defaults and catalog-view dependency', () => {
  // Gerencia (rango 100) con acceso por defecto tiene permiso
  assert.equal(resolveCanExportCatalogTechnicians({}, 100), true);
  // Jefatura (rango 80) con catálogo por defecto NO tiene exportación salvo habilitación explícita
  assert.equal(resolveCanExportCatalogTechnicians({}, 80), false);
  // Nivel < 100 explícitamente habilitado por Gerencia (incluso en Solo vista) sí exporta
  assert.equal(
    resolveCanExportCatalogTechnicians(
      {
        can_view_catalogs_masters: true,
        can_view_catalog_technicians: true,
        can_manage_catalog_technicians: false,
        can_export_catalog_technicians: true,
      },
      50
    ),
    true
  );
  // Si Técnicos de Campo o Catálogos Maestros está apagado, nunca permite exportar aunque la llave venga true
  assert.equal(
    resolveCanExportCatalogTechnicians(
      {
        can_view_catalogs_masters: true,
        can_view_catalog_technicians: false,
        can_export_catalog_technicians: true,
      },
      100
    ),
    false
  );
  assert.equal(
    resolveCanExportCatalogTechnicians(
      {
        can_view_catalogs_masters: false,
        can_view_catalog_technicians: true,
        can_export_catalog_technicians: true,
      },
      100
    ),
    false
  );
});
