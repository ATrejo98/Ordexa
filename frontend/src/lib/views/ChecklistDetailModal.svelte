<script lang="ts">
  import ModalShell from '../components/ModalShell.svelte';
  import { formatDateTimeExact, formatIsoDate } from '../dateFormat';
  import {
    getChecklistResultBadgeClasses,
    getChecklistResultLabel,
  } from '../checklistScoring';
  import { sanitizeHexColor } from '../filterUtils';
  import { formatBytesCompact } from '../imageCompression';
  import { appSession } from '../state/appSession.svelte';
  import { checklistsStore } from '../state/checklistsStore.svelte';

  let detail = $derived(checklistsStore.selectedDetail);
  let lightbox = $derived(checklistsStore.lightboxAttachment);
  let itemLabelById = $derived.by(() => {
    const map = new Map<string, string>();
    for (const ans of detail?.answers ?? []) {
      if (ans.item_id) map.set(ans.item_id, ans.item_label);
    }
    return map;
  });
  let innerTab = $state<'summary' | 'logs'>('summary');
  let showRequestReopen = $state(false);
  let reopenReason = $state('');
  let showDirectReopen = $state(false);
  let directReopenNote = $state('');
  let reviewNote = $state('');
  let lastDetailId = $state<string | null>(null);
  let lastSessionGen = appSession.sessionGeneration;

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastSessionGen) {
      lastSessionGen = gen;
      lastDetailId = null;
      innerTab = 'summary';
      showRequestReopen = false;
      reopenReason = '';
      showDirectReopen = false;
      directReopenNote = '';
      reviewNote = '';
    }
  });

  function formatExactStamp(iso: string | null | undefined): string {
    const { date, time } = formatDateTimeExact(iso);
    return time ? `${date} ${time}` : date;
  }

  $effect(() => {
    const id = detail?.inspection.id ?? null;
    if (id !== lastDetailId) {
      lastDetailId = id;
      innerTab = 'summary';
      showRequestReopen = false;
      reopenReason = '';
      showDirectReopen = false;
      directReopenNote = '';
      reviewNote = '';
    }
  });

  function workflowBadge(wf: string): { label: string; cls: string } {
    if (wf === 'EN_CURSO') {
      return {
        label: 'EN CURSO',
        cls: appSession.isDarkMode
          ? 'bg-sky-500/15 text-sky-300 border-sky-500/35'
          : 'bg-sky-50 text-sky-700 border-sky-300',
      };
    }
    if (wf === 'REABIERTA') {
      return {
        label: 'REABIERTA',
        cls: appSession.isDarkMode
          ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
          : 'bg-amber-50 text-amber-800 border-amber-300',
      };
    }
    return {
      label: 'FINALIZADA',
      cls: appSession.isDarkMode
        ? 'bg-slate-800 text-slate-300 border-slate-700'
        : 'bg-slate-100 text-slate-700 border-slate-300',
    };
  }

  function answerBadge(state: string): { text: string; cls: string } {
    if (state === 'pass') {
      return {
        text: 'Cumple',
        cls: appSession.isDarkMode
          ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
          : 'bg-emerald-50 text-emerald-700 border-emerald-300',
      };
    }
    if (state === 'minor') {
      return {
        text: 'Obs. leve',
        cls: appSession.isDarkMode
          ? 'bg-sky-500/15 text-sky-300 border-sky-500/30'
          : 'bg-sky-50 text-sky-700 border-sky-300',
      };
    }
    if (state === 'obs') {
      return {
        text: 'Cumple parcial',
        cls: appSession.isDarkMode
          ? 'bg-amber-500/15 text-amber-300 border-amber-500/30'
          : 'bg-amber-50 text-amber-800 border-amber-300',
      };
    }
    if (state === 'fail') {
      return {
        text: 'No cumple',
        cls: appSession.isDarkMode
          ? 'bg-rose-500/15 text-rose-300 border-rose-500/30'
          : 'bg-rose-50 text-rose-700 border-rose-300',
      };
    }
    if (state === 'absent') {
      return {
        text: 'Ausente',
        cls: appSession.isDarkMode
          ? 'bg-rose-950/60 text-rose-200 border-rose-500/45'
          : 'bg-rose-100 text-rose-800 border-rose-400',
      };
    }
    return {
      text: 'N/A',
      cls: appSession.isDarkMode
        ? 'bg-slate-800 text-slate-300 border-slate-700'
        : 'bg-slate-100 text-slate-600 border-slate-300',
    };
  }
</script>

{#if detail}
  <ModalShell
    zIndexClass="z-[70]"
    closeOnEscape={true}
    closeOnBackdrop={true}
    onClose={() => {
      if (checklistsStore.lightboxAttachment) {
        checklistsStore.lightboxAttachment = null;
      } else {
        checklistsStore.selectedDetail = null;
      }
    }}
    panelClass={`w-full max-w-4xl max-h-[92vh] overflow-y-auto rounded-2xl border shadow-2xl ${
      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
    <!-- Encabezado del detalle -->
    <div class={`sm:sticky sm:top-0 z-10 px-4 sm:px-5 py-3.5 border-b flex flex-wrap items-start justify-between gap-3 ${
      appSession.isDarkMode ? 'bg-[#0b1220]/95 border-slate-800 backdrop-blur-md' : 'bg-white/95 border-slate-200 backdrop-blur-md'
    }`}>
      <div class="min-w-0 flex-1 space-y-1">
        <div class="flex items-start justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <h3 class="text-sm sm:text-base font-bold truncate">{detail.inspection.technician_name}</h3>
          {#if detail.inspection.technician_crew_role === 'AUXILIAR'}
            <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${
              appSession.isDarkMode ? 'bg-violet-500/15 text-violet-300 border-violet-500/35' : 'bg-violet-50 text-violet-700 border-violet-300'
            }`}>
              AUXILIAR
            </span>
          {/if}
          <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${getChecklistResultBadgeClasses(detail.inspection.result_status, appSession.isDarkMode)}`}>
            {getChecklistResultLabel(detail.inspection.result_status)}
          </span>
          {#if detail.inspection.workflow_status}
            {@const wf = workflowBadge(detail.inspection.workflow_status)}
            <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${wf.cls}`}>
              {wf.label}
            </span>
          {/if}
          {#if detail.inspection.reopen_request_status === 'PENDIENTE'}
            <span class="px-2 py-0.5 rounded-full text-[10px] font-bold border border-amber-500/50 bg-amber-500/15 text-amber-300">
              REAPERTURA PENDIENTE
            </span>
          {/if}
          {#if detail.inspection.template_category_tag}
            {@const typeColor = sanitizeHexColor(detail.inspection.audit_type_color || undefined, '#64748b')}
            <span
              class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-semibold border"
              style={`background-color: ${typeColor}1a; border-color: ${typeColor}55; color: ${typeColor};`}
            >
              <span class="w-1.5 h-1.5 rounded-full" style={`background-color: ${typeColor};`}></span>
              {detail.inspection.template_category_tag}
            </span>
          {/if}
          </div>
          <button
            type="button"
            onclick={() => (checklistsStore.selectedDetail = null)}
            aria-label="Cerrar detalle de inspección"
            class={`sm:hidden p-2 rounded-lg border transition cursor-pointer shrink-0 ${
              appSession.isDarkMode
                ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                : 'border-slate-200 text-slate-600 hover:bg-slate-100'
            }`}
          >
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </div>
        <div class={`text-xs flex flex-wrap items-center gap-x-3 gap-y-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          <span>Plantilla: <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>{detail.inspection.template_name}</strong></span>
          <span>Fecha: <strong class="font-mono">{formatIsoDate(detail.inspection.inspection_date)}</strong></span>
          <span>Base: {detail.inspection.base_name || 'Sin base'}</span>
          <span>Empresa: {detail.inspection.contractor_name || 'Interno'}</span>
          {#if detail.inspection.vehicle_plate}
            <span>Vehículo / Placa: <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>{detail.inspection.vehicle_plate}</strong></span>
          {/if}
          <span>Inspector: {detail.inspection.inspector_name}</span>
        </div>
        {#if detail.assistants && detail.assistants.length > 0}
          <div class="flex flex-wrap items-center gap-1.5 pt-1">
            <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Auxiliares en cuadrilla ({detail.assistants.length}):
            </span>
            {#each detail.assistants as asst (asst.id)}
              {@const isAsstAbsent = asst.attendance_status === 'AUSENTE'}
              <span
                title={isAsstAbsent && asst.absence_note ? `Ausente: ${asst.absence_note}` : undefined}
                class={`inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-semibold border ${
                  isAsstAbsent
                    ? appSession.isDarkMode
                      ? 'bg-amber-950/40 border-amber-500/45 text-amber-200'
                      : 'bg-amber-50 border-amber-300 text-amber-900'
                    : appSession.isDarkMode
                      ? 'bg-slate-800/90 border-slate-700 text-slate-200'
                      : 'bg-slate-100 border-slate-300 text-slate-800'
                }`}
              >
                <span>{asst.technician_name}</span>
                <span class="opacity-65">({asst.crew_role === 'AUXILIAR' ? 'Aux.' : 'Líder'})</span>
                {#if isAsstAbsent}
                  <span class="font-bold text-amber-400">
                    · Ausente{asst.absence_note ? ` (${asst.absence_note})` : ''}
                  </span>
                {/if}
              </span>
            {/each}
          </div>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2 shrink-0">
        {#if detail.inspection.workflow_status === 'FINALIZADA' && appSession.canExportChecklists}
          <button
            type="button"
            disabled={checklistsStore.exportingInspectionId === detail.inspection.id}
            onclick={() => checklistsStore.handleExportIndividualExcel(detail.inspection.id)}
            class="px-3 py-1.5 rounded-lg text-xs font-bold bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white transition cursor-pointer"
          >
            {checklistsStore.exportingInspectionId === detail.inspection.id ? 'Generando...' : 'Descargar Excel'}
          </button>
        {/if}
        {#if (detail.inspection.workflow_status === 'EN_CURSO' || detail.inspection.workflow_status === 'REABIERTA') && appSession.canApplyChecklists}
          <button
            type="button"
            onclick={() => checklistsStore.openResumeInApplyTab(detail.inspection.id)}
            class="px-3 py-1.5 rounded-lg text-xs font-bold bg-[#0080FF] hover:bg-[#0070E0] text-white transition cursor-pointer"
          >
            {detail.inspection.workflow_status === 'REABIERTA' ? 'Editar / Subir Foto' : 'Continuar Auditoría'}
          </button>
        {:else if detail.inspection.workflow_status === 'FINALIZADA'}
          {#if appSession.canApplyChecklists && !appSession.canApproveChecklistReopen && detail.inspection.reopen_request_status !== 'PENDIENTE'}
            <button
              type="button"
              onclick={() => {
                showRequestReopen = !showRequestReopen;
                showDirectReopen = false;
              }}
              class={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border transition cursor-pointer ${
                appSession.isDarkMode
                  ? 'border-amber-500/40 bg-amber-500/15 text-amber-300 hover:bg-amber-500/25'
                  : 'border-amber-300 bg-amber-50 text-amber-800 hover:bg-amber-100'
              }`}
            >
              Solicitar Reapertura
            </button>
          {/if}
          {#if appSession.canApproveChecklistReopen && detail.inspection.reopen_request_status !== 'PENDIENTE'}
            <button
              type="button"
              onclick={() => {
                showDirectReopen = !showDirectReopen;
                showRequestReopen = false;
              }}
              class={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border transition cursor-pointer ${
                appSession.isDarkMode
                  ? 'border-sky-500/40 bg-sky-500/15 text-sky-300 hover:bg-sky-500/25'
                  : 'border-sky-300 bg-sky-50 text-sky-700 hover:bg-sky-100'
              }`}
            >
              Reabrir Auditoría
            </button>
          {/if}
        {/if}

        {#if appSession.canManageChecklistTemplates || (detail.inspection.workflow_status === 'EN_CURSO' && appSession.canApplyChecklists)}
          <button
            type="button"
            onclick={() =>
              checklistsStore.requestDeleteInspection(
                detail.inspection.id,
                detail.inspection.technician_name,
                detail.inspection.workflow_status === 'EN_CURSO',
                detail.inspection.version
              )}
            class={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border transition cursor-pointer ${
              appSession.isDarkMode
                ? 'border-rose-500/35 bg-rose-950/35 text-rose-300 hover:bg-rose-900/50'
                : 'border-rose-300 bg-rose-50 text-rose-700 hover:bg-rose-100'
            }`}
          >
            Eliminar
          </button>
        {/if}
        <button
          type="button"
          onclick={() => (checklistsStore.selectedDetail = null)}
          aria-label="Cerrar detalle de inspección"
          class={`hidden sm:inline-flex p-1.5 rounded-lg border transition cursor-pointer ${
            appSession.isDarkMode
              ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
              : 'border-slate-200 text-slate-600 hover:bg-slate-100'
          }`}
        >
          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
          </svg>
        </button>
      </div>
    </div>

    <div class="p-4 sm:p-5 space-y-4">
      <!-- Pestañas internas Ficha vs Logs -->
      <div class={`flex flex-wrap items-center gap-2 border-b pb-2.5 text-xs ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <button
          type="button"
          onclick={() => (innerTab = 'summary')}
          class={`px-3 py-1.5 rounded-lg font-semibold cursor-pointer transition ${
            innerTab === 'summary'
              ? 'bg-[#0080FF] text-white'
              : appSession.isDarkMode ? 'bg-slate-800/70 text-slate-300 hover:bg-slate-800' : 'bg-slate-100 text-slate-700 hover:bg-slate-200'
          }`}
        >
          Ficha y Evaluación ({detail.answers.length})
        </button>
        <button
          type="button"
          onclick={() => (innerTab = 'logs')}
          class={`px-3 py-1.5 rounded-lg font-semibold cursor-pointer transition ${
            innerTab === 'logs'
              ? 'bg-[#0080FF] text-white'
              : appSession.isDarkMode ? 'bg-slate-800/70 text-slate-300 hover:bg-slate-800' : 'bg-slate-100 text-slate-700 hover:bg-slate-200'
          }`}
        >
          Historial / Logs ({detail.logs?.length ?? 0})
        </button>
      </div>

      <!-- Paneles de Solicitud / Autorización de Reapertura -->
      {#if detail.inspection.reopen_request_status === 'PENDIENTE'}
        <div class={`rounded-xl border p-3.5 space-y-2.5 text-xs ${
          appSession.isDarkMode ? 'bg-amber-950/20 border-amber-500/40' : 'bg-amber-50 border-amber-300'
        }`}>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="font-bold text-amber-400">Solicitud de Reapertura Pendiente</div>
            <span class="text-[11px] text-slate-400">
              Solicitado por <strong>{detail.inspection.reopen_requested_by_name}</strong>
              {#if detail.inspection.reopen_requested_at}
                · {formatExactStamp(detail.inspection.reopen_requested_at)}
              {/if}
            </span>
          </div>
          <p class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>
            Motivo: {detail.inspection.reopen_request_reason}
          </p>
          {#if appSession.canApproveChecklistReopen}
            <div class="flex flex-col sm:flex-row gap-2 pt-1">
              <input
                type="text"
                bind:value={reviewNote}
                maxlength={500}
                placeholder="Nota u observación de Jefatura/Gerencia (opcional)..."
                class={`flex-1 rounded-lg border px-2.5 py-1.5 text-xs ${
                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                }`}
              />
              <div class="flex flex-wrap items-center gap-2 shrink-0">
                <button
                  type="button"
                  disabled={checklistsStore.reopenActionLoading}
                  onclick={async () => {
                    const ok = await checklistsStore.submitReviewReopen(
                      detail.inspection.id,
                      'APPROVE',
                      reviewNote,
                      detail.inspection.version
                    );
                    if (ok) reviewNote = '';
                  }}
                  class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold cursor-pointer disabled:opacity-50"
                >
                  Autorizar Reapertura
                </button>
                <button
                  type="button"
                  disabled={checklistsStore.reopenActionLoading}
                  onclick={async () => {
                    const ok = await checklistsStore.submitReviewReopen(
                      detail.inspection.id,
                      'REJECT',
                      reviewNote,
                      detail.inspection.version
                    );
                    if (ok) reviewNote = '';
                  }}
                  class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white font-bold cursor-pointer disabled:opacity-50"
                >
                  Rechazar
                </button>
              </div>
            </div>
          {:else}
            <div class="text-[11px] text-slate-400">
              Esperando aprobación de Jefatura, Gerencia o supervisor autorizado para reabrir esta auditoría.
            </div>
          {/if}
        </div>
      {/if}

      {#if showRequestReopen && detail.inspection.workflow_status === 'FINALIZADA' && !appSession.canApproveChecklistReopen}
        <form
          onsubmit={async (e) => {
            e.preventDefault();
            if (reopenReason.trim().length < 5) return;
            const ok = await checklistsStore.sendReopenRequest(detail.inspection.id, reopenReason, detail.inspection.version);
            if (ok) {
              showRequestReopen = false;
              reopenReason = '';
            }
          }}
          class={`rounded-xl border p-3.5 space-y-2 text-xs ${
            appSession.isDarkMode ? 'bg-[#060a14] border-amber-500/35' : 'bg-amber-50/70 border-amber-300'
          }`}
        >
          <div class="font-bold text-amber-400">Solicitar Reapertura a Jefatura / Gerencia</div>
          <div class="flex flex-col sm:flex-row gap-2">
            <input
              type="text"
              required
              minlength="5"
              maxlength={500}
              bind:value={reopenReason}
              placeholder="Ej. Faltó adjuntar foto de escalera / calibración..."
              class={`flex-1 rounded-lg border px-2.5 py-1.5 text-xs ${
                appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
              }`}
            />
            <button
              type="submit"
              disabled={checklistsStore.reopenActionLoading || reopenReason.trim().length < 5}
              class="px-3.5 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-500 text-white font-bold cursor-pointer disabled:opacity-50"
            >
              Enviar Solicitud
            </button>
          </div>
        </form>
      {/if}

      {#if showDirectReopen && detail.inspection.workflow_status === 'FINALIZADA' && appSession.canApproveChecklistReopen}
        <form
          onsubmit={async (e) => {
            e.preventDefault();
            if (directReopenNote.trim().length < 5) return;
            const ok = await checklistsStore.submitReviewReopen(detail.inspection.id, 'APPROVE', directReopenNote, detail.inspection.version);
            if (ok) {
              showDirectReopen = false;
              directReopenNote = '';
            }
          }}
          class={`rounded-xl border p-3.5 space-y-2 text-xs ${
            appSession.isDarkMode ? 'bg-[#060a14] border-sky-500/35' : 'bg-sky-50 border-sky-300'
          }`}
        >
          <div class="font-bold text-sky-400">Reapertura Directa Autorizada</div>
          <div class="flex flex-col sm:flex-row gap-2">
            <input
              type="text"
              required
              minlength="5"
              maxlength={500}
              bind:value={directReopenNote}
              placeholder="Motivo de reapertura (quedará en bitácora)..."
              class={`flex-1 rounded-lg border px-2.5 py-1.5 text-xs ${
                appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
              }`}
            />
            <button
              type="submit"
              disabled={checklistsStore.reopenActionLoading || directReopenNote.trim().length < 5}
              class="px-3.5 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white font-bold cursor-pointer disabled:opacity-50"
            >
              Confirmar Reapertura
            </button>
          </div>
        </form>
      {/if}

      {#if innerTab === 'summary'}
      <!-- Marcador resumido -->
      <div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
        <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
          <div class="text-[11px] text-slate-400">Puntaje Global (Prom. Cat.)</div>
          <div class="text-xl font-extrabold font-mono mt-0.5">{detail.inspection.score_pct}%</div>
          <div class="text-[11px] font-mono text-slate-400">
            {detail.inspection.earned_points}/{detail.inspection.max_points} pts (Meta {detail.inspection.pass_score_snapshot}%)
          </div>
        </div>
        <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
          <div class="text-[11px] text-slate-400">Cumple / Obs. leve</div>
          <div class="text-xl font-extrabold font-mono mt-0.5">
            <span class="text-emerald-400">{detail.inspection.pass_count}</span>
            <span class="text-slate-500 text-base"> / </span>
            <span class="text-sky-400">{detail.inspection.minor_count ?? 0}</span>
          </div>
          <div class="text-[11px] text-slate-400">{detail.inspection.na_count} marcados N/A</div>
        </div>
        <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
          <div class="text-[11px] text-slate-400">Parcial / No Cumple</div>
          <div class="text-xl font-extrabold font-mono text-amber-400 mt-0.5">
            {detail.inspection.obs_count} / {detail.inspection.fail_count}
          </div>
          <div class="text-[11px] text-rose-400">{detail.inspection.critical_failed_count} falla(s) crítica(s)</div>
        </div>
        <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
          <div class="text-[11px] text-slate-400">Evidencias Adjuntas</div>
          <div class="text-xl font-extrabold font-mono text-sky-400 mt-0.5">{detail.attachments.length}</div>
          <div class="text-[11px] text-slate-400">
            {#if detail.inspection.concluded_at}
              Concluida {formatExactStamp(detail.inspection.concluded_at)}
            {:else}
              Iniciada {formatExactStamp(detail.inspection.started_at)}
            {/if}
          </div>
        </div>
      </div>

      {#if detail.inspection.is_absent || detail.inspection.result_status === 'AUSENTE'}
        <div class={`rounded-xl border px-3.5 py-2.5 text-xs ${
          appSession.isDarkMode ? 'bg-rose-950/25 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'
        }`}>
          Inasistencia registrada en la jornada: calificación cerrada automáticamente en <strong>0%</strong> (sin exigencia de fotografías ni cantidades).
        </div>
      {/if}

      <!-- Desglose Base 100 por categoría -->
      {#if detail.category_scores && detail.category_scores.length > 0}
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2 text-xs">
          {#each detail.category_scores as cs (cs.category_name)}
            <div class={`px-3 py-2 rounded-xl border flex items-center justify-between gap-2 ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
            }`}>
              <span class="font-semibold truncate">{cs.category_name}</span>
              <span class="font-mono font-bold text-[#0080FF] shrink-0">
                {cs.score_pct}% <span class="text-[10px] font-normal text-slate-400">({cs.earned_points}/{cs.max_points})</span>
              </span>
            </div>
          {/each}
        </div>
      {/if}

      {#if detail.inspection.general_notes}
        <div class={`p-3 rounded-xl border text-xs ${
          appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-300' : 'bg-slate-50 border-slate-200 text-slate-700'
        }`}>
          <div class="font-semibold text-[11px] uppercase tracking-wider text-slate-400 mb-1">
            Observación General del Supervisor
          </div>
          <p class="whitespace-pre-wrap">{detail.inspection.general_notes}</p>
        </div>
      {/if}

      <!-- Desglose de ítems evaluados -->
      <div class={`rounded-xl border overflow-hidden ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <div class={`px-3.5 py-2.5 border-b text-xs font-bold ${
          appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-200' : 'bg-slate-50 border-slate-200 text-slate-800'
        }`}>
          Desglose por Ítem Evaluado ({detail.answers.length})
        </div>
        <div class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800' : 'divide-slate-200'}`}>
          {#each detail.answers as ans (ans.id)}
            {@const badge = answerBadge(ans.state)}
            {@const linkedPhotos = ans.item_id ? detail.attachments.filter((a) => a.item_id === ans.item_id) : []}
            <div class="p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs">
              <div class="min-w-0 flex-1 space-y-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class={`text-[10px] font-semibold px-1.5 py-0.5 rounded ${
                    appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-100 text-slate-600'
                  }`}>
                    {ans.category_name}
                  </span>
                  {#if ans.is_critical}
                    <span class="text-[10px] font-bold px-1.5 py-0.5 rounded border border-rose-500/40 text-rose-400">
                      Crítico
                    </span>
                  {/if}
                  {#if ans.require_photo}
                    <span class="text-[10px] font-medium px-1.5 py-0.5 rounded border border-sky-500/35 text-sky-400">
                      Foto req.
                    </span>
                  {/if}
                </div>
                <div class="font-medium leading-snug">{ans.item_label}</div>
                {#if ans.note}
                  <div class={`text-[11px] italic ${appSession.isDarkMode ? 'text-amber-300/90' : 'text-amber-800'}`}>
                    Nota: {ans.note}
                  </div>
                {/if}
                {#if linkedPhotos.length > 0}
                  <div class="flex flex-wrap items-center gap-1.5 pt-0.5">
                    {#each linkedPhotos as lp (lp.id)}
                      <button
                        type="button"
                        onclick={() => (checklistsStore.lightboxAttachment = lp)}
                        class="w-10 h-10 rounded-lg overflow-hidden border border-sky-500/40 hover:scale-105 transition cursor-pointer shrink-0"
                        title={lp.caption || ans.item_label}
                      >
                        <img src={lp.preview_url} alt={lp.caption || ans.item_label} class="w-full h-full object-cover" />
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>

              <div class="flex flex-wrap items-center justify-between sm:justify-end gap-2 shrink-0">
                {#if ans.expected_quantity !== null || ans.actual_quantity !== null}
                  <span class={`px-2 py-0.5 rounded font-mono text-[10px] border ${
                    (ans.quantity_diff ?? 0) < 0
                      ? 'border-rose-500/40 bg-rose-500/15 text-rose-300'
                      : appSession.isDarkMode
                        ? 'border-slate-700 bg-slate-900 text-slate-300'
                        : 'border-slate-200 bg-slate-100 text-slate-700'
                  }`}>
                    Cant: {ans.actual_quantity ?? '—'}/{ans.expected_quantity ?? '—'}
                    {#if (ans.quantity_diff ?? 0) < 0}
                      ({ans.quantity_diff})
                    {/if}
                  </span>
                {/if}
                <span class="font-mono text-[11px] text-slate-400">
                  {ans.state === 'na' ? '—' : `${ans.points_earned}/${ans.points_possible} pts`}
                </span>
                <span class={`px-2 py-0.5 rounded-full border text-[11px] font-bold ${badge.cls}`}>
                  {badge.text}
                </span>
              </div>
            </div>
          {/each}
        </div>
      </div>

      <!-- Evidencia fotográfica -->
      <div class="space-y-2.5">
        <div class="flex items-center justify-between">
          <h4 class="text-xs font-bold uppercase tracking-wider text-slate-400">
            Evidencia Fotográfica ({detail.attachments.length})
          </h4>
        </div>

        {#if detail.attachments.length === 0}
          <div class={`p-4 rounded-xl border border-dashed text-center text-xs ${
            appSession.isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-400'
          }`}>
            No se adjuntaron fotografías en esta inspección.
          </div>
        {:else}
          <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2.5">
            {#each detail.attachments as att (att.id)}
              <button
                type="button"
                onclick={() => (checklistsStore.lightboxAttachment = att)}
                class={`group text-left rounded-xl border overflow-hidden transition cursor-pointer ${
                  appSession.isDarkMode
                    ? 'bg-[#060a14] border-slate-800 hover:border-sky-500/60'
                    : 'bg-slate-50 border-slate-200 hover:border-sky-400'
                }`}
              >
                <div class="aspect-video w-full overflow-hidden bg-black/40">
                  <img
                    src={att.preview_url}
                    alt={att.caption || 'Evidencia de inspección'}
                    loading="lazy"
                    class="w-full h-full object-cover group-hover:scale-105 transition-transform duration-200"
                  />
                </div>
                <div class="p-2 space-y-0.5">
                  {#if att.item_id && itemLabelById.has(att.item_id)}
                    <div class="text-[10px] font-bold text-sky-400 truncate" title={itemLabelById.get(att.item_id)}>
                      Ítem: {itemLabelById.get(att.item_id)}
                    </div>
                  {/if}
                  <div class="text-[11px] font-semibold truncate">{att.caption || 'Evidencia campo'}</div>
                  <div class="text-[10px] font-mono text-slate-400 flex items-center justify-between gap-1">
                    <span>{att.width_px}×{att.height_px}</span>
                    <span class="text-emerald-400">{formatBytesCompact(att.file_size_bytes)}</span>
                  </div>
                </div>
              </button>
            {/each}
          </div>
        {/if}
      </div>
      {:else}
        <!-- Bitácora dedicada de Auditoría -->
        <div class={`rounded-xl border overflow-hidden ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
          <div class={`px-3.5 py-2.5 border-b text-xs font-bold ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-200' : 'bg-slate-50 border-slate-200 text-slate-800'
          }`}>
            Bitácora de Eventos de esta Auditoría
          </div>
          {#if !detail.logs || detail.logs.length === 0}
            <div class="p-4 text-xs text-slate-400 text-center">Sin eventos registrados aún.</div>
          {:else}
            <div class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800' : 'divide-slate-200'}`}>
              {#each detail.logs as lg (lg.id)}
                <div class="p-3 text-xs space-y-1">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="px-1.5 py-0.5 rounded text-[10px] font-mono font-bold bg-[#0080FF]/15 text-[#0080FF]">
                        {lg.action_type}
                      </span>
                      <span class="font-bold">{lg.title}</span>
                    </div>
                    <span class="text-[11px] font-mono text-slate-400">{formatExactStamp(lg.created_at)}</span>
                  </div>
                  {#if lg.details}
                    <div class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}>{lg.details}</div>
                  {/if}
                  <div class="text-[11px] text-slate-400">Responsable: <strong>{lg.actor_name}</strong></div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </ModalShell>
{/if}

<!-- Lightbox de fotografía ampliada -->
{#if lightbox}
  <ModalShell
    zIndexClass="z-[80]"
    closeOnEscape={true}
    closeOnBackdrop={true}
    onClose={() => (checklistsStore.lightboxAttachment = null)}
    panelClass={`w-full max-w-4xl rounded-2xl border overflow-hidden shadow-2xl ${
      appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
    <div class={`px-4 py-2.5 border-b flex items-center justify-between gap-3 ${
      appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
    }`}>
      <div class="min-w-0">
        <div class="text-xs font-bold truncate">{lightbox.caption || 'Fotografía de evidencia'}</div>
        <div class="text-[11px] font-mono text-slate-400">
          {lightbox.width_px}×{lightbox.height_px} px · {formatBytesCompact(lightbox.file_size_bytes)}
          {#if lightbox.original_size_bytes && lightbox.original_size_bytes > lightbox.file_size_bytes}
            · original {formatBytesCompact(lightbox.original_size_bytes)}
          {/if}
        </div>
      </div>
      <div class="flex items-center gap-2">
        <a
          href={lightbox.preview_url}
          download={`evidencia-${lightbox.id.slice(0, 8)}`}
          class="px-2.5 py-1 rounded-lg bg-[#0080FF] text-white text-xs font-semibold hover:bg-[#0070E0] transition"
        >
          Descargar
        </a>
        <button
          type="button"
          onclick={() => (checklistsStore.lightboxAttachment = null)}
          class={`p-1.5 rounded-lg border cursor-pointer ${
            appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-200 text-slate-600 hover:bg-slate-100'
          }`}
        >
          ✕
        </button>
      </div>
    </div>
    <div class="bg-black flex items-center justify-center max-h-[78vh] overflow-auto p-2">
      <img
        src={lightbox.preview_url}
        alt={lightbox.caption || 'Vista ampliada'}
        class="max-w-full max-h-[74vh] object-contain rounded"
      />
    </div>
  </ModalShell>
{/if}
