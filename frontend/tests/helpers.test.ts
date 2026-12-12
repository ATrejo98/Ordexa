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
