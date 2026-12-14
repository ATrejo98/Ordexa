<script lang="ts">
  import ModalShell from './ModalShell.svelte';
  import { executeOperationalReset } from '../api';
  import type { OperationalResetResponse } from '../types';
  import {
    OPERATIONAL_RESET_HOLD_SECONDS,
    canConfirmOperationalReset,
  } from '../uiHelpers';
  import { alertsStore } from '../state/alertsStore.svelte';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { dashboardStore } from '../state/dashboardStore.svelte';
  import { importStore } from '../state/importStore.svelte';
  import { ordersStore } from '../state/ordersStore.svelte';

  let isModalOpen = $state<boolean>(false);
  let countdownSeconds = $state<number>(OPERATIONAL_RESET_HOLD_SECONDS);
  let confirmPassword = $state<string>('');
  let showPassword = $state<boolean>(false);
  let isSubmitting = $state<boolean>(false);
  let modalError = $state<string | null>(null);
  let lastResetResult = $state<OperationalResetResponse | null>(null);

  let cardBg = $derived(
    appSession.isDarkMode
      ? 'bg-[#0d1424] border-slate-800/80'
      : 'bg-white border-slate-200'
  );
  let mutedPanelBg = $derived(
    appSession.isDarkMode
      ? 'bg-slate-900/60 border-slate-800'
      : 'bg-slate-50 border-slate-200/80'
  );
  let canSubmit = $derived(
    canConfirmOperationalReset(countdownSeconds, confirmPassword, isSubmitting)
  );
  let countdownProgressPct = $derived(
    Math.min(
      100,
      Math.max(
        0,
        Math.round(
          ((OPERATIONAL_RESET_HOLD_SECONDS - countdownSeconds) /
            OPERATIONAL_RESET_HOLD_SECONDS) *
            100
        )
      )
    )
  );

  $effect(() => {
    if (!isModalOpen) return;
    const timer = setInterval(() => {
      if (countdownSeconds > 0) {
        countdownSeconds -= 1;
      }
    }, 1000);
    return () => clearInterval(timer);
  });

  function openResetModal(): void {
    if (!appSession.canManageGovernance) return;
    countdownSeconds = OPERATIONAL_RESET_HOLD_SECONDS;
    confirmPassword = '';
    showPassword = false;
    modalError = null;
    isModalOpen = true;
  }

  function closeResetModal(): void {
    if (isSubmitting) return;
    isModalOpen = false;
    confirmPassword = '';
    showPassword = false;
    modalError = null;
  }

  async function handleConfirmReset(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!canSubmit) return;
    isSubmitting = true;
    modalError = null;
    try {
      const res = await executeOperationalReset(confirmPassword);
      lastResetResult = res;
      isModalOpen = false;
      confirmPassword = '';
      showPassword = false;

      appSession.clearConflictReview();
      ordersStore.reset();
      importStore.reset();
      dashboardStore.reset();
      alertsStore.reset(false);

      await Promise.allSettled([
        ordersStore.loadOrders(),
        catalogsStore.loadStatuses(),
        catalogsStore.loadOrderTypes(),
        alertsStore.loadMctAlerts(),
        appSession.canViewDashboard
          ? dashboardStore.loadAllDashboardData()
          : Promise.resolve(),
      ]);

      appSession.showNotification(
        res.message,
        'success',
        'Reinicio Operativo Completado'
      );
    } catch (err: any) {
      modalError =
        err?.message ||
        'No se pudo ejecutar el reinicio operativo. Verifica tu contraseña.';
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div class="space-y-6">
  <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${cardBg}`}>
    <div class="flex flex-wrap items-start justify-between gap-4 mb-5 pb-4 border-b border-slate-700/50">
      <div class="space-y-1 max-w-3xl">
        <div class="flex items-center gap-2.5 flex-wrap">
          <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
            <svg class="w-5 h-5 text-rose-500 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z" />
            </svg>
            <span>Reinicio Operativo del Sistema (Dejar en 0)</span>
          </h2>
          <span class="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-rose-500/15 text-rose-400 border border-rose-500/35">
            Exclusivo Gerencia
          </span>
        </div>
        <p class={`text-xs leading-relaxed ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          Restablece a cero únicamente los datos operativos acumulados para comenzar un nuevo ciclo o arranque limpio sin perder la configuración, homologaciones, usuarios ni auditoría histórica de ORDEXA.
        </p>
      </div>

      <button
        type="button"
        data-testid="open-operational-reset-btn"
        onclick={openResetModal}
        class="px-4 py-2 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold shadow-md shadow-rose-950/30 transition cursor-pointer flex items-center gap-2 active:scale-95 flex-shrink-0"
      >
        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16" />
        </svg>
        <span>Reiniciar Datos Operativos a 0...</span>
      </button>
    </div>

    <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-xs">
      <div class={`p-4 rounded-xl border space-y-2.5 ${
        appSession.isDarkMode ? 'bg-rose-950/20 border-rose-500/30' : 'bg-rose-50/70 border-rose-200'
      }`}>
        <div class={`font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-rose-300' : 'text-rose-800'}`}>
          <span class="w-2 h-2 rounded-full bg-rose-500"></span>
          <span>Datos que se eliminarán permanentemente (quedan en 0)</span>
        </div>
        <ul class={`space-y-1.5 text-[11px] leading-relaxed ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
          <li>• Todas las <strong>Órdenes de Trabajo</strong> (Pendientes, Programadas, Ejecutadas, Anuladas y Fuera de Área).</li>
          <li>• Historial de gestiones y bitácoras individuales por orden.</li>
          <li>• Historial de <strong>Lotes de Importación</strong> y referencias externas acumuladas.</li>
          <li>• Bandeja de <strong>Solicitudes Fuera de Área</strong> (pendientes y resueltas).</li>
          <li>• Historial diario de rutas de técnicos y asignaciones/turnos operativos diarios.</li>
        </ul>
      </div>

      <div class={`p-4 rounded-xl border space-y-2.5 ${
        appSession.isDarkMode ? 'bg-emerald-950/20 border-emerald-500/30' : 'bg-emerald-50/70 border-emerald-200'
      }`}>
        <div class={`font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-emerald-300' : 'text-emerald-800'}`}>
          <span class="w-2 h-2 rounded-full bg-emerald-500"></span>
          <span>Configuración y registros que se conservan intactos</span>
        </div>
        <ul class={`space-y-1.5 text-[11px] leading-relaxed ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
          <li>• Cuentas de <strong>Usuarios</strong>, Niveles/Roles, contraseñas y permisos por base/sistema.</li>
          <li>• <strong>Sucursales / Bases</strong>, Contratistas, Cupos y catálogo de <strong>Técnicos</strong>.</li>
          <li>• <strong>Sectores</strong>, polígonos KML y homologaciones de Colonias / Bases / Técnicos.</li>
          <li>• Sistemas de origen, mapeo de columnas Excel, estados homologados y tipos de orden.</li>
          <li>• Reglas de Garantía, Umbrales SLA, Logos personalizados de ORDEXA y <strong>Logs de Auditoría global</strong>.</li>
        </ul>
      </div>
    </div>

    <div class={`mt-4 p-3.5 rounded-xl border text-[11px] flex items-center gap-3 ${mutedPanelBg}`}>
      <svg class="w-4 h-4 text-amber-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z" />
      </svg>
      <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}>
        Por seguridad operativa, al iniciar el reinicio se exigirá esperar <strong>{OPERATIONAL_RESET_HOLD_SECONDS} segundos</strong> e ingresar tu <strong>contraseña actual de acceso</strong> antes de confirmar.
      </span>
    </div>

    {#if lastResetResult}
      <div class={`mt-4 p-4 rounded-xl border text-xs space-y-2 ${
        appSession.isDarkMode ? 'bg-emerald-950/25 border-emerald-500/35 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-900'
      }`}>
        <div class="font-bold flex items-center gap-2">
          <svg class="w-4 h-4 text-emerald-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7" />
          </svg>
          <span>Último Reinicio Operativo ejecutado</span>
        </div>
        <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-6 gap-2 font-mono text-[11px]">
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">OTs</span>
            <strong>{lastResetResult.deleted_work_orders}</strong>
          </div>
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">Lotes Import.</span>
            <strong>{lastResetResult.deleted_import_batches}</strong>
          </div>
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">Sol. Fuera Área</span>
            <strong>{lastResetResult.deleted_outside_requests}</strong>
          </div>
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">Rutas Hist.</span>
            <strong>{lastResetResult.deleted_route_history}</strong>
          </div>
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">Turnos Diarios</span>
            <strong>{lastResetResult.deleted_daily_assignments}</strong>
          </div>
          <div class="p-2 rounded bg-black/15 border border-emerald-500/20">
            <span class="block text-[10px] opacity-75">Refs. Externas</span>
            <strong>{lastResetResult.deleted_external_refs}</strong>
          </div>
        </div>
      </div>
    {/if}
  </div>
</div>

{#if isModalOpen}
  <ModalShell
    zIndexClass="z-[10002]"
    ariaLabelledby="operational-reset-modal-title"
    closeOnEscape={!isSubmitting}
    closeOnBackdrop={false}
    onClose={closeResetModal}
    panelClass={`w-full max-w-lg rounded-2xl border p-6 shadow-2xl space-y-5 animate-in zoom-in-95 duration-150 ${
      appSession.isDarkMode
        ? 'bg-[#0f172a] border-rose-500/45 text-white'
        : 'bg-white border-rose-300 text-slate-900'
    }`}
  >
    <div data-testid="operational-reset-modal" class="space-y-4">
      <div class="flex items-start gap-3">
        <div class="w-11 h-11 rounded-xl bg-rose-500/15 border border-rose-500/40 text-rose-500 flex items-center justify-center flex-shrink-0">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z" />
          </svg>
        </div>
        <div>
          <h3 id="operational-reset-modal-title" class="text-base font-bold">
            Confirmación Crítica: Dejar Operación en 0
          </h3>
          <p class={`text-xs mt-1 leading-relaxed ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
            Esta acción eliminará permanentemente todas las órdenes de trabajo, lotes importados, rutas y solicitudes registradas, dejando el sistema listo para un nuevo arranque.
          </p>
        </div>
      </div>

      <!-- Temporizador de seguridad de 15 segundos -->
      <div class={`p-3.5 rounded-xl border space-y-2 ${
        countdownSeconds > 0
          ? (appSession.isDarkMode ? 'bg-amber-950/25 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900')
          : (appSession.isDarkMode ? 'bg-emerald-950/20 border-emerald-500/35 text-emerald-200' : 'bg-emerald-50 border-emerald-300 text-emerald-900')
      }`}>
        <div class="flex items-center justify-between text-xs font-bold">
          <span>
            {countdownSeconds > 0
              ? 'Verificación temporal de seguridad en curso'
              : 'Temporizador completado'}
          </span>
          <span data-testid="operational-reset-countdown" class="font-mono tabular-nums px-2 py-0.5 rounded bg-black/20">
            {countdownSeconds > 0 ? `${countdownSeconds}s restantes` : 'Desbloqueado'}
          </span>
        </div>
        <div class={`w-full h-2 rounded-full overflow-hidden ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-black/10'}`}>
          <div
            class={`h-full transition-all duration-300 ${countdownSeconds > 0 ? 'bg-amber-500' : 'bg-emerald-500'}`}
            style={`width: ${countdownProgressPct}%;`}
          ></div>
        </div>
      </div>

      <form onsubmit={handleConfirmReset} class="space-y-4">
        <div class="space-y-1.5">
          <label
            for="operational-reset-password"
            class={`block text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}
          >
            Ingresa tu contraseña actual ({appSession.currentUser?.username || 'Gerencia'}):
          </label>
          <div class="relative">
            <input
              id="operational-reset-password"
              data-testid="operational-reset-password"
              type={showPassword ? 'text' : 'password'}
              bind:value={confirmPassword}
              autocomplete="current-password"
              required
              disabled={isSubmitting}
              placeholder="Contraseña obligatoria para autorizar"
              class={`w-full pr-20 pl-3.5 py-2.5 rounded-xl border text-xs outline-none transition ${
                appSession.isDarkMode
                  ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-rose-500'
                  : 'bg-slate-50 border-slate-300 text-slate-900 placeholder-slate-400 focus:border-rose-500'
              }`}
            />
            <button
              type="button"
              onclick={() => { showPassword = !showPassword; }}
              class={`absolute right-2.5 top-1/2 -translate-y-1/2 text-[11px] font-semibold px-2 py-1 rounded cursor-pointer ${
                appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
              }`}
            >
              {showPassword ? 'Ocultar' : 'Ver'}
            </button>
          </div>
        </div>

        {#if modalError}
          <div
            data-testid="operational-reset-error"
            class={`p-3 rounded-xl border text-xs font-medium ${
              appSession.isDarkMode
                ? 'bg-rose-950/60 border-rose-500/45 text-rose-200'
                : 'bg-rose-50 border-rose-300 text-rose-800'
            }`}
          >
            {modalError}
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2.5 pt-2 border-t border-slate-700/40">
          <button
            type="button"
            onclick={closeResetModal}
            disabled={isSubmitting}
            class={`px-4 py-2 rounded-xl border text-xs font-semibold transition cursor-pointer ${
              appSession.isDarkMode
                ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            data-testid="confirm-operational-reset-btn"
            disabled={!canSubmit}
            class="px-4 py-2 rounded-xl bg-rose-600 hover:bg-rose-500 disabled:opacity-45 disabled:cursor-not-allowed text-white text-xs font-bold shadow-lg shadow-rose-950/30 transition cursor-pointer flex items-center gap-2"
          >
            {#if isSubmitting}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>Reiniciando sistema...</span>
            {:else if countdownSeconds > 0}
              <span>Espera {countdownSeconds}s...</span>
            {:else}
              <span>Confirmar Reinicio Total a 0</span>
            {/if}
          </button>
        </div>
      </form>
    </div>
  </ModalShell>
{/if}
