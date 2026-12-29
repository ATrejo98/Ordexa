<script lang="ts">
  import { onMount } from 'svelte';
  import { formatIsoDate as formatDate } from '../dateFormat';
  import LazyView from '../LazyView.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import SmartFilterDropdown from '../SmartFilterDropdown.svelte';
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import { sanitizeHexColor } from '../filterUtils';
  import {
    ORDER_TYPE_ENSE_OPTIONS,
    PRESET_STATUS_COLORS,
    getDynamicBadgeStyle as getDynamicBadgeStyleRaw,
    getMappingStatusFilterOptions,
    getSystemBadgeClass as getSystemBadgeClassRaw,
    playAlertChime,
  } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import type { Technician } from '../types';

  const loadBrandingGovernancePanel = () => import('../components/BrandingGovernancePanel.svelte');
  const loadOperationalResetPanel = () => import('../components/OperationalResetPanel.svelte');
  const loadStateBackupPanel = () => import('../components/StateBackupPanel.svelte');

  const getDynamicBadgeStyle = (hex?: string | null, borderStrong = false) =>
    getDynamicBadgeStyleRaw(hex, appSession.isDarkMode, borderStrong);

  const getSystemBadgeClass = (sys?: string | null) =>
    getSystemBadgeClassRaw(sys, appSession.isDarkMode);

  onMount(() => {
    void catalogsStore.ensureGovernanceLoaded();
    void catalogsStore.ensureDashboardSettingsLoaded();
    void catalogsStore.ensureWarrantyRulesLoaded();
    if (appSession.canViewCatOrderTypes) {
      void catalogsStore.loadSubcategories();
    }
  });
</script>

        <div class="w-full space-y-4">
          <!-- BARRA DE SUBPESTAÑAS HOMOGÉNEA Y 100% VISIBLE (SIN RECORTE HORIZONTAL) -->
          <div class={`flex flex-wrap items-center gap-1 border-b pb-1 ${appSession.isDarkMode ? 'border-slate-700/60' : 'border-slate-200'}`}>
            {#if appSession.adminScope === 'masters' && appSession.canViewCatalogsMasters}
              <!-- SUBTABS: CATÁLOGOS MAESTROS OPERATIVOS (SOLO VISTA O CREAR/EDITAR SEGÚN NIVEL) -->
              {#if appSession.canViewCatTechs}
                <button 
                  type="button"
                  onclick={() => { appSession.adminMasterSubtab = 'technicians'; appSession.adminCatalogSubtab = 'technicians'; }}
                  class={`flex items-center gap-1.5 px-3 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                    appSession.adminMasterSubtab === 'technicians'
                      ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                      : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                  }`}
                >
                  <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17 20h5v-2a3 3 0 00-5.356-1.857M17 20H7m10 0v-2c0-.656-.126-1.283-.356-1.857M7 20H2v-2a3 3 0 015.356-1.857M7 20v-2c0-.656.126-1.283.356-1.857m0 0a5.002 5.002 0 019.288 0M15 7a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                  <span>Técnicos de Campo</span>
                  <span class="text-[11px] px-2 py-0.5 rounded-full bg-blue-500/20 text-[#0080FF] font-mono font-semibold" title={`${catalogsStore.activeTechniciansCount} activos / ${catalogsStore.inactiveTechniciansCount} inactivos`}>
                    {catalogsStore.activeTechniciansCount}{#if catalogsStore.inactiveTechniciansCount > 0}/{catalogsStore.allTechnicians.length}{/if}
                  </span>
                  {#if !appSession.canManageCatTechs}
                    <span class="text-[9px] px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-400 border border-sky-500/30 font-semibold">Vista</span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewCatCompanies}
                <button 
                  type="button"
                  onclick={() => { appSession.adminMasterSubtab = 'companies'; appSession.adminCatalogSubtab = 'companies'; }}
                  class={`flex items-center gap-1.5 px-3 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                    appSession.adminMasterSubtab === 'companies'
                      ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                      : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                  }`}
                >
                  <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4"/></svg>
                  <span>Empresas / Proveedores</span>
                  <span class="text-[11px] px-2 py-0.5 rounded-full bg-blue-500/20 text-[#0080FF] font-mono font-semibold">
                    {catalogsStore.companies.length}
                  </span>
                  {#if !appSession.canManageCatCompanies}
                    <span class="text-[9px] px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-400 border border-sky-500/30 font-semibold">Vista</span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewCatOrderTypes}
                <button 
                  type="button"
                  onclick={() => { appSession.adminMasterSubtab = 'order_types'; appSession.adminCatalogSubtab = 'order_types'; catalogsStore.loadSubcategories(); catalogsStore.loadOrderTypes(); }}
                  class={`flex items-center gap-1.5 px-3 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                    appSession.adminMasterSubtab === 'order_types'
                      ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                      : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                  }`}
                >
                  <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h.01M7 3h5c.512 0 1.024.195 1.414.586l7 7a2 2 0 010 2.828l-7 7a2 2 0 01-2.828 0l-7-7A1.994 1.994 0 013 12V7a4 4 0 014-4z"/></svg>
                  <span>Tipos de Orden (Labores)</span>
                  <span class="text-[11px] px-2 py-0.5 rounded-full bg-sky-500/20 text-sky-400 font-mono font-semibold">
                    {catalogsStore.orderTypes.length}
                  </span>
                  {#if !appSession.canManageCatOrderTypes}
                    <span class="text-[9px] px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-400 border border-sky-500/30 font-semibold">Vista</span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewCatStatuses}
                <button 
                  type="button"
                  onclick={() => { appSession.adminMasterSubtab = 'mct_statuses'; appSession.adminCatalogSubtab = 'mct_statuses'; catalogsStore.loadStatuses(); }}
                  class={`flex items-center gap-1.5 px-3 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                    appSession.adminMasterSubtab === 'mct_statuses'
                      ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                      : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                  }`}
                >
                  <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h.01M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6"/></svg>
                  <span>Situaciones MCT</span>
                  <span class="text-[11px] px-2 py-0.5 rounded-full bg-blue-500/20 text-[#0080FF] font-mono font-semibold">
                    {catalogsStore.statuses.length}
                  </span>
                  {#if !appSession.canManageCatStatuses}
                    <span class="text-[9px] px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-400 border border-sky-500/30 font-semibold">Vista</span>
                  {/if}
                </button>
              {/if}

            {:else if appSession.canViewGovernance}
              <!-- SUBTABS: GOBERNANZA & INTEGRACIONES (TODAS VISIBLES EN PANTALLA) -->
              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'systems'; appSession.adminCatalogSubtab = 'systems'; catalogsStore.selectedSystemForMapping = null; catalogsStore.loadSystems(); }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'systems'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 7v10c0 2 1.5 3 3.5 3h9c2 0 3.5-1 3.5-3V7M4 7c0-2 1.5-3 3.5-3h9c2 0 3.5 1 3.5 3M4 7h16m-5 5h.01M9 12h.01M9 16h6" />
                </svg>
                <span>Sistemas & Columnas</span>
                <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-sky-500/20 text-sky-400 font-mono font-semibold">
                  {catalogsStore.systems.length}
                </span>
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'branch_mappings'; appSession.adminCatalogSubtab = 'branch_mappings'; }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'branch_mappings'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
                title={catalogsStore.unlinkedJirehBasesCount > 0 ? `${catalogsStore.unlinkedJirehBasesCount} sucursales por vincular` : `${catalogsStore.bases.length} bases operativas`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4" />
                </svg>
                <span>Sucursales & Bases</span>
                {#if catalogsStore.unlinkedJirehBasesCount > 0}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-semibold animate-pulse">
                    {catalogsStore.unlinkedJirehBasesCount} pend.
                  </span>
                {:else}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-400 font-mono font-semibold">
                    {catalogsStore.bases.length}
                  </span>
                {/if}
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'tech_mappings'; appSession.adminCatalogSubtab = 'tech_mappings'; }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'tech_mappings'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
                title={catalogsStore.unlinkedJirehTechCount > 0 ? `${catalogsStore.unlinkedJirehTechCount} técnicos por vincular` : `${catalogsStore.jirehMappings.length} técnicos homologados`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z"/></svg>
                <span>Técnicos</span>
                {#if catalogsStore.unlinkedJirehTechCount > 0}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-semibold animate-pulse">
                    {catalogsStore.unlinkedJirehTechCount} pend.
                  </span>
                {:else}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-400 font-mono font-semibold">
                    {catalogsStore.jirehMappings.length}
                  </span>
                {/if}
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'colonia_mappings'; appSession.adminCatalogSubtab = 'colonia_mappings'; }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'colonia_mappings'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
                title={catalogsStore.unlinkedColoniasCount > 0 ? `${catalogsStore.unlinkedColoniasCount} colonias sin vincular` : `${catalogsStore.sectors.length} sectores`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                <span>Sectores & Colonias</span>
                {#if catalogsStore.unlinkedColoniasCount > 0}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-semibold animate-pulse">
                    {catalogsStore.unlinkedColoniasCount} pend.
                  </span>
                {:else if catalogsStore.jirehColonias.length > 0}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-400 font-mono font-semibold">
                    {catalogsStore.sectors.length}
                  </span>
                {/if}
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'status_mappings'; appSession.adminCatalogSubtab = 'status_mappings'; catalogsStore.loadStatusMappings(); }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'status_mappings'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
                title={catalogsStore.unlinkedStatusMappingsCount > 0 ? `${catalogsStore.unlinkedStatusMappingsCount} estados externos por clasificar` : `${catalogsStore.statusMappings.length} estados homologados`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-6 9l2 2 4-4"/></svg>
                <span>Estados</span>
                {#if catalogsStore.unlinkedStatusMappingsCount > 0}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-semibold animate-pulse">
                    {catalogsStore.unlinkedStatusMappingsCount} pend.
                  </span>
                {:else}
                  <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-400 font-mono font-semibold">
                    {catalogsStore.statusMappings.length}
                  </span>
                {/if}
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'sla'; appSession.adminCatalogSubtab = 'sla'; }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'sla'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                <span>SLA y Alertas</span>
                <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-sky-500/20 text-sky-400 font-mono font-semibold">
                  {catalogsStore.slaSettings.green_max_days}/{catalogsStore.slaSettings.yellow_max_days}/{catalogsStore.slaSettings.red_min_days}d
                </span>
              </button>

              <button 
                type="button"
                onclick={() => { appSession.adminGovSubtab = 'warranty_rules'; appSession.adminCatalogSubtab = 'warranty_rules'; void catalogsStore.loadWarrantyRulesConfig(); }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'warranty_rules'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"/></svg>
                <span>Reglas de Garantía</span>
                <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-500/20 text-amber-400 font-mono font-semibold">
                  {catalogsStore.warrantyRulesConfig?.policy.default_warranty_days ?? 30}d · {catalogsStore.warrantyRulesConfig?.rules.filter(r => r.is_active).length ?? 5}
                </span>
              </button>

              <button 
                type="button"
                data-testid="gov-subtab-branding"
                onclick={() => { appSession.adminGovSubtab = 'branding'; appSession.adminCatalogSubtab = 'branding'; void catalogsStore.ensureBrandLogosLoaded(); }}
                class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                  appSession.adminGovSubtab === 'branding'
                    ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                    : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
                <span>Marca y Logos</span>
                <span class={`text-[10px] px-1.5 py-0.5 rounded-full font-mono font-semibold ${appSession.hasCustomBrandLogo ? 'bg-emerald-500/20 text-emerald-400' : 'bg-blue-500/20 text-[#0080FF]'}`}>
                  {appSession.hasCustomBrandLogo ? 'Personalizado' : 'ORDEXA'}
                </span>
              </button>

              {#if appSession.canManageGovernance}
                <button 
                  type="button"
                  data-testid="gov-subtab-maintenance"
                  onclick={() => { appSession.adminGovSubtab = 'maintenance'; appSession.adminCatalogSubtab = 'maintenance'; }}
                  class={`flex items-center gap-1.5 px-2.5 py-2 text-[11px] font-bold uppercase tracking-wide border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                    appSession.adminGovSubtab === 'maintenance'
                      ? 'border-rose-500 text-rose-500 bg-rose-500/10 rounded-t-lg shadow-sm'
                      : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-rose-300 hover:border-rose-500/50' : 'border-transparent text-slate-500 hover:text-rose-700 hover:border-rose-300'
                  }`}
                >
                  <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
                  <span>Mantenimiento</span>
                </button>
              {/if}
            {/if}
          </div>

          {#if appSession.adminScope === 'governance' && !appSession.canManageGovernance}
            <div
              data-testid="governance-readonly-banner"
              class={`rounded-xl border px-4 py-3 text-xs flex flex-wrap items-center gap-2.5 ${
                appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900'
              }`}
            >
              <span class="font-bold uppercase tracking-wider px-2 py-0.5 rounded bg-amber-500/20 text-amber-300">
                Modo Solo Lectura
              </span>
              <span>
                Tu perfil tiene acceso de consulta en Gobernanza (<code>can_view_governance</code>). Las modificaciones globales requieren permiso explícito de administración (<code>can_manage_governance</code>, rango 100 y alcance en todas las bases y sistemas).
              </span>
            </div>
          {/if}

          <!-- SUBTAB: SISTEMAS DE ORIGEN Y MAPEO DINÁMICO DE COLUMNAS -->
          {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'systems'}
            <div class="space-y-6">
              
              {#if !catalogsStore.selectedSystemForMapping}
                <!-- VISTA 1: LISTADO DE SISTEMAS / GESTIONES DE ORIGEN -->
                <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                  <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                    <div>
                      <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 7v10c0 2 1.5 3 3.5 3h9c2 0 3.5-1 3.5-3V7M4 7c0-2 1.5-3 3.5-3h9c2 0 3.5 1 3.5 3M4 7h16m-5 5h.01M9 12h.01M9 16h6" />
                        </svg>
                        <span>Sistemas de Origen y Mapeo Dinámico de Columnas</span>
                      </h2>
                      <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                        Administra las plataformas o sistemas externos que alimentan órdenes a ORDEXA. Vincula las columnas de sus archivos Excel/CSV a los campos estándar canónicos para procesar cualquier formato sin alterar el sistema central.
                      </p>
                    </div>
                    {#if appSession.canManageGovernance}
                      <button
                        type="button"
                        onclick={catalogsStore.openCreateSystemModal}
                        class="px-4 py-2 bg-[#0080FF] hover:bg-[#0070E0] text-white font-bold text-xs rounded-lg shadow-md transition-all flex items-center gap-2 cursor-pointer flex-shrink-0 active:scale-95"
                      >
                        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                        <span>Registrar Nuevo Sistema / Gestión</span>
                      </button>
                    {/if}
                  </div>

                  <!-- TARJETAS DE SISTEMAS REGISTRADOS -->
                  {#if catalogsStore.systemsLoading}
                    <div class="py-12 flex flex-col items-center justify-center gap-3">
                      <div class="w-8 h-8 border-2 border-[#0080FF]/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                      <span class="text-xs text-slate-400">Cargando sistemas y configuración de mapeo...</span>
                    </div>
                  {:else if catalogsStore.systems.length === 0}
                    <div class="py-12 text-center text-xs text-slate-400">
                      No hay sistemas registrados actualmente. Haz clic en "Registrar Nuevo Sistema" para comenzar.
                    </div>
                  {:else}
                    <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                      {#each catalogsStore.systems as sys}
                        <div class={`border rounded-xl p-4 flex flex-col justify-between transition-all duration-200 hover:border-slate-600 ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                          <div>
                            <!-- CABECERA DE LA TARJETA -->
                            <div class="flex items-start justify-between gap-2 mb-2">
                              <div class="flex flex-wrap items-center gap-1.5">
                                <span class="px-2 py-0.5 rounded text-[11px] font-mono font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/30">
                                  {sys.code}
                                </span>
                                {#if sys.is_active}
                                  <span class="px-1.5 py-0.5 rounded text-[10px] font-semibold bg-sky-500/10 text-sky-400 border border-sky-500/20">
                                    Activo
                                  </span>
                                {/if}
                              </div>
                              {#if appSession.canManageGovernance}
                                <div class="flex items-center gap-1">
                                  <button
                                    type="button"
                                    onclick={() => catalogsStore.openEditSystemModal(sys)}
                                    class="p-1 text-slate-400 hover:text-white rounded hover:bg-slate-800 transition cursor-pointer"
                                    title="Editar nombre y descripción"
                                  >
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                                  </button>
                                  <button
                                    type="button"
                                    onclick={() => catalogsStore.handleDeleteSystem(sys)}
                                    class="p-1 text-slate-400 hover:text-rose-400 rounded hover:bg-rose-500/10 transition cursor-pointer"
                                    title="Eliminar sistema"
                                  >
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                  </button>
                                </div>
                              {/if}
                            </div>

                            <!-- NOMBRE Y DESCRIPCIÓN -->
                            <h3 class={`text-sm font-bold mb-1 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                              {sys.name}
                            </h3>
                            <p class={`text-xs line-clamp-2 mb-3 min-h-[32px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                              {sys.description || 'Sin descripción adicional para este sistema.'}
                            </p>

                            <!-- ESTADÍSTICAS Y PROGRESO -->
                            <div class="space-y-1.5 p-2.5 rounded-lg bg-black/20 border border-slate-800/80 mb-3">
                              <div class="flex items-center justify-between text-[11px]">
                                <span class="text-slate-400">Columnas Mapeadas</span>
                                <span class="font-mono font-bold text-sky-400">
                                  {sys.mapped_columns_count ?? 0} / {catalogsStore.targetFields.length || 22}
                                </span>
                              </div>
                              <div data-win98-progress-track="true" class="w-full h-1.5 rounded-full bg-slate-800 overflow-hidden">
                                <div 
                                  data-win98-progress-fill="true"
                                  class="h-full rounded-full bg-[#0080FF] transition-all duration-300"
                                  style={`width: ${Math.min(100, Math.round(((sys.mapped_columns_count ?? 0) / (catalogsStore.targetFields.length || 22)) * 100))}%`}
                                ></div>
                              </div>
                              <div class="flex items-center justify-between text-[10px] text-slate-500 pt-1">
                                <span>Órdenes asociadas</span>
                                <span class="font-mono text-slate-300 font-semibold">{sys.orders_count ?? 0}</span>
                              </div>
                            </div>
                          </div>

                          <!-- ACCIÓN PRINCIPAL -->
                          <button
                            type="button"
                            onclick={() => catalogsStore.openSystemMapping(sys)}
                            class="w-full py-2 px-3 rounded-lg bg-[#0080FF]/15 hover:bg-[#0080FF]/25 border border-[#0080FF]/40 text-[#0080FF] hover:text-sky-300 text-xs font-bold transition-all flex items-center justify-center gap-2 cursor-pointer active:scale-95"
                          >
                            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 17V7m0 10a2 2 0 01-2 2H5a2 2 0 01-2-2V7a2 2 0 012-2h2a2 2 0 012 2m0 10a2 2 0 002 2h2a2 2 0 002-2M9 7a2 2 0 012-2h2a2 2 0 012 2m0 10V7m0 10a2 2 0 002 2h2a2 2 0 002-2V7a2 2 0 00-2-2h-2a2 2 0 00-2 2" />
                            </svg>
                            <span>Mapear Columnas de Excel →</span>
                          </button>
                        </div>
                      {/each}
                    </div>
                  {/if}
                </div>

              {:else}
                <!-- VISTA 2: MAPEADOR INTERACTIVO DE COLUMNAS -->
                <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 space-y-6 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                  
                  <!-- BARRA DE CABECERA CON BOTÓN VOLVER -->
                  <div class="flex flex-wrap items-center justify-between gap-3 pb-4 border-b border-slate-700/60">
                    <div class="flex flex-wrap items-center gap-3 min-w-0 flex-1">
                      <button
                        type="button"
                        onclick={() => catalogsStore.selectedSystemForMapping = null}
                        class="px-3 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 text-xs font-semibold flex items-center gap-1.5 transition cursor-pointer shrink-0"
                      >
                        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 19l-7-7m0 0l7-7m-7 7h18"/></svg>
                        <span>Volver a Sistemas</span>
                      </button>
                      <div class="min-w-0 flex-1">
                        <div class="flex flex-wrap items-center gap-2">
                          <span class="px-2 py-0.5 rounded text-[11px] font-mono font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/30">
                            {catalogsStore.selectedSystemForMapping.code}
                          </span>
                          <h2 class={`text-sm sm:text-base font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                            Mapeo Dinámico de Columnas: {catalogsStore.selectedSystemForMapping.name}
                          </h2>
                        </div>
                        <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                          Vincula las columnas del reporte de este sistema con los campos estándar canónicos de ORDEXA.
                        </p>
                      </div>
                    </div>

                    <!-- CONTADORES DE ESTADO -->
                    <div class="flex flex-wrap items-center gap-2">
                      <div class="px-3 py-1.5 rounded-lg bg-black/30 border border-slate-800 text-center">
                        <span class="block text-[10px] text-slate-400">Total Campos</span>
                        <span class="text-xs font-mono font-bold text-white">{catalogsStore.totalTargetFieldsCount}</span>
                      </div>
                      <div class="px-3 py-1.5 rounded-lg bg-emerald-500/10 border border-emerald-500/30 text-center">
                        <span class="block text-[10px] text-emerald-400">Vinculados</span>
                        <span class="text-xs font-mono font-bold text-emerald-300">{catalogsStore.mappedTargetFieldsCount}</span>
                      </div>
                      {#if catalogsStore.unmappedRequiredCount > 0}
                        <div class="px-3 py-1.5 rounded-lg bg-rose-500/10 border border-rose-500/30 text-center">
                          <span class="block text-[10px] text-rose-400">Req. Faltantes</span>
                          <span class="text-xs font-mono font-bold text-rose-300">{catalogsStore.unmappedRequiredCount}</span>
                        </div>
                      {/if}
                    </div>
                  </div>

                  <!-- PANEL DE DETECCIÓN CON ARCHIVO EXCEL DE MUESTRA -->
                  <div class={`p-4 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <div class="flex flex-wrap items-center justify-between gap-3 mb-2">
                      <div class="flex items-center gap-2">
                        <div class="w-8 h-8 rounded-lg bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-[#0080FF]/30">
                          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 16a4 4 0 01-.88-7.903A5 5 0 1115.9 6L16 6a5 5 0 011 9.9M15 13l-3-3m0 0l-3 3m3-3v12"/></svg>
                        </div>
                        <div>
                          <h3 class="text-xs font-bold uppercase tracking-wider text-white">
                            Subir Archivo Excel o CSV de Muestra
                          </h3>
                          <p class="text-[11px] text-slate-400">
                            Carga un reporte real de {catalogsStore.selectedSystemForMapping.name} (.xlsx, .xls, .csv). El motor extraerá todos los encabezados y sugerirá coincidencias automáticas instantáneamente.
                          </p>
                        </div>
                      </div>

                      <!-- INPUT FILE -->
                      {#if appSession.canManageGovernance}
                        <label class="px-4 py-2 bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold rounded-lg shadow-md transition-all flex items-center gap-2 cursor-pointer flex-shrink-0 active:scale-95">
                          {#if catalogsStore.isDetectingHeaders}
                            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
                            <span>Analizando Columnas...</span>
                          {:else}
                            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"/></svg>
                            <span>Cargar Archivo de Muestra</span>
                          {/if}
                          <input
                            type="file"
                            accept=".xlsx,.xls,.csv"
                            onchange={catalogsStore.handleDetectHeadersFile}
                            disabled={catalogsStore.isDetectingHeaders}
                            class="hidden"
                          />
                        </label>
                      {/if}
                    </div>

                    <!-- BANNER RESULTADOS DE DETECCIÓN -->
                    {#if catalogsStore.detectedHeadersForSystem.length > 0}
                      <div class="mt-3 pt-3 border-t border-slate-800 space-y-2">
                        <div class="flex items-center justify-between text-xs">
                          <span class="text-emerald-400 font-semibold flex items-center gap-1.5">
                            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                            {catalogsStore.detectedHeadersForSystem.length} columnas detectadas en "{catalogsStore.detectedFileName}":
                          </span>
                          <span class="text-[11px] text-slate-400">
                            Haz clic en los selectores de abajo para vincularlas directamente
                          </span>
                        </div>
                        <div class="flex flex-wrap gap-1.5 max-h-24 overflow-y-auto p-2 bg-black/40 rounded-lg border border-slate-800">
                          {#each catalogsStore.detectedHeadersForSystem as header}
                            <span class="px-2 py-0.5 rounded text-[10px] font-mono bg-slate-800 text-slate-300 border border-slate-700">
                              {header}
                            </span>
                          {/each}
                        </div>
                      </div>
                    {/if}

                    {#if catalogsStore.detectHeadersError}
                      <div class="mt-3 p-2.5 rounded-lg bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs">
                        {catalogsStore.detectHeadersError}
                      </div>
                    {/if}
                  </div>

                  <!-- FILTROS Y BÚSQUEDA DE CAMPOS -->
                  <div class="flex flex-wrap items-center justify-between gap-3">
                    <!-- CATEGORÍAS -->
                    <div class="flex flex-wrap items-center gap-1.5">
                      {#each catalogsStore.targetCategories as cat}
                        <button
                          type="button"
                          onclick={() => catalogsStore.mappingFilterCategory = cat}
                          class={`px-2.5 py-1 rounded-lg text-xs font-semibold transition cursor-pointer ${
                            catalogsStore.mappingFilterCategory === cat
                              ? 'bg-[#0080FF] text-white shadow-sm'
                              : 'bg-slate-800/80 text-slate-400 hover:text-white border border-slate-700/60'
                          }`}
                        >
                          {cat === 'TODAS' ? 'Todas las Categorías' : cat.toUpperCase()}
                        </button>
                      {/each}
                    </div>

                    <!-- BUSCADOR -->
                    <div class="relative w-full sm:w-auto sm:min-w-[240px]">
                      <input
                        type="text"
                        bind:value={catalogsStore.mappingSearchQuery}
                        placeholder="Buscar campo o columna..."
                        class={`w-full py-1.5 pl-8 pr-3 text-xs rounded-lg border ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                      />
                      <svg class="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-2.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                    </div>
                  </div>

                  <!-- TABLA DE VINCULACIÓN DE COLUMNAS -->
                  <div class="overflow-x-auto rounded-xl border border-slate-800">
                    <table class="w-full text-xs text-left">
                      <thead class={`uppercase text-[10px] tracking-wider font-semibold border-b ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                        <tr>
                          <th class="p-3 w-1/3">Campo ORDEXA (Destino)</th>
                          <th class="p-3 w-28 text-center">Requisito</th>
                          <th class="p-3 w-2/5">Columna en Excel ({catalogsStore.selectedSystemForMapping.code})</th>
                          <th class="p-3 w-36">Valor por Defecto</th>
                          <th class="p-3 w-24 text-center">Estado</th>
                        </tr>
                      </thead>
                      <tbody class="divide-y divide-slate-800/60">
                        {#if catalogsStore.filteredTargetFields.length === 0}
                          <tr>
                            <td colspan="5" class="p-6 text-center text-slate-500">
                              No se encontraron campos con el filtro aplicado.
                            </td>
                          </tr>
                        {/if}
                        {#each catalogsStore.filteredTargetFields as tf}
                          {@const currentMapping = catalogsStore.editableMappings[tf.key] || { source_column: '', is_required: tf.is_required, default_value: '', transformation_rule: '' }}
                          {@const isMapped = !!currentMapping.source_column && currentMapping.source_column.trim().length > 0}
                          <tr class={`transition-colors ${isMapped ? (appSession.isDarkMode ? 'bg-slate-900/30' : 'bg-blue-50/20') : (appSession.isDarkMode ? 'bg-transparent' : 'bg-white')}`}>
                            
                            <!-- COLUMNA 1: CAMPO JANTRAR -->
                            <td class="p-3">
                              <div class="flex items-center gap-2">
                                <span class="font-bold text-white text-xs">{tf.label}</span>
                                <span class="px-1.5 py-0.2 rounded text-[9px] font-mono bg-slate-800 text-slate-400 border border-slate-700">
                                  {tf.key}
                                </span>
                              </div>
                              <p class="text-[11px] text-slate-400 mt-0.5 line-clamp-1">
                                {tf.description}
                              </p>
                            </td>

                            <!-- COLUMNA 2: CATEGORÍA Y REQUISITO -->
                            <td class="p-3 text-center">
                              {#if tf.is_required}
                                <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-rose-500/15 text-rose-400 border border-rose-500/30">
                                  Obligatorio
                                </span>
                              {:else}
                                <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-slate-800 text-slate-400 border border-slate-700">
                                  Opcional
                                </span>
                              {/if}
                              <div class="text-[9px] text-slate-500 font-semibold mt-1 uppercase">
                                {tf.category}
                              </div>
                            </td>

                            <!-- COLUMNA 3: COLUMNA EN EXCEL -->
                            <td class="p-3">
                              {#if catalogsStore.editableMappings[tf.key]}
                                {#if catalogsStore.detectedHeadersForSystem.length > 0}
                                  <!-- SELECTOR DE COLUMNAS DETECTADAS -->
                                  <div class="space-y-1">
                                    <select
                                      disabled={!appSession.canManageGovernance}
                                      bind:value={catalogsStore.editableMappings[tf.key].source_column}
                                      class={`w-full p-2 text-xs rounded-lg border font-mono transition-colors ${
                                        isMapped 
                                          ? 'bg-sky-950/40 border-sky-500/50 text-sky-200 font-semibold' 
                                          : 'bg-[#0a0f1d] border-slate-700 text-slate-400'
                                      }`}
                                    >
                                      <option value="">-- Sin Vincular --</option>
                                      {#each catalogsStore.detectedHeadersForSystem as header}
                                        <option value={header}>{header}</option>
                                      {/each}
                                      {#if catalogsStore.editableMappings[tf.key].source_column && !catalogsStore.detectedHeadersForSystem.includes(catalogsStore.editableMappings[tf.key].source_column)}
                                        <option value={catalogsStore.editableMappings[tf.key].source_column}>{catalogsStore.editableMappings[tf.key].source_column}</option>
                                      {/if}
                                    </select>
                                  </div>
                                {:else}
                                  <!-- INPUT TEXTUAL SI NO SE HA SUBIDO ARCHIVO -->
                                  <input
                                    type="text"
                                    disabled={!appSession.canManageGovernance}
                                    bind:value={catalogsStore.editableMappings[tf.key].source_column}
                                    placeholder="Nombre de la columna en Excel (ej. {tf.label.toUpperCase()})"
                                    class={`w-full p-2 text-xs rounded-lg border font-mono uppercase ${
                                      isMapped
                                        ? 'bg-sky-950/40 border-sky-500/50 text-sky-200 font-semibold'
                                        : 'bg-[#0a0f1d] border-slate-700 text-white'
                                    }`}
                                  />
                                {/if}
                              {/if}
                            </td>

                            <!-- COLUMNA 4: VALOR POR DEFECTO -->
                            <td class="p-3">
                              {#if catalogsStore.editableMappings[tf.key]}
                                <input
                                  type="text"
                                  disabled={!appSession.canManageGovernance}
                                  bind:value={catalogsStore.editableMappings[tf.key].default_value}
                                  placeholder="Opcional..."
                                  class="w-full p-1.5 text-xs rounded-lg border bg-[#0a0f1d] border-slate-700 text-slate-300 placeholder-slate-600"
                                />
                              {/if}
                            </td>

                            <!-- COLUMNA 5: ESTADO -->
                            <td class="p-3 text-center">
                              {#if isMapped}
                                <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-bold bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                                  <span>OK</span>
                                </span>
                              {:else if tf.is_required}
                                <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-bold bg-amber-500/15 text-amber-400 border border-amber-500/30" title="Campo requerido sin columna asignada">
                                  <span>Pendiente</span>
                                </span>
                              {:else}
                                <span class="px-2 py-0.5 rounded text-[10px] font-normal text-slate-500">
                                  --
                                </span>
                              {/if}
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>

                  <!-- BARRA INFERIOR DE GUARDADO -->
                  <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-between gap-3 pt-4 border-t border-slate-800">
                    <button
                      type="button"
                      onclick={() => catalogsStore.selectedSystemForMapping = null}
                      class="w-full sm:w-auto px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-semibold text-xs transition cursor-pointer"
                    >
                      Volver a Sistemas
                    </button>

                    <div class="flex flex-wrap items-center justify-between sm:justify-end gap-2.5 sm:gap-3 w-full sm:w-auto">
                      <span class="text-xs text-slate-400">
                        Campos vinculados: <strong class="text-white font-mono">{catalogsStore.mappedTargetFieldsCount}</strong> de {catalogsStore.totalTargetFieldsCount}
                      </span>
                      {#if appSession.canManageGovernance}
                        <button
                          type="button"
                          onclick={catalogsStore.handleSaveSystemMappings}
                          disabled={catalogsStore.isSavingMappings}
                          class="w-full sm:w-auto justify-center px-6 py-2.5 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-xl shadow-lg shadow-blue-500/25 transition-all flex items-center gap-2 cursor-pointer active:scale-95"
                        >
                          {#if catalogsStore.isSavingMappings}
                            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
                            <span>Guardando Mapeo...</span>
                          {:else}
                            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                            <span>Guardar Mapeo de Columnas</span>
                          {/if}
                        </button>
                      {/if}
                    </div>
                  </div>

                </div>
              {/if}

            </div>
          {/if}

          <!-- GOBERNANZA: HOMOLOGACIÓN DE SUCURSALES & BASES OPERATIVAS -->
          {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'branch_mappings'}
            <div class="space-y-4">
              
              <!-- PANEL 1: CATÁLOGO MAESTRO DE BASES OPERATIVAS (PROPIAS DE JANTRAR) -->
              <div class={`border rounded-xl p-4 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                <div class="flex flex-wrap items-center justify-between gap-3 mb-3 pb-3 border-b border-slate-700/60">
                  <div class="flex items-center gap-2.5">
                    <div class="w-8 h-8 rounded-lg bg-[#0080FF]/10 border border-[#0080FF]/30 flex items-center justify-center text-[#0080FF]">
                      <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4" />
                      </svg>
                    </div>
                    <div>
                      <div class="flex items-center gap-2">
                        <h2 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                          Catálogo Maestro de Bases Operativas (ORDEXA)
                        </h2>
                        <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/30">
                          {catalogsStore.bases.length} Registradas
                        </span>
                      </div>
                      <p class={`text-[11px] mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                        Crea y administra las bases operativas o sucursales propias de ORDEXA (p. ej. Sede Norte, Central, Sur) para asociarlas con tus sistemas de origen.
                      </p>
                    </div>
                  </div>

                    {#if appSession.canManageGovernance}
                      <button
                        type="button"
                        onclick={() => catalogsStore.isBaseFormCollapsed = !catalogsStore.isBaseFormCollapsed}
                        class={`px-3 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 transition-all shadow-sm ${
                          !catalogsStore.isBaseFormCollapsed 
                            ? 'bg-slate-700 hover:bg-slate-600 text-slate-200' 
                            : 'bg-[#0080FF] hover:bg-[#0080FF]/90 text-white'
                        }`}
                      >
                        {#if catalogsStore.isBaseFormCollapsed}
                          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                          <span>+ Registrar Base</span>
                        {:else}
                          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                          <span>Cerrar Formulario</span>
                        {/if}
                      </button>
                    {/if}
                </div>

                <!-- FORMULARIO CREAR BASE -->
                {#if appSession.canManageGovernance && !catalogsStore.isBaseFormCollapsed}
                  <div class={`p-3 rounded-lg border mb-4 transition-all ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 text-xs">
                      <div>
                        <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="new-base-code">
                          Código de Base <span class="text-rose-400">*</span>
                        </label>
                        <input 
                          id="new-base-code"
                          type="text"
                          bind:value={catalogsStore.newBaseCode}
                          placeholder="Ej: SPS / COF / TGU"
                          class={`w-full px-2.5 py-1.5 rounded-lg border uppercase font-mono text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                        />
                      </div>
                      <div class="md:col-span-2">
                        <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="new-base-name">
                          Nombre de la Base / Sucursal <span class="text-rose-400">*</span>
                        </label>
                        <div class="flex gap-2">
                          <input 
                            id="new-base-name"
                            type="text"
                            bind:value={catalogsStore.newBaseName}
                            placeholder="Ej: SAN PEDRO SULA / COFRADIA / TEGUCIGALPA"
                            class={`w-full px-2.5 py-1.5 rounded-lg border uppercase text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                          />
                          <button
                            type="button"
                            onclick={catalogsStore.handleCreateBase}
                            disabled={catalogsStore.isCreatingBase || !catalogsStore.newBaseCode.trim() || !catalogsStore.newBaseName.trim()}
                            class="px-3.5 py-1.5 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-lg shadow-sm transition-all flex items-center gap-1.5 cursor-pointer flex-shrink-0 active:scale-95"
                          >
                            {#if catalogsStore.isCreatingBase}
                              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
                              <span>Guardando...</span>
                            {:else}
                              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                              <span>Crear Base</span>
                            {/if}
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>
                {/if}

                <!-- BARRA DE HERRAMIENTAS Y VISTAS COMPACTAS -->
                <div class="flex flex-wrap items-center justify-between gap-2.5 mb-3">
                  <div class="flex items-center gap-2 w-full sm:w-auto sm:flex-1 min-w-0 sm:max-w-md">
                    <div class="relative w-full">
                      <svg class="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-slate-400 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
                      </svg>
                      <input 
                        type="text"
                        bind:value={catalogsStore.baseSearchQuery}
                        placeholder="Buscar base por nombre o código..."
                        class={`w-full h-8 pl-8 pr-7 rounded-full border text-xs outline-none transition-colors ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                            : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                        }`}
                      />
                      {#if catalogsStore.baseSearchQuery}
                        <button
                          type="button"
                          onclick={() => (catalogsStore.baseSearchQuery = '')}
                          aria-label="Limpiar búsqueda"
                          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          ✕
                        </button>
                      {/if}
                    </div>
                    {#if catalogsStore.baseSearchQuery.trim()}
                      <button 
                        type="button" 
                        onclick={() => catalogsStore.baseSearchQuery = ''} 
                        class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer shrink-0 ${
                          appSession.isDarkMode
                            ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                            : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                        }`}
                      >
                        Limpiar
                      </button>
                    {/if}
                  </div>

                  <div class="flex items-center gap-2">
                    <span class="text-xs text-slate-400 font-medium">
                      Mostrando <strong class="text-white font-mono">{catalogsStore.filteredBases.length}</strong> de {catalogsStore.bases.length} bases
                    </span>

                    <div class="flex items-center rounded-lg border border-slate-700/80 bg-slate-900/40 p-0.5">
                      <button
                        type="button"
                        onclick={() => catalogsStore.baseViewMode = 'grid'}
                        class={`p-1 rounded text-xs font-semibold flex items-center gap-1 transition ${
                          catalogsStore.baseViewMode === 'grid' ? 'bg-[#0080FF] text-white shadow-sm' : 'text-slate-400 hover:text-white'
                        }`}
                        title="Vista en tarjetas compactas"
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2V6zM14 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2V6zM4 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2v-2zM14 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2v-2z"/></svg>
                      </button>
                      <button
                        type="button"
                        onclick={() => catalogsStore.baseViewMode = 'table'}
                        class={`p-1 rounded text-xs font-semibold flex items-center gap-1 transition ${
                          catalogsStore.baseViewMode === 'table' ? 'bg-[#0080FF] text-white shadow-sm' : 'text-slate-400 hover:text-white'
                        }`}
                        title="Vista en tabla de alta densidad"
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
                      </button>
                    </div>
                  </div>
                </div>

                <!-- CONTENIDO: GRID O TABLA COMPACTA -->
                {#if catalogsStore.filteredBases.length === 0}
                  <EmptyState
                    isDarkMode={appSession.isDarkMode}
                    paddingClass="p-6"
                    message="No se encontraron bases con los criterios indicados."
                  />
                {:else if catalogsStore.baseViewMode === 'grid'}
                  <div class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5">
                    {#each catalogsStore.filteredBases as b}
                      <div class={`p-3 rounded-xl border transition-all ${
                        appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 hover:border-slate-700' : 'bg-white border-slate-200 hover:border-slate-300 shadow-sm'
                      }`}>
                        <div class="flex items-center justify-between gap-1.5 mb-2">
                          <div class="flex items-center gap-1.5 min-w-0">
                            <span class="w-2 h-2 rounded-full bg-emerald-400 flex-shrink-0"></span>
                            <span class="font-bold text-xs truncate text-white" title={b.name}>{b.name}</span>
                          </div>
                          {#if appSession.canManageGovernance}
                            <div class="flex items-center gap-0.5 flex-shrink-0">
                              <button
                                type="button"
                                onclick={() => catalogsStore.openEditBase(b)}
                                class="p-1 rounded text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
                                title="Editar base"
                              >
                                <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                              </button>
                              <button
                                type="button"
                                onclick={() => catalogsStore.handleDeleteBase(b)}
                                class="p-1 rounded text-slate-400 hover:text-rose-400 hover:bg-rose-500/10 transition cursor-pointer"
                                title="Eliminar base"
                              >
                                <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                              </button>
                            </div>
                          {/if}
                        </div>

                        <div class="flex items-center justify-between gap-2 pt-2 border-t border-slate-800/80 text-[11px]">
                          <span class="font-mono font-bold text-sky-400 bg-sky-500/10 px-1.5 py-0.5 rounded border border-sky-500/20 text-[10px]">
                            {b.code}
                          </span>
                          <div class="flex items-center gap-1.5 text-slate-400 text-[10px]">
                            {#if (b.technicians_count || 0) > 0 && appSession.canViewCatTechs}
                              <button
                                type="button"
                                onclick={() => catalogsStore.goToTechniciansForBase(b.id)}
                                title="Ver y gestionar técnicos asignados a esta base"
                                class="text-emerald-400 font-semibold hover:underline cursor-pointer"
                              >
                                <strong class="font-mono">{b.technicians_count ?? 0}</strong> téc
                              </button>
                            {:else}
                              <span title="Técnicos de campo asignados">
                                <strong class="font-mono">{b.technicians_count ?? 0}</strong> téc
                              </span>
                            {/if}
                            <span>•</span>
                            <span title="Sectores territoriales vinculados" class={(b.sectors_count || 0) > 0 ? 'text-sky-300 font-semibold' : ''}>
                              <strong class="font-mono">{b.sectors_count ?? 0}</strong> sec
                            </span>
                            <span>•</span>
                            <span title="Órdenes de trabajo" class={(b.orders_count || 0) > 0 ? 'text-[#0080FF] font-semibold' : ''}>
                              <strong class="font-mono">{b.orders_count ?? 0}</strong> OT
                            </span>
                          </div>
                        </div>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <!-- TABLA DE ALTA DENSIDAD -->
                  <div class="overflow-x-auto rounded-xl border border-slate-800">
                    <table class="w-full text-left text-xs border-collapse">
                      <thead class={`border-b ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'}`}>
                        <tr>
                          <th class="p-2.5 font-bold">Base / Sucursal</th>
                          <th class="p-2.5 font-bold">Código Oficial</th>
                          <th class="p-2.5 font-bold text-center">Técnicos</th>
                          <th class="p-2.5 font-bold text-center">Sectores</th>
                          <th class="p-2.5 font-bold text-center">Órdenes OT</th>
                          <th class="p-2.5 font-bold text-right">Acciones</th>
                        </tr>
                      </thead>
                      <tbody class="divide-y divide-slate-800/60">
                        {#each catalogsStore.filteredBases as b}
                          <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-900/40 text-slate-200' : 'hover:bg-slate-50 text-slate-800'}`}>
                            <td class="p-2.5 font-bold flex items-center gap-2">
                              <span class="w-2 h-2 rounded-full bg-emerald-400 flex-shrink-0"></span>
                              <span class="text-white">{b.name}</span>
                            </td>
                            <td class="p-2.5 font-mono text-sky-400 font-bold">{b.code}</td>
                            <td class="p-2.5 text-center font-mono font-bold text-emerald-400">
                              {#if (b.technicians_count || 0) > 0 && appSession.canViewCatTechs}
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.goToTechniciansForBase(b.id)}
                                  class="hover:underline cursor-pointer"
                                  title="Ver técnicos de esta base"
                                >
                                  {b.technicians_count ?? 0}
                                </button>
                              {:else}
                                {b.technicians_count ?? 0}
                              {/if}
                            </td>
                            <td class="p-2.5 text-center font-mono font-bold text-sky-300">{b.sectors_count ?? 0}</td>
                            <td class="p-2.5 text-center font-mono font-bold text-[#0080FF]">{b.orders_count ?? 0}</td>
                            <td class="p-2.5 text-right">
                              {#if appSession.canManageGovernance}
                                <div class="inline-flex items-center gap-1">
                                  <button
                                    type="button"
                                    onclick={() => catalogsStore.openEditBase(b)}
                                    class="p-1 rounded text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
                                    title="Editar base"
                                  >
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                                  </button>
                                  <button
                                    type="button"
                                    onclick={() => catalogsStore.handleDeleteBase(b)}
                                    class="p-1 rounded text-slate-400 hover:text-rose-400 hover:bg-rose-500/10 transition cursor-pointer"
                                    title="Eliminar base"
                                  >
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                  </button>
                                </div>
                              {/if}
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}

              </div>
              <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                
                <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                  <div>
                    <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4" />
                      </svg>
                      <span>Homologación de Sucursales vs Bases Propias</span>
                    </h2>
                    <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                      Vincula las sucursales detectadas en los archivos de tus sistemas de origen externos con las Bases Operativas oficiales de JANTRAR para asociar automáticamente las órdenes y mantener la jerarquía <strong>Base &rarr; Sector &rarr; Colonia</strong>.
                    </p>
                  </div>

                  <div class="flex items-center gap-2">
                    {#if catalogsStore.unlinkedJirehBasesCount > 0}
                      <span class="text-xs px-3 py-1 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-bold animate-pulse">
                        {catalogsStore.unlinkedJirehBasesCount} por vincular
                      </span>
                    {:else}
                      <span class="text-xs px-3 py-1 rounded-full bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 font-mono font-bold flex items-center gap-1.5">
                        <span class="w-2 h-2 rounded-full bg-emerald-400"></span>
                        Todas Vinculadas ({catalogsStore.jirehBaseMappings.length})
                      </span>
                    {/if}
                  </div>
                </div>

                <!-- BARRA DE FILTROS Y BÚSQUEDA -->
                <div class={`p-3 rounded-xl border mb-4 flex flex-wrap items-center justify-between gap-3 ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="flex flex-wrap items-center gap-3">
                    <div class="relative">
                      <input
                        type="text"
                        bind:value={catalogsStore.branchMappingSearch}
                        placeholder="Buscar sucursal o base..."
                        class={`h-8 pl-8 pr-7 text-xs rounded-full border transition-colors w-56 outline-none ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                            : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                        }`}
                      />
                      <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                      {#if catalogsStore.branchMappingSearch}
                        <button
                          type="button"
                          onclick={() => (catalogsStore.branchMappingSearch = '')}
                          aria-label="Limpiar búsqueda"
                          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          ✕
                        </button>
                      {/if}
                    </div>

                    <SmartFilterDropdown
                      label="Sistema"
                      items={catalogsStore.systemFilterOptions}
                      bind:selected={catalogsStore.branchMappingSystemFilter}
                      bind:mode={catalogsStore.branchMappingSystemMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar sistema..."
                      title="Filtrar sucursales por sistema de origen (Incluir / Excluir)"
                    />

                    <SmartFilterDropdown
                      label="Estado"
                      items={getMappingStatusFilterOptions(catalogsStore.unlinkedJirehBasesCount, catalogsStore.jirehBaseMappings.length - catalogsStore.unlinkedJirehBasesCount)}
                      bind:selected={catalogsStore.branchMappingStatusFilter}
                      bind:mode={catalogsStore.branchMappingStatusMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar estado..."
                      title="Filtrar por estado de homologación (Incluir / Excluir)"
                    />
                  </div>

                  {#if catalogsStore.branchMappingSearch || catalogsStore.branchMappingSystemFilter.size > 0 || catalogsStore.branchMappingStatusFilter.size > 0}
                    <button
                      type="button"
                      onclick={() => {
                        catalogsStore.branchMappingSearch = '';
                        catalogsStore.branchMappingSystemFilter = new Set();
                        catalogsStore.branchMappingSystemMode = 'include';
                        catalogsStore.branchMappingStatusFilter = new Set();
                        catalogsStore.branchMappingStatusMode = 'include';
                      }}
                      class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                        appSession.isDarkMode
                          ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                          : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                      }`}
                    >
                      Limpiar
                    </button>
                  {/if}
                </div>

                <!-- TABLA DE HOMOLOGACIÓN -->
                {#if catalogsStore.jirehBaseMappingsLoading}
                  <div class="py-12 text-center text-xs text-slate-400">
                    <div class="inline-block animate-spin rounded-full h-6 w-6 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
                    <div>Cargando sucursales de sistemas de origen...</div>
                  </div>
                {:else if catalogsStore.filteredBranchMappings.length === 0}
                  <EmptyState
                    isDarkMode={appSession.isDarkMode}
                    paddingClass="p-8"
                    message="No se encontraron sucursales con los filtros aplicados."
                  />
                {:else}
                  <div class="overflow-x-auto rounded-xl border border-slate-800">
                    <table class="w-full text-left text-xs border-collapse">
                      <thead>
                        <tr class="bg-slate-900/90 text-slate-400 border-b border-slate-800">
                          <th class="py-2.5 px-4 font-semibold">Sucursal en Archivo de Origen</th>
                          <th class="py-2.5 px-4 font-semibold">Sistema(s) de Origen</th>
                          <th class="py-2.5 px-4 font-semibold">Órdenes Detectadas</th>
                          <th class="py-2.5 px-4 font-semibold">Estado</th>
                          <th class="py-2.5 px-4 font-semibold">Base Propia Asignada</th>
                          <th class="py-2.5 px-4 font-semibold text-right">Acción</th>
                        </tr>
                      </thead>
                      <tbody class="divide-y divide-slate-800/60">
                        {#each catalogsStore.filteredBranchMappings as jb}
                          <tr class={`transition-colors ${jb.base_id ? 'hover:bg-slate-900/40' : 'bg-amber-950/15 hover:bg-amber-950/25'}`}>
                            <td class="py-3 px-4 font-bold text-white uppercase font-mono">
                              {jb.jireh_branch_name}
                            </td>
                            <td class="py-3 px-4">
                              <div class="flex items-center gap-1.5 flex-wrap">
                                {#each (jb.source_systems || 'JIREH').split(',') as sys}
                                  <span data-system-badge="true" class={`px-2.5 py-0.5 rounded-full text-[10px] font-semibold whitespace-nowrap ${getSystemBadgeClass(sys)}`}>
                                    {sys.trim()}
                                  </span>
                                {/each}
                              </div>
                            </td>
                            <td class="py-3 px-4 text-slate-300 font-mono">
                              <span class="px-2 py-0.5 rounded bg-slate-800 text-slate-200 font-bold">
                                {jb.orders_count} OTs
                              </span>
                            </td>
                            <td class="py-3 px-4">
                              {#if jb.base_id}
                                <span class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/20 text-emerald-400 border border-emerald-500/30">
                                  <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
                                  Vinculada
                                </span>
                              {:else}
                                <span class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/20 text-amber-400 border border-amber-500/30 animate-pulse">
                                  <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                                  Pendiente Vincular
                                </span>
                              {/if}
                            </td>
                            <td class="py-3 px-4">
                              <select 
                                disabled={!appSession.canManageGovernance}
                                value={catalogsStore.pendingMapJirehBranch === jb.jireh_branch_name && catalogsStore.isMapBaseModalOpen ? catalogsStore.pendingMapBaseId : (jb.base_id || '')}
                                onchange={(e) => {
                                  const val = e.currentTarget.value;
                                  if (val) {
                                    catalogsStore.requestMapBaseConfirmation(jb.jireh_branch_name, val, jb.orders_count, jb.source_system || jb.source_systems || 'JIREH');
                                  }
                                }}
                                class={`w-full max-w-[260px] text-xs font-semibold px-2.5 py-1.5 rounded-lg border transition-colors cursor-pointer ${
                                  jb.base_id 
                                    ? 'bg-blue-500/10 border-blue-500/40 text-[#0080FF]' 
                                    : 'bg-amber-500/10 border-amber-500/40 text-amber-300'
                                }`}
                              >
                                <option value="">-- Sin Vincular --</option>
                                {#each catalogsStore.bases as b}
                                  <option value={b.id}>{b.name} ({b.code})</option>
                                {/each}
                              </select>
                            </td>
                            <td class="py-3 px-4 text-right">
                              {#if appSession.canManageGovernance}
                                <div class="flex items-center justify-end gap-2">
                                  {#if jb.base_id && jb.mapping_id}
                                    <button
                                      type="button"
                                      onclick={() => catalogsStore.handleUnmapJirehBase(jb.mapping_id!, jb.jireh_branch_name)}
                                      class="text-xs text-amber-400 hover:text-amber-300 px-2.5 py-1 rounded-lg hover:bg-amber-500/15 border border-amber-500/30 transition cursor-pointer font-medium active:scale-95"
                                      title="Desvincular base asignada"
                                    >
                                      Desvincular
                                    </button>
                                  {/if}
                                  {#if jb.mapping_id && (jb.orders_count === 0 || !jb.base_id)}
                                    <button
                                      type="button"
                                      onclick={() => catalogsStore.handleDeleteDetectedBranch(jb.mapping_id!, jb.jireh_branch_name, jb.source_system || jb.source_systems || 'JIREH')}
                                      class="text-xs text-rose-400 hover:text-rose-300 px-2.5 py-1 rounded-lg hover:bg-rose-500/15 border border-rose-500/30 transition cursor-pointer font-medium flex items-center gap-1 active:scale-95"
                                      title="Eliminar sucursal detectada de la homologación"
                                    >
                                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                      <span>Eliminar</span>
                                    </button>
                                  {/if}
                                </div>
                              {:else}
                                <span class="text-[11px] text-slate-500">Solo lectura</span>
                              {/if}
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <!-- SUBTAB: TÉCNICOS DE CAMPO (CATÁLOGO MAESTRO) -->
          {#if appSession.adminScope === 'masters' && appSession.adminMasterSubtab === 'technicians' && appSession.canViewCatTechs}
            <div class="space-y-4">
              {#if appSession.canManageCatTechs}
              <!-- REGISTRO DE NUEVO TÉCNICO -->
              <div class={`border rounded-lg p-4 shadow-sm ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <h3 class={`text-xs font-bold uppercase tracking-wider mb-3 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                  Registrar Nuevo Técnico de Campo
                </h3>
                <div class="grid grid-cols-1 md:grid-cols-12 gap-3 text-xs">
                  <div class="md:col-span-3">
                    <label for="new-tech-name" class="block text-[11px] text-slate-400 mb-1">Nombre Completo <span class="text-rose-400">*</span>:</label>
                    <input 
                      id="new-tech-name"
                      type="text" 
                      bind:value={catalogsStore.newTechName} 
                      placeholder="Ej: JUAN PEREZ"
                      class={`w-full p-2 rounded border uppercase ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                    />
                  </div>
                  <div class="md:col-span-2">
                    <label for="new-tech-dni" class="block text-[11px] text-slate-400 mb-1">DNI (Identidad) <span class="text-rose-400">*</span>:</label>
                    <input 
                      id="new-tech-dni"
                      type="text" 
                      bind:value={catalogsStore.newTechCode} 
                      placeholder="Ej: 0501199012345"
                      class={`w-full p-2 rounded border uppercase font-mono ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                    />
                  </div>
                  <div class="md:col-span-3">
                    <label for="new-tech-role" class="block text-[11px] text-slate-400 mb-1">Rol de Cuadrilla <span class="text-rose-400">*</span>:</label>
                    <select
                      id="new-tech-role"
                      bind:value={catalogsStore.newTechCrewRole}
                      class={`w-full p-2 rounded border font-medium ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                    >
                      <option value="LIDER">Líder (OTs + Checklists)</option>
                      <option value="AUXILIAR">Auxiliar (Solo Checklists)</option>
                    </select>
                  </div>
                  <div class="md:col-span-2">
                    <label for="new-tech-company" class="block text-[11px] text-slate-400 mb-1">Empresa / Proveedor <span class="text-rose-400">*</span>:</label>
                    <select 
                      id="new-tech-company"
                      bind:value={catalogsStore.newTechCompanyId}
                      class={`w-full p-2 rounded border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                    >
                      <option value="">-- Seleccionar Empresa --</option>
                      {#each catalogsStore.companies as comp}
                        <option value={comp.id}>{comp.name}</option>
                      {/each}
                    </select>
                  </div>
                  <div class="md:col-span-2">
                    <label for="new-tech-base" class="block text-[11px] text-slate-400 mb-1">
                      Base Operativa {#if !appSession.currentUser?.all_bases}<span class="text-rose-400">*</span>{/if}:
                    </label>
                    <select 
                      id="new-tech-base"
                      bind:value={catalogsStore.newTechBaseId}
                      class={`w-full p-2 rounded border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                    >
                      <option value="">
                        {appSession.currentUser?.all_bases ? '-- Sin Base Asignada (Opcional) --' : '-- Seleccionar Base --'}
                      </option>
                      {#each catalogsStore.bases as b}
                        <option value={b.id}>{b.name} ({b.code})</option>
                      {/each}
                    </select>
                  </div>

                  <div class="md:col-span-4">
                    <label for="new-tech-spec" class="block text-[11px] text-slate-400 mb-1">Especialidad Sugerida:</label>
                    <select
                      id="new-tech-spec"
                      disabled={catalogsStore.newTechCrewRole === 'AUXILIAR'}
                      bind:value={catalogsStore.newTechDefaultCategory}
                      class={`w-full p-2 rounded border disabled:opacity-50 ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                      title="Referencia informativa opcional para líderes; MCT decide el turno por fecha al asignar"
                    >
                      <option value="">{catalogsStore.newTechCrewRole === 'AUXILIAR' ? 'No aplica a Auxiliares (Solo Checklists)' : 'Flexible (Lo define MCT)'}</option>
                      {#each catalogsStore.subcategories as sub}
                        <option value={sub.code}>{sub.name}</option>
                      {/each}
                    </select>
                  </div>
                  <div class="md:col-span-5 flex items-end">
                    <p class={`text-[11px] pb-1.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                      {#if catalogsStore.newTechCrewRole === 'AUXILIAR'}
                        Los <strong class="text-violet-400">Auxiliares</strong> solo aparecen en Checklists (no saturan Centro de Control ni Monitoreo).
                      {:else}
                        Los <strong class="text-[#0080FF]">Líderes</strong> participan en programación de OTs, Monitoreo, Productividad y Checklists.
                      {/if}
                    </p>
                  </div>
                  <div class="md:col-span-3 flex items-end">
                    <button 
                      type="button"
                      disabled={catalogsStore.isSavingTech || !catalogsStore.newTechName.trim() || !catalogsStore.newTechCode.trim() || !catalogsStore.newTechCompanyId || (!catalogsStore.newTechBaseId && !appSession.currentUser?.all_bases)}
                      onclick={catalogsStore.handleCreateTechnician}
                      class="w-full py-2 bg-[#0080FF] hover:bg-[#0070E0] text-white font-bold rounded transition-colors disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
                    >
                      {catalogsStore.isSavingTech ? 'Guardando...' : catalogsStore.newTechCrewRole === 'AUXILIAR' ? 'Agregar Auxiliar' : 'Agregar Técnico Líder'}
                    </button>
                  </div>
                </div>
              </div>
              {:else}
                <div class={`border rounded-lg px-4 py-2.5 text-xs flex items-center gap-2 ${appSession.isDarkMode ? 'bg-sky-500/10 border-sky-500/30 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
                  <span class="px-2 py-0.5 rounded bg-sky-500/20 font-bold text-[10px] uppercase">Solo vista</span>
                  <span>Tu nivel de acceso permite consultar el catálogo de Técnicos de Campo, pero no crear, editar ni desvincular registros.</span>
                </div>
              {/if}

              <!-- LISTADO DE TÉCNICOS -->
              {#snippet techBaseBadge(t: Technician)}
                {#if t.base_id && t.base_name}
                  <span class={`inline-block px-1.5 py-0.5 rounded border text-[10px] font-semibold whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                      : 'bg-sky-50 text-sky-700 border-sky-300'
                  }`}>
                    {t.base_name}
                  </span>
                {:else}
                  <span class={`inline-block px-1.5 py-0.5 rounded border text-[10px] font-semibold whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-amber-500/15 text-amber-300 border-amber-500/30'
                      : 'bg-amber-50 text-amber-700 border-amber-300'
                  }`}>
                    Sin Base Asignada
                  </span>
                {/if}
              {/snippet}

              {#snippet techRoleBadge(t: Technician, showSoloChecklist = false)}
                {#if t.crew_role === 'AUXILIAR'}
                  <span class={`inline-block px-1.5 py-0.5 rounded font-sans text-[10px] font-bold border whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-violet-500/15 text-violet-300 border-violet-500/35'
                      : 'bg-violet-50 text-violet-700 border-violet-300'
                  }`}>
                    {showSoloChecklist ? 'AUXILIAR · Solo Checklist' : 'AUXILIAR'}
                  </span>
                {:else}
                  <span class={`inline-block px-1.5 py-0.5 rounded font-sans text-[10px] font-bold border whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
                      : 'bg-emerald-50 text-emerald-700 border-emerald-300'
                  }`}>
                    LÍDER
                  </span>
                {/if}
              {/snippet}

              {#snippet techSpecialtyBadge(t: Technician)}
                {#if t.default_category_code && t.crew_role !== 'AUXILIAR'}
                  <span class={`inline-block px-1.5 py-0.5 rounded font-sans text-[10px] font-bold border whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-blue-500/15 text-[#0080FF] border-blue-500/30'
                      : 'bg-blue-50 text-blue-700 border-blue-200'
                  }`}>
                    {catalogsStore.getSubcategoryDisplayName(t.default_category_code)}
                  </span>
                {/if}
              {/snippet}

              {#snippet techOrdersMeta(t: Technician, inline = false)}
                {#if t.crew_role === 'AUXILIAR'}
                  <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold inline-block whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-violet-500/10 text-violet-300 border-violet-500/25'
                      : 'bg-violet-50 text-violet-700 border-violet-200'
                  }`}>
                    Checklists
                  </span>
                {:else if inline}
                  <div class="inline-flex items-center justify-end gap-2 whitespace-nowrap">
                    <span class="text-[10px] text-slate-400 font-mono">
                      <span class="text-emerald-400 font-semibold">{t.active_orders_count ?? 0} act</span> · <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}>{t.completed_orders_count ?? 0} fin</span>
                    </span>
                    <span class={`font-mono text-[11px] px-2 py-0.5 rounded font-bold ${
                      (t.total_orders_count ?? 0) > 0
                        ? (appSession.isDarkMode ? 'bg-sky-500/15 text-sky-400 border border-sky-500/30' : 'bg-sky-50 text-sky-700 border border-sky-200')
                        : (appSession.isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-100 text-slate-500')
                    }`} title="Total de órdenes históricas vinculadas (activas + finalizadas)">
                      {t.total_orders_count ?? 0} Totales
                    </span>
                  </div>
                {:else}
                  <div class="text-right">
                    <span class={`font-mono text-xs px-2 py-0.5 rounded font-bold inline-block ${
                      (t.total_orders_count ?? 0) > 0
                        ? (appSession.isDarkMode ? 'bg-sky-500/15 text-sky-400 border border-sky-500/30' : 'bg-sky-50 text-sky-700 border border-sky-200')
                        : (appSession.isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-100 text-slate-500')
                    }`} title="Total de órdenes históricas vinculadas (activas + finalizadas)">
                      {t.total_orders_count ?? 0} Totales
                    </span>
                    <div class="text-[9px] text-slate-400 font-mono mt-0.5">
                      <span class="text-emerald-400 font-semibold">{t.active_orders_count ?? 0} act</span> • <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}>{t.completed_orders_count ?? 0} fin</span>
                    </div>
                  </div>
                {/if}
              {/snippet}

              {#snippet techStatusBadge(t: Technician)}
                {#if t.is_active}
                  <span class={`inline-block px-1.5 py-0.5 rounded font-sans text-[10px] font-bold border whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
                      : 'bg-emerald-50 text-emerald-700 border-emerald-300'
                  }`} title={t.status_note ? `Última obs: ${t.status_note}` : 'Disponible para programación y checklists'}>
                    Activo
                  </span>
                {:else}
                  <span class={`inline-block px-1.5 py-0.5 rounded font-sans text-[10px] font-bold border whitespace-nowrap ${
                    appSession.isDarkMode
                      ? 'bg-rose-500/15 text-rose-300 border-rose-500/35'
                      : 'bg-rose-50 text-rose-700 border-rose-300'
                  }`} title={t.status_note ? `Motivo: ${t.status_note}` : 'Técnico inactivo (excluido de selectores)'}>
                    Inactivo
                  </span>
                {/if}
              {/snippet}

              {#snippet techActionButtons(t: Technician)}
                <div class="inline-flex items-center gap-1 flex-shrink-0">
                  <button
                    type="button"
                    data-testid={`tech-dependencies-${t.id}`}
                    onclick={() => void catalogsStore.openTechnicianDependencies(t)}
                    class={`p-1.5 rounded transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-slate-800 hover:text-sky-300'
                        : 'text-slate-500 hover:bg-slate-100 hover:text-sky-700'
                    }`}
                    title="Ver vínculos, OTs relacionadas e historial"
                  >
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                  </button>
                  {#if appSession.canManageCatTechs}
                    <button
                      type="button"
                      data-testid={`tech-toggle-status-${t.id}`}
                      onclick={() => catalogsStore.openToggleTechnicianStatus(t)}
                      class={`p-1.5 rounded transition-colors cursor-pointer ${
                        t.is_active
                          ? 'text-amber-400 hover:bg-amber-500/10 hover:text-amber-300'
                          : 'text-emerald-400 hover:bg-emerald-500/10 hover:text-emerald-300'
                      }`}
                      title={t.is_active ? 'Desactivar técnico (con observación)' : 'Reactivar técnico (con observación)'}
                    >
                      {#if t.is_active}
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 9v6m4-6v6m7-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                      {:else}
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                      {/if}
                    </button>
                    {#if t.base_id && appSession.currentUser?.all_bases}
                      <button
                        type="button"
                        onclick={() => catalogsStore.handleUnlinkTechnicianBase(t)}
                        class="p-1.5 rounded text-amber-400 hover:bg-amber-500/10 hover:text-amber-300 transition-colors cursor-pointer"
                        title={`Desvincular de la base ${t.base_name || ''}`}
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1M4 4l16 16"/></svg>
                      </button>
                    {/if}
                    <button
                      type="button"
                      onclick={() => catalogsStore.openEditTechnician(t)}
                      class="p-1.5 rounded text-sky-400 hover:bg-sky-500/10 hover:text-sky-300 transition-colors cursor-pointer"
                      title="Editar datos del técnico"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"></path></svg>
                    </button>
                    <button
                      type="button"
                      onclick={() => catalogsStore.handleDeleteTechnician(t)}
                      class="p-1.5 rounded text-rose-400 hover:bg-rose-500/10 hover:text-rose-300 transition-colors cursor-pointer"
                      title="Eliminar técnico del catálogo"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                    </button>
                  {/if}
                </div>
              {/snippet}

              <div class={`border rounded-lg p-4 sm:p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                <div class={`mb-3 pb-3 border-b space-y-2.5 ${appSession.isDarkMode ? 'border-slate-700/60' : 'border-slate-200'}`}>
                  <div class="flex flex-wrap items-start justify-between gap-2.5">
                    <div>
                      <h2 class={`text-base font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        Catálogo de Técnicos de Campo ({catalogsStore.filteredTechniciansForAdmin.length}{#if catalogsStore.filteredTechniciansForAdmin.length !== catalogsStore.allTechnicians.length}{' '}de {catalogsStore.allTechnicians.length}{/if})
                      </h2>
                      <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                        <strong class="text-emerald-400">{catalogsStore.activeTechniciansCount} Activos</strong> · <strong class="text-rose-400">{catalogsStore.inactiveTechniciansCount} Inactivos</strong> · <strong class="text-[#0080FF]">{catalogsStore.leadersCount} Líderes</strong> (OTs, Monitoreo y Checklists) · <strong class="text-violet-400">{catalogsStore.auxiliariesCount} Auxiliares</strong> (Solo Checklists).
                      </p>
                    </div>

                    <div class="flex flex-wrap items-center gap-2 flex-shrink-0">
                      {#if appSession.canExportCatTechs}
                        <button
                          type="button"
                          data-testid="tech-export-excel-btn"
                          onclick={() => void catalogsStore.handleExportTechniciansExcel()}
                          disabled={catalogsStore.isExportingTechExcel || catalogsStore.filteredTechniciansForAdmin.length === 0}
                          class="h-8 px-3 rounded-lg text-xs font-semibold bg-emerald-600 hover:bg-emerald-500 text-white transition-colors flex items-center gap-1.5 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
                          title="Exportar catálogo filtrado de técnicos a Excel (.xlsx)"
                        >
                          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 10v6m0 0l-3-3m3 3l3-3m2 8H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/></svg>
                          <span>{catalogsStore.isExportingTechExcel ? 'Generando...' : 'Exportar Excel'}</span>
                        </button>
                      {/if}

                      <div
                        class={`inline-flex items-center rounded-lg p-0.5 border flex-shrink-0 ${
                          appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
                        }`}
                        role="group"
                        aria-label="Modo de visualización del catálogo de técnicos"
                      >
                        <button
                          type="button"
                          data-testid="tech-view-list-btn"
                          onclick={() => (catalogsStore.techViewMode = 'list')}
                          class={`px-2.5 py-1 rounded-md text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                            catalogsStore.techViewMode === 'list'
                              ? 'bg-[#0080FF] text-white shadow-sm'
                              : appSession.isDarkMode
                                ? 'text-slate-300 hover:text-white'
                                : 'text-slate-600 hover:text-slate-900'
                          }`}
                          title="Vista en lista compacta"
                        >
                          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
                          <span>Lista</span>
                        </button>
                        <button
                          type="button"
                          data-testid="tech-view-cards-btn"
                          onclick={() => (catalogsStore.techViewMode = 'cards')}
                          class={`px-2.5 py-1 rounded-md text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                            catalogsStore.techViewMode === 'cards'
                              ? 'bg-[#0080FF] text-white shadow-sm'
                              : appSession.isDarkMode
                                ? 'text-slate-300 hover:text-white'
                                : 'text-slate-600 hover:text-slate-900'
                          }`}
                          title="Vista en tarjetas"
                        >
                          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2V6zM14 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2V6zM4 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2v-2zM14 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2v-2z"/></svg>
                          <span>Tarjetas</span>
                        </button>
                      </div>
                    </div>
                  </div>

                  <div class="flex flex-wrap items-center gap-2">
                    <div class={`inline-flex rounded-full border p-0.5 text-xs font-medium ${
                      appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'
                    }`}>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogStatusFilter = 'ALL')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogStatusFilter === 'ALL'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Todos ({catalogsStore.allTechnicians.length})
                      </button>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogStatusFilter = 'ACTIVE')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogStatusFilter === 'ACTIVE'
                            ? 'bg-emerald-600 text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Activos ({catalogsStore.activeTechniciansCount})
                      </button>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogStatusFilter = 'INACTIVE')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogStatusFilter === 'INACTIVE'
                            ? 'bg-rose-600 text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Inactivos ({catalogsStore.inactiveTechniciansCount})
                      </button>
                    </div>

                    <div class={`inline-flex rounded-full border p-0.5 text-xs font-medium ${
                      appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'
                    }`}>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogRoleFilter = 'ALL')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogRoleFilter === 'ALL'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Rol: Todos
                      </button>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogRoleFilter = 'LIDER')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogRoleFilter === 'LIDER'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Líderes ({catalogsStore.leadersCount})
                      </button>
                      <button
                        type="button"
                        onclick={() => (catalogsStore.techCatalogRoleFilter = 'AUXILIAR')}
                        class={`px-2.5 py-1 rounded-full cursor-pointer transition ${
                          catalogsStore.techCatalogRoleFilter === 'AUXILIAR'
                            ? 'bg-violet-600 text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Auxiliares ({catalogsStore.auxiliariesCount})
                      </button>
                    </div>

                    <div class="relative w-full sm:w-56">
                      <input
                        type="text"
                        bind:value={catalogsStore.techCatalogSearch}
                        placeholder="Buscar técnico, DNI o base..."
                        class={`w-full h-8 pl-8 pr-7 text-xs rounded-full border transition-colors outline-none ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                            : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                        }`}
                      />
                      <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                      {#if catalogsStore.techCatalogSearch}
                        <button
                          type="button"
                          onclick={() => (catalogsStore.techCatalogSearch = '')}
                          aria-label="Limpiar búsqueda"
                          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          ✕
                        </button>
                      {/if}
                    </div>

                    <SmartFilterDropdown
                      label="Base"
                      items={catalogsStore.techBaseFilterOptions}
                      bind:selected={catalogsStore.techCatalogBaseFilter}
                      bind:mode={catalogsStore.techCatalogBaseMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar base..."
                      title="Filtrar técnicos por base operativa asignada (Incluir / Excluir)"
                    />

                    <SmartFilterDropdown
                      label="Empresa"
                      items={catalogsStore.companyOptions}
                      bind:selected={catalogsStore.techCatalogCompanyFilter}
                      bind:mode={catalogsStore.techCatalogCompanyMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar empresa..."
                      title="Filtrar técnicos por empresa o contratista (Incluir / Excluir)"
                    />

                    {#if catalogsStore.techCatalogSearch || catalogsStore.techCatalogRoleFilter !== 'ALL' || catalogsStore.techCatalogStatusFilter !== 'ALL' || catalogsStore.techCatalogBaseFilter.size > 0 || catalogsStore.techCatalogBaseMode !== 'include' || catalogsStore.techCatalogCompanyFilter.size > 0 || catalogsStore.techCatalogCompanyMode !== 'include'}
                      <button
                        type="button"
                        onclick={() => catalogsStore.resetTechCatalogFilters()}
                        class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                            : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                        }`}
                      >
                        Limpiar
                      </button>
                    {/if}
                  </div>
                </div>

                {#if catalogsStore.allTechnicians.length === 0}
                  <div class={`p-8 text-center rounded-lg border border-dashed ${appSession.isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-400'}`}>
                    <p class="font-medium text-sm">No hay técnicos registrados en el catálogo.</p>
                    <p class="text-xs mt-1">Usa el formulario superior para registrar el personal técnico con su DNI y Empresa correspondiente.</p>
                  </div>
                {:else if catalogsStore.filteredTechniciansForAdmin.length === 0}
                  <EmptyState
                    isDarkMode={appSession.isDarkMode}
                    paddingClass="p-8"
                    messageClass="font-medium text-sm"
                    message="No se encontraron técnicos con los filtros aplicados."
                  />
                {:else if catalogsStore.techViewMode === 'list'}
                  <!-- MÓVIL (< 768px): LISTA COMPACTA -->
                  <div class={`md:hidden rounded-xl border divide-y overflow-hidden ${
                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 divide-slate-800/70' : 'bg-white border-slate-200 divide-slate-100'
                  }`}>
                    {#each catalogsStore.filteredTechniciansForAdmin as t, idx (t.id)}
                      <div class={`p-3 space-y-1.5 ${!t.is_active ? 'opacity-75' : ''}`}>
                        <div class="flex items-start justify-between gap-2">
                          <div class="min-w-0">
                            <div class="flex items-center gap-1.5 min-w-0">
                              <span class="text-[10px] font-mono text-slate-400 tabular-nums">{idx + 1}.</span>
                              <span class={`font-bold text-xs truncate ${appSession.isDarkMode ? 'text-[#0080FF]' : 'text-[#0066CC]'}`}>
                                {t.full_name}
                              </span>
                            </div>
                            <div class="flex flex-wrap items-center gap-1.5 mt-1">
                              <span class="text-[10px] font-mono font-bold text-amber-400">DNI: {t.code || 'SIN DNI'}</span>
                              {@render techRoleBadge(t)}
                              {@render techStatusBadge(t)}
                              {@render techSpecialtyBadge(t)}
                            </div>
                          </div>
                          {@render techActionButtons(t)}
                        </div>
                        <div class="flex flex-wrap items-center justify-between gap-2 pt-1 text-[10px]">
                          <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                            <span class={`truncate ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                              {t.contractor_name || 'Sin Empresa'}
                            </span>
                            {@render techBaseBadge(t)}
                          </div>
                          {@render techOrdersMeta(t, true)}
                        </div>
                        {#if t.status_note}
                          <div class={`text-[10px] truncate ${!t.is_active ? 'text-rose-400/90' : 'text-slate-400'}`} title={t.status_note}>
                            Obs. estado: {t.status_note}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>

                  <!-- DESKTOP / TABLET (>= 768px): LISTA TABULAR DE ALTA DENSIDAD -->
                  <div class={`hidden md:block overflow-x-auto rounded-xl border ${
                    appSession.isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-white'
                  }`}>
                    <table class="w-full text-left text-xs border-collapse">
                      <thead class={`text-[10px] uppercase tracking-wider font-bold border-b ${
                        appSession.isDarkMode
                          ? 'bg-[#091020] border-slate-800 text-slate-400'
                          : 'bg-slate-50 border-slate-200 text-slate-600'
                      }`}>
                        <tr>
                          <th class="py-2 px-3 w-10 text-center">#</th>
                          <th class="py-2 px-3">Técnico</th>
                          <th class="py-2 px-3 whitespace-nowrap">DNI</th>
                          <th class="py-2 px-3 whitespace-nowrap">Rol</th>
                          <th class="py-2 px-3 whitespace-nowrap">Estado</th>
                          <th class="py-2 px-3">Empresa / Proveedor</th>
                          <th class="py-2 px-3">Base</th>
                          <th class="py-2 px-3 text-right whitespace-nowrap">Carga / OTs</th>
                          {#if appSession.canManageCatTechs}
                            <th class="py-2 px-3 text-right whitespace-nowrap">Acciones</th>
                          {/if}
                        </tr>
                      </thead>
                      <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-100'}`}>
                        {#each catalogsStore.filteredTechniciansForAdmin as t, idx (t.id)}
                          <tr class={`transition-colors ${!t.is_active ? 'opacity-75' : ''} ${appSession.isDarkMode ? 'hover:bg-slate-900/50 text-slate-200' : 'hover:bg-slate-50 text-slate-800'}`}>
                            <td class="py-2 px-3 text-center text-[11px] font-mono text-slate-400 tabular-nums">{idx + 1}</td>
                            <td class="py-2 px-3 min-w-[210px] max-w-[300px]">
                              <div class="flex flex-wrap items-center gap-1.5">
                                <span class={`font-bold text-xs ${appSession.isDarkMode ? 'text-[#0080FF]' : 'text-[#0066CC]'}`}>
                                  {t.full_name}
                                </span>
                                {@render techSpecialtyBadge(t)}
                              </div>
                              {#if t.status_note}
                                <div class={`text-[10px] truncate mt-0.5 ${!t.is_active ? 'text-rose-400/90' : 'text-slate-400'}`} title={t.status_note}>
                                  Obs: {t.status_note}
                                </div>
                              {/if}
                            </td>
                            <td class="py-2 px-3 font-mono text-[11px] font-bold text-amber-400 whitespace-nowrap tabular-nums">
                              {t.code || 'SIN DNI'}
                            </td>
                            <td class="py-2 px-3 whitespace-nowrap">
                              {@render techRoleBadge(t)}
                            </td>
                            <td class="py-2 px-3 whitespace-nowrap">
                              {@render techStatusBadge(t)}
                            </td>
                            <td class={`py-2 px-3 text-[11px] max-w-[220px] truncate ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} title={t.contractor_name || 'Sin Empresa'}>
                              {t.contractor_name || 'Sin Empresa'}
                            </td>
                            <td class="py-2 px-3 whitespace-nowrap">
                              {@render techBaseBadge(t)}
                            </td>
                            <td class="py-2 px-3 text-right whitespace-nowrap">
                              {@render techOrdersMeta(t, true)}
                            </td>
                            {#if appSession.canManageCatTechs}
                              <td class="py-2 px-3 text-right whitespace-nowrap">
                                {@render techActionButtons(t)}
                              </td>
                            {/if}
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {:else}
                  <!-- VISTA EN TARJETAS -->
                  <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2.5">
                    {#each catalogsStore.filteredTechniciansForAdmin as t (t.id)}
                      <div class={`p-3 rounded-md border flex items-center justify-between gap-2 ${!t.is_active ? 'opacity-75' : ''} ${
                        appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                      }`}>
                        <div class="overflow-hidden min-w-0">
                          <div class="flex items-center gap-1.5 min-w-0">
                            <span class="font-bold text-xs truncate text-[#0080FF]">{t.full_name}</span>
                            {@render techStatusBadge(t)}
                          </div>
                          <div class={`text-[10px] font-medium truncate mt-0.5 flex items-center gap-1.5 flex-wrap ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}`}>
                            <span>{t.contractor_name || 'Sin Empresa'}</span>
                            {@render techBaseBadge(t)}
                          </div>
                          <div class="text-[10px] text-slate-400 font-mono mt-0.5 flex items-center gap-1.5 flex-wrap">
                            <span class="text-amber-400 font-bold">DNI: {t.code || 'SIN DNI'}</span>
                            {@render techRoleBadge(t, true)}
                            {@render techSpecialtyBadge(t)}
                          </div>
                          {#if t.status_note}
                            <div class={`text-[10px] truncate mt-0.5 ${!t.is_active ? 'text-rose-400/90' : 'text-slate-400'}`} title={t.status_note}>
                              Obs: {t.status_note}
                            </div>
                          {/if}
                        </div>
                        <div class="flex items-center gap-1.5 flex-shrink-0">
                          {@render techOrdersMeta(t)}
                          {@render techActionButtons(t)}
                        </div>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <!-- SUBTAB: EMPRESAS Y PROVEEDORES (CATÁLOGO MAESTRO) -->
          {#if appSession.adminScope === 'masters' && appSession.adminMasterSubtab === 'companies' && appSession.canViewCatCompanies}
            <div class="space-y-4">
              {#if appSession.canManageCatCompanies}
              <!-- REGISTRO DE NUEVA EMPRESA -->
              <div class={`border rounded-lg p-4 shadow-sm ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <h3 class={`text-xs font-bold uppercase tracking-wider mb-3 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                  Registrar Nueva Empresa / Proveedor
                </h3>
                <div class="flex flex-col sm:flex-row items-stretch sm:items-center gap-2.5 sm:gap-3 text-xs max-w-xl">
                  <input 
                    type="text" 
                    bind:value={catalogsStore.newCompanyName} 
                    placeholder="Nombre de la empresa o contratista..."
                    class={`flex-1 p-2 rounded border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'}`}
                  />
                  <button 
                    type="button"
                    disabled={catalogsStore.isSavingCompany || !catalogsStore.newCompanyName.trim()}
                    onclick={catalogsStore.handleCreateCompany}
                    class="w-full sm:w-auto px-4 py-2 bg-emerald-600 hover:bg-emerald-500 text-white font-bold rounded transition-colors disabled:opacity-50"
                  >
                    {catalogsStore.isSavingCompany ? 'Guardando...' : 'Registrar Empresa'}
                  </button>
                </div>
              </div>
              {:else}
                <div class={`border rounded-lg px-4 py-2.5 text-xs flex items-center gap-2 ${appSession.isDarkMode ? 'bg-sky-500/10 border-sky-500/30 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
                  <span class="px-2 py-0.5 rounded bg-sky-500/20 font-bold text-[10px] uppercase">Solo vista</span>
                  <span>Tu nivel de acceso permite consultar Empresas / Proveedores y sus topes, pero no crear ni modificar reglas.</span>
                </div>
              {/if}

              <!-- LISTADO DE EMPRESAS -->
              <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                <h2 class={`text-base font-bold mb-1 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                  Empresas y Proveedores ({catalogsStore.companies.length})
                </h2>
                <p class={`text-xs mb-4 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  Empresas a las que están asignados los técnicos para segmentar la programación.
                </p>

                {#if catalogsStore.companies.length === 0}
                  <div class={`p-8 text-center rounded-lg border border-dashed ${appSession.isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-400'}`}>
                    <p class="font-medium text-sm">No hay empresas ni proveedores registrados.</p>
                    <p class="text-xs mt-1">Usa el formulario superior para registrar la empresa propia o contratistas externos.</p>
                  </div>
                {:else}
                  <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
                    {#each catalogsStore.companies as comp}
                      <div class={`p-4 rounded-xl border flex flex-col justify-between gap-3 ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                        <div>
                          <div class="flex items-start justify-between gap-2">
                            <div class={`font-bold text-sm ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{comp.name}</div>
                            {#if appSession.canManageCatCompanies}
                              <div class="flex items-center gap-1 flex-shrink-0">
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.openEditCompanyModal(comp)}
                                  class="px-2 py-1 rounded-lg bg-blue-500/15 text-[#0080FF] hover:bg-[#0080FF] hover:text-white text-[11px] font-bold transition-colors cursor-pointer"
                                  title="Configurar topes diarios y política anti-mixteo"
                                >
                                  Reglas
                                </button>
                                <button 
                                  type="button"
                                  onclick={() => catalogsStore.handleDeleteCompany(comp)}
                                  class="p-1 rounded text-rose-400 hover:bg-rose-500/10 hover:text-rose-300 transition-colors cursor-pointer"
                                  title="Eliminar empresa"
                                >
                                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                                </button>
                              </div>
                            {/if}
                          </div>

                          <div class="mt-2.5 flex flex-wrap items-center gap-1.5 text-[10px] font-bold">
                            {#if comp.allow_mixed_categories}
                              <span class="px-2 py-0.5 rounded-md bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                                Mixto / Libre
                              </span>
                            {:else}
                              <span class="px-2 py-0.5 rounded-md bg-amber-500/15 text-amber-300 border border-amber-500/30">
                                Exclusivo por día (No mixtear)
                              </span>
                            {/if}
                            <span class="px-2 py-0.5 rounded-md bg-slate-800 text-slate-300 border border-slate-700">
                              {comp.allow_mct_exceptions ? 'Excepción c/ nota' : 'Bloqueo estricto'}
                            </span>
                          </div>

                          {#if comp.quota_groups && comp.quota_groups.length > 0}
                            <div class="mt-2.5 flex flex-col gap-1.5">
                              {#each comp.quota_groups as grp}
                                <div class="px-2 py-1 rounded bg-blue-500/10 border border-blue-500/25 text-[10px] text-blue-200 flex items-center justify-between gap-2">
                                  <span class="font-bold truncate">
                                    {grp.name}{grp.is_catch_all ? ' (+ Resto)' : ''}
                                  </span>
                                  <span class="font-mono font-bold text-[#0080FF] whitespace-nowrap">máx {grp.daily_max_orders}/día</span>
                                </div>
                              {/each}
                            </div>
                          {:else if comp.category_limits && comp.category_limits.length > 0}
                            <div class="mt-2.5 flex flex-wrap gap-1.5">
                              {#each comp.category_limits as lim}
                                <span class="px-2 py-0.5 rounded bg-blue-500/10 border border-blue-500/25 text-[10px] font-semibold text-blue-300">
                                  {lim.category_name || lim.category_code}: máx {lim.daily_max_orders}/día
                                </span>
                              {/each}
                            </div>
                          {:else if comp.default_daily_limit}
                            <div class="mt-2 text-[10px] text-slate-400">
                              Tope general diario: <strong class="text-slate-200">{comp.default_daily_limit} OTs</strong>
                            </div>
                          {:else}
                            <div class="mt-2 text-[10px] text-slate-500 italic">
                              Sin límite máximo diario definido
                            </div>
                          {/if}
                          {#if comp.warranty_category_codes && comp.warranty_category_codes.length > 0}
                            <div class="mt-2 flex flex-wrap gap-1">
                              {#each comp.warranty_category_codes as wc}
                                <span class="px-1.5 py-0.5 rounded bg-amber-500/15 border border-amber-500/30 text-[10px] font-semibold text-amber-300">
                                  Garantía cond.: {catalogsStore.getSubcategoryDisplayName(wc)}
                                </span>
                              {/each}
                            </div>
                          {/if}
                        </div>

                        <div class="text-xs text-slate-400 pt-2 border-t border-slate-800/70 flex items-center justify-between">
                          <span>Técnicos vinculados:</span>
                          <span class="font-mono font-bold text-emerald-400">{comp.technicians_count}</span>
                        </div>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <!-- GOBERNANZA: HOMOLOGACIÓN DE TÉCNICOS -->
          {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'tech_mappings'}
            <div class="space-y-4">
              <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
                
                <!-- ENCABEZADO Y FILTRO -->
                <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                  <div>
                    <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z"/></svg>
                      <span>Homologación de Técnicos de Campo</span>
                    </h2>
                    <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                      Asocia los nombres oficiales que reportan los sistemas de origen externos con la plantilla oficial de Técnicos de JANTRAR para unificar el conteo y métricas.
                    </p>
                  </div>

                  <div class="flex flex-wrap items-center gap-1.5">
                    <!-- Búsqueda -->
                    <div class="relative">
                      <input 
                        type="text" 
                        bind:value={catalogsStore.jirehTechSearch} 
                        placeholder="Buscar técnico..." 
                        class={`h-8 pl-8 pr-7 text-xs rounded-full border transition-colors w-48 outline-none ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                            : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                        }`}
                      />
                      <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                      {#if catalogsStore.jirehTechSearch}
                        <button
                          type="button"
                          onclick={() => (catalogsStore.jirehTechSearch = '')}
                          aria-label="Limpiar búsqueda"
                          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          ✕
                        </button>
                      {/if}
                    </div>

                    <!-- Filtro por Base -->
                    <SmartFilterDropdown
                      label="Base"
                      items={catalogsStore.techBaseFilterOptions}
                      bind:selected={catalogsStore.techMappingBaseFilter}
                      bind:mode={catalogsStore.techMappingBaseMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar base..."
                      title="Filtrar vinculaciones por base operativa (Incluir / Excluir)"
                    />

                    <!-- Filtro por Sistema -->
                    <SmartFilterDropdown
                      label="Sistema"
                      items={catalogsStore.systemFilterOptions}
                      bind:selected={catalogsStore.techMappingSystemFilter}
                      bind:mode={catalogsStore.techMappingSystemMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar sistema..."
                      title="Filtrar técnicos de origen por sistema (Incluir / Excluir)"
                    />

                    <!-- Filtro por Estado -->
                    <SmartFilterDropdown
                      label="Estado"
                      items={getMappingStatusFilterOptions(catalogsStore.unlinkedJirehTechCount, catalogsStore.jirehMappings.length - catalogsStore.unlinkedJirehTechCount)}
                      bind:selected={catalogsStore.techMappingStatusFilter}
                      bind:mode={catalogsStore.techMappingStatusMode}
                      isDarkMode={appSession.isDarkMode}
                      dropdownWidthClass="w-56"
                      placeholder="Buscar estado..."
                      title="Filtrar por estado de vinculación (Incluir / Excluir)"
                    />

                    {#if catalogsStore.jirehTechSearch || catalogsStore.techMappingBaseFilter.size > 0 || catalogsStore.techMappingSystemFilter.size > 0 || catalogsStore.techMappingStatusFilter.size > 0}
                      <button 
                        type="button" 
                        onclick={catalogsStore.resetTechMappingFilters}
                        class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                            : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                        }`}
                      >
                        Limpiar
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- MÉTRICAS RÁPIDAS -->
                <div class="grid grid-cols-1 md:grid-cols-3 gap-3 mb-4">
                  <div class={`p-3 rounded-lg border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <div class="text-[11px] text-slate-400 font-medium">Técnicos Detectados en Sistemas de Origen</div>
                    <div class="text-xl font-bold font-mono text-white mt-1">{catalogsStore.jirehMappings.length}</div>
                    <div class="text-[10px] text-slate-500 mt-0.5">Extraídos de las órdenes importadas</div>
                  </div>

                  <div class={`p-3 rounded-lg border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <div class="text-[11px] text-slate-400 font-medium">Técnicos Vinculados a Plantilla Oficial</div>
                    <div class="text-xl font-bold font-mono text-emerald-400 mt-1">
                      {catalogsStore.jirehMappings.filter(m => m.mapping_id).length}
                    </div>
                    <div class="text-[10px] text-emerald-500/80 mt-0.5">Asociados formalmente a técnicos internos</div>
                  </div>

                  <div class={`p-3 rounded-lg border ${
                    catalogsStore.unlinkedJirehTechCount > 0 
                      ? 'bg-amber-950/20 border-amber-800/50' 
                      : appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                  }`}>
                    <div class="text-[11px] text-slate-400 font-medium">Pendientes de Vinculación</div>
                    <div class={`text-xl font-bold font-mono mt-1 ${catalogsStore.unlinkedJirehTechCount > 0 ? 'text-amber-400' : 'text-slate-400'}`}>
                      {catalogsStore.unlinkedJirehTechCount}
                    </div>
                    <div class="text-[10px] text-slate-500 mt-0.5">
                      {catalogsStore.unlinkedJirehTechCount > 0 ? 'Requieren vincularse para unificar conteos en Finalizadas' : 'Todos los técnicos de origen están vinculados'}
                    </div>
                  </div>
                </div>

                <!-- NOTA INFORMATIVA OPERATIVA -->
                <div class={`p-3 rounded-md mb-4 flex items-start gap-2.5 text-xs ${
                  appSession.isDarkMode ? 'bg-[#060a14] border border-sky-900/40 text-sky-300' : 'bg-sky-50 border border-sky-200 text-sky-800'
                }`}>
                  <svg class="w-4 h-4 text-sky-400 flex-shrink-0 mt-0.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                  <div>
                    <span class="font-bold">Regla de Liquidación Multisistema:</span> Al descargar los reportes oficiales de tus sistemas de origen, las órdenes finalizadas registran el técnico que cerró la labor. Al vincular el nombre exacto de ese reporte con el técnico oficial de JANTRAR, las órdenes liquidadas se suman a su métrica histórica sin reiniciarse.
                  </div>
                </div>

                <!-- TABLA DE VINCULACIÓN -->
                {#if catalogsStore.jirehMappingsLoading}
                  <div class="p-8 text-center text-slate-400 text-xs">
                    Cargando técnicos de sistemas de origen...
                  </div>
                {:else if catalogsStore.filteredJirehMappings.length === 0}
                  <EmptyState
                    isDarkMode={appSession.isDarkMode}
                    paddingClass="p-8"
                    messageClass="font-medium text-sm"
                    message="No se encontraron técnicos con los filtros aplicados."
                  />
                {:else}
                  <div class="max-h-[500px] overflow-auto border border-slate-700/60 rounded-xl">
                    <table class="w-full text-left text-xs border-collapse">
                      <thead class="sticky top-0 z-10">
                        <tr class={`border-b font-semibold ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                          <th class="p-2.5">Nombre Oficial en Sistema de Origen</th>
                          <th class="p-2.5">Sistema(s) de Origen</th>
                          <th class="p-2.5 text-center">Órdenes (OTs)</th>
                          <th class="p-2.5">Técnico Oficial JANTRAR Asignado</th>
                          <th class="p-2.5 text-right">Acción</th>
                        </tr>
                      </thead>
                      <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-200 text-slate-800'}`}>
                        {#each catalogsStore.filteredJirehMappings as m}
                          <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-50'}`}>
                            <!-- Nombre en Sistema -->
                            <td class="p-2.5 font-bold font-mono">
                              <div class="flex items-center gap-2">
                                {#if m.mapping_id}
                                  <span class="w-2 h-2 rounded-full bg-emerald-400 flex-shrink-0" title="Vinculado"></span>
                                {:else}
                                  <span class="w-2 h-2 rounded-full bg-amber-400 flex-shrink-0" title="Sin vincular"></span>
                                {/if}
                                <div>
                                  <span class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>{m.jireh_tech_name}</span>
                                  {#if m.origin_base_names}
                                    <div class="text-[10px] font-sans font-medium text-slate-400 mt-0.5">
                                      Base OTs: <span class="font-mono text-sky-400">{m.origin_base_names}</span>
                                    </div>
                                  {/if}
                                </div>
                              </div>
                            </td>

                            <!-- Badges de Sistemas de Origen -->
                            <td class="p-2.5">
                              <div class="flex items-center gap-1.5 flex-wrap">
                                {#each (m.source_systems || 'JIREH').split(',') as sys}
                                  <span data-system-badge="true" class={`px-2.5 py-0.5 rounded-full text-[10px] font-semibold whitespace-nowrap ${getSystemBadgeClass(sys)}`}>
                                    {sys.trim()}
                                  </span>
                                {/each}
                              </div>
                            </td>

                            <!-- Conteo de Órdenes -->
                            <td class="p-2.5 text-center font-mono font-bold text-slate-300">
                              <span class="px-2 py-0.5 rounded bg-slate-800/80 border border-slate-700 text-xs">
                                {m.orders_count} OTs
                              </span>
                            </td>

                            <!-- Técnico de Catálogo Asignado -->
                            <td class="p-2.5">
                              {#if m.mapping_id}
                                <div class="flex items-center gap-2 flex-wrap">
                                  <span class={`px-2.5 py-1 rounded-md text-xs font-semibold border flex items-center gap-1.5 ${
                                    appSession.isDarkMode
                                      ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300'
                                      : 'bg-emerald-50 border-emerald-300 text-emerald-800'
                                  }`}>
                                    <svg class="w-3.5 h-3.5 text-emerald-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                                    {m.technician_name}
                                    {#if m.contractor_name}
                                      <span class={`text-[10px] font-normal ${appSession.isDarkMode ? 'text-emerald-400/80' : 'text-emerald-700'}`}>({m.contractor_name})</span>
                                    {/if}
                                  </span>
                                  {#if m.base_id && m.base_name}
                                    <span class={`px-2 py-0.5 rounded-md text-[11px] font-semibold border font-mono whitespace-nowrap ${
                                      appSession.isDarkMode
                                        ? 'bg-sky-500/15 border-sky-500/35 text-sky-300'
                                        : 'bg-sky-50 border-sky-300 text-sky-700'
                                    }`} title="Base operativa asignada al técnico oficial">
                                      {m.base_name}{m.base_code ? ` (${m.base_code})` : ''}
                                    </span>
                                  {:else}
                                    <span class={`px-2 py-0.5 rounded-md text-[11px] font-semibold border whitespace-nowrap ${
                                      appSession.isDarkMode
                                        ? 'bg-amber-500/15 border-amber-500/35 text-amber-300'
                                        : 'bg-amber-50 border-amber-300 text-amber-700'
                                    }`} title="Técnico desvinculado de base operativa">
                                      Sin Base Asignada
                                    </span>
                                  {/if}
                                </div>
                              {:else}
                                <div class="flex items-center gap-2">
                                  <select 
                                    disabled={!appSession.canManageGovernance}
                                    value={catalogsStore.selectedTechForMapping[m.jireh_tech_name] || ''}
                                    onchange={(e) => {
                                      catalogsStore.selectedTechForMapping[m.jireh_tech_name] = (e.currentTarget as HTMLSelectElement).value;
                                    }}
                                    class={`text-xs px-2.5 py-1.5 rounded border min-w-[220px] ${
                                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-slate-200' : 'bg-white border-slate-300 text-slate-800'
                                    }`}
                                  >
                                    <option value="">
                                      {catalogsStore.availableTechniciansForMapping.length === 0
                                        ? '-- Sin técnicos disponibles por vincular --'
                                        : '-- Seleccionar Técnico de Catálogo --'}
                                    </option>
                                    {#each catalogsStore.availableTechniciansForMapping as tech}
                                      <option value={tech.id}>{tech.full_name} ({tech.contractor_name || 'Sin Empresa'} • {tech.base_name || 'Sin Base'})</option>
                                    {/each}
                                  </select>
                                </div>
                              {/if}
                            </td>

                            <!-- Acción -->
                            <td class="p-2.5 text-right">
                              {#if appSession.canManageGovernance}
                                {#if m.mapping_id}
                                  <button 
                                    type="button"
                                    onclick={() => catalogsStore.handleUnmapJirehTechnician(m.mapping_id!, m.jireh_tech_name)}
                                    class="px-3 py-1 rounded text-xs font-medium bg-rose-600/20 hover:bg-rose-600 text-rose-300 hover:text-white border border-rose-500/40 transition-colors"
                                    title="Eliminar vinculación con este técnico"
                                  >
                                    Desvincular
                                  </button>
                                {:else}
                                  <button 
                                    type="button"
                                    disabled={!catalogsStore.selectedTechForMapping[m.jireh_tech_name]}
                                    onclick={() => {
                                      const techId = catalogsStore.selectedTechForMapping[m.jireh_tech_name];
                                      if (techId) {
                                        catalogsStore.handleMapJirehTechnician(m.jireh_tech_name, techId);
                                      }
                                    }}
                                    class="px-3 py-1.5 rounded text-xs font-bold bg-[#0080FF] hover:bg-sky-500 text-white disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
                                    title="Vincular nombre de origen al técnico seleccionado"
                                  >
                                    Vincular
                                  </button>
                                {/if}
                              {:else}
                                <span class="text-[11px] text-slate-500">Solo lectura</span>
                              {/if}
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <!-- SUBTAB: TIPOS DE ORDEN (CATÁLOGO MAESTRO) -->
          {#if appSession.adminScope === 'masters' && appSession.adminMasterSubtab === 'order_types' && appSession.canViewCatOrderTypes}
          <div class="space-y-4">
            {#if !appSession.canManageCatOrderTypes}
              <div class={`border rounded-lg px-4 py-2.5 text-xs flex items-center gap-2 ${appSession.isDarkMode ? 'bg-sky-500/10 border-sky-500/30 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
                <span class="px-2 py-0.5 rounded bg-sky-500/20 font-bold text-[10px] uppercase">Solo vista</span>
                <span>Tu nivel de acceso permite consultar Subclasificaciones y Labores, pero no crear, reclasificar ni eliminar registros.</span>
              </div>
            {/if}
            
            <!-- PANEL 1: SUBCLASIFICACIONES OPERATIVAS DINÁMICAS (CATÁLOGO PROPIO) -->
            <div class={`border rounded-xl p-4 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-3 pb-3 border-b border-slate-700/60">
                <div class="flex items-center gap-2.5">
                  <div class="w-8 h-8 rounded-lg bg-[#0080FF]/10 border border-[#0080FF]/30 flex items-center justify-center text-[#0080FF]">
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h.01M7 3h5c.512 0 1.024.195 1.414.586l7 7a2 2 0 010 2.828l-7 7a2 2 0 01-2.828 0l-7-7A1.994 1.994 0 013 12V7a4 4 0 014-4z"/></svg>
                  </div>
                  <div>
                    <div class="flex items-center gap-2">
                      <h2 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        Catálogo Propio de Subclasificaciones Operativas
                      </h2>
                      <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/30">
                        {catalogsStore.subcategories.length} Registradas
                      </span>
                    </div>
                    <p class={`text-[11px] mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Categorías analíticas creadas para homologar las labores de cualquier sistema de origen en Dashboard y SLA.
                    </p>
                  </div>
                </div>

                {#if appSession.canManageCatOrderTypes}
                  <button
                    type="button"
                    onclick={() => catalogsStore.isSubcatFormCollapsed = !catalogsStore.isSubcatFormCollapsed}
                    class={`px-3 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 transition-all shadow-sm ${
                      !catalogsStore.isSubcatFormCollapsed 
                        ? 'bg-slate-700 hover:bg-slate-600 text-slate-200' 
                        : 'bg-[#0080FF] hover:bg-[#0080FF]/90 text-white'
                    }`}
                  >
                    {#if catalogsStore.isSubcatFormCollapsed}
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                      <span>+ Nueva Subclasificación</span>
                    {:else}
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                      <span>Cerrar Formulario</span>
                    {/if}
                  </button>
                {/if}
              </div>

              <!-- FORMULARIO DESPLEGABLE DE CREACIÓN -->
              {#if appSession.canManageCatOrderTypes && !catalogsStore.isSubcatFormCollapsed}
                <div class={`mb-4 p-3.5 rounded-lg border transition-all ${
                  appSession.isDarkMode ? 'bg-[#060a14]/80 border-[#0080FF]/30' : 'bg-slate-50 border-slate-300'
                }`}>
                  <div class="text-xs font-bold uppercase tracking-wider mb-2.5 text-[#0080FF] flex items-center gap-1.5">
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v3m0 0v3m0-3h3m-3 0H9m12 0a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                    <span>Registrar Nueva Subclasificación</span>
                  </div>
                  <form onsubmit={(e) => { e.preventDefault(); catalogsStore.handleCreateSubcategory(); }} class="space-y-3">
                    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
                      <div>
                        <label for="subcat-name-input" class="block text-[11px] font-semibold mb-1 text-slate-400">Nombre Descriptivo *</label>
                        <input
                          id="subcat-name-input"
                          type="text"
                          bind:value={catalogsStore.newSubcatName}
                          placeholder="Ej: Garantía, Mantenimiento..."
                          maxlength="100"
                          required
                          class={`w-full px-2.5 py-1.5 text-xs rounded border transition-colors ${
                            appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF]' : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                          }`}
                        />
                      </div>
                      <div>
                        <label for="subcat-code-input" class="block text-[11px] font-semibold mb-1 text-slate-400">Código Único (Opcional)</label>
                        <input
                          id="subcat-code-input"
                          type="text"
                          bind:value={catalogsStore.newSubcatCode}
                          placeholder="Se autogenera del nombre"
                          maxlength="50"
                          class={`w-full px-2.5 py-1.5 text-xs rounded border uppercase font-mono transition-colors ${
                            appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF]' : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                          }`}
                        />
                      </div>
                      <div>
                        <label for="subcat-color-input" class="block text-[11px] font-semibold mb-1 text-slate-400">Color Distintivo</label>
                        <div class="flex items-center gap-2">
                          <input
                            id="subcat-color-input"
                            type="color"
                            bind:value={catalogsStore.newSubcatColor}
                            class="w-8 h-8 rounded border border-slate-700 cursor-pointer bg-transparent"
                          />
                          <div class="flex items-center gap-1">
                            {#each ['#0080FF', '#10b981', '#f59e0b', '#ef4444', '#8b5cf6', '#ec4899', '#06b6d4', '#64748b'] as preset}
                              <button
                                type="button"
                                onclick={() => catalogsStore.newSubcatColor = preset}
                                class={`w-4 h-4 rounded-full border transition-transform ${catalogsStore.newSubcatColor.toLowerCase() === preset.toLowerCase() ? 'scale-125 border-white shadow' : 'border-transparent hover:scale-110'}`}
                                style="background-color: {preset};"
                                title={preset}
                              ></button>
                            {/each}
                          </div>
                        </div>
                      </div>
                      <div>
                        <label for="subcat-desc-input" class="block text-[11px] font-semibold mb-1 text-slate-400">Descripción (Opcional)</label>
                        <input
                          id="subcat-desc-input"
                          type="text"
                          bind:value={catalogsStore.newSubcatDescription}
                          placeholder="Descripción de la categoría..."
                          class={`w-full px-2.5 py-1.5 text-xs rounded border transition-colors ${
                            appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF]' : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                          }`}
                        />
                      </div>
                    </div>

                    <div class="flex justify-end gap-2 pt-1">
                      <button
                        type="button"
                        onclick={() => catalogsStore.isSubcatFormCollapsed = true}
                        class="px-3 py-1.5 text-xs rounded border border-slate-700 hover:bg-slate-800 text-slate-300"
                      >
                        Cancelar
                      </button>
                      <button
                        type="submit"
                        disabled={catalogsStore.isCreatingSubcat}
                        class="px-3.5 py-1.5 text-xs rounded bg-[#0080FF] hover:bg-[#0080FF]/90 text-white font-semibold disabled:opacity-50 flex items-center gap-1.5 shadow"
                      >
                        {#if catalogsStore.isCreatingSubcat}
                          <span class="inline-block w-3.5 h-3.5 border-2 border-white border-t-transparent rounded-full animate-spin"></span>
                          <span>Guardando...</span>
                        {:else}
                          <span>Guardar Subclasificación</span>
                        {/if}
                      </button>
                    </div>
                  </form>
                </div>
              {/if}

              <!-- LISTA COMPACTA DE SUBCLASIFICACIONES REGISTRADAS -->
              {#if catalogsStore.subcategoriesLoading}
                <div class="py-6 text-center text-xs text-slate-400">
                  <span class="inline-block w-4 h-4 border-2 border-[#0080FF] border-t-transparent rounded-full animate-spin mr-2 align-middle"></span>
                  Cargando subclasificaciones operativas...
                </div>
              {:else if catalogsStore.subcategories.length === 0}
                <div class="py-6 text-center text-xs text-slate-400">
                  No hay subclasificaciones creadas. Haga clic en "+ Nueva Subclasificación" para registrar una.
                </div>
              {:else}
                <div class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5">
                  {#each catalogsStore.subcategories as subcat (subcat.id)}
                    {@const color = sanitizeHexColor(subcat.color, '#0080FF')}
                    <div class={`rounded-lg p-3 border transition-all flex flex-col justify-between ${
                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-800/90 hover:border-slate-700' : 'bg-slate-50 border-slate-200 hover:border-slate-300'
                    }`}>
                      <div class="flex items-start justify-between gap-1.5 mb-2">
                        <div class="flex items-center gap-1.5 min-w-0">
                          <span class="w-2.5 h-2.5 rounded-full shrink-0" style="background-color: {color};"></span>
                          <span class={`text-xs font-bold truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`} title={subcat.description || subcat.name}>
                            {subcat.name}
                          </span>
                        </div>
                        {#if appSession.canManageCatOrderTypes}
                          <div class="flex items-center gap-0.5 shrink-0">
                            <button
                              type="button"
                              onclick={() => catalogsStore.openEditSubcategory(subcat)}
                              title="Editar Subclasificación"
                              aria-label={`Editar ${subcat.name}`}
                              class="text-slate-400 hover:text-sky-400 transition-colors p-1 rounded hover:bg-sky-500/10 cursor-pointer"
                            >
                              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"/></svg>
                            </button>
                            <button
                              type="button"
                              onclick={() => catalogsStore.handleDeleteSubcategory(subcat)}
                              title="Eliminar Subclasificación"
                              aria-label={`Eliminar ${subcat.name}`}
                              class="text-slate-400 hover:text-rose-400 transition-colors p-1 rounded hover:bg-rose-500/10 cursor-pointer"
                            >
                              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                            </button>
                          </div>
                        {/if}
                      </div>
                      <div class="flex items-center justify-between gap-1">
                        <span class="text-[10px] font-mono px-1.5 py-0.5 rounded font-semibold text-slate-400 bg-slate-800/60 border border-slate-700/50 truncate" title={`Código: ${subcat.code}`}>
                          {subcat.code}
                        </span>
                        <span 
                          class="text-[10px] font-bold px-1.5 py-0.5 rounded border shrink-0"
                          style="background-color: {color}15; color: {color}; border-color: {color}30;"
                        >
                          {subcat.linked_types_count || 0} labores
                        </span>
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>

            <!-- PANEL 2: CATÁLOGO MAESTRO DE TIPOS DE ORDEN (LABORES) -->
            <div class={`border rounded-xl p-4 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              
              <!-- HEADER Y CONTADORES RESUMEN -->
              <div class="flex flex-wrap items-center justify-between gap-3 mb-3 pb-3 border-b border-slate-700/60">
                <div class="flex items-center gap-2.5">
                  <div class="w-8 h-8 rounded-lg bg-sky-500/10 border border-sky-500/30 flex items-center justify-center text-sky-400">
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10"/></svg>
                  </div>
                  <div>
                    <h2 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      Catálogo de Tipos de Orden (Labores Detectadas)
                    </h2>
                    <p class={`text-[11px] mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Labores autodetectadas desde los Excels de cada sistema. Defina qué tipos son procesados en la operación y su subclasificación.
                    </p>
                  </div>
                </div>

                <!-- PILLS MÉTRICAS Y ACCIONES POR LOTE -->
                <div class="flex flex-wrap items-center gap-2 text-xs">
                  <span class="px-2 py-0.5 rounded-full font-bold bg-slate-800 text-slate-300 border border-slate-700">
                    Total: {catalogsStore.orderTypes.length}
                  </span>
                  <span class="px-2 py-0.5 rounded-full font-bold bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                    Activos Operación: {catalogsStore.orderTypes.filter(t => t.is_ense_applicable).length}
                  </span>
                  <span class="px-2 py-0.5 rounded-full font-bold bg-rose-500/15 text-rose-400 border border-rose-500/30">
                    Descartados: {catalogsStore.orderTypes.filter(t => !t.is_ense_applicable).length}
                  </span>
                  <span class="px-2 py-0.5 rounded-full font-bold bg-amber-500/15 text-amber-400 border border-amber-500/30">
                    Sin Asignar: {catalogsStore.orderTypes.filter(t => !t.operation_category).length}
                  </span>

                  {#if appSession.canManageCatOrderTypes && catalogsStore.selectedOrderTypeIds.size > 0}
                    <button
                      type="button"
                      onclick={catalogsStore.handleBatchDeleteOrderTypes}
                      disabled={catalogsStore.isDeletingOrderTypes}
                      class="px-2.5 py-1 rounded-lg font-bold bg-rose-600 hover:bg-rose-500 text-white transition flex items-center gap-1.5 shadow-sm cursor-pointer"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                      Eliminar ({catalogsStore.selectedOrderTypeIds.size})
                    </button>
                  {/if}

                  {#if appSession.canManageCatOrderTypes && catalogsStore.unusedOrderTypesCount > 0}
                    <button
                      type="button"
                      onclick={catalogsStore.handlePurgeUnusedOrderTypes}
                      disabled={catalogsStore.isDeletingOrderTypes}
                      class="px-2.5 py-1 rounded-lg font-medium bg-rose-500/10 hover:bg-rose-500/20 text-rose-400 border border-rose-500/30 transition flex items-center gap-1.5 cursor-pointer"
                      title="Eliminar todas las labores sin órdenes para dejar el catálogo limpio"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                      Limpiar sin OTs ({catalogsStore.unusedOrderTypesCount})
                    </button>
                  {/if}
                </div>
              </div>

              <!-- BARRA DE FILTROS AVANZADOS MULTISISTEMA (ESTILO CENTRO DE CONTROL) -->
              <div class="space-y-2 mb-3">
                <div class="relative w-full">
                  <input 
                    type="text" 
                    bind:value={catalogsStore.orderTypeSearch} 
                    placeholder="Buscar por labor, tipo unificado, subclasificación..." 
                    class={`w-full h-8 pl-8 pr-7 text-xs rounded-full border transition-colors outline-none ${
                      appSession.isDarkMode
                        ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                        : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                    }`}
                  />
                  <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                  {#if catalogsStore.orderTypeSearch}
                    <button
                      type="button"
                      onclick={() => (catalogsStore.orderTypeSearch = '')}
                      aria-label="Limpiar búsqueda"
                      class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                    >
                      ✕
                    </button>
                  {/if}
                </div>

                <div class={`flex flex-wrap items-center gap-1.5 pt-2 border-t ${appSession.isDarkMode ? 'border-white/[0.05]' : 'border-slate-200/80'}`}>
                  <SmartFilterDropdown
                    label="Sistema"
                    items={catalogsStore.orderTypeSystemOptions}
                    bind:selected={catalogsStore.orderTypeSystemFilter}
                    bind:mode={catalogsStore.orderTypeSystemMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-56"
                    placeholder="Buscar sistema..."
                    title="Filtrar tipos de orden por sistema de origen (Incluir / Excluir)"
                  />

                  <SmartFilterDropdown
                    label="Subclasificación"
                    allLabel="Todas"
                    items={catalogsStore.orderTypeCategoryOptions}
                    bind:selected={catalogsStore.orderTypeCategoryFilter}
                    bind:mode={catalogsStore.orderTypeCategoryMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-60"
                    placeholder="Buscar categoría JANTRAR..."
                    title="Filtrar por subclasificación JANTRAR (Incluir / Excluir)"
                  />

                  <SmartFilterDropdown
                    label="Estado Operación"
                    items={ORDER_TYPE_ENSE_OPTIONS}
                    bind:selected={catalogsStore.orderTypeEnseFilter}
                    bind:mode={catalogsStore.orderTypeEnseMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-56"
                    placeholder="Buscar estado operativo..."
                    title="Filtrar tipos de orden activos en operación o descartados en Fuera de Área (Incluir / Excluir)"
                  />

                  {#if catalogsStore.orderTypeSearch || catalogsStore.orderTypeSystemFilter.size > 0 || catalogsStore.orderTypeCategoryFilter.size > 0 || catalogsStore.orderTypeEnseFilter.size > 0}
                    <button
                      type="button"
                      onclick={() => {
                        catalogsStore.orderTypeSearch = '';
                        catalogsStore.orderTypeSystemFilter = new Set();
                        catalogsStore.orderTypeSystemMode = 'include';
                        catalogsStore.orderTypeCategoryFilter = new Set();
                        catalogsStore.orderTypeCategoryMode = 'include';
                        catalogsStore.orderTypeEnseFilter = new Set();
                        catalogsStore.orderTypeEnseMode = 'include';
                      }}
                      class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                        appSession.isDarkMode
                          ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                          : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                      }`}
                    >
                      Limpiar
                    </button>
                  {/if}
                </div>
              </div>

              <datalist id="ordexa-unified-type-options">
                {#each catalogsStore.unifiedTypeSuggestions as suggestion}
                  <option value={suggestion}></option>
                {/each}
              </datalist>

              <!-- TABLA DE LABORES -->
              <div class="max-h-[500px] overflow-auto border border-slate-700/60 rounded-md">
                <table class="w-full text-left text-xs border-collapse">
                  <thead class="sticky top-0 z-10">
                    <tr class={`border-b font-semibold ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                      {#if appSession.canManageCatOrderTypes}
                        <th class="p-2.5 w-8 text-center">
                          <input
                            type="checkbox"
                            checked={catalogsStore.isAllEligibleOrderTypesSelected}
                            onchange={catalogsStore.toggleSelectAllOrderTypes}
                            class="rounded text-[#0080FF] focus:ring-0 cursor-pointer"
                            title="Seleccionar todas las labores sin órdenes de trabajo"
                          />
                        </th>
                      {/if}
                      <th class="p-2.5">Labor / Tipo de Orden en Archivo</th>
                      <th class="p-2.5">Sistema(s) Origen</th>
                      <th class="p-2.5 text-center">Órdenes OT</th>
                      <th class="p-2.5">Filtro Ingestión Operativa</th>
                      <th class="p-2.5">Subclasificación Operativa</th>
                      <th class="p-2.5" title="Agrupa múltiples nombres de sistemas externos bajo un único tipo consolidado en ORDEXA (ej. Sin Internet)">
                        Tipo Unificado ORDEXA
                      </th>
                      {#if appSession.canManageCatOrderTypes}
                        <th class="p-2.5 text-right">Acciones</th>
                      {/if}
                    </tr>
                  </thead>
                  <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-200 text-slate-800'}`}>
                    {#if catalogsStore.filteredOrderTypesForAdmin.length === 0}
                      <tr>
                        <td colspan={appSession.canManageCatOrderTypes ? 8 : 6} class="p-8 text-center text-slate-400">
                          No se encontraron tipos de orden con los criterios de búsqueda aplicados.
                        </td>
                      </tr>
                    {:else}
                      {#each catalogsStore.filteredOrderTypesForAdmin as ot}
                        <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-50'}`}>
                          {#if appSession.canManageCatOrderTypes}
                            <td class="p-2.5 text-center">
                              <input
                                type="checkbox"
                                checked={catalogsStore.selectedOrderTypeIds.has(ot.id)}
                                disabled={(ot.orders_count || 0) > 0}
                                onchange={() => catalogsStore.toggleSelectOrderType(ot.id)}
                                class="rounded text-[#0080FF] focus:ring-0 cursor-pointer disabled:opacity-20 disabled:cursor-not-allowed"
                                title={(ot.orders_count || 0) > 0 ? 'Tiene órdenes de trabajo activas' : 'Seleccionar para eliminar'}
                              />
                            </td>
                          {/if}
                          <td class="p-2.5 font-bold font-mono text-slate-200">
                            {ot.name}
                          </td>
                          <td class="p-2.5">
                            <div class="flex flex-wrap gap-1">
                              {#each (ot.source_systems || 'JIREH').split(',') as sys}
                                {@const s = sys.trim().toUpperCase()}
                                <span data-system-badge="true" class={`px-2.5 py-0.5 rounded-full text-[10px] font-semibold whitespace-nowrap ${getSystemBadgeClass(s)}`}>
                                  {s}
                                </span>
                              {/each}
                            </div>
                          </td>
                          <td class="p-2.5 text-center font-mono">
                            <span class={`px-2 py-0.5 rounded-full text-[11px] font-semibold ${
                              (ot.orders_count || 0) > 0 ? 'bg-[#0080FF]/15 text-[#0080FF]' : 'text-slate-500'
                            }`}>
                              {ot.orders_count || 0}
                            </span>
                          </td>
                          <td class="p-2.5">
                            {#if ot.is_ense_applicable}
                              <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-bold bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
                                <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
                                Activo Operación
                              </span>
                            {:else}
                              <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-bold bg-rose-500/10 text-rose-400 border border-rose-500/20">
                                <span class="w-1.5 h-1.5 rounded-full bg-rose-400"></span>
                                Descartado (Fuera de Área)
                              </span>
                            {/if}
                          </td>
                          <td class="p-2.5">
                            <div class="flex items-center gap-2">
                              <select
                                value={ot.operation_category || 'SIN_CATEGORIA'}
                                disabled={!appSession.canManageCatOrderTypes || catalogsStore.updatingCategoryTypeId === ot.id}
                                onchange={(e) => catalogsStore.handleCategoryChange(ot, (e.currentTarget as HTMLSelectElement).value)}
                                class={`px-2 py-1 text-xs rounded border font-medium transition-colors ${appSession.canManageCatOrderTypes ? 'cursor-pointer' : 'opacity-75 cursor-not-allowed'} ${
                                  appSession.isDarkMode 
                                    ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF]' 
                                    : 'bg-white border-slate-300 text-slate-800 focus:border-[#0080FF]'
                                }`}
                              >
                                <option value="SIN_CATEGORIA">(Sin Subclasificar)</option>
                                {#each catalogsStore.subcategories as subcat}
                                  <option value={subcat.code}>{subcat.name}</option>
                                {/each}
                              </select>
                              {#if ot.operation_category}
                                {@const color = sanitizeHexColor(catalogsStore.getCategoryColor(ot.operation_category), '#0080FF')}
                                <span 
                                  class="px-2 py-0.5 rounded text-[10px] font-bold border flex items-center gap-1"
                                  style="background-color: {color}15; color: {color}; border-color: {color}40;"
                                >
                                  <span class="w-1.5 h-1.5 rounded-full" style="background-color: {color};"></span>
                                  {catalogsStore.getCategoryLabel(ot.operation_category)}
                                </span>
                              {:else}
                                <span class="px-2 py-0.5 rounded text-[10px] font-medium border bg-amber-500/10 text-amber-400 border-amber-500/20">
                                  Sin Asignar
                                </span>
                              {/if}
                              {#if catalogsStore.updatingCategoryTypeId === ot.id}
                                <span class="text-[10px] text-sky-400 animate-pulse font-bold">Guardando...</span>
                              {/if}
                            </div>
                          </td>
                          <td class="p-2.5">
                            <div class="flex items-center gap-1.5 min-w-[205px]">
                              <input
                                type="text"
                                list="ordexa-unified-type-options"
                                maxlength="120"
                                disabled={!appSession.canManageCatOrderTypes || catalogsStore.updatingUnifiedTypeId === ot.id}
                                value={catalogsStore.unifiedTypeDrafts[ot.id] ?? ot.unified_type_name ?? ''}
                                placeholder={appSession.canManageCatOrderTypes ? 'Sin agrupar (usa origen)' : '—'}
                                oninput={(e) => catalogsStore.setUnifiedTypeDraft(ot.id, (e.currentTarget as HTMLInputElement).value)}
                                onblur={(e) => void catalogsStore.handleSaveUnifiedType(ot, (e.currentTarget as HTMLInputElement).value)}
                                onkeydown={(e) => {
                                  if (e.key === 'Enter') {
                                    e.preventDefault();
                                    (e.currentTarget as HTMLInputElement).blur();
                                  }
                                }}
                                title={appSession.canManageCatOrderTypes ? 'Asigna un nombre consolidado en ORDEXA para agrupar labores equivalentes (Enter o clic fuera para guardar)' : 'Solo vista'}
                                class={`w-44 px-2 py-1 text-xs rounded border transition-colors ${!appSession.canManageCatOrderTypes ? 'opacity-75 cursor-not-allowed' : ''} ${
                                  appSession.isDarkMode
                                    ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
                                    : 'bg-white border-slate-300 text-slate-800 placeholder-slate-400 focus:border-[#0080FF]'
                                }`}
                              />
                              {#if appSession.canManageCatOrderTypes && ot.unified_type_name}
                                <button
                                  type="button"
                                  disabled={catalogsStore.updatingUnifiedTypeId === ot.id}
                                  onclick={() => void catalogsStore.handleSaveUnifiedType(ot, '')}
                                  title="Quitar agrupación unificada"
                                  class="px-1.5 py-0.5 rounded text-[11px] font-bold text-slate-400 hover:text-rose-400 hover:bg-rose-500/10 cursor-pointer"
                                >
                                  ×
                                </button>
                              {/if}
                              {#if catalogsStore.updatingUnifiedTypeId === ot.id}
                                <span class="text-[10px] text-sky-400 animate-pulse font-bold">...</span>
                              {/if}
                            </div>
                          </td>
                          {#if appSession.canManageCatOrderTypes}
                            <td class="p-2.5 text-right">
                              <div class="flex items-center justify-end gap-1.5">
                                <button 
                                  disabled={catalogsStore.updatingTypeId === ot.id}
                                  onclick={() => catalogsStore.handleToggleOrderType(ot)}
                                  class={`px-2.5 py-1 rounded text-[11px] font-medium transition-colors ${
                                    ot.is_ense_applicable 
                                      ? 'bg-rose-600/80 hover:bg-rose-600 text-white' 
                                      : 'bg-emerald-600/80 hover:bg-emerald-600 text-white'
                                  }`}
                                >
                                  {catalogsStore.updatingTypeId === ot.id ? '...' : ot.is_ense_applicable ? 'Excluir' : 'Habilitar'}
                                </button>
                                {#if (ot.orders_count || 0) === 0}
                                  <button
                                    type="button"
                                    onclick={() => catalogsStore.handleDeleteSingleOrderType(ot)}
                                    class="p-1 text-slate-400 hover:text-rose-400 rounded hover:bg-rose-500/10 transition cursor-pointer"
                                    title="Eliminar labor sin órdenes"
                                  >
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                  </button>
                                {:else}
                                  <span class="p-1 text-slate-600 opacity-30 cursor-not-allowed" title="No se puede eliminar: tiene órdenes activas">
                                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                  </span>
                                {/if}
                              </div>
                            </td>
                          {/if}
                        </tr>
                      {/each}
                    {/if}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
          {/if}

        <!-- GOBERNANZA: HOMOLOGACIÓN TERRITORIAL (SECTORES Y COLONIAS) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'colonia_mappings'}
          <div class="space-y-4">
            
            <!-- PANEL 1: CATÁLOGO MAESTRO DE SECTORES TERRITORIALES (PROPIOS DE JANTRAR) -->
            <div class={`border rounded-xl p-4 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-3 pb-3 border-b border-slate-700/60">
                <div class="flex items-center gap-2.5">
                  <div class="w-8 h-8 rounded-lg bg-[#0080FF]/10 border border-[#0080FF]/30 flex items-center justify-center text-[#0080FF]">
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 20l-5.447-2.724A1 1 0 013 16.382V5.618a1 1 0 011.447-.894L9 7m0 13l6-3m-6 3V7m6 10l4.553 2.276A1 1 0 0021 18.382V7.618a1 1 0 00-.553-.894L15 4m0 13V4m0 0L9 7"/></svg>
                  </div>
                  <div>
                    <div class="flex items-center gap-2">
                      <h2 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        Catálogo Maestro de Sectores Territoriales (JANTRAR)
                      </h2>
                      <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/30">
                        {catalogsStore.sectors.length} Registrados
                      </span>
                    </div>
                    <p class={`text-[11px] mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Crea y administra tus sectorizaciones operativas por Base oficial para vincular barrios y colonias detectados en los sistemas de origen.
                    </p>
                  </div>
                </div>

                {#if appSession.canEditCoverageMap}
                  <button
                    type="button"
                    onclick={() => catalogsStore.isSectorFormCollapsed = !catalogsStore.isSectorFormCollapsed}
                    class={`px-3 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 transition-all shadow-sm ${
                      !catalogsStore.isSectorFormCollapsed 
                        ? 'bg-slate-700 hover:bg-slate-600 text-slate-200' 
                        : 'bg-[#0080FF] hover:bg-[#0080FF]/90 text-white'
                    }`}
                  >
                    {#if catalogsStore.isSectorFormCollapsed}
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                      <span>+ Registrar Sector</span>
                    {:else}
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                      <span>Cerrar Formulario</span>
                    {/if}
                  </button>
                {/if}
              </div>

              <!-- FORMULARIO CREAR SECTOR -->
              {#if appSession.canEditCoverageMap && !catalogsStore.isSectorFormCollapsed}
                <div class={`p-3 rounded-lg border mb-4 transition-all ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="grid grid-cols-1 md:grid-cols-5 gap-2.5 text-xs">
                    <div>
                      <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="sec-base-modal">
                        Base / Sucursal <span class="text-rose-400">*</span>
                      </label>
                      <select 
                        id="sec-base-modal"
                        bind:value={catalogsStore.newSectorBaseId}
                        required
                        class={`w-full px-2.5 py-1.5 rounded-lg border font-semibold text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                      >
                        <option value="" disabled>-- Selecciona Base --</option>
                        {#each catalogsStore.bases as b}
                          <option value={b.id}>{b.name} ({b.code})</option>
                        {/each}
                      </select>
                    </div>
                    <div class="md:col-span-2">
                      <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="sec-name-modal">
                        Nombre del Sector <span class="text-rose-400">*</span>
                      </label>
                      <input 
                        id="sec-name-modal"
                        type="text"
                        bind:value={catalogsStore.newSectorName}
                        placeholder="Ej: SECTOR 1 - COFRADIA / SECTOR NORTE"
                        class={`w-full px-2.5 py-1.5 rounded-lg border uppercase text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                      />
                    </div>
                    <div>
                      <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="sec-code-modal">
                        Código / Id (Opcional)
                      </label>
                      <input 
                        id="sec-code-modal"
                        type="text"
                        bind:value={catalogsStore.newSectorCode}
                        placeholder="Ej: SEC-01"
                        class={`w-full px-2.5 py-1.5 rounded-lg border uppercase font-mono text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                      />
                    </div>
                    <div>
                      <label class="block font-semibold mb-1 text-slate-300 text-[11px]" for="sec-desc-modal">
                        Descripción (Opcional)
                      </label>
                      <input 
                        id="sec-desc-modal"
                        type="text"
                        bind:value={catalogsStore.newSectorDescription}
                        placeholder="Ej: Cobertura zona norte"
                        class={`w-full px-2.5 py-1.5 rounded-lg border text-xs ${appSession.isDarkMode ? 'bg-[#0a0f1d] border-slate-700 text-white' : 'bg-white border-slate-300'}`}
                      />
                    </div>
                  </div>

                  <div class="mt-2.5 flex justify-end gap-2">
                    <button
                      type="button"
                      onclick={() => catalogsStore.isSectorFormCollapsed = true}
                      class="px-3 py-1.5 text-xs rounded border border-slate-700 hover:bg-slate-800 text-slate-300"
                    >
                      Cancelar
                    </button>
                    <button
                      type="button"
                      onclick={catalogsStore.handleCreateSector}
                      disabled={catalogsStore.isSavingSector || !catalogsStore.newSectorName.trim() || !catalogsStore.newSectorBaseId}
                      class="px-3.5 py-1.5 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 disabled:cursor-not-allowed text-white text-xs font-bold rounded-lg shadow-sm transition-all flex items-center gap-1.5 cursor-pointer active:scale-95"
                    >
                      {#if catalogsStore.isSavingSector}
                        <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
                        <span>Guardando...</span>
                      {:else}
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                        <span>Agregar Sector</span>
                      {/if}
                    </button>
                  </div>
                </div>
              {/if}

              <!-- BARRA DE HERRAMIENTAS Y VISTAS COMPACTAS -->
              <div class="flex flex-wrap items-center justify-between gap-2.5 mb-3">
                <div class="flex flex-wrap items-center gap-1.5 w-full sm:w-auto sm:flex-1 min-w-0 sm:max-w-xl">
                  <div class="relative flex-1 min-w-[180px]">
                    <svg class="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-slate-400 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
                    </svg>
                    <input 
                      type="text"
                      bind:value={catalogsStore.sectorSearchQuery}
                      placeholder="Buscar sector por nombre o código..."
                      class={`w-full h-8 pl-8 pr-7 rounded-full border text-xs outline-none transition-colors ${
                        appSession.isDarkMode
                          ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                          : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                      }`}
                    />
                    {#if catalogsStore.sectorSearchQuery}
                      <button
                        type="button"
                        onclick={() => (catalogsStore.sectorSearchQuery = '')}
                        aria-label="Limpiar búsqueda"
                        class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                      >
                        ✕
                      </button>
                    {/if}
                  </div>
                  {#if catalogsStore.sectorSearchQuery.trim()}
                    <button 
                      type="button" 
                      onclick={() => catalogsStore.sectorSearchQuery = ''} 
                      class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                        appSession.isDarkMode
                          ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                          : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                      }`}
                    >
                      Limpiar
                    </button>
                  {/if}

                  <SmartFilterDropdown
                    label="Bases"
                    allLabel={`Todas (${catalogsStore.bases.length})`}
                    items={catalogsStore.baseIdFilterOptions}
                    bind:selected={catalogsStore.sectorBaseFilter}
                    bind:mode={catalogsStore.sectorBaseFilterMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-60"
                    placeholder="Buscar base..."
                    title="Filtrar sectores por base (Incluir / Excluir)"
                  />
                </div>

                <div class="flex items-center gap-2">
                  <span class="text-xs text-slate-400 font-medium">
                    Mostrando <strong class="text-white font-mono">{catalogsStore.filteredSectors.length}</strong> de {catalogsStore.sectors.length} sectores
                  </span>

                  <div class="flex items-center rounded-lg border border-slate-700/80 bg-slate-900/40 p-0.5">
                    <button
                      type="button"
                      onclick={() => catalogsStore.sectorViewMode = 'grid'}
                      class={`p-1 rounded text-xs font-semibold flex items-center gap-1 transition ${
                        catalogsStore.sectorViewMode === 'grid' ? 'bg-[#0080FF] text-white shadow-sm' : 'text-slate-400 hover:text-white'
                      }`}
                      title="Vista en tarjetas compactas"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2V6zM14 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2V6zM4 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2v-2zM14 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2v-2z"/></svg>
                    </button>
                    <button
                      type="button"
                      onclick={() => catalogsStore.sectorViewMode = 'table'}
                      class={`p-1 rounded text-xs font-semibold flex items-center gap-1 transition ${
                        catalogsStore.sectorViewMode === 'table' ? 'bg-[#0080FF] text-white shadow-sm' : 'text-slate-400 hover:text-white'
                      }`}
                      title="Vista en tabla de alta densidad"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
                    </button>
                  </div>
                </div>
              </div>

              <!-- CONTENIDO: GRID O TABLA COMPACTA -->
              {#if catalogsStore.filteredSectors.length === 0}
                <EmptyState
                  isDarkMode={appSession.isDarkMode}
                  paddingClass="p-6"
                  message="No se encontraron sectores territoriales con los filtros seleccionados."
                />
              {:else if catalogsStore.sectorViewMode === 'grid'}
                <div class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-2.5">
                  {#each catalogsStore.filteredSectors as sec (sec.id)}
                    {@const baseObj = catalogsStore.bases.find(b => b.id === sec.base_id)}
                    <div class={`p-3 rounded-xl border transition-all ${
                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 hover:border-slate-700' : 'bg-white border-slate-200 hover:border-slate-300 shadow-sm'
                    }`}>
                      <div class="flex items-center justify-between gap-1.5 mb-2">
                        <div class="flex items-center gap-1.5 min-w-0">
                          <span class="w-2 h-2 rounded-full bg-sky-400 flex-shrink-0"></span>
                          <span class="font-bold text-xs truncate text-white" title={sec.name}>{sec.name}</span>
                        </div>
                        {#if appSession.canEditCoverageMap}
                          <div class="flex items-center gap-0.5 flex-shrink-0">
                            <button
                              type="button"
                              onclick={() => catalogsStore.openEditSector(sec)}
                              class="p-1 rounded text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
                              title="Editar sector"
                            >
                              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                            </button>
                            <button
                              type="button"
                              onclick={() => catalogsStore.handleDeleteSector(sec)}
                              class="p-1 rounded text-slate-400 hover:text-rose-400 hover:bg-rose-500/10 transition cursor-pointer"
                              title="Eliminar sector"
                            >
                              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                            </button>
                          </div>
                        {/if}
                      </div>

                      <div class="flex items-center justify-between gap-1 mb-2">
                        <span class="px-1.5 py-0.5 rounded text-[10px] font-bold bg-emerald-500/10 text-emerald-400 border border-emerald-500/20 truncate" title={baseObj?.name || 'Base'}>
                          {baseObj?.name || 'Sin Base'} ({baseObj?.code || '---'})
                        </span>
                        {#if sec.code}
                          <span class="font-mono text-[10px] text-slate-400 bg-slate-800/80 px-1 py-0.2 rounded border border-slate-700/60">
                            {sec.code}
                          </span>
                        {/if}
                      </div>

                      <div class="flex items-center justify-between pt-2 border-t border-slate-800/80 text-[10px] text-slate-400 font-mono">
                        <span><strong class="text-emerald-400">{sec.colonias_count ?? 0}</strong> colonias</span>
                        <span>•</span>
                        <span><strong class="text-[#0080FF]">{sec.orders_count ?? 0}</strong> órdenes OT</span>
                      </div>
                    </div>
                  {/each}
                </div>
              {:else}
                <!-- TABLA DE ALTA DENSIDAD -->
                <div class="overflow-x-auto rounded-xl border border-slate-800">
                  <table class="w-full text-left text-xs border-collapse">
                    <thead class={`border-b ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'}`}>
                      <tr>
                        <th class="p-2.5 font-bold">Sector Territorial</th>
                        <th class="p-2.5 font-bold">Base Oficial</th>
                        <th class="p-2.5 font-bold">Código</th>
                        <th class="p-2.5 font-bold text-center">Colonias</th>
                        <th class="p-2.5 font-bold text-center">Órdenes OT</th>
                        <th class="p-2.5 font-bold text-right">Acciones</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-slate-800/60">
                      {#each catalogsStore.filteredSectors as sec (sec.id)}
                        {@const baseObj = catalogsStore.bases.find(b => b.id === sec.base_id)}
                        <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-900/40 text-slate-200' : 'hover:bg-slate-50 text-slate-800'}`}>
                          <td class="p-2.5 font-bold flex items-center gap-2">
                            <span class="w-2 h-2 rounded-full bg-sky-400 flex-shrink-0"></span>
                            <span class="text-white">{sec.name}</span>
                          </td>
                          <td class="p-2.5 text-emerald-400 font-semibold">{baseObj?.name || '---'} ({baseObj?.code || '---'})</td>
                          <td class="p-2.5 font-mono text-slate-400">{sec.code || '---'}</td>
                          <td class="p-2.5 text-center font-mono font-bold text-emerald-400">{sec.colonias_count ?? 0}</td>
                          <td class="p-2.5 text-center font-mono font-bold text-[#0080FF]">{sec.orders_count ?? 0}</td>
                          <td class="p-2.5 text-right">
                            {#if appSession.canEditCoverageMap}
                              <div class="inline-flex items-center gap-1">
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.openEditSector(sec)}
                                  class="p-1 rounded text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
                                  title="Editar sector"
                                >
                                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                                </button>
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.handleDeleteSector(sec)}
                                  class="p-1 rounded text-slate-400 hover:text-rose-400 hover:bg-rose-500/10 transition cursor-pointer"
                                  title="Eliminar sector"
                                >
                                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                </button>
                              </div>
                            {/if}
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>

            <!-- PANEL 2: HOMOLOGACIÓN TERRITORIAL DE COLONIAS -->
            <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-emerald-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                    <span>Homologación Territorial de Colonias vs Sectores</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Asigna barrios y colonias detectados en las órdenes de tus sistemas de origen externos a los Sectores territoriales y Bases correspondientes.
                  </p>
                </div>

                <!-- MÉTRICAS DE COBERTURA -->
                <div class="flex items-center gap-2 text-xs">
                  <span class="px-2.5 py-1 rounded-lg bg-slate-800 text-slate-300 font-mono font-bold">
                    {catalogsStore.jirehColonias.length} Únicas
                  </span>
                  <span class="px-2.5 py-1 rounded-lg bg-emerald-500/15 border border-emerald-500/30 text-emerald-400 font-mono font-bold">
                    {catalogsStore.linkedColoniasCount} Vinculadas
                  </span>
                  {#if catalogsStore.unlinkedColoniasCount > 0}
                    <span class="px-2.5 py-1 rounded-lg bg-amber-500/15 border border-amber-500/30 text-amber-400 font-mono font-bold animate-pulse">
                      {catalogsStore.unlinkedColoniasCount} Sin Sector
                    </span>
                  {/if}
                </div>
              </div>

              <!-- BARRA DE BÚSQUEDA Y FILTROS RÁPIDOS -->
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4">
                <div class="flex flex-wrap items-center gap-1.5">
                  <div class="relative">
                    <input 
                      type="text" 
                      bind:value={catalogsStore.coloniaSearchQuery} 
                      placeholder="Buscar colonia o sector..." 
                      class={`h-8 pl-8 pr-7 text-xs rounded-full border transition-colors w-56 outline-none ${
                        appSession.isDarkMode
                          ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                          : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                      }`}
                    />
                    <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                    {#if catalogsStore.coloniaSearchQuery}
                      <button
                        type="button"
                        onclick={() => (catalogsStore.coloniaSearchQuery = '')}
                        aria-label="Limpiar búsqueda"
                        class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                      >
                        ✕
                      </button>
                    {/if}
                  </div>

                  <!-- Filtro por Sistema -->
                  <SmartFilterDropdown
                    label="Sistema"
                    items={catalogsStore.systemFilterOptions}
                    bind:selected={catalogsStore.coloniaSystemFilter}
                    bind:mode={catalogsStore.coloniaSystemMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-56"
                    placeholder="Buscar sistema..."
                    title="Filtrar colonias por sistema de origen (Incluir / Excluir)"
                  />

                  <!-- BOTONES DE FILTRO RÁPIDO -->
                  <div class={`inline-flex rounded-full border p-0.5 text-xs ${
                    appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'
                  }`}>
                    <button
                      type="button"
                      onclick={() => catalogsStore.coloniaFilterMode = 'all'}
                      class={`px-3 py-1 rounded-full font-medium transition cursor-pointer ${catalogsStore.coloniaFilterMode === 'all' ? 'bg-[#0080FF] text-white font-semibold' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                    >
                      Todas ({catalogsStore.jirehColonias.length})
                    </button>
                    <button
                      type="button"
                      onclick={() => catalogsStore.coloniaFilterMode = 'unlinked'}
                      class={`px-3 py-1 rounded-full font-medium transition cursor-pointer ${catalogsStore.coloniaFilterMode === 'unlinked' ? 'bg-amber-600 text-white font-semibold' : 'text-amber-400 hover:text-amber-300'}`}
                    >
                      Sin Sector ({catalogsStore.unlinkedColoniasCount})
                    </button>
                    <button
                      type="button"
                      onclick={() => catalogsStore.coloniaFilterMode = 'linked'}
                      class={`px-3 py-1 rounded-full font-medium transition cursor-pointer ${catalogsStore.coloniaFilterMode === 'linked' ? 'bg-emerald-600 text-white font-semibold' : 'text-emerald-400 hover:text-emerald-300'}`}
                    >
                      Vinculadas ({catalogsStore.linkedColoniasCount})
                    </button>
                  </div>
                </div>

                <!-- ACCIÓN MASIVA PARA COLONIAS SELECCIONADAS -->
                {#if appSession.canEditGovernanceColonias && catalogsStore.selectedColoniaNames.size > 0}
                  <div class="flex flex-wrap items-center gap-2 bg-sky-500/10 border border-sky-500/30 px-3 py-2 sm:py-1.5 rounded-lg text-xs animate-in fade-in duration-150">
                    <span class="font-bold text-sky-300">
                      {catalogsStore.selectedColoniaNames.size} seleccionadas:
                    </span>
                    <select
                      bind:value={catalogsStore.batchColoniaSectorId}
                      class="w-full sm:w-auto max-w-full min-w-0 bg-slate-900 border border-slate-700 text-white text-xs px-2 py-1 rounded font-semibold"
                    >
                      <option value="" disabled>-- Asignar Sector a Selección --</option>
                      {#each catalogsStore.sectors as sec}
                        <option value={sec.id}>{sec.name} [{sec.base_code || sec.base_name || 'BASE'}]</option>
                      {/each}
                    </select>
                    <button
                      type="button"
                      onclick={catalogsStore.handleBatchLinkColonias}
                      disabled={catalogsStore.isBatchLinkingColonias || !catalogsStore.batchColoniaSectorId}
                      class="px-3 py-1 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold rounded transition cursor-pointer"
                    >
                      {catalogsStore.isBatchLinkingColonias ? 'Aplicando...' : 'Vincular Selección'}
                    </button>
                    <button
                      type="button"
                      onclick={() => catalogsStore.selectedColoniaNames = new Set()}
                      class="text-slate-400 hover:text-white text-xs px-1"
                    >
                      Limpiar
                    </button>
                  </div>
                {/if}
              </div>

              <!-- TABLA DE COLONIAS JIREH -->
              {#if catalogsStore.jirehColoniasLoading}
                <div class="py-12 text-center text-xs text-slate-400">
                  <div class="inline-block animate-spin rounded-full h-6 w-6 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
                  <div>Cargando colonias de sistemas de origen...</div>
                </div>
              {:else if catalogsStore.filteredJirehColonias.length === 0}
                <EmptyState
                  isDarkMode={appSession.isDarkMode}
                  paddingClass="p-8"
                  messageClass="font-medium text-sm"
                  message="No se encontraron colonias con el criterio de búsqueda."
                />
              {:else}
                <div class="max-h-[500px] overflow-auto border border-slate-700/60 rounded-xl">
                  <table class="w-full text-left text-xs border-collapse">
                    <thead class="sticky top-0 z-10">
                      <tr class={`border-b font-semibold ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                        <th class="p-2.5 w-10 text-center">
                          <input
                            type="checkbox"
                            disabled={!appSession.canEditGovernanceColonias}
                            checked={catalogsStore.selectedColoniaNames.size === catalogsStore.filteredJirehColonias.length && catalogsStore.filteredJirehColonias.length > 0}
                            onchange={catalogsStore.toggleSelectAllColonias}
                            class="rounded accent-[#0080FF] cursor-pointer"
                            title="Seleccionar todas las visibles"
                          />
                        </th>
                        <th class="p-2.5">Colonia / Barrio en Sistema de Origen</th>
                        <th class="p-2.5">Sistema(s) de Origen</th>
                        <th class="p-2.5 text-center">Órdenes Activas</th>
                        <th class="p-2.5">Sectorización Vinculada</th>
                        <th class="p-2.5 text-right">Acción</th>
                      </tr>
                    </thead>
                    <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-200 text-slate-800'}`}>
                      {#each catalogsStore.filteredJirehColonias as c}
                        <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-50'}`}>
                          <!-- Checkbox -->
                          <td class="p-2.5 text-center">
                            <input
                              type="checkbox"
                              disabled={!appSession.canEditGovernanceColonias}
                              checked={catalogsStore.selectedColoniaNames.has(c.colonia_name)}
                              onchange={() => catalogsStore.toggleSelectColonia(c.colonia_name)}
                              class="rounded accent-[#0080FF] cursor-pointer"
                            />
                          </td>

                          <!-- Colonia / Barrio -->
                          <td class="p-2.5 font-bold font-mono">
                            <div class="flex items-center gap-2">
                              {#if c.mapping_id}
                                <span class="w-2 h-2 rounded-full bg-emerald-400 flex-shrink-0" title="Vinculada"></span>
                              {:else}
                                <span class="w-2 h-2 rounded-full bg-amber-400 flex-shrink-0 animate-pulse" title="Sin sectorizar"></span>
                              {/if}
                              <span class="text-white text-xs">{c.colonia_name}</span>
                            </div>
                          </td>

                          <!-- Sistema(s) de Origen -->
                          <td class="p-2.5">
                            <div class="flex items-center gap-1.5 flex-wrap">
                              {#each (c.source_systems || 'JIREH').split(',') as sys}
                                <span data-system-badge="true" class={`px-2.5 py-0.5 rounded-full text-[10px] font-semibold whitespace-nowrap ${getSystemBadgeClass(sys)}`}>
                                  {sys.trim()}
                                </span>
                              {/each}
                            </div>
                          </td>

                          <!-- Órdenes -->
                          <td class="p-2.5 text-center">
                            <span class="px-2 py-0.5 rounded text-[11px] font-mono bg-sky-500/10 text-sky-400 font-bold border border-sky-500/20">
                              {c.orders_count} OTs
                            </span>
                          </td>

                          <!-- Sector Asignado -->
                          <td class="p-2.5">
                            {#if c.mapping_id}
                              <div class="flex items-center gap-2 flex-wrap">
                                <span class="px-2.5 py-1 rounded-md text-xs font-semibold bg-emerald-500/15 border border-emerald-500/40 text-emerald-300 flex items-center gap-1.5">
                                  <svg class="w-3.5 h-3.5 text-emerald-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                                  <span>{c.sector_name}</span>
                                  {#if c.sector_code}
                                    <span class="text-[10px] text-emerald-400/70 font-mono">({c.sector_code})</span>
                                  {/if}
                                </span>
                                <span class="text-[10px] font-bold px-2 py-0.5 rounded bg-blue-500/15 text-[#0080FF] border border-blue-500/30 font-mono">
                                  Base: {c.base_code || c.base_name || '---'}
                                </span>
                              </div>
                            {:else}
                              <div class="flex items-center gap-2">
                                <select 
                                  disabled={!appSession.canEditGovernanceColonias}
                                  value={catalogsStore.selectedSectorForColonia[c.colonia_name] || ''}
                                  onchange={(e) => {
                                    catalogsStore.selectedSectorForColonia[c.colonia_name] = (e.currentTarget as HTMLSelectElement).value;
                                  }}
                                  class={`text-xs px-2.5 py-1.5 rounded-lg border min-w-[240px] font-semibold ${
                                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-slate-200' : 'bg-white border-slate-300 text-slate-800'
                                  }`}
                                >
                                  <option value="">-- Selecciona Sectorización --</option>
                                  {#each catalogsStore.sectors as sec}
                                    <option value={sec.id}>{sec.name} [{sec.base_code || sec.base_name || 'BASE'}]</option>
                                  {/each}
                                </select>
                              </div>
                            {/if}
                          </td>

                          <!-- Acciones -->
                          <td class="p-2.5 text-right">
                            {#if appSession.canEditGovernanceColonias}
                              {#if c.mapping_id}
                                <button 
                                  type="button"
                                  onclick={() => catalogsStore.handleUnmapColonia(c.mapping_id!, c.colonia_name)}
                                  class="px-2.5 py-1 rounded text-xs font-medium bg-rose-600/20 hover:bg-rose-600 text-rose-300 hover:text-white border border-rose-500/40 transition-colors cursor-pointer"
                                  title="Desvincular sector de esta colonia"
                                >
                                  Desvincular
                                </button>
                              {:else}
                                <button 
                                  type="button"
                                  disabled={!catalogsStore.selectedSectorForColonia[c.colonia_name]}
                                  onclick={() => {
                                    const sId = catalogsStore.selectedSectorForColonia[c.colonia_name];
                                    if (sId) catalogsStore.handleMapColonia(c.colonia_name, sId);
                                  }}
                                  class="px-3 py-1 rounded text-xs font-bold bg-[#0080FF] hover:bg-[#0070E0] text-white disabled:opacity-40 disabled:cursor-not-allowed transition-all shadow-sm cursor-pointer active:scale-95"
                                >
                                  Vincular
                                </button>
                              {/if}
                            {:else}
                              <span class="text-[11px] text-slate-500">Solo lectura</span>
                            {/if}
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>

          </div>
        {/if}

        <!-- GOBERNANZA: HOMOLOGACIÓN DE ESTADOS DE ORIGEN (ÁMBITO ESTRATÉGICO) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'status_mappings'}
          <div class="space-y-6">

            <!-- PANEL 1: CATÁLOGO DE ESTADOS JANTRAR -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10"/>
                    </svg>
                    <span>1. Catálogo de Estados JANTRAR (Estados Oficiales)</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Crea y administra los estados oficiales de la empresa. Cada estado se vincula a una pestaña operativa de la Mesa de Control (Abiertas, OT Ejecutadas o Anuladas).
                  </p>
                </div>

                <button
                  type="button"
                  onclick={catalogsStore.loadJantrarStatuses}
                  disabled={catalogsStore.jantrarStatusesLoading}
                  class="px-3 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition flex items-center gap-1.5 cursor-pointer active:scale-95"
                  title="Actualizar listado de estados JANTRAR"
                >
                  <svg class={`w-3.5 h-3.5 ${catalogsStore.jantrarStatusesLoading ? 'animate-spin text-[#0080FF]' : 'text-slate-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                  <span>{catalogsStore.jantrarStatusesLoading ? 'Cargando...' : 'Refrescar'}</span>
                </button>
              </div>

              <!-- FORMULARIO CREAR ESTADO JANTRAR -->
              {#if appSession.canManageGovernance}
                <form 
                  onsubmit={(e) => { e.preventDefault(); catalogsStore.handleCreateJantrarStatus(); }} 
                  class={`p-4 rounded-xl border mb-5 ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}
                >
                <div class="text-xs font-bold text-slate-300 mb-2.5 flex items-center gap-1.5">
                  <svg class="w-4 h-4 text-emerald-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                  <span>Nuevo Estado Oficial JANTRAR</span>
                </div>
                <div class="grid grid-cols-1 md:grid-cols-12 gap-3 items-end">
                  <div class="md:col-span-4">
                    <label for="new-jantrar-status-name" class="block text-[11px] font-semibold text-slate-400 mb-1">Nombre del Estado *</label>
                    <input
                      id="new-jantrar-status-name"
                      type="text"
                      bind:value={catalogsStore.newJantrarStatusName}
                      placeholder="Ej. Control de Calidad, En Proceso..."
                      class={`w-full px-3 py-1.5 text-xs rounded-lg border font-semibold ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white placeholder-slate-500' : 'bg-white border-slate-300 text-slate-800'}`}
                      required
                    />
                  </div>

                  <div class="md:col-span-3">
                    <label for="new-jantrar-status-tab" class="block text-[11px] font-semibold text-slate-400 mb-1">Pestaña Operativa de MCT *</label>
                    <select
                      id="new-jantrar-status-tab"
                      bind:value={catalogsStore.newJantrarStatusTab}
                      class={`w-full px-3 py-1.5 text-xs rounded-lg border font-semibold ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-800'}`}
                    >
                      <option value="ABIERTA">Pestaña Abiertas / En Gestión</option>
                      <option value="EJECUTADA">Pestaña OT Ejecutada (Finalizadas)</option>
                      <option value="ANULADA">Pestaña Anuladas</option>
                    </select>
                  </div>

                  <div class="md:col-span-2">
                    <label for="new-jantrar-status-color" class="block text-[11px] font-semibold text-slate-400 mb-1">Color Identificador</label>
                    <div class="flex items-center gap-2">
                      <input
                        id="new-jantrar-status-color"
                        type="color"
                        bind:value={catalogsStore.newJantrarStatusColor}
                        class="w-8 h-8 rounded border border-slate-700 bg-transparent cursor-pointer p-0.5"
                      />
                      <span class="text-xs font-mono text-slate-300 uppercase">{catalogsStore.newJantrarStatusColor}</span>
                    </div>
                  </div>

                  <div class="md:col-span-3 flex justify-end">
                    <button
                      type="submit"
                      disabled={catalogsStore.isCreatingJantrarStatus || !catalogsStore.newJantrarStatusName.trim()}
                      class="w-full px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold transition flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed shadow-sm active:scale-95"
                    >
                      <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                      <span>{catalogsStore.isCreatingJantrarStatus ? 'Guardando...' : 'Crear Estado JANTRAR'}</span>
                    </button>
                  </div>
                </div>
              </form>
              {/if}

              <!-- TABLA DE ESTADOS JANTRAR -->
              {#if catalogsStore.jantrarStatusesLoading}
                <div class="py-6 text-center text-xs text-slate-400">
                  <div class="inline-block animate-spin rounded-full h-5 w-5 border-2 border-[#0080FF] border-t-transparent mb-1"></div>
                  <div>Cargando estados JANTRAR...</div>
                </div>
              {:else if catalogsStore.jantrarStatuses.length === 0}
                <div class="p-6 text-center rounded-xl border border-dashed border-slate-800 text-slate-500 text-xs">
                  No se han definido estados de JANTRAR.
                </div>
              {:else}
                <div class="overflow-x-auto rounded-xl border border-slate-800">
                  <table class="w-full text-left text-xs border-collapse">
                    <thead>
                      <tr class="bg-slate-900/90 text-slate-400 border-b border-slate-800">
                        <th class="py-2.5 px-4 font-semibold">Estado Oficial JANTRAR</th>
                        <th class="py-2.5 px-4 font-semibold">Pestaña Destino en MCT</th>
                        <th class="py-2.5 px-4 font-semibold text-center">Estados de Origen Mapeados</th>
                        <th class="py-2.5 px-4 font-semibold text-center">Órdenes Asociadas</th>
                        <th class="py-2.5 px-4 font-semibold text-right">Acción</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-slate-800/60">
                      {#each catalogsStore.jantrarStatuses as js}
                        <tr class={`transition-colors ${catalogsStore.editingJantrarStatusId === js.id ? 'bg-blue-950/20' : 'hover:bg-slate-900/40'}`}>
                          {#if catalogsStore.editingJantrarStatusId === js.id}
                            <!-- MODO EDICIÓN -->
                            <td class="py-2.5 px-4">
                              <div class="flex items-center gap-2">
                                <input
                                  type="color"
                                  bind:value={catalogsStore.editJantrarStatusColor}
                                  class="w-7 h-7 rounded border border-slate-700 bg-transparent cursor-pointer p-0.5 flex-shrink-0"
                                  title="Cambiar color del estado"
                                />
                                <input
                                  type="text"
                                  bind:value={catalogsStore.editJantrarStatusName}
                                  placeholder="Nombre del estado..."
                                  class={`px-2.5 py-1 text-xs rounded-lg border font-semibold w-full max-w-[220px] ${
                                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-800'
                                  }`}
                                  required
                                />
                              </div>
                            </td>
                            <td class="py-2.5 px-4">
                              <select
                                bind:value={catalogsStore.editJantrarStatusTab}
                                class={`px-2.5 py-1 text-xs rounded-lg border font-semibold ${
                                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-800'
                                }`}
                              >
                                <option value="ABIERTA">Pestaña Abiertas</option>
                                <option value="EJECUTADA">Pestaña OT Ejecutada</option>
                                <option value="ANULADA">Pestaña Anuladas</option>
                              </select>
                            </td>
                            <td class="py-2.5 px-4 text-center font-mono text-slate-400">
                              {js.mapped_external_statuses_count || 0}
                            </td>
                            <td class="py-2.5 px-4 text-center font-mono text-slate-400">
                              {js.orders_count || 0} OTs
                            </td>
                            <td class="py-2.5 px-4 text-right">
                              <div class="flex items-center justify-end gap-1.5">
                                <button
                                  type="button"
                                  disabled={catalogsStore.isUpdatingJantrarStatus || !catalogsStore.editJantrarStatusName.trim()}
                                  onclick={() => catalogsStore.handleSaveEditJantrarStatus(js.id)}
                                  class="px-3 py-1 rounded text-xs font-bold bg-[#0080FF] hover:bg-[#0070E0] text-white transition active:scale-95 disabled:opacity-40 cursor-pointer shadow-sm"
                                >
                                  {catalogsStore.isUpdatingJantrarStatus ? '...' : 'Guardar'}
                                </button>
                                <button
                                  type="button"
                                  onclick={catalogsStore.cancelEditJantrarStatus}
                                  class="px-2.5 py-1 rounded text-xs text-slate-400 hover:text-white transition cursor-pointer"
                                >
                                  Cancelar
                                </button>
                              </div>
                            </td>
                          {:else}
                            <!-- MODO VISUALIZACIÓN NORMAL -->
                            <td class="py-2.5 px-4">
                              <span 
                                class="px-2.5 py-1 rounded-md text-xs font-bold inline-flex items-center gap-1.5 border font-mono"
                                style={getDynamicBadgeStyle(js.color_hex)}
                              >
                                <span class="w-2 h-2 rounded-full" style={`background-color: ${sanitizeHexColor(js.color_hex, '#0080FF')}`}></span>
                                <span>{js.name}</span>
                              </span>
                              {#if js.is_system}
                                <span class="ml-2 text-[10px] text-slate-500 font-mono">[Sistema]</span>
                              {/if}
                            </td>
                            <td class="py-2.5 px-4">
                              {#if js.target_tab === 'ABIERTA'}
                                <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-amber-500/15 border border-amber-500/30 text-amber-300">
                                  Pestaña Abiertas
                                </span>
                              {:else if js.target_tab === 'EJECUTADA'}
                                <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-emerald-500/15 border border-emerald-500/30 text-emerald-300">
                                  Pestaña OT Ejecutada
                                </span>
                              {:else}
                                <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-rose-500/15 border border-rose-500/30 text-rose-300">
                                  Pestaña Anuladas
                                </span>
                              {/if}
                            </td>
                            <td class="py-2.5 px-4 text-center font-mono text-slate-300 font-semibold">
                              {js.mapped_external_statuses_count || 0}
                            </td>
                            <td class="py-2.5 px-4 text-center font-mono text-slate-300 font-semibold">
                              {js.orders_count || 0} OTs
                            </td>
                            <td class="py-2.5 px-4 text-right">
                              {#if appSession.canManageGovernance}
                                {#if !js.is_system}
                                  <div class="flex items-center justify-end gap-2">
                                    <button
                                      type="button"
                                      onclick={() => catalogsStore.startEditJantrarStatus(js)}
                                      class="text-xs text-[#0080FF] hover:text-sky-300 px-2 py-1 rounded hover:bg-blue-500/15 transition cursor-pointer font-medium"
                                      title="Modificar nombre, color o pestaña de este estado"
                                    >
                                      Editar
                                    </button>
                                    <button
                                      type="button"
                                      onclick={() => catalogsStore.handleDeleteJantrarStatus(js)}
                                      class="text-xs text-rose-400 hover:text-rose-300 px-2 py-1 rounded hover:bg-rose-500/15 transition cursor-pointer font-medium"
                                      title="Eliminar estado JANTRAR"
                                    >
                                      Eliminar
                                    </button>
                                  </div>
                                {:else}
                                  <span class="text-[11px] text-slate-500 italic">Sistema (Fijo)</span>
                                {/if}
                              {:else}
                                <span class="text-[11px] text-slate-500">{js.is_system ? 'Sistema (Fijo)' : 'Solo lectura'}</span>
                              {/if}
                            </td>
                          {/if}
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>

            <!-- PANEL 2: HOMOLOGACIÓN DE ESTADOS DE ARCHIVOS DE ORIGEN -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <!-- HEADER SECCIÓN -->
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-6 9l2 2 4-4"/>
                    </svg>
                    <span>2. Homologación de Estados Detectados en Archivos de Origen</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Vincula los estados detectados en los archivos de los sistemas de origen con los Estados Oficiales JANTRAR definidos arriba.
                  </p>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onclick={catalogsStore.loadStatusMappings}
                    disabled={catalogsStore.statusMappingsLoading}
                    class="px-3 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition flex items-center gap-1.5 cursor-pointer active:scale-95"
                    title="Actualizar listado de estados detectados"
                  >
                    <svg class={`w-3.5 h-3.5 ${catalogsStore.statusMappingsLoading ? 'animate-spin text-[#0080FF]' : 'text-slate-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                    <span>{catalogsStore.statusMappingsLoading ? 'Cargando...' : 'Refrescar'}</span>
                  </button>

                  {#if catalogsStore.unlinkedStatusMappingsCount > 0}
                    <span class="text-xs px-3 py-1 rounded-full bg-amber-500/20 text-amber-400 border border-amber-500/30 font-mono font-bold animate-pulse">
                      {catalogsStore.unlinkedStatusMappingsCount} por vincular
                    </span>
                  {:else}
                    <span class="text-xs px-3 py-1 rounded-full bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 font-mono font-bold flex items-center gap-1.5">
                      <span class="w-2 h-2 rounded-full bg-emerald-400"></span>
                      Todos Vinculados ({catalogsStore.statusMappings.length})
                    </span>
                  {/if}

                  {#if appSession.canManageGovernance}
                    <button
                      type="button"
                      onclick={catalogsStore.handlePurgeUnusedStatusMappings}
                      disabled={catalogsStore.isPurgingStatusMappings}
                      class="px-3 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition flex items-center gap-1.5 cursor-pointer active:scale-95"
                      title="Eliminar estados detectados con 0 órdenes asociadas"
                    >
                      <svg class="w-3.5 h-3.5 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                      <span>Depurar Obsoletos (0 OTs)</span>
                    </button>
                  {/if}
                </div>
              </div>

              <!-- BARRA DE FILTROS Y BÚSQUEDA -->
              <div class={`p-3 rounded-xl border mb-4 flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'}`}>
                <div class="flex flex-wrap items-center gap-1.5">
                  <div class="relative">
                    <input
                      type="text"
                      bind:value={catalogsStore.statusMappingSearch}
                      placeholder="Buscar estado de origen..."
                      class={`h-8 pl-8 pr-7 text-xs rounded-full border transition-colors w-56 outline-none ${
                        appSession.isDarkMode
                          ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                          : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                      }`}
                    />
                    <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                    {#if catalogsStore.statusMappingSearch}
                      <button
                        type="button"
                        onclick={() => (catalogsStore.statusMappingSearch = '')}
                        aria-label="Limpiar búsqueda"
                        class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                      >
                        ✕
                      </button>
                    {/if}
                  </div>

                  <SmartFilterDropdown
                    label="Sistema"
                    items={catalogsStore.systemFilterOptions}
                    bind:selected={catalogsStore.statusMappingSystemFilter}
                    bind:mode={catalogsStore.statusMappingSystemMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-56"
                    placeholder="Buscar sistema..."
                    title="Filtrar estados externos por sistema de origen (Incluir / Excluir)"
                  />

                  <SmartFilterDropdown
                    label="Estado"
                    items={getMappingStatusFilterOptions(catalogsStore.unlinkedStatusMappingsCount, catalogsStore.linkedStatusMappingsCount)}
                    bind:selected={catalogsStore.statusMappingFilter}
                    bind:mode={catalogsStore.statusMappingStatusMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-56"
                    placeholder="Buscar estado de vinculación..."
                    title="Filtrar estados por vinculación JANTRAR (Incluir / Excluir)"
                  />
                </div>

                {#if catalogsStore.statusMappingSearch || catalogsStore.statusMappingSystemFilter.size > 0 || catalogsStore.statusMappingFilter.size > 0}
                  <button
                    type="button"
                    onclick={() => {
                      catalogsStore.statusMappingSearch = '';
                      catalogsStore.statusMappingSystemFilter = new Set();
                      catalogsStore.statusMappingSystemMode = 'include';
                      catalogsStore.statusMappingFilter = new Set();
                      catalogsStore.statusMappingStatusMode = 'include';
                    }}
                    class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                        : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                    }`}
                  >
                    Limpiar
                  </button>
                {/if}
              </div>

              <!-- TABLA DE HOMOLOGACIÓN DE ESTADOS -->
              {#if catalogsStore.statusMappingsLoading}
                <div class="py-12 text-center text-xs text-slate-400">
                  <div class="inline-block animate-spin rounded-full h-6 w-6 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
                  <div>Cargando estados de sistemas de origen...</div>
                </div>
              {:else if catalogsStore.filteredStatusMappings.length === 0}
                <EmptyState
                  isDarkMode={appSession.isDarkMode}
                  paddingClass="p-8"
                  message="No se encontraron estados de origen con los filtros aplicados."
                />
              {:else}
                <div class="overflow-x-auto rounded-xl border border-slate-800">
                  <table class="w-full text-left text-xs border-collapse">
                    <thead>
                      <tr class="bg-slate-900/90 text-slate-400 border-b border-slate-800">
                        <th class="py-2.5 px-4 font-semibold">Estado en Archivo de Origen</th>
                        <th class="py-2.5 px-4 font-semibold">Sistema de Origen</th>
                        <th class="py-2.5 px-4 font-semibold">Órdenes Detectadas</th>
                        <th class="py-2.5 px-4 font-semibold">Estado de Vinculación</th>
                        <th class="py-2.5 px-4 font-semibold">Estado Oficial JANTRAR Vinculado</th>
                        <th class="py-2.5 px-4 font-semibold text-right">Acción</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-slate-800/60">
                      {#each catalogsStore.filteredStatusMappings as sm}
                        <tr class={`transition-colors ${sm.jantrar_status_id || sm.operational_category ? 'hover:bg-slate-900/40' : 'bg-amber-950/15 hover:bg-amber-950/25'}`}>
                          <td class="py-3 px-4 font-bold text-white uppercase font-mono">
                            {sm.external_status_name}
                          </td>
                          <td class="py-3 px-4">
                            <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-slate-800/90 border border-slate-700 text-slate-300 font-mono">
                              {sm.source_system}
                            </span>
                          </td>
                          <td class="py-3 px-4 text-slate-300 font-mono">
                            <span class="px-2 py-0.5 rounded bg-slate-800 text-slate-200 font-bold">
                              {sm.orders_count} OTs
                            </span>
                          </td>
                          <td class="py-3 px-4">
                            {#if sm.jantrar_status_id || sm.operational_category}
                              <span class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/20 text-emerald-400 border border-emerald-500/30">
                                <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
                                Vinculado
                              </span>
                            {:else}
                              <span class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/20 text-amber-400 border border-amber-500/30 animate-pulse">
                                <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                                Pendiente Vincular
                              </span>
                            {/if}
                          </td>
                          <td class="py-3 px-4">
                            <select 
                              disabled={!appSession.canManageGovernance}
                              value={sm.jantrar_status_id || ''}
                              onchange={(e) => {
                                const val = e.currentTarget.value;
                                if (val) {
                                  catalogsStore.handleMapExternalStatus(sm.source_system, sm.external_status_name, val);
                                }
                              }}
                              class={`w-full max-w-[280px] text-xs font-semibold px-2.5 py-1.5 rounded-lg border transition-colors cursor-pointer ${
                                sm.jantrar_status_id
                                  ? 'bg-[#0d1424] border-slate-700 text-slate-200'
                                  : 'bg-amber-500/10 border-amber-500/40 text-amber-300'
                              }`}
                            >
                              <option value="">-- Selecciona Estado JANTRAR --</option>
                              {#each catalogsStore.jantrarStatuses as js}
                                <option value={js.id}>
                                  {js.name} ({js.target_tab === 'ABIERTA' ? 'Abiertas' : js.target_tab === 'EJECUTADA' ? 'Ejecutadas' : 'Anuladas'})
                                </option>
                              {/each}
                            </select>
                          </td>
                          <td class="py-3 px-4 text-right">
                            <div class="flex items-center justify-end gap-2">
                              {#if appSession.canManageGovernance && (sm.jantrar_status_id || sm.operational_category) && sm.id}
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.handleUnmapExternalStatus(sm.id!, sm.external_status_name, sm.source_system)}
                                  class="text-xs text-amber-400 hover:text-amber-300 px-2.5 py-1 rounded-lg hover:bg-amber-500/15 border border-amber-500/30 transition cursor-pointer font-medium active:scale-95"
                                  title="Retirar vinculación de estado"
                                >
                                  Desvincular
                                </button>
                              {/if}
                            </div>
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>

          </div>
        {/if}

        <!-- SUBTAB: UMBRALES SLA Y ALERTAS (GOBERNANZA) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'sla'}
          <div class="space-y-6">
            
            <!-- PANEL: UMBRALES SLA Y SEMÁFOROS OPERATIVOS -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-emerald-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z" />
                    </svg>
                    <span>Configuración de Umbrales SLA y Alertas por Pestaña</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Define los rangos de días para la semaforización de órdenes (Verde, Amarillo y Rojo) y selecciona en qué pestañas de trabajo se deben desplegar las alertas.
                  </p>
                </div>

                <div class="flex items-center gap-2">
                  {#if appSession.canManageGovernance}
                    <button
                      type="button"
                      onclick={catalogsStore.handleUpdateSlaSettings}
                      disabled={catalogsStore.isSavingSlaSettings}
                      class="px-4 py-2 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-lg transition-all shadow-md flex items-center gap-2 cursor-pointer active:scale-95"
                    >
                      {#if catalogsStore.isSavingSlaSettings}
                        <span class="w-3.5 h-3.5 border-2 border-white border-t-transparent rounded-full animate-spin"></span>
                        <span>Guardando...</span>
                      {:else}
                        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                        <span>Guardar Umbrales SLA</span>
                      {/if}
                    </button>
                  {/if}
                </div>
              </div>

              <!-- TARJETAS DE LOS 3 NIVELES DE ALERTA -->
              <div class="grid grid-cols-1 md:grid-cols-3 gap-4 mb-6">
                <!-- 1. VERDE: AL DÍA / ÓPTIMO -->
                <div class="p-4 rounded-xl border border-emerald-500/30 bg-emerald-500/5 flex flex-col justify-between">
                  <div>
                    <div class="flex items-center justify-between mb-2">
                      <div class="flex items-center gap-2">
                        <span class="w-3 h-3 rounded-full bg-emerald-400 shadow-sm shadow-emerald-400/50"></span>
                        <h3 class="text-xs font-bold text-emerald-400 uppercase tracking-wider">Verde (Al día / Óptimo)</h3>
                      </div>
                      <span class="text-[10px] px-2 py-0.5 rounded bg-emerald-500/20 text-emerald-300 font-mono font-bold">Normal</span>
                    </div>
                    <p class="text-[11px] text-slate-300 mb-3">
                      Órdenes gestionadas dentro del plazo ideal sin retrasos operativos.
                    </p>
                  </div>
                  <div class="pt-3 border-t border-emerald-500/20">
                    <label class="block text-[11px] font-semibold text-emerald-300 mb-1" for="green-max">
                      Rango de días (0 hasta):
                    </label>
                    <div class="flex items-center gap-2">
                      <span class="text-xs font-mono text-slate-400">0 a</span>
                      <input 
                        id="green-max"
                        type="number" 
                        min="0"
                        max="30"
                        disabled={!appSession.canManageGovernance}
                        bind:value={catalogsStore.slaSettings.green_max_days}
                        class="w-24 p-2 rounded-lg border border-emerald-500/40 bg-slate-900 text-white font-mono font-bold text-center text-sm focus:outline-none focus:ring-2 focus:ring-emerald-500"
                      />
                      <span class="text-xs font-mono text-slate-400">días</span>
                    </div>
                    <span class="text-[10px] text-slate-400 mt-1 block">
                      Valores actuales: <strong>0 a {catalogsStore.slaSettings.green_max_days} días</strong>
                    </span>
                  </div>
                </div>

                <!-- 2. AMARILLO: ATENCIÓN PREVENTIVA -->
                <div class="p-4 rounded-xl border border-amber-500/30 bg-amber-500/5 flex flex-col justify-between">
                  <div>
                    <div class="flex items-center justify-between mb-2">
                      <div class="flex items-center gap-2">
                        <span class="w-3 h-3 rounded-full bg-amber-400 shadow-sm shadow-amber-400/50"></span>
                        <h3 class="text-xs font-bold text-amber-400 uppercase tracking-wider">Amarillo (Atención)</h3>
                      </div>
                      <span class="text-[10px] px-2 py-0.5 rounded bg-amber-500/20 text-amber-300 font-mono font-bold">Seguimiento</span>
                    </div>
                    <p class="text-[11px] text-slate-300 mb-3">
                      Órdenes que requieren atención inmediata para evitar que pasen a estado crítico.
                    </p>
                  </div>
                  <div class="pt-3 border-t border-amber-500/20">
                    <label class="block text-[11px] font-semibold text-amber-300 mb-1" for="yellow-max">
                      Límite superior de atención:
                    </label>
                    <div class="flex items-center gap-2">
                      <span class="text-xs font-mono text-slate-400">{catalogsStore.slaSettings.green_max_days + 1} a</span>
                      <input 
                        id="yellow-max"
                        type="number" 
                        min={catalogsStore.slaSettings.green_max_days + 1}
                        max="60"
                        disabled={!appSession.canManageGovernance}
                        bind:value={catalogsStore.slaSettings.yellow_max_days}
                        class="w-24 p-2 rounded-lg border border-amber-500/40 bg-slate-900 text-white font-mono font-bold text-center text-sm focus:outline-none focus:ring-2 focus:ring-amber-500"
                      />
                      <span class="text-xs font-mono text-slate-400">días</span>
                    </div>
                    <span class="text-[10px] text-slate-400 mt-1 block">
                      Valores actuales: <strong>{catalogsStore.slaSettings.green_max_days + 1} a {catalogsStore.slaSettings.yellow_max_days} días</strong>
                    </span>
                  </div>
                </div>

                <!-- 3. ROJO: CRÍTICA / VENCIDA -->
                <div class="p-4 rounded-xl border border-rose-500/30 bg-rose-500/5 flex flex-col justify-between">
                  <div>
                    <div class="flex items-center justify-between mb-2">
                      <div class="flex items-center gap-2">
                        <span class="w-3 h-3 rounded-full bg-rose-400 shadow-sm shadow-rose-400/50 animate-pulse"></span>
                        <h3 class="text-xs font-bold text-rose-400 uppercase tracking-wider">Rojo (Crítica / Vencida)</h3>
                      </div>
                      <span class="text-[10px] px-2 py-0.5 rounded bg-rose-500/20 text-rose-300 font-mono font-bold">Urgente</span>
                    </div>
                    <p class="text-[11px] text-slate-300 mb-3">
                      Órdenes con retraso severo que exceden el tiempo máximo de atención permitido.
                    </p>
                  </div>
                  <div class="pt-3 border-t border-rose-500/20">
                    <label class="block text-[11px] font-semibold text-rose-300 mb-1" for="red-min">
                      Umbral de alerta crítica (a partir de):
                    </label>
                    <div class="flex items-center gap-2">
                      <span class="text-xs font-mono text-slate-400">&ge;</span>
                      <input 
                        id="red-min"
                        type="number" 
                        min={catalogsStore.slaSettings.yellow_max_days + 1}
                        max="90"
                        disabled={!appSession.canManageGovernance}
                        bind:value={catalogsStore.slaSettings.red_min_days}
                        class="w-24 p-2 rounded-lg border border-rose-500/40 bg-slate-900 text-white font-mono font-bold text-center text-sm focus:outline-none focus:ring-2 focus:ring-rose-500"
                      />
                      <span class="text-xs font-mono text-slate-400">días en adelante</span>
                    </div>
                    <span class="text-[10px] text-slate-400 mt-1 block">
                      Valores actuales: <strong>{catalogsStore.slaSettings.red_min_days} días o más</strong>
                    </span>
                  </div>
                </div>
              </div>

              <!-- SELECCIÓN DE PESTAÑAS HABILITADAS -->
              <div class={`p-4 rounded-xl border mb-5 ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                <div class="flex items-center gap-2 mb-3">
                  <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
                  <h3 class="text-xs font-bold uppercase tracking-wider text-[#0080FF]">
                    Pestañas donde se aplicará la Semaforización de Alertas
                  </h3>
                </div>
                <p class="text-xs text-slate-400 mb-4 leading-relaxed">
                  Elige en qué pestañas de la Mesa de Control deseas mostrar los colores de advertencia (Verde / Amarillo / Rojo). En las pestañas no seleccionadas, se mostrarán únicamente los días transcurridos de forma neutra y limpia.
                </p>

                <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
                  <!-- Pestaña Pendientes -->
                  <label class={`flex items-start gap-3 p-3 rounded-lg border cursor-pointer transition-all ${
                    catalogsStore.slaSettings.enabled_tabs.includes('pendientes')
                      ? 'border-[#0080FF] bg-[#0080FF]/10 text-white'
                      : appSession.isDarkMode ? 'border-slate-800 bg-slate-900/40 text-slate-400 hover:border-slate-700' : 'border-slate-200 bg-white text-slate-600'
                  }`}>
                    <input 
                      type="checkbox" 
                      disabled={!appSession.canManageGovernance}
                      checked={catalogsStore.slaSettings.enabled_tabs.includes('pendientes')} 
                      onchange={() => catalogsStore.toggleSlaTab('pendientes')}
                      class="mt-0.5 rounded accent-[#0080FF]"
                    />
                    <div>
                      <span class="text-xs font-bold block">1. Pendientes sin Asignar</span>
                      <span class="text-[11px] text-slate-400 block mt-0.5">Órdenes que ingresaron y aún no tienen técnico asignado (Recomendado activo).</span>
                    </div>
                  </label>

                  <!-- Pestaña Programadas -->
                  <label class={`flex items-start gap-3 p-3 rounded-lg border cursor-pointer transition-all ${
                    catalogsStore.slaSettings.enabled_tabs.includes('programadas')
                      ? 'border-[#0080FF] bg-[#0080FF]/10 text-white'
                      : appSession.isDarkMode ? 'border-slate-800 bg-slate-900/40 text-slate-400 hover:border-slate-700' : 'border-slate-200 bg-white text-slate-600'
                  }`}>
                    <input 
                      type="checkbox" 
                      disabled={!appSession.canManageGovernance}
                      checked={catalogsStore.slaSettings.enabled_tabs.includes('programadas')} 
                      onchange={() => catalogsStore.toggleSlaTab('programadas')}
                      class="mt-0.5 rounded accent-[#0080FF]"
                    />
                    <div>
                      <span class="text-xs font-bold block">2. Programadas con Técnico</span>
                      <span class="text-[11px] text-slate-400 block mt-0.5">Órdenes ya asignadas a un técnico de campo (Recomendado activo).</span>
                    </div>
                  </label>

                  <!-- Pestaña Todas -->
                  <label class={`flex items-start gap-3 p-3 rounded-lg border cursor-pointer transition-all ${
                    catalogsStore.slaSettings.enabled_tabs.includes('todas')
                      ? 'border-[#0080FF] bg-[#0080FF]/10 text-white'
                      : appSession.isDarkMode ? 'border-slate-800 bg-slate-900/40 text-slate-400 hover:border-slate-700' : 'border-slate-200 bg-white text-slate-600'
                  }`}>
                    <input 
                      type="checkbox" 
                      disabled={!appSession.canManageGovernance}
                      checked={catalogsStore.slaSettings.enabled_tabs.includes('todas')} 
                      onchange={() => catalogsStore.toggleSlaTab('todas')}
                      class="mt-0.5 rounded accent-[#0080FF]"
                    />
                    <div>
                      <span class="text-xs font-bold block">3. Todas las Órdenes</span>
                      <span class="text-[11px] text-slate-400 block mt-0.5">Vista consolidada global de todas las órdenes del sistema.</span>
                    </div>
                  </label>
                </div>

                <!-- NOTA EXPLICATIVA SOBRE FINALIZADAS Y ANULADAS -->
                <div class="mt-4 p-3 rounded-lg bg-sky-950/30 border border-sky-800/40 flex items-center gap-2.5">
                  <svg class="w-5 h-5 text-sky-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                  <span class="text-[11px] text-slate-300 leading-relaxed">
                    <strong>Regla de negocio garantizada:</strong> Las órdenes en las pestañas <strong>Finalizadas / Histórico</strong> y <strong>Anuladas</strong> se consideran ciclos cerrados y concluidos, por lo que <em>nunca mostrarán alertas de retraso</em> independientemente del tiempo que transcurrió, manteniendo la vista limpia y sin falsas alarmas.
                  </span>
                </div>
              </div>

              <!-- VISTA PREVIA EN VIVO DE CÓMO SE VERÁ EL SEMÁFORO -->
              <div class={`p-4 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                <h4 class="text-xs font-bold uppercase tracking-wider text-slate-400 mb-2">Vista previa de Insignias Semáforo:</h4>
                <div class="flex flex-wrap items-center gap-3">
                  <div class="flex items-center gap-2">
                    <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold font-mono bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                      <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
                      <span>{catalogsStore.slaSettings.green_max_days}d • Al día (0 - {catalogsStore.slaSettings.green_max_days}d)</span>
                    </span>
                  </div>
                  <div class="flex items-center gap-2">
                    <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold font-mono bg-amber-500/20 text-amber-300 border border-amber-500/40">
                      <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                      <span>{catalogsStore.slaSettings.yellow_max_days}d • Atención ({catalogsStore.slaSettings.green_max_days + 1} - {catalogsStore.slaSettings.yellow_max_days}d)</span>
                    </span>
                  </div>
                  <div class="flex items-center gap-2">
                    <span class="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-xs font-bold font-mono bg-rose-500/20 text-rose-300 border border-rose-500/40 animate-pulse">
                      <svg class="w-3 h-3 text-rose-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
                      <span>{catalogsStore.slaSettings.red_min_days}d • Crítica (&ge; {catalogsStore.slaSettings.red_min_days}d)</span>
                    </span>
                  </div>
                  <div class="flex items-center gap-2">
                    <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold font-mono bg-slate-800/70 text-slate-400 border border-slate-700/80">
                      <span class="w-1.5 h-1.5 rounded-full bg-slate-500"></span>
                      <span>5d • Concluida (Neutro)</span>
                    </span>
                  </div>
                </div>
              </div>

              <!-- ALERTAS PREVENTIVAS DE REPROGRAMACIONES MCT (7.4) -->
              <div class={`mt-6 p-4 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-purple-500/30' : 'bg-purple-50/60 border-purple-200'}`}>
                <div class="flex flex-wrap items-center justify-between gap-3 mb-3">
                  <div>
                    <h3 class="text-xs font-bold uppercase tracking-wider text-purple-300 flex items-center gap-2">
                      <span class="w-2.5 h-2.5 rounded-full bg-purple-400"></span>
                      <span>Alertas Preventivas MCT (Órdenes Reprogramadas)</span>
                    </h3>
                    <p class="text-[11px] text-slate-400 mt-0.5 leading-relaxed">
                      Notifica un día antes desde la hora indicada las órdenes reprogramadas abiertas para mañana (y las de hoy/atrasadas que sigan pendientes). Aunque cierren la notificación, vuelve a recordar en el intervalo indicado hasta que se atiendan.
                    </p>
                  </div>
                  <label class="inline-flex items-center gap-2 text-xs font-semibold cursor-pointer select-none">
                    <input
                      type="checkbox"
                      disabled={!appSession.canManageGovernance}
                      bind:checked={catalogsStore.slaSettings.reprogram_alert_enabled}
                      class="rounded accent-purple-500"
                    />
                    <span class={catalogsStore.slaSettings.reprogram_alert_enabled ? 'text-purple-300' : 'text-slate-500'}>
                      {catalogsStore.slaSettings.reprogram_alert_enabled ? 'Alertas Activas' : 'Desactivadas'}
                    </span>
                  </label>
                </div>

                <div class="grid grid-cols-1 md:grid-cols-3 gap-4 items-end">
                  <div>
                    <label class="block text-[11px] font-semibold text-slate-300 mb-1" for="reprogram-alert-time">
                      Inicio alerta preventiva (día previo):
                    </label>
                    <input
                      id="reprogram-alert-time"
                      type="time"
                      disabled={!appSession.canManageGovernance}
                      bind:value={catalogsStore.slaSettings.reprogram_alert_time}
                      class="w-full p-2 rounded-lg border border-purple-500/40 bg-slate-900 text-white font-mono text-xs font-bold focus:outline-none focus:ring-2 focus:ring-purple-500"
                    />
                  </div>

                  <div>
                    <label class="block text-[11px] font-semibold text-slate-300 mb-1" for="reprogram-reminder-mins">
                      Repetir recordatorio cada (min):
                    </label>
                    <div class="flex items-center gap-2">
                      <input
                        id="reprogram-reminder-mins"
                        type="number"
                        min="5"
                        max="240"
                        disabled={!appSession.canManageGovernance}
                        bind:value={catalogsStore.slaSettings.reprogram_reminder_minutes}
                        class="w-24 p-2 rounded-lg border border-purple-500/40 bg-slate-900 text-white font-mono text-xs font-bold text-center focus:outline-none focus:ring-2 focus:ring-purple-500"
                      />
                      <span class="text-xs text-slate-400">minutos</span>
                    </div>
                  </div>

                  <div class="flex items-center justify-between gap-2 pb-1">
                    <label class="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer select-none">
                      <input
                        type="checkbox"
                        disabled={!appSession.canManageGovernance}
                        bind:checked={catalogsStore.slaSettings.reprogram_sound_enabled}
                        class="rounded accent-sky-500"
                      />
                      <span>Timbre sonoro</span>
                    </label>
                    <button
                      type="button"
                      onclick={playAlertChime}
                      class="px-3 py-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 hover:bg-sky-500/25 text-sky-300 text-[11px] font-bold cursor-pointer"
                    >
                      Probar timbre
                    </button>
                  </div>
                </div>
                <div class="mt-3 text-[10px] text-slate-400">
                  Recuerda pulsar <strong class="text-slate-200">"Guardar Umbrales SLA"</strong> arriba para persistir los cambios horarios.
                </div>
              </div>

            </div>

            <!-- PANEL: CATÁLOGO BÁSICO DE PRIORIDADES (7.7) -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-3 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <span class="w-2.5 h-2.5 rounded-full bg-rose-500"></span>
                    <span>Niveles de Prioridad de Órdenes (Mesa de Control)</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Personaliza las etiquetas y colores de los 4 niveles de prioridad operativa. En la tabla principal solo resaltan Urgente (1) y Alta (2) para mantener limpia la vista.
                  </p>
                </div>
              </div>

              <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-3">
                {#each catalogsStore.priorityConfigs as prio (prio.level)}
                  <div class={`p-3 rounded-xl border space-y-2.5 ${appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <div class="flex items-center justify-between text-[10px] font-mono text-slate-400">
                      <span>NIVEL {prio.level} ({prio.code})</span>
                      <span class="w-2.5 h-2.5 rounded-full" style={`background-color: ${sanitizeHexColor(prio.color_hex, '#0080FF')}`}></span>
                    </div>
                    <input
                      type="text"
                      disabled={!appSession.canManageGovernance}
                      bind:value={prio.name}
                      class={`w-full px-2.5 py-1.5 rounded-lg border text-xs font-semibold focus:outline-none ${
                        appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-800'
                      }`}
                    />
                    <div class="flex items-center justify-between gap-2">
                      <div class="flex items-center gap-1.5">
                        <input
                          type="color"
                          disabled={!appSession.canManageGovernance}
                          bind:value={prio.color_hex}
                          class="w-7 h-7 rounded cursor-pointer bg-transparent border-0"
                        />
                        <span class="font-mono text-[10px] text-slate-400">{prio.color_hex}</span>
                      </div>
                      {#if appSession.canManageGovernance}
                        <button
                          type="button"
                          disabled={catalogsStore.savingPriorityLevel === prio.level}
                          onclick={() => void catalogsStore.handleSavePriorityConfig(prio)}
                          class="px-2.5 py-1 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white text-[11px] font-bold cursor-pointer"
                        >
                          {catalogsStore.savingPriorityLevel === prio.level ? '...' : 'Guardar'}
                        </button>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            </div>

            <!-- PANEL: CONFIGURACIÓN DE RANKINGS Y TOPS DEL DASHBOARD ESTADÍSTICO -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 19v-6a2 2 0 00-2-2H5a2 2 0 00-2 2v6a2 2 0 002 2h2a2 2 0 002-2zm0 0V9a2 2 0 012-2h2a2 2 0 012 2v10m-6 0a2 2 0 002 2h2a2 2 0 002-2m0 0V5a2 2 0 012-2h2a2 2 0 012 2v14a2 2 0 01-2 2h-2a2 2 0 01-2-2z" />
                    </svg>
                    <span>Configuración de Rankings y Tops del Dashboard Estadístico</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Establece el tamaño o cantidad predeterminada de registros para los rankings del Dashboard (Top Colonias recurrentes en reparaciones, Top de órdenes más antiguas con alerta SLA y Top de motivos en subclasificación).
                  </p>
                </div>

                <div class="flex items-center gap-2">
                  <span class="text-xs text-slate-400">Sincronización en tiempo real</span>
                </div>
              </div>

              <div class={`flex flex-wrap items-center justify-between gap-6 p-4 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                <div>
                  <h3 class={`text-sm font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                    <span>Límite de Registros por Defecto (Top N):</span>
                    <span class="px-2.5 py-0.5 rounded-full text-xs font-mono font-bold bg-[#0080FF]/20 text-[#0080FF] border border-[#0080FF]/40">
                      Top {catalogsStore.dashboardTopLimit}
                    </span>
                  </h3>
                  <p class="text-xs text-slate-400 mt-1 max-w-xl leading-relaxed">
                    Selecciona cuántos elementos se visualizarán de forma predeterminada al ingresar al Dashboard Estadístico. Los usuarios también pueden alternar este valor en vivo desde los controles superiores del Dashboard.
                  </p>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  {#each [5, 10, 15, 20] as limitOption}
                    <button
                      type="button"
                      disabled={!appSession.canManageGovernance}
                      onclick={() => catalogsStore.handleUpdateDashboardTopLimit(limitOption)}
                      class={`px-4 py-2 rounded-lg font-mono font-bold text-xs transition-all cursor-pointer ${
                        catalogsStore.dashboardTopLimit === limitOption
                          ? 'bg-[#0080FF] text-white shadow-md shadow-blue-500/30 scale-105 ring-2 ring-[#0080FF]/50'
                          : appSession.isDarkMode
                            ? 'bg-slate-800 text-slate-300 hover:bg-slate-700 hover:text-white border border-slate-700'
                            : 'bg-white text-slate-700 hover:bg-slate-100 border border-slate-300'
                      }`}
                    >
                      Top {limitOption}
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          </div>
        {/if}

        <!-- SUBTAB: REGLAS Y PERÍODO DE GARANTÍA (GOBERNANZA — SOLO GERENCIA) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'warranty_rules'}
          <div class="space-y-5">
            <!-- POLÍTICA GLOBAL DE PERÍODO Y ANCLAJE -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"/>
                    </svg>
                    <span>Política Global y Reglas de Detección de Garantías</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Define cuántos días cubre una garantía contados desde la ejecución de la última OT aplicable (cruzando de mes cuando corresponda) y qué secuencias JANTRAR disparan revisión automática.
                  </p>
                </div>
                {#if appSession.canManageGovernance}
                  <button
                    type="button"
                    onclick={() => void catalogsStore.handleSaveWarrantyPolicy()}
                    disabled={catalogsStore.savingWarrantyPolicy}
                    class="px-4 py-2 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-lg transition cursor-pointer"
                  >
                    {catalogsStore.savingWarrantyPolicy ? 'Guardando...' : 'Guardar Política Global'}
                  </button>
                {/if}
              </div>

              <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-xs">
                <div class={`p-4 rounded-xl border space-y-2 ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <label for="warranty-default-days" class="block font-bold text-slate-300">
                    Período base de garantía (días calendario)
                  </label>
                  <div class="flex items-center gap-3">
                    <input
                      id="warranty-default-days"
                      type="number"
                      min="1"
                      max="365"
                      disabled={!appSession.canManageGovernance}
                      bind:value={catalogsStore.policyDefaultDays}
                      class={`w-28 h-9 px-3 rounded-lg border font-mono font-bold text-sm ${
                        appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                      }`}
                    />
                    <span class="text-[11px] text-slate-400">
                      Por defecto: <strong>30 días</strong> (aplica a todas las reglas que usen el período global).
                    </span>
                  </div>
                </div>

                <div class={`p-4 rounded-xl border space-y-2 ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <span class="block font-bold text-slate-300">Base del conteo de días entre OTs</span>
                  <div class="flex flex-wrap items-center gap-2 pt-0.5">
                    <button
                      type="button"
                      disabled={!appSession.canManageGovernance}
                      onclick={() => catalogsStore.policyAnchorExecution = true}
                      class={`px-3 py-1.5 rounded-lg border text-xs font-semibold cursor-pointer transition-colors ${
                        catalogsStore.policyAnchorExecution
                          ? 'bg-[#0080FF] border-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-slate-300' : 'bg-white border-slate-300 text-slate-700'
                      }`}
                    >
                      Desde fecha de ejecución (Recomendado)
                    </button>
                    <button
                      type="button"
                      disabled={!appSession.canManageGovernance}
                      onclick={() => catalogsStore.policyAnchorExecution = false}
                      class={`px-3 py-1.5 rounded-lg border text-xs font-semibold cursor-pointer transition-colors ${
                        !catalogsStore.policyAnchorExecution
                          ? 'bg-[#0080FF] border-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-slate-300' : 'bg-white border-slate-300 text-slate-700'
                      }`}
                    >
                      Desde fecha de registro
                    </button>
                  </div>
                  <p class="text-[11px] text-slate-400">
                    Si una OT terminó el 30 nov y el cliente vuelve a reportar el 1 dic, el conteo corre desde la ejecución del 30 nov aunque cambie de mes.
                  </p>
                </div>
              </div>
            </div>

            <!-- ESQUEMAS / MODELOS POR CATEGORÍA JANTRAR -->
            <div class={`border rounded-lg p-5 shadow-sm space-y-4 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    Esquemas de Detección por Categoría JANTRAR (Ordenados por Prioridad)
                  </h3>
                  <p class="text-[11px] text-slate-400 mt-0.5">
                    Si entre dos fallas hubo otra gestión intermedia (ej. Reparación → Adición → Reparación), el motor busca hacia atrás la última OT ejecutada cuya regla tenga menor número de prioridad.
                  </p>
                </div>
                {#if catalogsStore.editingWarrantyRuleId}
                  <button
                    type="button"
                    onclick={catalogsStore.resetWarrantyRuleForm}
                    class="px-3 py-1 rounded-md text-xs font-semibold bg-slate-700 hover:bg-slate-600 text-white cursor-pointer"
                  >
                    Cancelar edición
                  </button>
                {/if}
              </div>

              {#if appSession.canManageGovernance}
                <form onsubmit={catalogsStore.handleSaveWarrantyRule} class={`p-4 rounded-xl border grid grid-cols-1 md:grid-cols-12 gap-3 text-xs ${
                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                }`}>
                <div class="md:col-span-3">
                  <label for="rule-from-cat" class="block text-[11px] font-semibold text-slate-400 mb-1">OT Previa (JANTRAR)</label>
                  <select
                    id="rule-from-cat"
                    bind:value={catalogsStore.ruleFromCategory}
                    class={`w-full h-8 px-2 rounded border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'}`}
                  >
                    {#each catalogsStore.subcategories as sc}
                      <option value={sc.code}>{sc.name}</option>
                    {/each}
                  </select>
                </div>

                <div class="md:col-span-3">
                  <label for="rule-to-cat" class="block text-[11px] font-semibold text-slate-400 mb-1">OT Posterior (JANTRAR)</label>
                  <select
                    id="rule-to-cat"
                    bind:value={catalogsStore.ruleToCategory}
                    class={`w-full h-8 px-2 rounded border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'}`}
                  >
                    {#each catalogsStore.subcategories as sc}
                      <option value={sc.code}>{sc.name}</option>
                    {/each}
                  </select>
                </div>

                <div class="md:col-span-2">
                  <label for="rule-prio" class="block text-[11px] font-semibold text-slate-400 mb-1">Prioridad (1 = mayor)</label>
                  <input
                    id="rule-prio"
                    type="number"
                    min="1"
                    max="9999"
                    bind:value={catalogsStore.rulePriorityOrder}
                    class={`w-full h-8 px-2 rounded border font-mono ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'}`}
                  />
                </div>

                <div class="md:col-span-4">
                  <span class="block text-[11px] font-semibold text-slate-400 mb-1">Ventana de Días</span>
                  <div class="flex items-center gap-2 h-8">
                    <label class="inline-flex items-center gap-1.5 cursor-pointer">
                      <input type="checkbox" bind:checked={catalogsStore.ruleUseGlobalDays} class="accent-[#0080FF]" />
                      <span>Usar global ({catalogsStore.policyDefaultDays}d)</span>
                    </label>
                    {#if !catalogsStore.ruleUseGlobalDays}
                      <input
                        type="number"
                        min="0"
                        max="365"
                        aria-label="Días específicos de regla"
                        bind:value={catalogsStore.ruleCustomDays}
                        class={`w-20 h-8 px-2 rounded border font-mono ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'}`}
                      />
                    {/if}
                  </div>
                </div>

                <div class="md:col-span-6">
                  <label for="rule-notes" class="block text-[11px] font-semibold text-slate-400 mb-1">Descripción operativa</label>
                  <input
                    id="rule-notes"
                    type="text"
                    bind:value={catalogsStore.ruleNotes}
                    placeholder="Ej. Falla recurrente atribuible a reparación ejecutada previa..."
                    class={`w-full h-8 px-2.5 rounded border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'}`}
                  />
                </div>

                <div class="md:col-span-4 flex flex-wrap items-center gap-4 pt-4">
                  <label class="inline-flex items-center gap-1.5 cursor-pointer">
                    <input type="checkbox" bind:checked={catalogsStore.ruleRequireExecuted} class="accent-[#0080FF]" />
                    <span>Solo si OT previa fue ejecutada</span>
                  </label>
                  <label class="inline-flex items-center gap-1.5 cursor-pointer">
                    <input type="checkbox" bind:checked={catalogsStore.ruleIsActive} class="accent-[#0080FF]" />
                    <span>Activa</span>
                  </label>
                </div>

                <div class="md:col-span-2 flex items-end justify-end">
                  <button
                    type="submit"
                    disabled={catalogsStore.savingWarrantyRule}
                    class="w-full h-8 px-3 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold cursor-pointer disabled:opacity-50"
                  >
                    {catalogsStore.savingWarrantyRule ? 'Guardando...' : catalogsStore.editingWarrantyRuleId ? 'Actualizar Regla' : '+ Agregar Regla'}
                  </button>
                </div>

                {#if catalogsStore.findDuplicateWarrantyRule(catalogsStore.ruleFromCategory, catalogsStore.ruleToCategory, catalogsStore.editingWarrantyRuleId)}
                  {@const dupRule = catalogsStore.findDuplicateWarrantyRule(catalogsStore.ruleFromCategory, catalogsStore.ruleToCategory, catalogsStore.editingWarrantyRuleId)!}
                  <div class={`md:col-span-12 px-3 py-2 rounded-lg border text-[11px] flex flex-wrap items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900'
                  }`}>
                    <span>
                      ⚠️ El flujo <strong>{dupRule.from_category_label} → {dupRule.to_category_label}</strong> ya existe (Prioridad #{dupRule.priority_order}). No se realizará ningún cambio al enviar; usa <strong>Editar</strong> en la tabla si deseas modificarlo.
                    </span>
                    <button
                      type="button"
                      onclick={() => catalogsStore.handleEditWarrantyRule(dupRule)}
                      class={`px-2.5 py-1 rounded font-bold border cursor-pointer ${
                        appSession.isDarkMode ? 'bg-amber-500/20 hover:bg-amber-500/30 border-amber-400/40 text-amber-200' : 'bg-white hover:bg-amber-100 border-amber-300 text-amber-900'
                      }`}
                    >
                      Cargar #{dupRule.priority_order} para editar
                    </button>
                  </div>
                {/if}
              </form>
              {/if}

              {#if catalogsStore.warrantyRulesLoading && !catalogsStore.warrantyRulesConfig}
                <div class="p-6 text-center text-xs text-slate-400">Cargando esquemas configurados...</div>
              {:else if catalogsStore.warrantyRulesConfig}
                <div class="overflow-x-auto rounded-lg border border-slate-800/70">
                  <table class="w-full text-left text-xs border-collapse tabular-nums">
                    <thead class={`text-[11px] border-b ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'}`}>
                      <tr>
                        <th class="py-2 px-3 text-center">Prioridad</th>
                        <th class="py-2 px-3">OT Previa (Ejecutada)</th>
                        <th class="py-2 px-3">OT Posterior</th>
                        <th class="py-2 px-3 text-center">Cobertura</th>
                        <th class="py-2 px-3">Criterio</th>
                        <th class="py-2 px-3 text-center">Estado</th>
                        <th class="py-2 px-3 text-right">Acciones</th>
                      </tr>
                    </thead>
                    <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                      {#each catalogsStore.warrantyRulesConfig.rules as rule (rule.id)}
                        <tr class={!rule.is_active ? 'opacity-55' : ''}>
                          <td class="py-2.5 px-3 text-center font-mono font-bold text-[#0080FF]">#{rule.priority_order}</td>
                          <td class="py-2.5 px-3">
                            <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold" style={getDynamicBadgeStyle(rule.from_category_color)}>
                              {rule.from_category_label}
                            </span>
                          </td>
                          <td class="py-2.5 px-3">
                            <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold" style={getDynamicBadgeStyle(rule.to_category_color)}>
                              {rule.to_category_label}
                            </span>
                          </td>
                          <td class="py-2.5 px-3 text-center font-mono font-bold">
                            {#if rule.custom_max_days === null}
                              <span class="px-2 py-0.5 rounded bg-sky-500/15 text-sky-300">{rule.effective_max_days}d (Global)</span>
                            {:else}
                              <span class="px-2 py-0.5 rounded bg-amber-500/15 text-amber-300">{rule.custom_max_days}d (Fijo)</span>
                            {/if}
                          </td>
                          <td class="py-2.5 px-3 max-w-[260px]">
                            <div class="text-[11px] font-medium">
                              {rule.require_executed_previous ? 'Requiere OT previa ejecutada' : 'Cualquier OT previa'}
                            </div>
                            {#if rule.notes}
                              <div class="text-[10px] text-slate-400">{rule.notes}</div>
                            {/if}
                          </td>
                          <td class="py-2.5 px-3 text-center">
                            <button
                              type="button"
                              disabled={!appSession.canManageGovernance}
                              onclick={() => void catalogsStore.handleToggleWarrantyRuleActive(rule)}
                              class={`px-2 py-0.5 rounded-full text-[10px] font-bold ${appSession.canManageGovernance ? 'cursor-pointer' : 'opacity-70 cursor-not-allowed'} ${
                                rule.is_active ? 'bg-emerald-500/20 text-emerald-300' : 'bg-slate-700 text-slate-400'
                              }`}
                            >
                              {rule.is_active ? 'Activa' : 'Inactiva'}
                            </button>
                          </td>
                          <td class="py-2.5 px-3 text-right whitespace-nowrap">
                            {#if appSession.canManageGovernance}
                              <button
                                type="button"
                                onclick={() => catalogsStore.handleEditWarrantyRule(rule)}
                                class="px-2 py-1 rounded text-[11px] font-semibold text-sky-400 hover:bg-sky-500/15 cursor-pointer"
                              >
                                Editar
                              </button>
                              <button
                                type="button"
                                onclick={() => catalogsStore.handleDeleteWarrantyRule(rule)}
                                class="px-2 py-1 rounded text-[11px] font-semibold text-rose-400 hover:bg-rose-500/15 cursor-pointer ml-1"
                              >
                                Eliminar
                              </button>
                            {:else}
                              <span class="text-[11px] text-slate-500">Solo lectura</span>
                            {/if}
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>
          </div>
        {/if}

        <!-- SUBTAB: MARCA Y LOGOS DE ORDEXA (GOBERNANZA) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'branding' && appSession.canViewGovernance}
          <LazyView
            chunkKey="branding-governance"
            loader={loadBrandingGovernancePanel}
            label="Marca y Logos"
            isDarkMode={appSession.isDarkMode}
            sessionGeneration={appSession.sessionGeneration}
            compact={true}
          />
        {/if}

        <!-- SUBTAB: MANTENIMIENTO / RESPALDO PORTÁTIL Y REINICIO OPERATIVO (EXCLUSIVO GERENCIA) -->
        {#if appSession.adminScope === 'governance' && appSession.adminGovSubtab === 'maintenance' && appSession.canManageGovernance}
          <div class="space-y-6">
            <LazyView
              chunkKey="state-backup-panel"
              loader={loadStateBackupPanel}
              label="Respaldo Portátil"
              isDarkMode={appSession.isDarkMode}
              sessionGeneration={appSession.sessionGeneration}
              compact={true}
            />
            <LazyView
              chunkKey="operational-reset-panel"
              loader={loadOperationalResetPanel}
              label="Reinicio Operativo"
              isDarkMode={appSession.isDarkMode}
              sessionGeneration={appSession.sessionGeneration}
              compact={true}
            />
          </div>
        {/if}

        <!-- SUBTAB: CATÁLOGO DE SITUACIONES MCT (CATÁLOGO MAESTRO) -->
        {#if appSession.adminScope === 'masters' && appSession.adminMasterSubtab === 'mct_statuses' && appSession.canViewCatStatuses}
          <div class="space-y-6">

            <!-- PANEL SUPERIOR: INFORMACIÓN Y ESTADÍSTICAS -->
            <div class={`border rounded-lg p-5 shadow-sm transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-3 mb-4 pb-4 border-b border-slate-700/60">
                <div>
                  <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-5 h-5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-6 9l2 2 4-4" />
                    </svg>
                    <span>Catálogo de Situaciones de Seguimiento Operativo MCT</span>
                  </h2>
                  <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    Configura y agrega progresivamente los estados operativos más comunes durante las jornadas de campo. Los estados registrados aquí aparecen automáticamente en el selector de la ficha técnica y bitácoras inmutables.
                  </p>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onclick={catalogsStore.loadStatuses}
                    disabled={catalogsStore.statusesLoading}
                    class="px-3 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition flex items-center gap-1.5 cursor-pointer active:scale-95"
                    title="Actualizar conteo de órdenes por situación"
                  >
                    <svg class={`w-3.5 h-3.5 ${catalogsStore.statusesLoading ? 'animate-spin text-[#0080FF]' : 'text-slate-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                    <span>{catalogsStore.statusesLoading ? 'Actualizando...' : 'Refrescar Conteo'}</span>
                  </button>
                  <div class="px-3 py-1.5 rounded-lg bg-[#0080FF]/10 border border-[#0080FF]/30 text-[#0080FF] text-xs font-mono font-bold flex items-center gap-1.5">
                    <span class="w-2 h-2 rounded-full bg-[#0080FF]"></span>
                    <span>{catalogsStore.statuses.length} Situaciones registradas</span>
                  </div>
                  <div class="px-3 py-1.5 rounded-lg bg-emerald-500/10 border border-emerald-500/30 text-emerald-300 text-xs font-mono font-bold flex items-center gap-1.5">
                    <span class="w-2 h-2 rounded-full bg-emerald-400"></span>
                    <span>{catalogsStore.statuses.filter(s => s.is_final).length} Estados de Cierre</span>
                  </div>
                </div>
              </div>

              {#if appSession.canManageCatStatuses}
              <!-- FORMULARIO DE CREACIÓN DE NUEVA SITUACIÓN MCT -->
              <div class={`p-4 rounded-xl border mb-6 ${appSession.isDarkMode ? 'bg-[#060a14]/80 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                <div class="flex items-center justify-between mb-3">
                  <h3 class="text-xs font-bold text-white uppercase tracking-wider flex items-center gap-2">
                    <span class="w-2 h-2 rounded-full bg-[#0080FF]"></span>
                    <span>+ Agregar Nueva Situación Operativa</span>
                  </h3>
                  <span class="text-[11px] text-slate-400 font-mono">
                    Orden sugerido: {(Math.max(...catalogsStore.statuses.map(s => s.sort_order), 0) + 10)}
                  </span>
                </div>

                <form onsubmit={(e) => { e.preventDefault(); catalogsStore.handleCreateStatus(); }} class="space-y-4">
                  <div class="grid grid-cols-1 md:grid-cols-4 gap-3 text-xs">
                    <!-- Nombre de la situación -->
                    <div class="md:col-span-2">
                      <label for="new-status-name" class="block font-semibold text-slate-300 mb-1">
                        Nombre de la Situación <span class="text-rose-400">*</span>
                      </label>
                      <input 
                        id="new-status-name"
                        type="text" 
                        bind:value={catalogsStore.newStatusName}
                        placeholder="Ej: Sin Cobertura de Fibra, Cliente Ilocalizable..."
                        required
                        class="w-full p-2 rounded-lg border border-slate-700 bg-slate-900 text-white font-medium focus:outline-none focus:border-[#0080FF]"
                      />
                    </div>

                    <!-- Código Interno (opcional) -->
                    <div>
                      <label for="new-status-code" class="block font-semibold text-slate-300 mb-1">
                        Código Interno <span class="text-[10px] text-slate-500 font-normal">(Opcional)</span>
                      </label>
                      <input 
                        id="new-status-code"
                        type="text" 
                        bind:value={catalogsStore.newStatusCode}
                        placeholder="Auto: SIN_COBERTURA"
                        class="w-full p-2 rounded-lg border border-slate-700 bg-slate-900 text-white font-mono uppercase focus:outline-none focus:border-[#0080FF]"
                      />
                    </div>

                    <!-- Orden de visualización -->
                    <div>
                      <label for="new-status-order" class="block font-semibold text-slate-300 mb-1">
                        Orden de Visualización
                      </label>
                      <input 
                        id="new-status-order"
                        type="number" 
                        bind:value={catalogsStore.newStatusSortOrder}
                        placeholder={(Math.max(...catalogsStore.statuses.map(s => s.sort_order), 0) + 10).toString()}
                        class="w-full p-2 rounded-lg border border-slate-700 bg-slate-900 text-white font-mono focus:outline-none focus:border-[#0080FF]"
                      />
                    </div>
                  </div>

                  <!-- Color y paleta de preajustes -->
                  <div class="p-3 rounded-lg bg-slate-900/60 border border-slate-800 space-y-2">
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <span class="text-[11px] font-semibold text-slate-300">
                        Color Distintivo del Estado:
                      </span>
                      <div class="flex items-center gap-2">
                        <input 
                          type="color" 
                          bind:value={catalogsStore.newStatusColor}
                          class="w-7 h-7 rounded border-0 cursor-pointer bg-transparent"
                          title="Seleccionar color personalizado"
                        />
                        <span class="font-mono text-xs font-bold text-white px-2 py-0.5 rounded bg-slate-800 border border-slate-700">
                          {catalogsStore.newStatusColor.toUpperCase()}
                        </span>
                        <div 
                          class="px-2.5 py-0.5 rounded text-xs font-bold"
                          style={`background-color: ${catalogsStore.newStatusColor}22; color: ${catalogsStore.newStatusColor}; border: 1px solid ${catalogsStore.newStatusColor}55;`}
                        >
                          Vista Previa: {catalogsStore.newStatusName.trim() || 'Ejemplo de Estado'}
                        </div>
                      </div>
                    </div>

                    <!-- Preajustes cromáticos rápidos -->
                    <div class="flex flex-wrap items-center gap-1.5 pt-1">
                      <span class="text-[10px] text-slate-400 mr-1">Paleta rápida:</span>
                      {#each PRESET_STATUS_COLORS as color}
                        <button
                          type="button"
                          onclick={() => catalogsStore.newStatusColor = color}
                          class={`w-6 h-6 rounded-full transition-transform cursor-pointer ${
                            catalogsStore.newStatusColor.toLowerCase() === color.toLowerCase() 
                              ? 'ring-2 ring-white scale-110 shadow-md' 
                              : 'hover:scale-105 opacity-80 hover:opacity-100'
                          }`}
                          style={`background-color: ${color};`}
                          title={`Color ${color}`}
                          aria-label={`Seleccionar color ${color}`}
                        ></button>
                      {/each}
                    </div>
                  </div>

                  <!-- Checkbox de Estado Final y Botón de Envío -->
                  <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
                    <label class="flex items-center gap-2.5 cursor-pointer">
                      <input 
                        type="checkbox" 
                        bind:checked={catalogsStore.newStatusIsFinal}
                        class="rounded accent-[#0080FF] w-4 h-4 cursor-pointer"
                      />
                      <span class="text-xs text-slate-200 font-medium">
                        ¿Es Estado de Cierre Final?
                      </span>
                      <span class="text-[10px] text-slate-400">
                        (Indica que la gestión concluye satisfactoriamente el ciclo en JANTRAR)
                      </span>
                    </label>

                    <button
                      type="submit"
                      disabled={catalogsStore.isSavingStatus || !catalogsStore.newStatusName.trim()}
                      class="px-4 py-2 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-lg transition-all shadow-md flex items-center gap-2 cursor-pointer active:scale-95"
                    >
                      {#if catalogsStore.isSavingStatus}
                        <span class="w-3.5 h-3.5 border-2 border-white border-t-transparent rounded-full animate-spin"></span>
                        <span>Guardando...</span>
                      {:else}
                        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                        <span>Guardar Situación MCT</span>
                      {/if}
                    </button>
                  </div>
                </form>
              </div>
              {:else}
                <div class={`border rounded-lg px-4 py-2.5 mb-5 text-xs flex items-center gap-2 ${appSession.isDarkMode ? 'bg-sky-500/10 border-sky-500/30 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
                  <span class="px-2 py-0.5 rounded bg-sky-500/20 font-bold text-[10px] uppercase">Solo vista</span>
                  <span>Tu nivel de acceso permite consultar Situaciones MCT y su conteo de órdenes, pero no crear, editar ni eliminar situaciones.</span>
                </div>
              {/if}

              <!-- BUSCADOR Y LISTADO DE SITUACIONES MCT -->
              <div class="space-y-3">
                <div class="flex flex-wrap items-center justify-between gap-3">
                  <h3 class="text-xs font-bold text-white uppercase tracking-wider flex items-center gap-2">
                    <svg class="w-4 h-4 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
                    <span>Listado de Situaciones Disponibles ({catalogsStore.statuses.length})</span>
                  </h3>
                  <div class="w-full sm:w-64">
                    <input 
                      type="text" 
                      bind:value={catalogsStore.statusSearch}
                      placeholder="Buscar por nombre o código..."
                      class="w-full px-3 py-1.5 text-xs rounded-lg border border-slate-700 bg-slate-900 text-white focus:outline-none focus:border-[#0080FF]"
                    />
                  </div>
                </div>

                <div class="overflow-x-auto border border-slate-700/60 rounded-xl">
                  <table class="w-full text-left text-xs border-collapse">
                    <thead>
                      <tr class={`border-b font-semibold ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                        <th class="p-3 w-16 text-center">Orden</th>
                        <th class="p-3">Situación MCT / Visualización</th>
                        <th class="p-3">Código Interno</th>
                        <th class="p-3 text-center">Tipo de Estado</th>
                        <th class="p-3 text-center">Órdenes Asignadas</th>
                        <th class="p-3 text-center">Naturaleza</th>
                        {#if appSession.canManageCatStatuses}
                          <th class="p-3 text-right">Acciones</th>
                        {/if}
                      </tr>
                    </thead>
                    <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-200 text-slate-800'}`}>
                      {#each catalogsStore.statuses.filter(s => !catalogsStore.statusSearch || s.name.toLowerCase().includes(catalogsStore.statusSearch.toLowerCase()) || s.code.toLowerCase().includes(catalogsStore.statusSearch.toLowerCase())) as s (s.id)}
                        {@const safeStatusHex = sanitizeHexColor(s.color_hex, '#0080FF')}
                        <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-50'}`}>
                          <!-- Orden -->
                          <td class="p-3 text-center font-mono font-bold text-slate-400">
                            {s.sort_order}
                          </td>

                          <!-- Insignia y Nombre -->
                          <td class="p-3">
                            <div class="flex items-center gap-2.5">
                              <span 
                                class="w-3.5 h-3.5 rounded-full flex-shrink-0 shadow-sm"
                                style={`background-color: ${safeStatusHex}; box-shadow: 0 0 8px ${safeStatusHex}66;`}
                              ></span>
                              <span 
                                class="px-2.5 py-1 rounded-md text-xs font-bold inline-block border"
                                style={getDynamicBadgeStyle(s.color_hex)}
                              >
                                {s.name}
                              </span>
                            </div>
                          </td>

                          <!-- Código -->
                          <td class="p-3 font-mono text-[11px] text-slate-300">
                            <span class="px-2 py-0.5 rounded bg-slate-800 border border-slate-700">
                              {s.code}
                            </span>
                          </td>

                          <!-- Tipo de Estado -->
                          <td class="p-3 text-center">
                            {#if s.is_final}
                              <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                                Cierre Final
                              </span>
                            {:else}
                              <span class="px-2 py-0.5 rounded-full text-[10px] font-medium bg-blue-500/10 text-blue-300 border border-blue-500/20">
                                En Proceso
                              </span>
                            {/if}
                          </td>

                          <!-- Conteo de Órdenes -->
                          <td class="p-3 text-center font-mono">
                            {#if Number(s.orders_count || 0) > 0}
                              <span class="px-2 py-0.5 rounded-full text-xs font-bold bg-amber-500/20 text-amber-300 border border-amber-500/30">
                                {s.orders_count} OTs
                              </span>
                            {:else}
                              <span class="text-slate-500 text-[11px]">0</span>
                            {/if}
                          </td>

                          <!-- Naturaleza (Etiqueta MCT libre) -->
                          <td class="p-3 text-center">
                            <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-slate-800/90 text-slate-300 border border-slate-700 font-mono">
                              Etiqueta MCT
                            </span>
                          </td>

                          <!-- Acciones -->
                          {#if appSession.canManageCatStatuses}
                            <td class="p-3 text-right">
                              <div class="flex items-center justify-end gap-1.5">
                                <button
                                  type="button"
                                  onclick={() => catalogsStore.openEditStatusModal(s)}
                                  class="p-1.5 rounded-lg text-slate-300 hover:text-white hover:bg-slate-800 transition cursor-pointer"
                                  title="Editar nombre, color u orden"
                                  aria-label={`Editar situación ${s.name}`}
                                >
                                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
                                </button>

                                <button
                                  type="button"
                                  onclick={() => catalogsStore.openDeleteStatusModal(s)}
                                  class="p-1.5 rounded-lg text-rose-400 hover:text-rose-300 hover:bg-rose-500/10 transition cursor-pointer"
                                  title={Number(s.orders_count || 0) > 0 ? `Eliminar etiqueta (limpiará etiqueta en ${s.orders_count} OTs)` : "Eliminar situación"}
                                  aria-label={`Eliminar situación ${s.name}`}
                                >
                                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                                </button>
                              </div>
                            </td>
                          {/if}
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              </div>

            </div>
          </div>
        {/if}

      </div>

<!-- MODAL DE CONFIRMACIÓN PARA VINCULAR SUCURSAL JIREH A BASE OPERATIVA -->
{#if catalogsStore.isMapBaseModalOpen && catalogsStore.targetBaseForMapping}
  <ModalShell
    zIndexClass="z-[9998]"
    ariaLabelledby="map-base-modal-title"
    panelClass="w-full max-w-md rounded-2xl border border-[#0080FF]/30 bg-[#0d1424] shadow-2xl shadow-blue-950/50 p-6 space-y-5 text-white animate-in zoom-in-95 duration-150"
  >
      <!-- Encabezado con Icono y Título -->
      <div class="flex items-start gap-4">
        <div class="w-12 h-12 rounded-xl bg-[#0080FF]/15 border border-[#0080FF]/30 flex items-center justify-center flex-shrink-0 text-[#0080FF]">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/>
          </svg>
        </div>
        <div class="space-y-1">
          <h3 id="map-base-modal-title" class="text-base font-bold text-white tracking-tight">
            ¿Confirmar Vinculación de Sucursal?
          </h3>
          <p class="text-xs text-slate-300 leading-relaxed">
            Se asignará la base operativa seleccionada a todas las órdenes pertenecientes a esta sucursal de origen.
          </p>
        </div>
      </div>

      <!-- Tarjeta Resumen de la Operación -->
      <div class="p-3.5 rounded-xl border border-slate-700/60 bg-[#060a14]/60 space-y-2 text-xs">
        <div class="flex items-center justify-between py-1 border-b border-slate-800">
          <span class="text-slate-400">Sucursal de Origen:</span>
          <span class="font-bold text-white font-mono uppercase">{catalogsStore.pendingMapJirehBranch}</span>
        </div>
        <div class="flex items-center justify-between py-1 border-b border-slate-800">
          <span class="text-slate-400">Sistema de Origen:</span>
          <span class="font-bold text-slate-300 font-mono uppercase bg-slate-800 border border-slate-700 px-2 py-0.5 rounded text-[10px]">
            {catalogsStore.pendingMapSourceSystem}
          </span>
        </div>
        <div class="flex items-center justify-between py-1 border-b border-slate-800">
          <span class="text-slate-400">Base Interna Destino:</span>
          <span class="font-bold text-[#0080FF] flex items-center gap-1.5">
            <span class="w-2 h-2 rounded-full bg-[#0080FF]"></span>
            {catalogsStore.targetBaseForMapping.name} ({catalogsStore.targetBaseForMapping.code})
          </span>
        </div>
        <div class="flex items-center justify-between py-1">
          <span class="text-slate-400">Órdenes a Vincular:</span>
          <span class="px-2 py-0.5 rounded-full font-mono text-[11px] font-bold bg-blue-500/20 text-[#0080FF] border border-blue-500/30">
            {catalogsStore.pendingMapOrdersCount} OTs
          </span>
        </div>
      </div>

      <!-- Aviso informativo de seguridad y visibilidad -->
      <div class="p-3 rounded-lg bg-emerald-500/10 border border-emerald-500/25 text-[11px] text-emerald-300 leading-relaxed flex items-start gap-2">
        <svg class="w-4 h-4 text-emerald-400 flex-shrink-0 mt-0.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/>
        </svg>
        <span>
          Al confirmar, estas órdenes quedarán habilitadas inmediatamente en la Mesa de Control y los sectores asociados a esta base podrán vincularse correctamente.
        </span>
      </div>

      <!-- Botones de Acción -->
      <div class="flex items-center justify-end gap-3 pt-2 border-t border-slate-800">
        <button
          type="button"
          onclick={catalogsStore.closeMapBaseModal}
          disabled={catalogsStore.isMappingBaseExecuting}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 text-xs font-semibold transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.executeMapBaseAction}
          disabled={catalogsStore.isMappingBaseExecuting}
          class="px-5 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold transition shadow-lg shadow-blue-500/30 flex items-center gap-2 cursor-pointer active:scale-95 disabled:opacity-50"
        >
          {#if catalogsStore.isMappingBaseExecuting}
            <div class="w-3.5 h-3.5 border-2 border-white border-t-transparent rounded-full animate-spin"></div>
            <span>Vinculando...</span>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/>
            </svg>
            <span>Confirmar Vinculación</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL DE EDICIÓN DE TÉCNICO DE CAMPO (SIN EMOJIS) -->
{#if catalogsStore.editingTechnician}
  <ModalShell
    zIndexClass="z-[9998]"
    ariaLabelledby="edit-tech-modal-title"
    backdropClass="fixed inset-0 z-[9998] flex items-center justify-center p-4 bg-black/80 backdrop-blur-sm"
    panelClass="w-full max-w-md rounded-2xl border border-sky-500/30 bg-[#0d1424] shadow-2xl shadow-sky-950/40 p-6 space-y-5 text-white"
  >
      <!-- Encabezado con Icono y Título -->
      <div class="flex items-start gap-4">
        <div class="w-11 h-11 rounded-xl bg-sky-500/10 border border-sky-500/30 flex items-center justify-center flex-shrink-0 text-sky-400">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"></path></svg>
        </div>
        <div class="space-y-1">
          <h3 id="edit-tech-modal-title" class="text-base font-bold text-white tracking-tight">
            Editar Técnico de Campo
          </h3>
          <p class="text-xs text-slate-400 leading-relaxed">
            Modifica los datos del técnico. Se validará duplicidad de DNI y Nombre en el catálogo.
          </p>
        </div>
      </div>

      <!-- Formulario de Edición -->
      <div class="space-y-3.5 text-xs">
        <div>
          <label for="edit-tech-name" class="block text-[11px] text-slate-300 mb-1 font-medium">Nombre Completo <span class="text-rose-400">*</span>:</label>
          <input 
            id="edit-tech-name"
            type="text" 
            bind:value={catalogsStore.editTechName} 
            placeholder="Ej: JUAN PEREZ"
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white uppercase focus:border-sky-500 focus:outline-none transition"
          />
        </div>

        <div>
          <label for="edit-tech-dni" class="block text-[11px] text-slate-300 mb-1 font-medium">DNI (Identidad) <span class="text-rose-400">*</span>:</label>
          <input 
            id="edit-tech-dni"
            type="text" 
            bind:value={catalogsStore.editTechDni} 
            placeholder="Ej: 0501199012345"
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white uppercase font-mono focus:border-sky-500 focus:outline-none transition"
          />
        </div>

        <div>
          <label for="edit-tech-company" class="block text-[11px] text-slate-300 mb-1 font-medium">Empresa / Proveedor <span class="text-rose-400">*</span>:</label>
          <select 
            id="edit-tech-company"
            bind:value={catalogsStore.editTechCompanyId}
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white focus:border-sky-500 focus:outline-none transition"
          >
            <option value="">-- Seleccionar Empresa (Obligatorio) --</option>
            {#each catalogsStore.companies as comp}
              <option value={comp.id}>{comp.name}</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="edit-tech-base" class="block text-[11px] text-slate-300 mb-1 font-medium">
            Base Operativa Asignada {#if !appSession.currentUser?.all_bases}<span class="text-rose-400">*</span>{/if}:
          </label>
          <select 
            id="edit-tech-base"
            bind:value={catalogsStore.editTechBaseId}
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white focus:border-sky-500 focus:outline-none transition"
          >
            <option value="">
              {appSession.currentUser?.all_bases ? '-- Sin Base Asignada (Desvincular) --' : '-- Seleccionar Base (Obligatorio) --'}
            </option>
            {#each catalogsStore.bases as b}
              <option value={b.id}>{b.name} ({b.code})</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="edit-tech-role" class="block text-[11px] text-slate-300 mb-1 font-medium">Rol Operativo <span class="text-rose-400">*</span>:</label>
          <select
            id="edit-tech-role"
            bind:value={catalogsStore.editTechCrewRole}
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white font-medium focus:border-sky-500 focus:outline-none transition"
          >
            <option value="LIDER">Líder de Cuadrilla (OTs, Monitoreo y Checklists)</option>
            <option value="AUXILIAR">Auxiliar / Ayudante (Solo Checklists)</option>
          </select>
          <p class="text-[10px] text-slate-400 mt-1">
            {#if catalogsStore.editTechCrewRole === 'AUXILIAR'}
              Se ocultará en asignación de OTs, Monitoreo y Productividad; solo saldrá en Checklists.
            {:else}
              Disponible en asignación de OTs, Monitoreo de Técnicos, Productividad y Checklists.
            {/if}
          </p>
        </div>

        <div>
          <label for="edit-tech-spec" class="block text-[11px] text-slate-300 mb-1 font-medium">Especialidad Sugerida (Opcional):</label>
          <select
            id="edit-tech-spec"
            disabled={catalogsStore.editTechCrewRole === 'AUXILIAR'}
            bind:value={catalogsStore.editTechDefaultCategory}
            class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white disabled:opacity-50 focus:border-sky-500 focus:outline-none transition"
          >
            <option value="">{catalogsStore.editTechCrewRole === 'AUXILIAR' ? 'No aplica a Auxiliares' : 'Flexible (Lo define MCT cada día)'}</option>
            {#each catalogsStore.subcategories as sub}
              <option value={sub.code}>{sub.name}</option>
            {/each}
          </select>
        </div>
      </div>

      <!-- Botones de Acción -->
      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={catalogsStore.closeEditTechnician}
          disabled={catalogsStore.isUpdatingTech}
          class="px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition"
        >
          Cancelar
        </button>

        <button
          type="button"
          onclick={catalogsStore.handleUpdateTechnician}
          disabled={catalogsStore.isUpdatingTech || !catalogsStore.editTechName.trim() || !catalogsStore.editTechDni.trim() || !catalogsStore.editTechCompanyId || (!catalogsStore.editTechBaseId && !appSession.currentUser?.all_bases)}
          class="px-5 py-2.5 rounded-xl text-xs font-bold transition-all bg-[#0080FF] hover:bg-[#0070E0] text-white shadow-lg shadow-sky-900/50 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer active:scale-95"
        >
          {catalogsStore.isUpdatingTech ? 'Guardando...' : 'Guardar Cambios'}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: ACTIVAR / DESACTIVAR TÉCNICO CON OBSERVACIÓN OBLIGATORIA -->
{#if catalogsStore.statusTargetTechnician}
  {@const targetTech = catalogsStore.statusTargetTechnician}
  {@const openFieldOrders = targetTech.scheduled_active_orders_count ?? targetTech.active_orders_count ?? 0}
  {@const isDeactivating = !catalogsStore.statusTargetActive}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
    <div class="flex items-center gap-3">
      <div class={`w-10 h-10 rounded-xl flex items-center justify-center border flex-shrink-0 ${
        isDeactivating
          ? 'bg-amber-500/15 text-amber-400 border-amber-500/30'
          : 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
      }`}>
        {#if isDeactivating}
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 9v6m4-6v6m7-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
        {:else}
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
        {/if}
      </div>
      <div>
        <h3 class="text-sm font-bold text-white">
          {isDeactivating ? 'Desactivar Técnico de Campo' : 'Reactivar Técnico de Campo'}
        </h3>
        <p class="text-xs text-slate-400">
          {isDeactivating
            ? 'Saldrá de los selectores de asignación y checklists sin perder su historial.'
            : 'Volverá a estar disponible en asignaciones, monitoreo y checklists.'}
        </p>
      </div>
    </div>

    <div class="rounded-xl border border-slate-800 bg-[#060a14] p-3 text-xs space-y-1">
      <div class="font-bold text-[#0080FF]">{targetTech.full_name}</div>
      <div class="text-slate-300 flex flex-wrap items-center gap-2 text-[11px]">
        <span class="font-mono text-amber-400">DNI: {targetTech.code || 'SIN DNI'}</span>
        <span>·</span>
        <span>{targetTech.contractor_name || 'Sin Empresa'}</span>
        <span>·</span>
        <span>{targetTech.base_name || 'Sin Base'}</span>
      </div>
    </div>

    {#if isDeactivating && openFieldOrders > 0}
      <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 text-[11px] text-amber-200 leading-relaxed">
        <strong>Atención operativa:</strong> este técnico registra <strong>{openFieldOrders}</strong> orden(es) abierta(s) en campo. Al desactivarlo no podrá recibir nuevas asignaciones, pero sus órdenes actuales seguirán vinculadas a él hasta ser reasignadas o liquidadas.
      </div>
    {/if}

    {#if !isDeactivating && targetTech.status_note}
      <div class="rounded-xl border border-slate-700/70 bg-slate-900/60 p-2.5 text-[11px] text-slate-300">
        <span class="text-slate-400">Observación anterior:</span> {targetTech.status_note}
      </div>
    {/if}

    <div>
      <div class="flex items-center justify-between mb-1">
        <label for="tech-status-observation" class="text-[11px] text-slate-300 font-medium">
          Observación / Motivo <span class="text-rose-400">*</span>
        </label>
        <span class="text-[10px] font-mono text-slate-400">
          {catalogsStore.statusObservation.trim().length}/500
        </span>
      </div>
      <textarea
        id="tech-status-observation"
        rows="3"
        maxlength="500"
        bind:value={catalogsStore.statusObservation}
        placeholder={isDeactivating
          ? 'Ej: Baja definitiva por terminación laboral / Cambio de contratista...'
          : 'Ej: Reingreso operativo autorizado por Jefatura a base SPS...'}
        class="w-full p-2.5 rounded-xl border border-slate-700 bg-[#060a14] text-white text-xs focus:border-sky-500 focus:outline-none transition resize-none"
      ></textarea>
      <p class="text-[10px] text-slate-400 mt-1">
        Campo obligatorio (mínimo 5 caracteres). Quedará guardado en bitácora y exportación Excel.
      </p>
    </div>

    <div class="flex items-center justify-end gap-3 pt-1">
      <button
        type="button"
        onclick={catalogsStore.closeToggleTechnicianStatus}
        disabled={catalogsStore.isUpdatingTechStatus}
        class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
      >
        Cancelar
      </button>
      <button
        type="button"
        data-testid="tech-confirm-status-btn"
        onclick={() => void catalogsStore.handleConfirmTechnicianStatusChange()}
        disabled={catalogsStore.isUpdatingTechStatus || catalogsStore.statusObservation.trim().length < 5}
        class={`px-4 py-2 rounded-xl text-xs font-bold text-white transition cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed ${
          isDeactivating
            ? 'bg-amber-600 hover:bg-amber-500'
            : 'bg-emerald-600 hover:bg-emerald-500'
        }`}
      >
        {catalogsStore.isUpdatingTechStatus
          ? 'Aplicando...'
          : isDeactivating
            ? 'Confirmar Desactivación'
            : 'Confirmar Reactivación'}
      </button>
    </div>
  </ModalShell>
{/if}

<!-- MODAL: EDITAR SECTORIZACIÓN (SIN EMOJIS) -->
{#if catalogsStore.isEditingSectorModalOpen && catalogsStore.editingSector}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-blue-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">Editar Sectorización</h3>
          <p class="text-xs text-slate-400">Actualizar datos del sector operativo</p>
        </div>
      </div>

      <div class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-sec-base">
            Base / Sucursal Operativa <span class="text-rose-400">*</span>
          </label>
          <select
            id="edit-sec-base"
            bind:value={catalogsStore.editSectorBaseId}
            required
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white font-semibold focus:outline-none focus:border-[#0080FF]"
          >
            <option value="" disabled>-- Selecciona Base (Obligatorio) --</option>
            {#each catalogsStore.bases as b}
              <option value={b.id}>{b.name} ({b.code})</option>
            {/each}
          </select>
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-sec-name">
            Nombre del Sector <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-sec-name"
            type="text"
            bind:value={catalogsStore.editSectorName}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white uppercase focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-sec-code">
            Código / Identificador (Opcional)
          </label>
          <input
            id="edit-sec-code"
            type="text"
            bind:value={catalogsStore.editSectorCode}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white uppercase font-mono focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-sec-desc">
            Descripción (Opcional)
          </label>
          <textarea
            id="edit-sec-desc"
            bind:value={catalogsStore.editSectorDescription}
            rows="2"
            class="w-full bg-slate-900 border border-slate-700 rounded-xl p-2.5 text-xs text-white focus:outline-none focus:border-[#0080FF]"
          ></textarea>
        </div>
      </div>

      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={() => { catalogsStore.isEditingSectorModalOpen = false; catalogsStore.editingSector = null; }}
          disabled={catalogsStore.isUpdatingSector}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleUpdateSector}
          disabled={catalogsStore.isUpdatingSector || !catalogsStore.editSectorName.trim() || !catalogsStore.editSectorBaseId}
          class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs transition-all shadow-lg flex items-center gap-1.5 cursor-pointer"
        >
          {#if catalogsStore.isUpdatingSector}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Guardando...</span>
          {:else}
            <span>Guardar Cambios</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: EDITAR BASE OPERATIVA -->
{#if catalogsStore.isEditingBaseModalOpen && catalogsStore.editingBase}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-blue-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4"/></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">Editar Base Operativa</h3>
          <p class="text-xs text-slate-400">Actualizar código y nombre de la base oficial</p>
        </div>
      </div>

      <div class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-base-code">
            Código de Base <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-base-code"
            type="text"
            bind:value={catalogsStore.editBaseCode}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white uppercase font-mono focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-base-name">
            Nombre de la Base <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-base-name"
            type="text"
            bind:value={catalogsStore.editBaseName}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white uppercase focus:outline-none focus:border-[#0080FF]"
          />
        </div>
      </div>

      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={() => { catalogsStore.isEditingBaseModalOpen = false; catalogsStore.editingBase = null; }}
          disabled={catalogsStore.isUpdatingBase}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleUpdateBase}
          disabled={catalogsStore.isUpdatingBase || !catalogsStore.editBaseCode.trim() || !catalogsStore.editBaseName.trim()}
          class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs transition-all shadow-lg flex items-center gap-1.5 cursor-pointer"
        >
          {#if catalogsStore.isUpdatingBase}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Guardando...</span>
          {:else}
            <span>Guardar Cambios</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: EDITAR SITUACIÓN MCT -->
{#if catalogsStore.editingStatus}
  <ModalShell
    zIndexClass="z-50"
    ariaLabelledby="edit-status-modal-title"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-[#0080FF]/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"/></svg>
        </div>
        <div>
          <h3 id="edit-status-modal-title" class="text-base font-bold text-white">Editar Situación MCT</h3>
          <p class="text-xs text-slate-400 font-mono">Código: {catalogsStore.editingStatus.code}</p>
        </div>
      </div>

      <div class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-status-name">
            Nombre de la Situación <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-status-name"
            type="text"
            bind:value={catalogsStore.editStatusName}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-status-order">
            Orden de Visualización
          </label>
          <input
            id="edit-status-order"
            type="number"
            bind:value={catalogsStore.editStatusSortOrder}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white font-mono focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-status-target-tab">
            Pestaña Destino en MCT <span class="text-rose-400">*</span>
          </label>
          <select
            id="edit-status-target-tab"
            bind:value={catalogsStore.editStatusTargetTab}
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white font-semibold focus:outline-none focus:border-[#0080FF] cursor-pointer"
          >
            <option value="ABIERTA">Abiertas</option>
            <option value="EN_EJECUCION">En Ejecución</option>
            <option value="EJECUTADA">OT Ejecutadas</option>
            <option value="ANULADA">Anuladas</option>
          </select>
        </div>

        <div class="p-3 rounded-xl bg-slate-900/60 border border-slate-800 space-y-2">
          <div class="flex items-center justify-between">
            <span class="font-semibold text-slate-300">Color Distintivo:</span>
            <div class="flex items-center gap-2">
              <input 
                type="color" 
                bind:value={catalogsStore.editStatusColor}
                class="w-6 h-6 rounded border-0 cursor-pointer bg-transparent"
                title="Seleccionar color"
              />
              <span class="font-mono font-bold text-white text-[11px] px-2 py-0.5 rounded bg-slate-800">
                {catalogsStore.editStatusColor.toUpperCase()}
              </span>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 pt-1">
            {#each PRESET_STATUS_COLORS as color}
              <button
                type="button"
                onclick={() => catalogsStore.editStatusColor = color}
                class={`w-5 h-5 rounded-full transition-transform cursor-pointer ${
                  catalogsStore.editStatusColor.toLowerCase() === color.toLowerCase() 
                    ? 'ring-2 ring-white scale-110 shadow-md' 
                    : 'hover:scale-105 opacity-80'
                }`}
                style={`background-color: ${color};`}
                aria-label={`Seleccionar color ${color}`}
              ></button>
            {/each}
          </div>
        </div>

        <label class="flex items-center gap-2 cursor-pointer pt-1">
          <input 
            type="checkbox" 
            bind:checked={catalogsStore.editStatusIsFinal}
            class="rounded accent-[#0080FF] w-4 h-4 cursor-pointer"
          />
          <span class="text-xs text-slate-200 font-medium">¿Es Estado de Cierre Final?</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={catalogsStore.closeEditStatusModal}
          disabled={catalogsStore.isUpdatingStatus}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleUpdateStatus}
          disabled={catalogsStore.isUpdatingStatus || !catalogsStore.editStatusName.trim()}
          class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs transition-all shadow-lg flex items-center gap-1.5 cursor-pointer"
        >
          {#if catalogsStore.isUpdatingStatus}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Guardando...</span>
          {:else}
            <span>Guardar Cambios</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: EDITAR SUBCLASIFICACIÓN OPERATIVA -->
{#if catalogsStore.editingSubcategory}
  <ModalShell
    zIndexClass="z-50"
    ariaLabelledby="edit-subcat-modal-title"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-[#0080FF]/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"/></svg>
        </div>
        <div>
          <h3 id="edit-subcat-modal-title" class="text-base font-bold text-white">Editar Subclasificación Operativa</h3>
          <p class="text-xs text-slate-400">Personaliza el nombre, código, color y descripción</p>
        </div>
      </div>

      <form onsubmit={(e) => { e.preventDefault(); catalogsStore.handleUpdateSubcategory(); }} class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-subcat-name">
            Nombre Descriptivo <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-subcat-name"
            type="text"
            bind:value={catalogsStore.editSubcatName}
            maxlength="100"
            required
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-subcat-code">
            Código Único <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-subcat-code"
            type="text"
            bind:value={catalogsStore.editSubcatCode}
            maxlength="50"
            required
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white uppercase font-mono focus:outline-none focus:border-[#0080FF]"
          />
          <p class="text-[10px] text-slate-400 mt-1">
            Si modificas el código, los tipos de orden vinculados se reasignarán automáticamente.
          </p>
        </div>

        <div class="p-3 rounded-xl bg-slate-900/60 border border-slate-800 space-y-2">
          <div class="flex items-center justify-between">
            <span class="font-semibold text-slate-300">Color Distintivo:</span>
            <div class="flex items-center gap-2">
              <input 
                type="color" 
                bind:value={catalogsStore.editSubcatColor}
                class="w-6 h-6 rounded border-0 cursor-pointer bg-transparent"
                title="Seleccionar color"
              />
              <span class="font-mono font-bold text-white text-[11px] px-2 py-0.5 rounded bg-slate-800">
                {catalogsStore.editSubcatColor.toUpperCase()}
              </span>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 pt-1">
            {#each PRESET_STATUS_COLORS as color}
              <button
                type="button"
                onclick={() => catalogsStore.editSubcatColor = color}
                class={`w-5 h-5 rounded-full transition-transform cursor-pointer ${
                  catalogsStore.editSubcatColor.toLowerCase() === color.toLowerCase() 
                    ? 'ring-2 ring-white scale-110 shadow-md' 
                    : 'hover:scale-105 opacity-80'
                }`}
                style={`background-color: ${color};`}
                aria-label={`Seleccionar color ${color}`}
              ></button>
            {/each}
          </div>
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="edit-subcat-desc">
            Descripción (Opcional)
          </label>
          <input
            id="edit-subcat-desc"
            type="text"
            bind:value={catalogsStore.editSubcatDescription}
            placeholder="Descripción breve de esta subclasificación..."
            class="w-full bg-slate-900 border border-slate-700 rounded-xl px-3 py-2 text-xs text-white focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div class="flex items-center justify-end gap-3 pt-2">
          <button
            type="button"
            onclick={catalogsStore.closeEditSubcategoryModal}
            disabled={catalogsStore.isUpdatingSubcat}
            class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={catalogsStore.isUpdatingSubcat || !catalogsStore.editSubcatName.trim() || !catalogsStore.editSubcatCode.trim()}
            class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs transition-all shadow-lg flex items-center gap-1.5 cursor-pointer"
          >
            {#if catalogsStore.isUpdatingSubcat}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>Guardando...</span>
            {:else}
              <span>Guardar Cambios</span>
            {/if}
          </button>
        </div>
      </form>
  </ModalShell>
{/if}

<!-- MODAL: CONFIRMAR ELIMINACIÓN DE SITUACIÓN MCT -->
{#if catalogsStore.deletingStatus}
  <ModalShell
    zIndexClass="z-50"
    ariaLabelledby="delete-status-modal-title"
    panelClass="bg-[#0f172a] border border-rose-500/40 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-rose-500/15 text-rose-400 flex items-center justify-center border border-rose-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
        </div>
        <div>
          <h3 id="delete-status-modal-title" class="text-base font-bold text-white">Eliminar Situación MCT</h3>
          <p class="text-xs text-slate-400">Esta acción removerá el estado del catálogo</p>
        </div>
      </div>

      <div class="p-3.5 rounded-xl bg-slate-900 border border-slate-800 text-xs space-y-2">
        <div class="flex items-center justify-between">
          <span class="text-slate-400">Nombre:</span>
          <span class="font-bold text-white">{catalogsStore.deletingStatus.name}</span>
        </div>
        <div class="flex items-center justify-between">
          <span class="text-slate-400">Código:</span>
          <span class="font-mono text-slate-300">{catalogsStore.deletingStatus.code}</span>
        </div>
        <div class="flex items-center justify-between">
          <span class="text-slate-400">Órdenes asignadas:</span>
          <span class="font-mono font-bold {Number(catalogsStore.deletingStatus.orders_count || 0) > 0 ? 'text-amber-400' : 'text-slate-400'}">
            {catalogsStore.deletingStatus.orders_count || 0} OTs
          </span>
        </div>
      </div>

      {#if Number(catalogsStore.deletingStatus.orders_count || 0) > 0}
        <div class="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-300 space-y-1.5">
          <div class="font-bold flex items-center gap-1.5">
            <svg class="w-4 h-4 text-amber-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
            <span>Aviso: Etiqueta aplicada en {catalogsStore.deletingStatus.orders_count} {catalogsStore.deletingStatus.orders_count === 1 ? 'orden' : 'órdenes'}</span>
          </div>
          <p class="text-[11px] text-amber-200/90 leading-relaxed">
            Al eliminar esta etiqueta operativa del catálogo, se retirará únicamente la etiqueta visual de esas órdenes (su estado oficial de Ámbito Estratégico no se verá afectado).
          </p>
        </div>
      {:else}
        <p class="text-xs text-rose-300/90 leading-relaxed">
          ¿Estás seguro de que deseas eliminar permanentemente esta etiqueta del catálogo? Esta acción no se puede deshacer.
        </p>
      {/if}

      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={catalogsStore.closeDeleteStatusModal}
          disabled={catalogsStore.isDeletingStatus}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleConfirmDeleteStatus}
          disabled={catalogsStore.isDeletingStatus}
          class="px-4 py-2 rounded-xl bg-rose-600 hover:bg-rose-500 disabled:opacity-40 disabled:cursor-not-allowed text-white font-bold text-xs transition-all shadow-lg flex items-center gap-1.5 cursor-pointer"
          title="Confirmar eliminación"
        >
          {#if catalogsStore.isDeletingStatus}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Eliminando...</span>
          {:else}
            <span>Confirmar Eliminación</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: REGISTRAR / EDITAR SISTEMA EXTERNO -->
{#if catalogsStore.isSystemModalOpen}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-md w-full p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-blue-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 7v10c0 2 1.5 3 3.5 3h9c2 0 3.5-1 3.5-3V7M4 7c0-2 1.5-3 3.5-3h9c2 0 3.5 1 3.5 3M4 7h16m-5 5h.01M9 12h.01M9 16h6"/></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">
            {catalogsStore.systemModalMode === 'create' ? 'Registrar Nuevo Sistema / Gestión' : 'Editar Sistema de Origen'}
          </h3>
          <p class="text-xs text-slate-400">
            {catalogsStore.systemModalMode === 'create' ? 'Crea un nuevo origen de órdenes para mapear sus reportes Excel' : 'Actualiza los datos del sistema de origen'}
          </p>
        </div>
      </div>

      {#if catalogsStore.systemModalError}
        <div class="p-2.5 rounded-lg bg-rose-500/15 border border-rose-500/30 text-rose-300 text-xs">
          {catalogsStore.systemModalError}
        </div>
      {/if}

      <div class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="sys-code">
            Código Único del Sistema <span class="text-rose-400">*</span>
          </label>
          <input
            id="sys-code"
            type="text"
            bind:value={catalogsStore.systemFormCode}
            disabled={catalogsStore.systemModalMode === 'edit'}
            placeholder="Ej: ISP / SIGO / FIBRA"
            class={`w-full p-2 rounded-lg border uppercase font-mono bg-[#0a0f1d] border-slate-700 text-white ${catalogsStore.systemModalMode === 'edit' ? 'opacity-60 cursor-not-allowed' : ''}`}
          />
          <span class="text-[10px] text-slate-500 mt-0.5 block">Identificador corto en mayúsculas (no modificable después).</span>
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="sys-name">
            Nombre de la Gestión o Sistema <span class="text-rose-400">*</span>
          </label>
          <input
            id="sys-name"
            type="text"
            bind:value={catalogsStore.systemFormName}
            placeholder="Ej: ISP - Sistema de Fibra Óptica"
            class="w-full p-2 rounded-lg border bg-[#0a0f1d] border-slate-700 text-white"
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="sys-desc">
            Descripción (Opcional)
          </label>
          <textarea
            id="sys-desc"
            bind:value={catalogsStore.systemFormDescription}
            rows="2"
            placeholder="Ej: Sistema utilizado para las bases de Cortés y Yoro..."
            class="w-full p-2 rounded-lg border bg-[#0a0f1d] border-slate-700 text-white resize-none"
          ></textarea>
        </div>
      </div>

      <div class="flex items-center justify-end gap-2.5 pt-3 border-t border-slate-800">
        <button
          type="button"
          onclick={() => catalogsStore.isSystemModalOpen = false}
          disabled={catalogsStore.isSavingSystem}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleSaveSystem}
          disabled={catalogsStore.isSavingSystem || !catalogsStore.systemFormCode.trim() || !catalogsStore.systemFormName.trim()}
          class="px-5 py-2 bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs rounded-xl shadow-md transition-all flex items-center gap-1.5 cursor-pointer"
        >
          {#if catalogsStore.isSavingSystem}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Guardando...</span>
          {:else}
            <span>{catalogsStore.systemModalMode === 'create' ? 'Crear Sistema' : 'Actualizar'}</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: REGLAS CONTRACTUALES Y TOPES OPERATIVOS POR EMPRESA / PROVEEDOR -->
{#if catalogsStore.editingCompany}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-2xl w-full max-h-[90vh] flex flex-col shadow-2xl overflow-hidden animate-in zoom-in-95 duration-150"
  >
      <div class="px-6 py-4 bg-[#090e1a] border-b border-slate-800 flex items-center justify-between gap-3">
        <div>
          <h3 class="text-base font-bold text-white">Reglas Operativas del Proveedor</h3>
          <p class="text-xs text-slate-400">
            Se aplican automáticamente a todas las cuadrillas vinculadas a <strong class="text-[#0080FF]">{catalogsStore.editingCompany.name}</strong>.
          </p>
        </div>
        <button
          type="button"
          onclick={catalogsStore.closeEditCompanyModal}
          class="p-2 rounded-xl text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
          title="Cerrar"
        >
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
        </button>
      </div>

      <div class="flex-1 overflow-y-auto p-6 space-y-5 text-xs">
        <div>
          <label for="edit-comp-name" class="block font-semibold text-slate-300 mb-1.5">
            Nombre de la Empresa / Contratista <span class="text-rose-400">*</span>
          </label>
          <input
            id="edit-comp-name"
            type="text"
            bind:value={catalogsStore.editCompanyName}
            class="w-full bg-[#060a14] border border-slate-700 rounded-xl px-3 py-2 text-xs text-white font-semibold focus:outline-none focus:border-[#0080FF]"
          />
        </div>

        <div class="space-y-2">
          <span class="block font-semibold text-slate-300">Política de Combinación Diaria por Técnico:</span>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <button
              type="button"
              onclick={() => catalogsStore.editCompanyAllowMixed = false}
              class={`p-3 rounded-xl border text-left transition cursor-pointer ${
                !catalogsStore.editCompanyAllowMixed
                  ? 'bg-amber-500/15 border-amber-400 ring-1 ring-amber-400/50 text-white'
                  : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
              }`}
            >
              <div class="font-bold text-amber-300">Exclusivo por día (No mixtear)</div>
              <p class="text-[11px] text-slate-400 mt-0.5">
                La 1ª OT del día fija el tipo de trabajo (ej. solo Instalación o solo Reparación).
              </p>
            </button>
            <button
              type="button"
              onclick={() => catalogsStore.editCompanyAllowMixed = true}
              class={`p-3 rounded-xl border text-left transition cursor-pointer ${
                catalogsStore.editCompanyAllowMixed
                  ? 'bg-emerald-500/15 border-emerald-400 ring-1 ring-emerald-400/50 text-white'
                  : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
              }`}
            >
              <div class="font-bold text-emerald-300">Mixto / Libre</div>
              <p class="text-[11px] text-slate-400 mt-0.5">
                El técnico puede llevar distintos tipos de OT en la misma jornada.
              </p>
            </button>
          </div>
        </div>

        <label class="flex items-start gap-2.5 p-3 rounded-xl bg-[#060a14] border border-slate-800 cursor-pointer select-none">
          <input
            type="checkbox"
            bind:checked={catalogsStore.editCompanyAllowExceptions}
            class="mt-0.5 rounded border-slate-600 text-[#0080FF] focus:ring-[#0080FF]"
          />
          <div>
            <div class="font-bold text-slate-200">Permitir Excepciones MCT con motivo obligatorio</div>
            <p class="text-[11px] text-slate-400">
              Si un operador necesita superar el tope o mixtear por emergencia, deberá activar la excepción y escribir justificación en bitácora.
            </p>
          </div>
        </label>

        <div class="space-y-3 p-3.5 rounded-xl bg-[#090e1a] border border-blue-500/30">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div>
              <div class="font-bold text-white text-xs">Grupos / Bolsas de Capacidad Diaria (Regla Contractual)</div>
              <p class="text-[11px] text-slate-400 mt-0.5">
                Agrupa subclasificaciones bajo un mismo límite sin modificar JANTRAR (ej: Instalaciones + Reinstalaciones = 5; Todo en Uno + Resto = 7).
              </p>
            </div>
            <button
              type="button"
              onclick={catalogsStore.addEditableQuotaGroup}
              class="px-2.5 py-1 rounded-lg bg-[#0080FF]/20 hover:bg-[#0080FF] text-[#0080FF] hover:text-white border border-blue-500/40 font-bold text-[11px] transition cursor-pointer whitespace-nowrap"
            >
              + Agregar Grupo / Bolsa
            </button>
          </div>

          {#if catalogsStore.editCompanyQuotaGroups.length === 0}
            <div class="p-3 rounded-lg border border-dashed border-slate-700 text-center text-[11px] text-slate-400">
              Sin bolsas agrupadas: se aplicarán los topes individuales por categoría de abajo.
            </div>
          {:else}
            <div class="space-y-2.5">
              {#each catalogsStore.editCompanyQuotaGroups as grp, gIdx}
                <div class="p-3 rounded-xl bg-[#060a14] border border-slate-800 space-y-2.5">
                  <div class="flex flex-wrap items-center gap-2">
                    <input
                      type="text"
                      bind:value={grp.name}
                      placeholder="Nombre del grupo (ej: Instalaciones o Todo en Uno)"
                      aria-label={`Nombre del grupo ${gIdx + 1}`}
                      class="flex-1 min-w-[180px] bg-slate-950 border border-slate-700 rounded-lg px-2.5 py-1.5 text-xs text-white font-semibold focus:outline-none focus:border-[#0080FF]"
                    />
                    <div class="flex items-center gap-1.5">
                      <span class="text-[11px] text-slate-400">Tope/día:</span>
                      <input
                        type="number"
                        min="1"
                        max="99"
                        bind:value={grp.daily_max_orders}
                        aria-label={`Tope máximo diario para grupo ${gIdx + 1}`}
                        class="w-16 bg-slate-950 border border-slate-700 rounded-lg px-2 py-1.5 text-xs text-white font-mono font-bold text-center focus:outline-none focus:border-[#0080FF]"
                      />
                    </div>
                    <button
                      type="button"
                      onclick={() => catalogsStore.removeEditableQuotaGroup(gIdx)}
                      class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 hover:text-rose-300 transition cursor-pointer"
                      title="Eliminar grupo"
                    >
                      <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                    </button>
                  </div>

                  <div class="flex flex-wrap gap-1.5">
                    {#each catalogsStore.subcategories as sub}
                      <button
                        type="button"
                        onclick={() => catalogsStore.toggleQuotaGroupCategory(gIdx, sub.code)}
                        class={`px-2 py-1 rounded-lg border text-[11px] font-semibold flex items-center gap-1.5 transition cursor-pointer ${
                          grp.category_codes.includes(sub.code.trim().toUpperCase())
                            ? 'bg-[#0080FF]/20 border-[#0080FF] text-white'
                            : 'bg-slate-950 border-slate-800 text-slate-400 hover:border-slate-600'
                        }`}
                      >
                        <span class="w-2 h-2 rounded-full" style={`background-color: ${sanitizeHexColor(sub.color, '#0080FF')};`}></span>
                        <span>{sub.name}</span>
                      </button>
                    {/each}
                  </div>

                  <label class="flex items-center gap-2 text-[11px] text-amber-300/90 cursor-pointer select-none pt-1">
                    <input
                      type="checkbox"
                      checked={grp.is_catch_all}
                      onchange={() => catalogsStore.toggleQuotaGroupCatchAll(gIdx)}
                      class="rounded border-amber-500/60 text-amber-500 focus:ring-amber-400"
                    />
                    <span>Incluir automáticamente el resto de tipos no asignados a otros grupos (Catch-All)</span>
                  </label>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <div class="space-y-2 p-3.5 rounded-xl bg-[#090e1a] border border-amber-500/30">
          <div>
            <div class="font-bold text-amber-300 text-xs">Garantías con Exención Condicional (Obligación del Proveedor)</div>
            <p class="text-[11px] text-slate-400 mt-0.5">
              Al asignar en MCT una OT de estas categorías, el operador confirmará si fue falla del proveedor (NO suma cupo ni mixtea) o ajena al proveedor (SÍ consume cupo).
            </p>
          </div>
          <div class="flex flex-wrap gap-1.5 pt-1">
            {#each catalogsStore.subcategories as sub (sub.id)}
              <button
                type="button"
                onclick={() => catalogsStore.toggleCompanyWarrantyCategory(sub.code)}
                class={`px-2.5 py-1 rounded-lg border text-[11px] font-semibold flex items-center gap-1.5 transition cursor-pointer ${
                  catalogsStore.editCompanyWarrantyCategories.includes(sub.code.trim().toUpperCase())
                    ? 'bg-amber-500/20 border-amber-400 text-amber-200 font-bold'
                    : 'bg-[#060a14] border-slate-800 text-slate-400 hover:border-slate-600'
                }`}
              >
                <span class="w-2 h-2 rounded-full" style={`background-color: ${sanitizeHexColor(sub.color, '#f59e0b')};`}></span>
                <span>{sub.name}</span>
              </button>
            {/each}
          </div>
        </div>

        <div class="space-y-2.5">
          <div class="flex items-center justify-between">
            <span class="font-semibold text-slate-300">
              {catalogsStore.editCompanyQuotaGroups.length > 0 ? 'Topes Individuales (Respaldo / Opcional):' : 'Topes Máximos Diarios por Tipo JANTRAR:'}
            </span>
            <span class="text-[10px] text-slate-500">Deja vacío si no tiene límite</span>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {#each catalogsStore.subcategories as sub (sub.id)}
              <div class="flex items-center justify-between gap-2 p-2.5 rounded-xl bg-[#060a14] border border-slate-800">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="w-2.5 h-2.5 rounded-full flex-shrink-0" style={`background-color: ${sanitizeHexColor(sub.color, '#0080FF')};`}></span>
                  <span class="font-semibold text-slate-200 truncate">{sub.name}</span>
                </div>
                <input
                  type="number"
                  min="1"
                  max="99"
                  bind:value={catalogsStore.editCompanyLimitsMap[sub.code.toUpperCase()]}
                  placeholder="S/L"
                  aria-label={`Tope diario para ${sub.name}`}
                  class="w-20 bg-slate-950 border border-slate-700 rounded-lg px-2 py-1 text-xs text-white font-mono text-center focus:outline-none focus:border-[#0080FF]"
                />
              </div>
            {/each}
          </div>

          <div class="flex items-center justify-between gap-2 p-2.5 rounded-xl bg-[#060a14] border border-slate-800">
            <div>
              <div class="font-semibold text-slate-300">Límite general alternativo (Opcional)</div>
              <div class="text-[10px] text-slate-500">Solo aplica a tipos sin grupo ni tope individual</div>
            </div>
            <input
              type="number"
              min="1"
              max="99"
              bind:value={catalogsStore.editCompanyDefaultLimit}
              placeholder="S/L"
              aria-label="Límite general diario alternativo"
              class="w-20 bg-slate-950 border border-slate-700 rounded-lg px-2 py-1 text-xs text-white font-mono text-center focus:outline-none focus:border-[#0080FF]"
            />
          </div>
        </div>
      </div>

      <div class="px-6 py-4 bg-[#090e1a] border-t border-slate-800 flex items-center justify-end gap-3">
        <button
          type="button"
          onclick={catalogsStore.closeEditCompanyModal}
          disabled={catalogsStore.isSavingCompanyRules}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={catalogsStore.handleSaveCompanyRules}
          disabled={catalogsStore.isSavingCompanyRules || !catalogsStore.editCompanyName.trim()}
          class="px-5 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white font-bold text-xs shadow-lg transition cursor-pointer"
        >
          {catalogsStore.isSavingCompanyRules ? 'Guardando...' : 'Guardar Reglas del Contrato'}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: INSPECTOR DE VÍNCULOS E HISTORIAL DEL TÉCNICO -->
{#if catalogsStore.techDependenciesModalOpen && catalogsStore.techDependenciesTarget}
  {@const depTech = catalogsStore.techDependenciesTarget}
  {@const rep = catalogsStore.techDependenciesReport}
  <ModalShell
    zIndexClass="z-50"
    panelClass={`border rounded-2xl max-w-3xl w-full max-h-[86vh] flex flex-col shadow-2xl overflow-hidden animate-in zoom-in-95 duration-150 ${
      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700/80 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
    <div class={`px-5 py-4 border-b flex items-start justify-between gap-3 flex-shrink-0 ${
      appSession.isDarkMode ? 'border-slate-800 bg-[#090e1a]' : 'border-slate-200 bg-slate-50'
    }`}>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <h3 class="text-sm font-bold truncate">{depTech.full_name}</h3>
          <span class={`text-[10px] font-semibold px-2 py-0.5 rounded-full border ${
            depTech.is_active
              ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/30'
              : 'bg-rose-500/10 text-rose-400 border-rose-500/30'
          }`}>
            {depTech.is_active ? 'Activo' : 'Inactivo'}
          </span>
          <span class="text-[10px] font-mono px-2 py-0.5 rounded-full border border-sky-500/30 bg-sky-500/10 text-sky-400">
            {depTech.crew_role || 'LIDER'}
          </span>
        </div>
        <p class={`text-xs mt-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          DNI: <span class="font-mono">{depTech.code || 'SIN DNI'}</span> · {depTech.base_name || 'Sin Base'} · {depTech.contractor_name || 'Sin Empresa'}
        </p>
      </div>
      <button
        type="button"
        onclick={catalogsStore.closeTechnicianDependencies}
        class={`p-1.5 rounded-lg transition-colors cursor-pointer ${
          appSession.isDarkMode ? 'text-slate-400 hover:bg-slate-800 hover:text-white' : 'text-slate-500 hover:bg-slate-200 hover:text-slate-900'
        }`}
        aria-label="Cerrar"
      >
        <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
      </button>
    </div>

    <div class="p-5 overflow-y-auto space-y-4 flex-1">
      {#if catalogsStore.techDependenciesLoading}
        <div class={`py-10 text-center text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          Analizando OTs vinculadas, historial de rutas, turnos, checklists y homologaciones...
        </div>
      {:else if catalogsStore.techDependenciesError}
        <div class="rounded-xl border border-rose-500/30 bg-rose-500/10 p-3 text-xs text-rose-300">
          {catalogsStore.techDependenciesError}
        </div>
      {:else if rep}
        {#if catalogsStore.techDependenciesBlockMessage || !rep.can_delete}
          <div class={`rounded-xl border p-3.5 text-xs space-y-2 ${
            appSession.isDarkMode ? 'border-amber-500/35 bg-amber-500/10 text-amber-100' : 'border-amber-300 bg-amber-50 text-amber-950'
          }`}>
            <div class="font-semibold flex items-center gap-2">
              <span class="w-2 h-2 rounded-full bg-amber-400 flex-shrink-0"></span>
              <span>Eliminación física bloqueada para preservar trazabilidad</span>
            </div>
            {#if catalogsStore.techDependenciesBlockMessage}
              <p class="leading-relaxed opacity-95">{catalogsStore.techDependenciesBlockMessage}</p>
            {/if}
            {#if rep.blocking_reasons.length > 0}
              <ul class="list-disc pl-5 space-y-0.5 text-[11px] opacity-90">
                {#each rep.blocking_reasons as reason}
                  <li>{reason}</li>
                {/each}
              </ul>
            {/if}
            <div class="pt-1 flex flex-wrap items-center gap-2">
              {#if depTech.is_active && appSession.canManageCatTechs}
                <button
                  type="button"
                  onclick={catalogsStore.switchToDeactivateFromDependencies}
                  class="px-3 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-semibold transition cursor-pointer"
                >
                  Desactivar técnico en su lugar
                </button>
              {/if}
              {#if rep.checklists_count === 0 && appSession.canManageGovernance}
                <button
                  type="button"
                  data-testid="tech-gov-purge-toggle"
                  onclick={() => { catalogsStore.govPurgeExpanded = !catalogsStore.govPurgeExpanded; }}
                  class="px-3 py-1.5 rounded-lg border border-rose-500/50 bg-rose-500/15 hover:bg-rose-500/25 text-rose-300 text-[11px] font-semibold transition cursor-pointer"
                >
                  {catalogsStore.govPurgeExpanded ? 'Ocultar eliminación Gobernanza' : 'Eliminar definitivamente (Gobernanza)'}
                </button>
              {/if}
            </div>
            {#if rep.checklists_count === 0 && !appSession.canManageGovernance}
              <p class="text-[11px] opacity-80 pt-1">
                Si necesitas borrarlo definitivamente depurando rutas y turnos sin perder las bitácoras de OTs, solicítalo a un usuario con permiso <strong>Administrar Gobernanza Global (Gerencia)</strong>.
              </p>
            {/if}
            {#if catalogsStore.govPurgeExpanded && rep.checklists_count === 0 && appSession.canManageGovernance}
              <div class={`mt-2 rounded-xl border p-3.5 space-y-3 ${
                appSession.isDarkMode ? 'border-rose-500/40 bg-[#090d16] text-slate-200' : 'border-rose-300 bg-white text-slate-800'
              }`}>
                <div class="text-xs font-bold text-rose-400">
                  Depuración y Eliminación Definitiva (Gobernanza Global)
                </div>
                <p class="text-[11px] leading-relaxed opacity-90">
                  Esta acción elimina a <strong>{depTech.full_name}</strong> del catálogo activo y depura sus <strong>{rep.route_history_count}</strong> evento(s) de ruta / <strong>{rep.daily_assignments_count}</strong> turno(s) diarios, pero <strong>conserva intactas todas las órdenes, sus bitácoras y menciones previas, el texto original de JIREH y un respaldo JSON forense en Logs de Actividad</strong>.
                </p>
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <div>
                    <label for="gov-purge-reason" class="block text-[11px] font-medium mb-1">Motivo obligatorio *</label>
                    <input
                      id="gov-purge-reason"
                      type="text"
                      maxlength="500"
                      bind:value={catalogsStore.govPurgeReason}
                      placeholder="Ej: Usuario temporal MCT depurado de catálogo..."
                      class={`w-full px-2.5 py-1.5 rounded-lg border text-xs ${
                        appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
                      }`}
                    />
                  </div>
                  <div>
                    <label for="gov-purge-password" class="block text-[11px] font-medium mb-1">Contraseña de Gobernanza *</label>
                    <input
                      id="gov-purge-password"
                      type="password"
                      autocomplete="current-password"
                      bind:value={catalogsStore.govPurgePassword}
                      placeholder="Confirma tu contraseña actual"
                      class={`w-full px-2.5 py-1.5 rounded-lg border text-xs ${
                        appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
                      }`}
                    />
                  </div>
                </div>
                <div class="flex items-center justify-end gap-2">
                  <button
                    type="button"
                    disabled={catalogsStore.isExecutingGovPurge || catalogsStore.govPurgeReason.trim().length < 5 || !catalogsStore.govPurgePassword}
                    onclick={() => void catalogsStore.handleGovernanceDeleteTechnician()}
                    class="px-3.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-45 disabled:cursor-not-allowed text-white text-[11px] font-bold transition cursor-pointer"
                  >
                    {catalogsStore.isExecutingGovPurge ? 'Eliminando...' : 'Confirmar Eliminación Definitiva'}
                  </button>
                </div>
              </div>
            {/if}
          </div>
        {:else}
          <div class={`rounded-xl border p-3 text-xs flex flex-wrap items-center justify-between gap-2 ${
            appSession.isDarkMode ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-200' : 'border-emerald-300 bg-emerald-50 text-emerald-900'
          }`}>
            <div>
              <strong>Sin historial restrictivo:</strong> este técnico puede eliminarse de forma segura.
              {#if rep.cleanable_free_daily_count > 0}
                <span class="opacity-85"> Se limpiarán {rep.cleanable_free_daily_count} turno(s) vacío(s) sin ruta.</span>
              {/if}
            </div>
            {#if appSession.canManageCatTechs}
              <button
                type="button"
                onclick={() => { catalogsStore.closeTechnicianDependencies(); catalogsStore.handleDeleteTechnician(depTech); }}
                class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-[11px] font-semibold transition cursor-pointer"
              >
                Eliminar técnico
              </button>
            {/if}
          </div>
        {/if}

        {#if rep.hidden_scope_orders_count > 0}
          <div class={`rounded-lg border px-3 py-2 text-[11px] ${
            appSession.isDarkMode ? 'border-slate-700 bg-slate-900/60 text-slate-300' : 'border-slate-200 bg-slate-50 text-slate-700'
          }`}>
            Además existen <strong>{rep.hidden_scope_orders_count}</strong> orden(es) en bases o sistemas externos fuera de tu alcance actual.
          </div>
        {/if}

        <div class="grid grid-cols-2 sm:grid-cols-4 gap-2">
          <button
            type="button"
            onclick={() => { catalogsStore.techDependenciesTab = 'ordenes'; }}
            class={`rounded-xl border p-2.5 text-left transition cursor-pointer ${
              catalogsStore.techDependenciesTab === 'ordenes'
                ? 'border-sky-500 bg-sky-500/10'
                : appSession.isDarkMode ? 'border-slate-800 bg-[#080d18] hover:border-slate-700' : 'border-slate-200 bg-slate-50 hover:border-slate-300'
            }`}
          >
            <div class="flex items-center justify-between gap-1">
              <span class="text-[11px] opacity-75">Órdenes vinculadas</span>
              <span class="text-[9px] px-1.5 py-0.5 rounded bg-slate-500/15 text-slate-400">No bloquea</span>
            </div>
            <div class="text-base font-bold font-mono mt-0.5">{rep.orders.length}</div>
            <div class="text-[10px] opacity-70 truncate">Prog: {rep.scheduled_orders_count} · JIREH: {rep.jireh_linked_orders_count}</div>
          </button>

          <button
            type="button"
            onclick={() => { catalogsStore.techDependenciesTab = 'rutas'; }}
            class={`rounded-xl border p-2.5 text-left transition cursor-pointer ${
              catalogsStore.techDependenciesTab === 'rutas'
                ? 'border-sky-500 bg-sky-500/10'
                : appSession.isDarkMode ? 'border-slate-800 bg-[#080d18] hover:border-slate-700' : 'border-slate-200 bg-slate-50 hover:border-slate-300'
            }`}
          >
            <div class="flex items-center justify-between gap-1">
              <span class="text-[11px] opacity-75">Rutas y Turnos</span>
              {#if rep.route_history_count + rep.daily_assignments_count > 0}
                <span class="text-[9px] px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-400">Bloquea</span>
              {/if}
            </div>
            <div class="text-base font-bold font-mono mt-0.5">{rep.route_history_count + rep.daily_assignments_count}</div>
            <div class="text-[10px] opacity-70 truncate">Rutas: {rep.route_history_count} · Turnos: {rep.daily_assignments_count}</div>
          </button>

          <button
            type="button"
            onclick={() => { catalogsStore.techDependenciesTab = 'checklists'; }}
            class={`rounded-xl border p-2.5 text-left transition cursor-pointer ${
              catalogsStore.techDependenciesTab === 'checklists'
                ? 'border-sky-500 bg-sky-500/10'
                : appSession.isDarkMode ? 'border-slate-800 bg-[#080d18] hover:border-slate-700' : 'border-slate-200 bg-slate-50 hover:border-slate-300'
            }`}
          >
            <div class="flex items-center justify-between gap-1">
              <span class="text-[11px] opacity-75">Checklists</span>
              {#if rep.checklists_count > 0}
                <span class="text-[9px] px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-400">Bloquea</span>
              {/if}
            </div>
            <div class="text-base font-bold font-mono mt-0.5">{rep.checklists_count}</div>
            <div class="text-[10px] opacity-70 truncate">Titular o auxiliar</div>
          </button>

          <button
            type="button"
            onclick={() => { catalogsStore.techDependenciesTab = 'homologaciones'; }}
            class={`rounded-xl border p-2.5 text-left transition cursor-pointer ${
              catalogsStore.techDependenciesTab === 'homologaciones'
                ? 'border-sky-500 bg-sky-500/10'
                : appSession.isDarkMode ? 'border-slate-800 bg-[#080d18] hover:border-slate-700' : 'border-slate-200 bg-slate-50 hover:border-slate-300'
            }`}
          >
            <div class="flex items-center justify-between gap-1">
              <span class="text-[11px] opacity-75">Mapeos JIREH</span>
              <span class="text-[9px] px-1.5 py-0.5 rounded bg-slate-500/15 text-slate-400">Se limpia</span>
            </div>
            <div class="text-base font-bold font-mono mt-0.5">{rep.jireh_mappings_count}</div>
            <div class="text-[10px] opacity-70 truncate">Nombres externos</div>
          </button>
        </div>

        {#if catalogsStore.techDependenciesTab === 'ordenes'}
          <div class={`rounded-xl border px-3 py-2 text-[11px] flex flex-wrap items-center justify-between gap-2 ${
            appSession.isDarkMode ? 'border-slate-800 bg-[#080d18] text-slate-300' : 'border-slate-200 bg-slate-50 text-slate-700'
          }`}>
            <span>
              <strong>Nota:</strong> Las órdenes vinculadas son solo informativas y <strong>no impiden borrar</strong> al técnico (se desvinculan sin afectar OTs ni bitácoras).
              {#if rep.jireh_mappings_count === 0 && rep.jireh_linked_orders_count > 0}
                {' '}Existe un vínculo residual de JIREH sin mapeo activo.
              {/if}
            </span>
            {#if rep.jireh_mappings_count === 0 && rep.jireh_linked_orders_count > 0 && appSession.canManageGovernance}
              <button
                type="button"
                disabled={catalogsStore.isSyncingStaleJirehLinks}
                onclick={() => void catalogsStore.handleSyncStaleJirehLinks()}
                class="px-2.5 py-1 rounded-lg border border-sky-500/40 bg-sky-500/10 hover:bg-sky-500/20 disabled:opacity-50 text-sky-400 text-[11px] font-semibold transition cursor-pointer flex-shrink-0"
              >
                {catalogsStore.isSyncingStaleJirehLinks ? 'Limpiando...' : 'Limpiar vínculo residual JIREH'}
              </button>
            {/if}
          </div>
          {#if rep.orders.length === 0}
            <div class={`rounded-xl border p-4 text-center text-xs ${appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-200 text-slate-500'}`}>
              No hay órdenes dentro de tu alcance vinculadas directamente o por homologación JIREH a este técnico.
            </div>
          {:else}
            <div class="space-y-2">
              {#each rep.orders as ord (ord.id)}
                <div class={`rounded-xl border p-3 text-xs flex flex-wrap items-center justify-between gap-2 ${
                  appSession.isDarkMode ? 'border-slate-800 bg-[#080d18]' : 'border-slate-200 bg-slate-50'
                }`}>
                  <div class="min-w-0 space-y-1">
                    <div class="flex flex-wrap items-center gap-1.5">
                      <span class="font-mono font-bold text-[#0080FF]">#{ord.customer_code || ord.sequential || ord.id.slice(0, 8)}</span>
                      <span class={`text-[10px] px-2 py-0.5 rounded-full border font-medium ${
                        ord.tab_bucket === 'Anuladas'
                          ? 'border-rose-500/30 bg-rose-500/10 text-rose-400'
                          : ord.tab_bucket === 'OT ejecutadas'
                            ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-400'
                            : ord.tab_bucket === 'Fuera de Área'
                              ? 'border-slate-500/30 bg-slate-500/10 text-slate-400'
                              : 'border-sky-500/30 bg-sky-500/10 text-sky-400'
                      }`}>
                        {ord.tab_bucket}
                      </span>
                      <span class={`text-[10px] px-2 py-0.5 rounded-full border ${
                        ord.link_type === 'PROGRAMADO'
                          ? 'border-emerald-500/30 text-emerald-400'
                          : ord.link_type === 'AMBOS'
                            ? 'border-sky-500/30 text-sky-400'
                            : 'border-amber-500/30 text-amber-400'
                      }`}>
                        {ord.link_type === 'PROGRAMADO'
                          ? 'Prog. interno'
                          : ord.link_type === 'AMBOS'
                            ? 'Prog. + JIREH'
                            : 'Homologado JIREH'}
                      </span>
                      <span class="text-[10px] opacity-70">{ord.source_system}</span>
                    </div>
                    <div class="font-medium truncate">{ord.customer_name || 'Cliente sin nombre'}</div>
                    <div class="text-[11px] opacity-75 flex flex-wrap gap-x-3 gap-y-0.5">
                      {#if ord.jireh_official_tech}
                        <span>JIREH: {ord.jireh_official_tech}</span>
                      {/if}
                      {#if ord.scheduled_technician_name}
                        <span>Prog. interno: {ord.scheduled_technician_name}</span>
                      {/if}
                      {#if ord.scheduled_date}
                        <span>Cita: {formatDate(ord.scheduled_date)}</span>
                      {/if}
                    </div>
                  </div>
                  <button
                    type="button"
                    onclick={() => catalogsStore.openOrderFromTechDependency(ord)}
                    class="px-2.5 py-1.5 rounded-lg border border-sky-500/40 bg-sky-500/10 hover:bg-sky-500/20 text-sky-400 text-[11px] font-semibold transition cursor-pointer flex-shrink-0"
                  >
                    Ver ficha
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        {:else if catalogsStore.techDependenciesTab === 'rutas'}
          <div class="space-y-3">
            {#if rep.route_history.length === 0 && rep.daily_assignments.length === 0}
              <div class={`rounded-xl border p-4 text-center text-xs ${appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-200 text-slate-500'}`}>
                Sin eventos en historial diario de rutas ni turnos registrados.
              </div>
            {/if}
            {#if rep.route_history.length > 0}
              <div class="space-y-1.5">
                <div class="text-[11px] font-semibold uppercase tracking-wide opacity-75">Historial de rutas ({rep.route_history_count})</div>
                {#each rep.route_history as rh (rh.id)}
                  <div class={`rounded-xl border p-2.5 text-xs flex flex-wrap items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'border-slate-800 bg-[#080d18]' : 'border-slate-200 bg-slate-50'
                  }`}>
                    <div class="min-w-0 space-y-0.5">
                      <div class="flex flex-wrap items-center gap-1.5">
                        <span class="font-mono font-semibold text-amber-400">{formatDate(rh.route_date)}</span>
                        <span>·</span>
                        {#if !rh.masked_scope}
                          <span class="font-mono font-bold text-[#0080FF]">#{rh.customer_code || rh.sequential || rh.work_order_id.slice(0, 8)}</span>
                        {:else}
                          <span class="opacity-75">Orden en otro ámbito</span>
                        {/if}
                        <span class="text-[10px] px-2 py-0.5 rounded-full border border-slate-600/50">{rh.tab_bucket}</span>
                        <span class="text-[10px] font-mono opacity-80">{rh.outcome}</span>
                      </div>
                      <div class="text-[11px] opacity-75 truncate">
                        {rh.customer_name || ''}{rh.mct_label_snapshot ? ` · ${rh.mct_label_snapshot}` : ''}
                      </div>
                    </div>
                    {#if !rh.masked_scope}
                      <button
                        type="button"
                        onclick={() => catalogsStore.openOrderFromTechDependency({ id: rh.work_order_id, customer_code: rh.customer_code, sequential: rh.sequential })}
                        class="px-2.5 py-1 rounded-lg border border-sky-500/40 bg-sky-500/10 hover:bg-sky-500/20 text-sky-400 text-[11px] font-semibold transition cursor-pointer"
                      >
                        Ver ficha
                      </button>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
            {#if rep.daily_assignments.length > 0}
              <div class="space-y-1.5">
                <div class="text-[11px] font-semibold uppercase tracking-wide opacity-75">Turnos / cuotas diarias ({rep.daily_assignments_count})</div>
                {#each rep.daily_assignments as da (da.id)}
                  <div class={`rounded-xl border p-2.5 text-xs flex flex-wrap items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'border-slate-800 bg-[#080d18]' : 'border-slate-200 bg-slate-50'
                  }`}>
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="font-mono font-semibold text-sky-400">{formatDate(da.work_date)}</span>
                      <span class="text-[10px] px-2 py-0.5 rounded-full border border-slate-600/50">{da.role_source}</span>
                      {#if da.assigned_category_code}
                        <span class="text-[11px] font-medium">{da.assigned_category_code}</span>
                      {/if}
                      {#if da.adjusted_quota !== null && da.adjusted_quota !== undefined}
                        <span class="text-[11px] opacity-80">Tope: {da.adjusted_quota}</span>
                      {/if}
                      {#if da.shortage_justified}
                        <span class="text-[10px] text-amber-400">Meta justificada{da.shortage_justification_note ? `: ${da.shortage_justification_note}` : ''}</span>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {:else if catalogsStore.techDependenciesTab === 'checklists'}
          {#if rep.checklists.length === 0}
            <div class={`rounded-xl border p-4 text-center text-xs ${appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-200 text-slate-500'}`}>
              Este técnico no registra auditorías ni checklists aplicados.
            </div>
          {:else}
            <div class="space-y-2">
              {#each rep.checklists as ck (ck.id)}
                <div class={`rounded-xl border p-3 text-xs flex flex-wrap items-center justify-between gap-2 ${
                  appSession.isDarkMode ? 'border-slate-800 bg-[#080d18]' : 'border-slate-200 bg-slate-50'
                }`}>
                  <div>
                    <div class="font-semibold">{ck.template_name_snapshot}</div>
                    <div class="text-[11px] opacity-75">
                      {formatDate(ck.inspection_date)} · Rol: {ck.role_in_checklist} · Estado: {ck.result_status}
                    </div>
                  </div>
                  <span class="font-mono font-bold text-sky-400">{Number(ck.score_pct).toFixed(1)}%</span>
                </div>
              {/each}
            </div>
          {/if}
        {:else if catalogsStore.techDependenciesTab === 'homologaciones'}
          {#if rep.jireh_mappings.length === 0}
            <div class={`rounded-xl border p-4 text-center text-xs ${appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-200 text-slate-500'}`}>
              Sin alias homologados desde JIREH / sistemas externos.
            </div>
          {:else}
            <div class="space-y-2">
              {#each rep.jireh_mappings as jm (jm.id)}
                <div class={`rounded-xl border p-3 text-xs flex flex-wrap items-center justify-between gap-2 ${
                  appSession.isDarkMode ? 'border-slate-800 bg-[#080d18]' : 'border-slate-200 bg-slate-50'
                }`}>
                  <div class="min-w-0">
                    <div class="font-semibold truncate">{jm.jireh_tech_name}</div>
                    <div class="text-[11px] opacity-75">{jm.linked_orders_count} orden(es) con este texto de origen</div>
                  </div>
                  {#if appSession.canManageGovernance}
                    <button
                      type="button"
                      disabled={catalogsStore.unlinkingJirehMappingId === jm.id}
                      onclick={() => void catalogsStore.unlinkJirehMappingFromDependencies(jm.id, jm.jireh_tech_name)}
                      class="px-2.5 py-1 rounded-lg border border-rose-500/40 bg-rose-500/10 hover:bg-rose-500/20 disabled:opacity-50 text-rose-400 text-[11px] font-semibold transition cursor-pointer"
                    >
                      {catalogsStore.unlinkingJirehMappingId === jm.id ? 'Desvinculando...' : 'Desvincular'}
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      {/if}
    </div>

    <div class={`px-5 py-3 border-t flex items-center justify-end gap-2 flex-shrink-0 ${
      appSession.isDarkMode ? 'border-slate-800 bg-[#090e1a]' : 'border-slate-200 bg-slate-50'
    }`}>
      <button
        type="button"
        onclick={catalogsStore.closeTechnicianDependencies}
        class={`px-4 py-1.5 rounded-xl border text-xs font-medium transition cursor-pointer ${
          appSession.isDarkMode ? 'border-slate-700 hover:bg-slate-800 text-slate-300' : 'border-slate-300 hover:bg-slate-100 text-slate-700'
        }`}
      >
        Cerrar
      </button>
    </div>
  </ModalShell>
{/if}


