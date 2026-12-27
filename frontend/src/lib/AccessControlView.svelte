<script lang="ts">
  import { onMount } from 'svelte';
  import ModalShell from './components/ModalShell.svelte';
  import OrdexaSelect from './components/OrdexaSelect.svelte';
  import SmartFilterDropdown, { type FilterOption } from './SmartFilterDropdown.svelte';
  import { matchesSmartFilter, sanitizeHexColor } from './filterUtils';
  import {
    ApiHttpError,
    fetchAccessLevels,
    createAccessLevel,
    updateAccessLevel,
    deleteAccessLevel,
    fetchUsers,
    createUser,
    updateUser,
    deleteUser,
    fetchBases,
    fetchSystems,
    isIgnorableSessionOrAbortError,
  } from './api';
  import { appSession } from './state/appSession.svelte';
  import { broadcastCrossTabDomainEvent, onDomainEvent } from './state/domainEvents';
  import { isConcurrencyConflictStatus } from './checklistScoring';
  import { isValidUsernameFormat, sanitizeUsernameInput } from './username';
  import { formatLastLogin } from './dateFormat';
  import type {
    AccessLevel,
    AuthUserProfile,
    Base,
    ExternalSystem,
    RolePermissions,
    UserAccountView,
  } from './types';

  interface Props {
    isDarkMode: boolean;
    currentUser: AuthUserProfile;
    bases: Base[];
    notify: (
      msg: string,
      type?: 'success' | 'error' | 'info' | 'warning',
      title?: string
    ) => void;
    onRequestConfirm: (
      title: string,
      message: string,
      onConfirm: () => Promise<void>,
      options?: { countdownLabel?: string; actionLabel?: string; busyLabel?: string }
    ) => void;
    onProfileRefresh?: () => Promise<void>;
  }

  let { isDarkMode, currentUser, bases, notify, onRequestConfirm, onProfileRefresh }: Props = $props();

  type SecuritySubtab = 'users' | 'levels';
  let activeSubtab = $state<SecuritySubtab>('users');

  let levels = $state<AccessLevel[]>([]);
  let users = $state<UserAccountView[]>([]);
  let localBases = $state<Base[]>([]);
  let localSystems = $state<ExternalSystem[]>([]);
  let loading = $state<boolean>(false);

  const DASHBOARD_TAB_PERM_DEFS: Array<{
    key: keyof RolePermissions;
    label: string;
    short: string;
    desc: string;
  }> = [
    { key: 'can_view_dashboard_general', label: 'General', short: 'General', desc: 'KPIs globales y resumen operativo general' },
    { key: 'can_view_dashboard_order_types', label: 'Tipos de Orden', short: 'Tipos', desc: 'Desglose por categorías y labores JANTRAR' },
    { key: 'can_view_dashboard_zones', label: 'Zonas y Bases', short: 'Zonas', desc: 'Incidencia por colonias, sectores y bases' },
    { key: 'can_view_dashboard_technicians', label: 'Productividad Técnicos', short: 'Técnicos', desc: 'Metas diarias, cumplimiento y rutas' },
    { key: 'can_view_dashboard_recurrence', label: 'Reincidencia (> 1 OT)', short: 'Reincidencia', desc: 'Clientes recurrentes, días entre OTs y secuencias' },
    { key: 'can_view_dashboard_warranties', label: 'Auditoría de Garantías', short: 'Garantías', desc: 'Clasificar garantías reales, no aplica y ocultas' },
  ];

  type CatalogAccessMode = 'none' | 'view' | 'manage';
  interface CatalogSubPermDef {
    id: string;
    viewKey: keyof RolePermissions;
    manageKey: keyof RolePermissions;
    label: string;
    short: string;
    desc: string;
  }

  const CATALOG_SUB_PERM_DEFS: CatalogSubPermDef[] = [
    {
      id: 'technicians',
      viewKey: 'can_view_catalog_technicians',
      manageKey: 'can_manage_catalog_technicians',
      label: 'Técnicos de Campo',
      short: 'Técnicos',
      desc: 'Consultar personal operativo o crear, editar y desvincular técnicos',
    },
    {
      id: 'companies',
      viewKey: 'can_view_catalog_companies',
      manageKey: 'can_manage_catalog_companies',
      label: 'Empresas / Proveedores',
      short: 'Empresas',
      desc: 'Consultar contratistas o registrar empresas, reglas y topes diarios',
    },
    {
      id: 'order_types',
      viewKey: 'can_view_catalog_order_types',
      manageKey: 'can_manage_catalog_order_types',
      label: 'Tipos de Orden (Labores)',
      short: 'Tipos OT',
      desc: 'Consultar labores o crear subclasificaciones, agrupar y excluir',
    },
    {
      id: 'mct_statuses',
      viewKey: 'can_view_catalog_mct_statuses',
      manageKey: 'can_manage_catalog_mct_statuses',
      label: 'Situaciones MCT',
      short: 'Situaciones MCT',
      desc: 'Consultar estados de seguimiento o crear, editar y eliminar',
    },
  ];

  const DASHBOARD_TAB_KEYS = DASHBOARD_TAB_PERM_DEFS.map(d => d.key);
  const CATALOG_VIEW_KEYS = CATALOG_SUB_PERM_DEFS.map(d => d.viewKey);
  const CATALOG_MANAGE_KEYS = CATALOG_SUB_PERM_DEFS.map(d => d.manageKey);

  const MODULAR_PERMISSION_DEFS: Array<{
    key: keyof RolePermissions;
    label: string;
    short: string;
    desc: string;
    group: 'ops' | 'admin';
    ownerOnly?: boolean;
  }> = [
    { key: 'can_view_orders', label: 'Control de Órdenes de Trabajo', short: 'Control Órdenes', desc: 'Consultar órdenes y/o programar técnicos, fechas y prioridades (Sin acceso / Solo vista / Ver y gestionar)', group: 'ops' },
    { key: 'can_view_dashboard', label: 'Dashboard Estadístico', short: 'Dashboard', desc: 'Acceso general y pestañas estadísticas configurables', group: 'ops' },
    { key: 'can_export_dashboard_excel', label: 'Exportar Excel Estadístico', short: 'Excel Estadístico', desc: 'Descargar libro Excel completo del Dashboard según permisos y filtros', group: 'ops' },
    { key: 'can_manage_dashboard_warranties', label: 'Clasificar / Auditar Garantías', short: 'Gestionar Garantías', desc: 'Confirmar o descartar garantías desde Dashboard o ficha (requiere además Control Órdenes en Ver y gestionar)', group: 'ops' },
    { key: 'can_view_import', label: 'Ingestión de Órdenes', short: 'Ingestión', desc: 'Cargar y previsualizar archivos Excel', group: 'ops' },
    { key: 'can_view_technicians_monitor', label: 'Monitoreo de Técnicos', short: 'Monitoreo', desc: 'Disponibilidad y carga en vivo', group: 'ops' },
    { key: 'can_view_field_visibility', label: 'Visibilidad en Campo (OT Asignadas)', short: 'Visibilidad Campo', desc: 'Visualización plana de OTs en campo por técnico y empresa', group: 'ops' },
    { key: 'can_export_field_visibility', label: 'Exportar Visibilidad en Campo (PNG / Excel)', short: 'Exportar Visibilidad', desc: 'Descargar imágenes PNG y Excel de asignaciones en campo', group: 'ops' },
    { key: 'can_view_coverage_map', label: 'Ver Mapa de Cobertura', short: 'Ver Mapa', desc: 'Consultar sectores y colonias', group: 'ops' },
    { key: 'can_edit_coverage_map', label: 'Modificar Mapa de Cobertura', short: 'Editar Mapa', desc: 'Dibujar polígonos, pines KML/colonias', group: 'ops' },
    { key: 'can_move_out_of_ense', label: 'Mover Fuera de Área', short: 'Fuera de Área', desc: 'Trasladar o reincorporar órdenes del área operativa', group: 'ops' },
    { key: 'can_delete_orders', label: 'Eliminar Órdenes de Trabajo', short: 'Eliminar OT', desc: 'Borrado definitivo de órdenes de trabajo (solo Gerencia)', group: 'ops', ownerOnly: true },
    { key: 'can_view_checklists', label: 'Checklists e Inspecciones', short: 'Checklists', desc: 'Acceso al módulo de inspecciones técnicas, evidencias y historial/ranking', group: 'ops' },
    { key: 'can_apply_checklists', label: 'Aplicar Inspecciones y Fotos', short: 'Aplicar Checklists', desc: 'Evaluar técnicos en campo y adjuntar evidencias fotográficas', group: 'ops' },
    { key: 'can_manage_checklist_templates', label: 'Configurar Plantillas Checklist', short: 'Plantillas Checklist', desc: 'Crear tipos de auditoría, plantillas, categorías, ítems, puntajes y eliminar registros', group: 'ops' },
    { key: 'can_approve_checklist_reopen', label: 'Autorizar Reapertura Auditorías', short: 'Reabrir Auditorías', desc: 'Aprobar solicitudes o reabrir auditorías finalizadas (por defecto Jefatura/Gerencia)', group: 'ops' },
    { key: 'can_export_checklists', label: 'Exportar Excel de Checklists', short: 'Excel Checklists', desc: 'Descargar libro Excel con ranking técnico e historial de inspecciones', group: 'ops' },
    { key: 'can_view_catalogs_masters', label: 'Catálogos Maestros', short: 'Catálogos', desc: 'Sub-catálogos operativos configurables por pestaña (Sin acceso / Solo vista / Ver y crear)', group: 'admin' },
    { key: 'can_view_governance', label: 'Consultar Gobernanza (Solo Lectura)', short: 'Ver Gobernanza', desc: 'Visualizar sistemas, homologaciones, SLA y reglas sin modificar configuraciones globales', group: 'admin' },
    { key: 'can_manage_governance', label: 'Administrar Gobernanza Global', short: 'Admin. Gobernanza', desc: 'Exclusivo Gerencia / Dueño (rango 100 + Todas las Bases/Sistemas): editar sistemas, bases, SLA y reglas', group: 'admin', ownerOnly: true },
    { key: 'can_view_activity_logs', label: 'Logs de Actividad (SmartOLT)', short: 'Logs Sistema', desc: 'Panel general e historial de movimientos por agente', group: 'admin' },
  ];

  const CHECKLIST_CHILD_PERM_KEYS: Array<keyof RolePermissions> = [
    'can_apply_checklists',
    'can_manage_checklist_templates',
    'can_approve_checklist_reopen',
    'can_export_checklists',
  ];
  const CHECKLIST_PERM_DEFS = MODULAR_PERMISSION_DEFS.filter(d =>
    CHECKLIST_CHILD_PERM_KEYS.includes(d.key)
  );
  const CARD_SUMMARY_PERM_DEFS = MODULAR_PERMISSION_DEFS.filter(
    d => !CHECKLIST_CHILD_PERM_KEYS.includes(d.key)
  );

  const OPERATIVE_ONLY_DEFS = MODULAR_PERMISSION_DEFS.filter(
    d =>
      d.group === 'ops' &&
      d.key !== 'can_view_orders' &&
      d.key !== 'can_view_dashboard' &&
      d.key !== 'can_export_dashboard_excel' &&
      d.key !== 'can_manage_dashboard_warranties' &&
      d.key !== 'can_view_checklists' &&
      !CHECKLIST_CHILD_PERM_KEYS.includes(d.key)
  );
  const ADMIN_EXTRA_DEFS = MODULAR_PERMISSION_DEFS.filter(
    d => d.group === 'admin' && d.key !== 'can_view_catalogs_masters'
  );

  function defaultPermsForRank(rank: number): RolePermissions {
    const dashOn = rank >= 50;
    const catOn = rank >= 80;
    const isOwner = rank >= 100;
    return {
      can_view_orders: true,
      can_manage_orders: rank >= 50,
      can_view_dashboard: dashOn,
      can_export_dashboard_excel: dashOn,
      can_view_dashboard_general: dashOn,
      can_view_dashboard_order_types: dashOn,
      can_view_dashboard_zones: dashOn,
      can_view_dashboard_technicians: dashOn,
      can_view_dashboard_recurrence: dashOn,
      can_view_dashboard_warranties: dashOn,
      can_manage_dashboard_warranties: dashOn,
      can_view_import: true,
      can_view_technicians_monitor: true,
      can_view_field_visibility: rank >= 50,
      can_export_field_visibility: rank >= 50,
      can_view_coverage_map: true,
      can_edit_coverage_map: rank >= 50,
      can_move_out_of_ense: rank >= 50,
      can_delete_orders: isOwner,
      can_view_catalogs_masters: catOn,
      can_view_catalog_technicians: catOn,
      can_manage_catalog_technicians: catOn,
      can_view_catalog_companies: catOn,
      can_manage_catalog_companies: catOn,
      can_view_catalog_order_types: catOn,
      can_manage_catalog_order_types: catOn,
      can_view_catalog_mct_statuses: catOn,
      can_manage_catalog_mct_statuses: catOn,
      can_view_checklists: dashOn,
      can_apply_checklists: dashOn,
      can_manage_checklist_templates: catOn,
      can_approve_checklist_reopen: catOn,
      can_export_checklists: dashOn,
      can_view_governance: isOwner,
      can_manage_governance: isOwner,
      can_view_activity_logs: rank >= 80,
    };
  }

  function extractLevelPerms(lvl: AccessLevel): RolePermissions {
    const def = defaultPermsForRank(lvl.hierarchy_rank);
    const raw = lvl.permissions || {};
    const boolOr = (k: keyof RolePermissions, fallback: boolean) =>
      typeof raw[k] === 'boolean' ? Boolean(raw[k]) : fallback;
    const dashMaster = boolOr('can_view_dashboard', def.can_view_dashboard);
    const fieldVisMaster = boolOr('can_view_field_visibility', Boolean(def.can_view_field_visibility));
    const anyChecklistChild = CHECKLIST_CHILD_PERM_KEYS.some(k => raw[k] === true);
    const checklistsMaster =
      raw.can_view_checklists === false
        ? false
        : boolOr('can_view_checklists', anyChecklistChild ? true : Boolean(def.can_view_checklists));
    const anyCatSub = CATALOG_SUB_PERM_DEFS.some(
      d => typeof raw[d.viewKey] === 'boolean' || typeof raw[d.manageKey] === 'boolean'
    );
    const catMaster = boolOr('can_view_catalogs_masters', anyCatSub ? true : def.can_view_catalogs_masters);
    const isOwner = lvl.hierarchy_rank >= 100;

    const catPerms: Partial<RolePermissions> = {};
    for (const cd of CATALOG_SUB_PERM_DEFS) {
      if (!catMaster) {
        catPerms[cd.viewKey] = false;
        catPerms[cd.manageKey] = false;
      } else {
        const rv = typeof raw[cd.viewKey] === 'boolean' ? Boolean(raw[cd.viewKey]) : undefined;
        const rm = typeof raw[cd.manageKey] === 'boolean' ? Boolean(raw[cd.manageKey]) : undefined;
        const manageVal =
          rv === false
            ? false
            : rm !== undefined
              ? rm
              : rv === true
                ? false
                : catMaster;
        const viewVal =
          manageVal
            ? true
            : rv !== undefined
              ? rv
              : rm === false
                ? false
                : catMaster;
        catPerms[cd.viewKey] = viewVal;
        catPerms[cd.manageKey] = manageVal;
      }
    }
    const finalCatMaster = catMaster && CATALOG_VIEW_KEYS.some(vk => Boolean(catPerms[vk]));

    const rawOrdersView = typeof raw.can_view_orders === 'boolean' ? Boolean(raw.can_view_orders) : undefined;
    const rawOrdersManage = typeof raw.can_manage_orders === 'boolean' ? Boolean(raw.can_manage_orders) : undefined;
    const ordersView =
      rawOrdersView === false ? false : rawOrdersManage === true ? true : (rawOrdersView ?? true);
    const ordersManage = !ordersView
      ? false
      : rawOrdersManage !== undefined
        ? rawOrdersManage
        : rawOrdersView === true
          ? false
          : true;

    return {
      can_view_orders: ordersView,
      can_manage_orders: ordersManage,
      can_view_dashboard: dashMaster,
      can_export_dashboard_excel: dashMaster && boolOr('can_export_dashboard_excel', Boolean(def.can_export_dashboard_excel)),
      can_view_dashboard_general: dashMaster && boolOr('can_view_dashboard_general', dashMaster),
      can_view_dashboard_order_types: dashMaster && boolOr('can_view_dashboard_order_types', dashMaster),
      can_view_dashboard_zones: dashMaster && boolOr('can_view_dashboard_zones', dashMaster),
      can_view_dashboard_technicians: dashMaster && boolOr('can_view_dashboard_technicians', dashMaster),
      can_view_dashboard_recurrence: dashMaster && boolOr('can_view_dashboard_recurrence', dashMaster),
      can_view_dashboard_warranties: dashMaster && boolOr('can_view_dashboard_warranties', dashMaster),
      can_manage_dashboard_warranties:
        dashMaster &&
        boolOr('can_view_dashboard_warranties', dashMaster) &&
        boolOr('can_manage_dashboard_warranties', Boolean(def.can_manage_dashboard_warranties)),
      can_view_import: boolOr('can_view_import', def.can_view_import),
      can_view_technicians_monitor: boolOr('can_view_technicians_monitor', def.can_view_technicians_monitor),
      can_view_field_visibility: fieldVisMaster,
      can_export_field_visibility: fieldVisMaster && boolOr('can_export_field_visibility', Boolean(def.can_export_field_visibility)),
      can_view_coverage_map: boolOr('can_view_coverage_map', def.can_view_coverage_map),
      can_edit_coverage_map: boolOr('can_edit_coverage_map', def.can_edit_coverage_map),
      can_move_out_of_ense: boolOr('can_move_out_of_ense', def.can_move_out_of_ense),
      can_delete_orders: isOwner ? boolOr('can_delete_orders', Boolean(def.can_delete_orders)) : false,
      can_view_catalogs_masters: finalCatMaster,
      ...catPerms,
      can_view_checklists: checklistsMaster,
      can_apply_checklists: checklistsMaster && boolOr('can_apply_checklists', Boolean(def.can_apply_checklists)),
      can_manage_checklist_templates: checklistsMaster && boolOr('can_manage_checklist_templates', Boolean(def.can_manage_checklist_templates)),
      can_approve_checklist_reopen: checklistsMaster && boolOr('can_approve_checklist_reopen', Boolean(def.can_approve_checklist_reopen)),
      can_export_checklists: checklistsMaster && boolOr('can_export_checklists', Boolean(def.can_export_checklists)),
      can_view_governance: boolOr('can_view_governance', def.can_view_governance) || (isOwner && boolOr('can_manage_governance', Boolean(def.can_manage_governance ?? def.can_view_governance))),
      can_manage_governance: isOwner
        ? (boolOr('can_view_governance', def.can_view_governance) &&
            boolOr('can_manage_governance', Boolean(def.can_manage_governance ?? def.can_view_governance)))
        : false,
      can_view_activity_logs: boolOr('can_view_activity_logs', def.can_view_activity_logs),
    };
  }

  function countEnabledPerms(perms: RolePermissions, keys: Array<keyof RolePermissions>): number {
    return keys.filter(k => Boolean(perms[k])).length;
  }

  function callerCanCatalogView(def: CatalogSubPermDef): boolean {
    if (!currentUser.permissions?.can_view_catalogs_masters) return false;
    return Boolean(currentUser.permissions?.[def.viewKey] ?? currentUser.permissions?.[def.manageKey]);
  }

  function callerCanCatalogManage(def: CatalogSubPermDef): boolean {
    if (!currentUser.permissions?.can_view_catalogs_masters) return false;
    return Boolean(currentUser.permissions?.[def.manageKey]);
  }

  function getCatalogSubMode(perms: RolePermissions, def: CatalogSubPermDef): CatalogAccessMode {
    if (!perms.can_view_catalogs_masters || !perms[def.viewKey]) return 'none';
    return perms[def.manageKey] ? 'manage' : 'view';
  }

  function setCatalogSubMode(def: CatalogSubPermDef, mode: CatalogAccessMode) {
    const next: RolePermissions = { ...levelPerms };
    next[def.viewKey] = mode !== 'none';
    next[def.manageKey] = mode === 'manage';
    next.can_view_catalogs_masters = CATALOG_VIEW_KEYS.some(vk => Boolean(next[vk]));
    levelPerms = next;
  }

  function toggleCatalogMaster(checked: boolean) {
    const next: RolePermissions = { ...levelPerms, can_view_catalogs_masters: checked };
    const defaultManage = Number(levelRank) >= 80;
    for (const def of CATALOG_SUB_PERM_DEFS) {
      if (!checked) {
        next[def.viewKey] = false;
        next[def.manageKey] = false;
      } else if (CATALOG_VIEW_KEYS.every(vk => !next[vk])) {
        if (callerCanCatalogView(def)) {
          next[def.viewKey] = true;
          next[def.manageKey] = defaultManage && callerCanCatalogManage(def);
        }
      }
    }
    next.can_view_catalogs_masters = checked && CATALOG_VIEW_KEYS.some(vk => Boolean(next[vk]));
    levelPerms = next;
  }

  function formatCatalogLevelSummary(perms: RolePermissions): { text: string; title: string } {
    const parts: string[] = [];
    let viewOnly = 0;
    let manage = 0;
    for (const def of CATALOG_SUB_PERM_DEFS) {
      const m = getCatalogSubMode(perms, def);
      if (m === 'manage') {
        manage += 1;
        parts.push(`${def.short}: Ver y crear`);
      } else if (m === 'view') {
        viewOnly += 1;
        parts.push(`${def.short}: Solo vista`);
      } else {
        parts.push(`${def.short}: Sin acceso`);
      }
    }
    if (manage === CATALOG_SUB_PERM_DEFS.length) {
      return { text: '', title: parts.join(' · ') };
    }
    if (manage > 0 && viewOnly > 0) {
      return { text: ` (${manage} crear, ${viewOnly} vista)`, title: parts.join(' · ') };
    }
    if (viewOnly > 0) {
      return { text: ` (${viewOnly} solo vista)`, title: parts.join(' · ') };
    }
    return { text: ` (${manage}/${CATALOG_SUB_PERM_DEFS.length} crear)`, title: parts.join(' · ') };
  }

  function getOrdersAccessMode(perms: RolePermissions): CatalogAccessMode {
    if (perms.can_view_orders === false) return 'none';
    return perms.can_manage_orders ? 'manage' : 'view';
  }

  function setOrdersAccessMode(mode: CatalogAccessMode) {
    levelPerms = {
      ...levelPerms,
      can_view_orders: mode !== 'none',
      can_manage_orders: mode === 'manage',
    };
  }

  function formatOrdersLevelSummary(perms: RolePermissions): { text: string; title: string } {
    const mode = getOrdersAccessMode(perms);
    if (mode === 'view') {
      return {
        text: ' (Solo vista)',
        title: 'Puede consultar órdenes y fichas sin programar técnicos ni cambiar prioridades o bitácora',
      };
    }
    if (mode === 'manage') {
      return {
        text: '',
        title: 'Acceso completo a Control de Órdenes: consultar, programar, priorizar y registrar gestión',
      };
    }
    return { text: '', title: 'Sin acceso al módulo Control de Órdenes' };
  }

  function formatChecklistLevelSummary(perms: RolePermissions): { text: string; title: string } {
    const enabledLabels: string[] = [];
    if (perms.can_apply_checklists) enabledLabels.push('Aplicar');
    if (perms.can_manage_checklist_templates) enabledLabels.push('Plantillas');
    if (perms.can_approve_checklist_reopen) enabledLabels.push('Reapertura');
    if (perms.can_export_checklists) enabledLabels.push('Excel');
    if (enabledLabels.length === 0) {
      return { text: ' (Solo vista)', title: 'Solo consulta historial de checklists' };
    }
    if (enabledLabels.length === CHECKLIST_CHILD_PERM_KEYS.length) {
      return { text: '', title: 'Acceso total: Ver, Aplicar, Plantillas, Reapertura y Exportar Excel' };
    }
    return {
      text: ` (${enabledLabels.join(' · ')})`,
      title: `Funciones activas: ${enabledLabels.join(', ')}`,
    };
  }

  function toggleChecklistMaster(checked: boolean) {
    const next: RolePermissions = { ...levelPerms, can_view_checklists: checked };
    if (!checked) {
      next.can_apply_checklists = false;
      next.can_manage_checklist_templates = false;
      next.can_approve_checklist_reopen = false;
      next.can_export_checklists = false;
    } else if (CHECKLIST_CHILD_PERM_KEYS.every(k => !next[k])) {
      const callerPerms = currentUser.permissions || {};
      next.can_apply_checklists = Boolean(callerPerms.can_apply_checklists ?? true) && Number(levelRank) >= 50;
      next.can_manage_checklist_templates = Boolean(callerPerms.can_manage_checklist_templates ?? false) && Number(levelRank) >= 80;
      next.can_approve_checklist_reopen = Boolean(callerPerms.can_approve_checklist_reopen ?? false) && Number(levelRank) >= 80;
      next.can_export_checklists = Boolean(callerPerms.can_export_checklists ?? true) && Number(levelRank) >= 50;
    }
    levelPerms = next;
  }

  function togglePermSubgroup(
    masterKey: 'can_view_dashboard',
    subKeys: Array<keyof RolePermissions>,
    subKey: keyof RolePermissions | 'MASTER',
    checked: boolean
  ) {
    const next: RolePermissions = { ...levelPerms };
    if (subKey === 'MASTER') {
      (next as any)[masterKey] = checked;
      for (const k of subKeys) {
        if (!checked) {
          (next as any)[k] = false;
        } else if (subKeys.every(sk => !next[sk])) {
          (next as any)[k] = Boolean(currentUser.permissions?.[k] ?? true);
        }
      }
      if (checked && subKeys.every(sk => !next[sk])) {
        for (const k of subKeys) {
          (next as any)[k] = Boolean(currentUser.permissions?.[k] ?? true);
        }
      }
      next.can_export_dashboard_excel = checked
        ? Boolean(next.can_export_dashboard_excel ?? (Number(levelRank) >= 50 && Boolean(currentUser.permissions?.can_export_dashboard_excel ?? true)))
        : false;
      next.can_manage_dashboard_warranties = checked && Boolean(next.can_view_dashboard_warranties)
        ? Boolean(next.can_manage_dashboard_warranties ?? (Number(levelRank) >= 50 && Boolean(currentUser.permissions?.can_manage_dashboard_warranties ?? true)))
        : false;
    } else {
      (next as any)[subKey] = checked;
      (next as any)[masterKey] = subKeys.some(sk => Boolean((next as any)[sk]));
      if (!next.can_view_dashboard) {
        next.can_export_dashboard_excel = false;
        next.can_manage_dashboard_warranties = false;
      } else if (!next.can_view_dashboard_warranties) {
        next.can_manage_dashboard_warranties = false;
      }
    }
    levelPerms = next;
  }

  // Filtros de Usuarios (SmartOLT Incluir / Excluir)
  let userSearch = $state<string>('');
  let filterRoleIds = $state<Set<string>>(new Set());
  let roleFilterMode = $state<'include' | 'exclude'>('include');
  let filterBaseScopes = $state<Set<string>>(new Set());
  let baseScopeFilterMode = $state<'include' | 'exclude'>('include');
  let filterStatuses = $state<Set<string>>(new Set());
  let statusFilterMode = $state<'include' | 'exclude'>('include');

  // Modal de Nivel de Acceso
  let isLevelModalOpen = $state<boolean>(false);
  let editingLevel = $state<AccessLevel | null>(null);
  let levelName = $state<string>('');
  let levelCode = $state<string>('');
  let levelDepartment = $state<string>('Operaciones');
  let levelCompanyScope = $state<string>('Operación / General');
  let levelRank = $state<number>(40);
  let levelColor = $state<string>('#0EA5E9');
  let levelDesc = $state<string>('');
  let levelCanViewSecurity = $state<boolean>(false);
  let levelCanManageRoles = $state<boolean>(false);
  let levelCanManageUsers = $state<boolean>(false);
  let levelCanAssignBases = $state<boolean>(false);
  let levelIsActive = $state<boolean>(true);
  let levelPerms = $state<RolePermissions>(defaultPermsForRank(40));
  let savingLevel = $state<boolean>(false);

  // Modal de Usuario
  let isUserModalOpen = $state<boolean>(false);
  let editingUser = $state<UserAccountView | null>(null);
  let uFullName = $state<string>('');
  let uUsername = $state<string>('');
  let uEmail = $state<string>('');
  let uPhone = $state<string>('');
  let uRoleId = $state<string>('');
  let uJobTitle = $state<string>('');
  let uDepartment = $state<string>('');
  let uPassword = $state<string>('');
  let uShowPassword = $state<boolean>(false);
  let uAllBases = $state<boolean>(false);
  let uSelectedBaseIds = $state<string[]>([]);
  let uAllSystems = $state<boolean>(false);
  let uSelectedSystemIds = $state<string[]>([]);
  let uIsActive = $state<boolean>(true);
  let uMustChangePassword = $state<boolean>(false);
  let savingUser = $state<boolean>(false);

  const COLOR_PRESETS = [
    '#7C3AED',
    '#0EA5E9',
    '#0080FF',
    '#10B981',
    '#F59E0B',
    '#EF4444',
    '#EC4899',
    '#6366F1',
  ];

  let effectiveBases = $derived(bases.length > 0 ? bases : localBases);

  let roleFilterOptions = $derived<FilterOption[]>(
    levels.map(lvl => ({
      id: lvl.id,
      label: lvl.name,
      sublabel: `Autoridad ${lvl.hierarchy_rank}`,
      color: lvl.color_hex,
    }))
  );

  let baseScopeFilterOptions = $derived<FilterOption[]>([
    { id: 'GLOBAL', label: 'Alcance Global', sublabel: 'Todas las Bases' },
    { id: 'RESTRICTED', label: 'Restringidos por Base', sublabel: 'Solo bases asignadas' },
    ...effectiveBases.map(b => ({
      id: b.id,
      label: b.name,
      sublabel: b.code,
    })),
  ]);

  const STATUS_FILTER_OPTIONS: FilterOption[] = [
    { id: 'ACTIVE', label: 'Cuentas Activas', color: '#10B981' },
    { id: 'INACTIVE', label: 'Cuentas Desactivadas', color: '#EF4444' },
  ];

  let assignableLevels = $derived(
    levels.filter(
      l =>
        l.is_active &&
        (currentUser.hierarchy_rank >= 100
          ? l.hierarchy_rank <= currentUser.hierarchy_rank
          : l.hierarchy_rank < currentUser.hierarchy_rank)
    )
  );

  let filteredUsers = $derived(
    users.filter(u => {
      if (userSearch.trim()) {
        const q = userSearch.trim().toLowerCase();
        const match =
          u.full_name.toLowerCase().includes(q) ||
          u.username.toLowerCase().includes(q) ||
          (u.email || '').toLowerCase().includes(q) ||
          (u.job_title || '').toLowerCase().includes(q) ||
          u.department.toLowerCase().includes(q) ||
          u.role_name.toLowerCase().includes(q);
        if (!match) return false;
      }
      if (!matchesSmartFilter(filterRoleIds, roleFilterMode, u.role_id, false)) return false;
      if (!matchesSmartFilter(filterStatuses, statusFilterMode, u.is_active ? 'ACTIVE' : 'INACTIVE')) return false;
      if (filterBaseScopes.size > 0) {
        const anyScopeMatch = Array.from(filterBaseScopes).some(tok => {
          if (tok === 'GLOBAL') return u.all_bases;
          if (tok === 'RESTRICTED') return !u.all_bases;
          return u.all_bases || u.assigned_bases.some(b => b.id === tok);
        });
        if (baseScopeFilterMode === 'exclude' ? anyScopeMatch : !anyScopeMatch) {
          return false;
        }
      }
      return true;
    })
  );

  let activeUsersCount = $derived(users.filter(u => u.is_active).length);
  let restrictedBaseUsersCount = $derived(users.filter(u => !u.all_bases).length);
  let totalActiveSessions = $derived(
    users.reduce((acc, u) => acc + (u.active_sessions_count || 0), 0)
  );

  function canAdminTargetRank(targetRank: number): boolean {
    if (currentUser.hierarchy_rank >= 100) {
      return targetRank <= currentUser.hierarchy_rank;
    }
    return targetRank < currentUser.hierarchy_rank;
  }

  function canEditUserRow(u: UserAccountView): boolean {
    if (!currentUser.can_manage_users) return false;
    if (u.id === currentUser.id) return true;
    return canAdminTargetRank(u.hierarchy_rank);
  }

  function canEditLevelRow(lvl: AccessLevel): boolean {
    if (!currentUser.can_manage_roles) return false;
    if (currentUser.hierarchy_rank >= 100) return true;
    return lvl.hierarchy_rank < currentUser.hierarchy_rank;
  }

  let loadAbortCtrl: AbortController | null = null;
  let loadSeq = 0;
  let lastSessionGen = appSession.sessionGeneration;

  function resetAccessControlOnSessionChange(): void {
    loadSeq += 1;
    if (loadAbortCtrl) {
      loadAbortCtrl.abort('session-changed');
      loadAbortCtrl = null;
    }
    loading = false;
    savingLevel = false;
    savingUser = false;
    isLevelModalOpen = false;
    isUserModalOpen = false;
    editingLevel = null;
    editingUser = null;
    uPassword = '';
    uShowPassword = false;
    levels = [];
    users = [];
    localBases = [];
    localSystems = [];
  }

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastSessionGen) {
      lastSessionGen = gen;
      resetAccessControlOnSessionChange();
    }
  });

  async function loadAllData() {
    if (!appSession.currentUser) return;
    if (loadAbortCtrl) {
      loadAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    loadAbortCtrl = ctrl;
    const seq = ++loadSeq;
    const startGen = appSession.sessionGeneration;

    loading = true;
    try {
      const [lvls, usrs, syss] = await Promise.all([
        fetchAccessLevels({ signal: ctrl.signal }),
        fetchUsers({ signal: ctrl.signal }),
        fetchSystems({ signal: ctrl.signal }).catch((err) => {
          if (isIgnorableSessionOrAbortError(err)) throw err;
          return [];
        }),
      ]);
      if (
        ctrl.signal.aborted ||
        seq !== loadSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      levels = lvls;
      users = usrs;
      localSystems = syss.filter(s => s.is_active);
      if (bases.length === 0) {
        const fetchedBases = await fetchBases({ signal: ctrl.signal });
        if (
          ctrl.signal.aborted ||
          seq !== loadSeq ||
          startGen !== appSession.sessionGeneration
        ) {
          return;
        }
        localBases = fetchedBases;
      }
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== loadSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      notify(err?.message || 'Error cargando módulo de seguridad', 'error', 'Accesos y Usuarios');
    } finally {
      if (loadAbortCtrl === ctrl) {
        loadAbortCtrl = null;
        loading = false;
      }
    }
  }

  onMount(() => {
    const offReload = onDomainEvent('accessControl:reload', () => {
      if (appSession.currentUser) {
        void loadAllData();
      }
    });
    void loadAllData();
    return () => {
      offReload();
      if (loadAbortCtrl) {
        loadAbortCtrl.abort('unmount');
        loadAbortCtrl = null;
      }
    };
  });

  // === ACCIONES NIVELES DE ACCESO ===

  function openCreateLevelModal() {
    editingLevel = null;
    levelName = '';
    levelCode = '';
    levelDepartment = 'Operaciones';
    levelCompanyScope = 'Operación / General';
    levelRank = Math.min(40, Math.max(10, currentUser.hierarchy_rank - 10));
    levelColor = '#0EA5E9';
    levelDesc = '';
    levelCanViewSecurity = false;
    levelCanManageRoles = false;
    levelCanManageUsers = false;
    levelCanAssignBases = false;
    levelIsActive = true;
    levelPerms = defaultPermsForRank(levelRank);
    isLevelModalOpen = true;
  }

  function openEditLevelModal(lvl: AccessLevel) {
    editingLevel = lvl;
    levelName = lvl.name;
    levelCode = lvl.code;
    levelDepartment = lvl.department;
    levelCompanyScope = lvl.company_scope;
    levelRank = lvl.hierarchy_rank;
    levelColor = lvl.color_hex || '#0EA5E9';
    levelDesc = lvl.description || '';
    levelCanViewSecurity = lvl.can_view_security_module;
    levelCanManageRoles = lvl.can_manage_roles;
    levelCanManageUsers = lvl.can_manage_users;
    levelCanAssignBases = lvl.can_assign_bases;
    levelIsActive = lvl.is_active;
    levelPerms = extractLevelPerms(lvl);
    isLevelModalOpen = true;
  }

  async function handleSaveLevel(e: SubmitEvent) {
    e.preventDefault();
    if (levelName.trim().length < 2) {
      notify('El nombre del nivel/puesto es obligatorio.', 'warning', 'Validación');
      return;
    }
    const numericRank = Number(levelRank);
    const isOwnerRank = numericRank >= 100;
    const anyDashTab = DASHBOARD_TAB_KEYS.some(k => Boolean(levelPerms[k]));
    const dashMaster = Boolean(levelPerms.can_view_dashboard) && anyDashTab;
    const anyCatSub = CATALOG_VIEW_KEYS.some(k => Boolean(levelPerms[k]));
    const catMaster = Boolean(levelPerms.can_view_catalogs_masters) && anyCatSub;
    const sanitizedCatPerms: Partial<RolePermissions> = {};
    for (const cd of CATALOG_SUB_PERM_DEFS) {
      const m = catMaster && Boolean(levelPerms[cd.manageKey]);
      const v = catMaster && (m || Boolean(levelPerms[cd.viewKey]));
      sanitizedCatPerms[cd.viewKey] = v;
      sanitizedCatPerms[cd.manageKey] = m;
    }
    const sanitizedPerms: RolePermissions = {
      ...levelPerms,
      can_view_orders: Boolean(levelPerms.can_view_orders),
      can_manage_orders: Boolean(levelPerms.can_view_orders) && Boolean(levelPerms.can_manage_orders),
      can_view_dashboard: dashMaster,
      can_export_dashboard_excel: dashMaster && Boolean(levelPerms.can_export_dashboard_excel),
      can_view_dashboard_general: dashMaster && Boolean(levelPerms.can_view_dashboard_general),
      can_view_dashboard_order_types: dashMaster && Boolean(levelPerms.can_view_dashboard_order_types),
      can_view_dashboard_zones: dashMaster && Boolean(levelPerms.can_view_dashboard_zones),
      can_view_dashboard_technicians: dashMaster && Boolean(levelPerms.can_view_dashboard_technicians),
      can_view_dashboard_recurrence: dashMaster && Boolean(levelPerms.can_view_dashboard_recurrence),
      can_view_dashboard_warranties: dashMaster && Boolean(levelPerms.can_view_dashboard_warranties),
      can_manage_dashboard_warranties:
        dashMaster &&
        Boolean(levelPerms.can_view_dashboard_warranties) &&
        Boolean(levelPerms.can_manage_dashboard_warranties),
      can_export_field_visibility: Boolean(levelPerms.can_view_field_visibility) && Boolean(levelPerms.can_export_field_visibility),
      can_view_checklists: Boolean(levelPerms.can_view_checklists),
      can_apply_checklists: Boolean(levelPerms.can_view_checklists) && Boolean(levelPerms.can_apply_checklists),
      can_manage_checklist_templates: Boolean(levelPerms.can_view_checklists) && Boolean(levelPerms.can_manage_checklist_templates),
      can_approve_checklist_reopen: Boolean(levelPerms.can_view_checklists) && Boolean(levelPerms.can_approve_checklist_reopen),
      can_export_checklists: Boolean(levelPerms.can_view_checklists) && Boolean(levelPerms.can_export_checklists),
      can_view_catalogs_masters: catMaster,
      ...sanitizedCatPerms,
      can_delete_orders: isOwnerRank ? Boolean(levelPerms.can_delete_orders) : false,
      can_view_governance: Boolean(levelPerms.can_view_governance) || (isOwnerRank && Boolean(levelPerms.can_manage_governance)),
      can_manage_governance:
        isOwnerRank && Boolean(levelPerms.can_view_governance) && Boolean(levelPerms.can_manage_governance),
    };
    const startGen = appSession.sessionGeneration;
    savingLevel = true;
    try {
      if (editingLevel) {
        await updateAccessLevel(editingLevel.id, {
          name: levelName.trim(),
          code: editingLevel.is_system ? undefined : levelCode.trim() || undefined,
          department: levelDepartment.trim() || 'Operaciones',
          company_scope: levelCompanyScope.trim() || 'Operación / General',
          hierarchy_rank: numericRank,
          color_hex: levelColor,
          description: levelDesc.trim() || null,
          can_view_security_module: levelCanViewSecurity,
          can_manage_roles: levelCanManageRoles,
          can_manage_users: levelCanManageUsers,
          can_assign_bases: levelCanAssignBases,
          is_active: levelIsActive,
          permissions: sanitizedPerms,
        });
        if (startGen !== appSession.sessionGeneration) return;
        notify(`Nivel "${levelName.trim()}" actualizado.`, 'success', 'Nivel Actualizado');
      } else {
        await createAccessLevel({
          name: levelName.trim(),
          code: levelCode.trim() || undefined,
          department: levelDepartment.trim() || 'Operaciones',
          company_scope: levelCompanyScope.trim() || 'Operación / General',
          hierarchy_rank: numericRank,
          color_hex: levelColor,
          description: levelDesc.trim() || null,
          can_view_security_module: levelCanViewSecurity,
          can_manage_roles: levelCanManageRoles,
          can_manage_users: levelCanManageUsers,
          can_assign_bases: levelCanAssignBases,
          is_active: levelIsActive,
          permissions: sanitizedPerms,
        });
        if (startGen !== appSession.sessionGeneration) return;
        notify(`Nivel "${levelName.trim()}" creado correctamente.`, 'success', 'Nuevo Nivel Modular');
      }
      isLevelModalOpen = false;
      await loadAllData();
      if (startGen !== appSession.sessionGeneration) return;
      if (onProfileRefresh) await onProfileRefresh();
      broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return;
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void loadAllData();
      }
      notify(err?.message || 'No se pudo guardar el nivel de acceso', 'error', 'Error');
    } finally {
      if (startGen === appSession.sessionGeneration) {
        savingLevel = false;
      }
    }
  }

  function handleDeleteLevel(lvl: AccessLevel) {
    if (lvl.is_system || lvl.users_count > 0) return;
    const startGen = appSession.sessionGeneration;
    onRequestConfirm(
      `¿Eliminar nivel "${lvl.name}"?`,
      `Se eliminará permanentemente el nivel modular "${lvl.name}" (${lvl.code}). Asegúrate de que no lo necesites antes de confirmar.`,
      async () => {
        try {
          await deleteAccessLevel(lvl.id);
          if (startGen !== appSession.sessionGeneration) return;
          notify(`Nivel "${lvl.name}" eliminado.`, 'success', 'Nivel Eliminado');
          await loadAllData();
          broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
        } catch (err: any) {
          if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
            void loadAllData();
          }
          throw err;
        }
      }
    );
  }

  // === ACCIONES USUARIOS Y ALCANCE DE BASES ===

  function handleRoleSelectChange(roleId: string) {
    uRoleId = roleId;
    const found = levels.find(l => l.id === roleId);
    if (found && !editingUser) {
      uJobTitle = found.name;
      uDepartment = found.department;
      // Sugerir alcance global automáticamente para Gerencia, restringido para operación MCT
      if (found.hierarchy_rank >= 100 && currentUser.all_bases) {
        uAllBases = true;
      }
      if (found.hierarchy_rank >= 100 && currentUser.all_systems) {
        uAllSystems = true;
      }
    }
  }

  function openCreateUserModal() {
    editingUser = null;
    const defaultRole =
      assignableLevels.find(l => l.code === 'OFICIAL_MCT') ||
      assignableLevels[assignableLevels.length - 1] ||
      assignableLevels[0];
    uFullName = '';
    uUsername = '';
    uEmail = '';
    uPhone = '';
    uRoleId = defaultRole?.id || '';
    uJobTitle = defaultRole?.name || '';
    uDepartment = defaultRole?.department || 'ENSE';
    uPassword = '';
    uShowPassword = false;
    uAllBases = false;
    uSelectedBaseIds =
      effectiveBases.length === 1 ? [effectiveBases[0].id] : [];
    uAllSystems = false;
    uSelectedSystemIds =
      localSystems.length === 1 ? [localSystems[0].id] : [];
    uIsActive = true;
    uMustChangePassword = false;
    isUserModalOpen = true;
  }

  function openEditUserModal(u: UserAccountView) {
    editingUser = u;
    uFullName = u.full_name;
    uUsername = sanitizeUsernameInput(u.username);
    uEmail = u.email || '';
    uPhone = u.phone || '';
    uRoleId = u.role_id;
    uJobTitle = u.job_title || u.role_name;
    uDepartment = u.department;
    uPassword = '';
    uShowPassword = false;
    uAllBases = u.all_bases;
    uSelectedBaseIds = u.assigned_bases.map(b => b.id);
    uAllSystems = u.all_systems;
    uSelectedSystemIds = (u.assigned_systems || []).map(s => s.id);
    uIsActive = u.is_active;
    uMustChangePassword = u.must_change_password;
    isUserModalOpen = true;
  }

  function toggleBaseSelection(baseId: string) {
    if (!currentUser.can_assign_bases) return;
    if (uSelectedBaseIds.includes(baseId)) {
      uSelectedBaseIds = uSelectedBaseIds.filter(id => id !== baseId);
    } else {
      uSelectedBaseIds = [...uSelectedBaseIds, baseId];
    }
  }

  function toggleSystemSelection(systemId: string) {
    if (!currentUser.can_assign_bases) return;
    if (uSelectedSystemIds.includes(systemId)) {
      uSelectedSystemIds = uSelectedSystemIds.filter(id => id !== systemId);
    } else {
      uSelectedSystemIds = [...uSelectedSystemIds, systemId];
    }
  }

  async function handleSaveUser(e: SubmitEvent) {
    e.preventDefault();
    const cleanUsername = sanitizeUsernameInput(uUsername);
    uUsername = cleanUsername;

    if (uFullName.trim().length < 2) {
      notify('El nombre completo es obligatorio.', 'warning', 'Validación');
      return;
    }
    if (!isValidUsernameFormat(cleanUsername)) {
      notify(
        'El usuario debe tener entre 3 y 60 letras mayúsculas (A-Z), sin números, espacios ni signos.',
        'warning',
        'Validación'
      );
      return;
    }
    if (!uRoleId) {
      notify('Selecciona un Nivel de Acceso.', 'warning', 'Validación');
      return;
    }
    if (!editingUser && uPassword.trim().length === 0) {
      notify('La contraseña inicial no puede estar vacía ni contener solo espacios.', 'warning', 'Validación');
      return;
    }
    if (!editingUser && [...uPassword].length < 8) {
      notify('Ingresa una contraseña inicial de al menos 8 caracteres (puedes usar una frase segura).', 'warning', 'Validación');
      return;
    }
    if (editingUser && uPassword.length > 0 && uPassword.trim().length === 0) {
      notify('La nueva contraseña no puede consistir únicamente en espacios.', 'warning', 'Validación');
      return;
    }
    if (editingUser && uPassword.length > 0 && [...uPassword].length < 8) {
      notify('La nueva contraseña debe tener al menos 8 caracteres.', 'warning', 'Validación');
      return;
    }
    if (!uAllBases && uSelectedBaseIds.length === 0) {
      notify(
        'Para evitar fugas de información, selecciona al menos 1 Base permitida o activa "Todas las Bases".',
        'warning',
        'Alcance Territorial Requerido'
      );
      return;
    }
    if (!uAllSystems && uSelectedSystemIds.length === 0) {
      notify(
        'Selecciona al menos 1 Sistema Externo autorizado o marca "Todos los Sistemas".',
        'warning',
        'Alcance de Sistemas Requerido'
      );
      return;
    }

    const startGen = appSession.sessionGeneration;
    const editedUserId = editingUser?.id ?? null;
    savingUser = true;
    try {
      if (editingUser) {
        await updateUser(editingUser.id, {
          full_name: uFullName.trim(),
          username: cleanUsername,
          email: uEmail.trim() || '',
          phone: uPhone.trim() || '',
          role_id: uRoleId,
          job_title: uJobTitle.trim() || uFullName.trim(),
          department: uDepartment.trim() || undefined,
          new_password: uPassword.length > 0 ? uPassword : undefined,
          ...(currentUser.can_assign_bases
            ? {
                all_bases: uAllBases,
                base_ids: uAllBases ? [] : uSelectedBaseIds,
                all_systems: uAllSystems,
                system_ids: uAllSystems ? [] : uSelectedSystemIds,
              }
            : {}),
          is_active: uIsActive,
          must_change_password: uMustChangePassword,
        });
        if (startGen !== appSession.sessionGeneration) return;
        notify(`Usuario "${uFullName.trim()}" actualizado.`, 'success', 'Cuenta Actualizada');
      } else {
        await createUser({
          full_name: uFullName.trim(),
          username: cleanUsername,
          email: uEmail.trim() || null,
          phone: uPhone.trim() || null,
          role_id: uRoleId,
          job_title: uJobTitle.trim() || null,
          department: uDepartment.trim() || null,
          password: uPassword,
          all_bases: uAllBases,
          base_ids: uAllBases ? [] : uSelectedBaseIds,
          all_systems: uAllSystems,
          system_ids: uAllSystems ? [] : uSelectedSystemIds,
          is_active: uIsActive,
          must_change_password: uMustChangePassword,
        });
        if (startGen !== appSession.sessionGeneration) return;
        notify(`Usuario "@${cleanUsername}" creado correctamente.`, 'success', 'Usuario Creado');
      }
      isUserModalOpen = false;
      uPassword = '';
      uShowPassword = false;
      await loadAllData();
      if (startGen !== appSession.sessionGeneration) return;
      if (editedUserId === currentUser.id && onProfileRefresh) {
        await onProfileRefresh();
      }
      broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return;
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void loadAllData();
      }
      notify(err?.message || 'No se pudo guardar el usuario', 'error', 'Error');
    } finally {
      if (startGen === appSession.sessionGeneration) {
        savingUser = false;
      }
    }
  }

  async function handleToggleUserActive(u: UserAccountView) {
    if (u.id === currentUser.id) return;
    const nextState = !u.is_active;
    const startGen = appSession.sessionGeneration;

    if (!nextState) {
      onRequestConfirm(
        `¿Desactivar cuenta de ${u.full_name}?`,
        `El usuario @${u.username} perderá el acceso de inmediato y se cerrarán todas sus sesiones activas.`,
        async () => {
          try {
            await updateUser(u.id, { is_active: false });
            if (startGen !== appSession.sessionGeneration) return;
            notify(`Cuenta "${u.full_name}" desactivada y sesiones revocadas.`, 'success', 'Cuenta Desactivada');
            await loadAllData();
            broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
          } catch (err: any) {
            if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
              void loadAllData();
            }
            throw err;
          }
        },
        {
          countdownLabel: 'Desactivar',
          actionLabel: 'Confirmar desactivación',
          busyLabel: 'Desactivando...',
        }
      );
      return;
    }

    try {
      await updateUser(u.id, { is_active: true });
      if (startGen !== appSession.sessionGeneration) return;
      notify(`Cuenta "${u.full_name}" reactivada.`, 'success', 'Estado Actualizado');
      await loadAllData();
      broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err) || startGen !== appSession.sessionGeneration) return;
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
        void loadAllData();
      }
      notify(err?.message || 'Error activando usuario', 'error', 'Error');
    }
  }

  function handleDeleteUser(u: UserAccountView) {
    if (u.id === currentUser.id) return;
    const startGen = appSession.sessionGeneration;
    onRequestConfirm(
      `¿Eliminar usuario "${u.full_name}"?`,
      `Se eliminará permanentemente la cuenta @${u.username} junto con sus permisos y sesiones. Si tiene bitácoras registradas, el sistema protegerá la auditoría.`,
      async () => {
        try {
          await deleteUser(u.id);
          if (startGen !== appSession.sessionGeneration) return;
          notify(`Usuario "${u.full_name}" eliminado.`, 'success', 'Usuario Eliminado');
          await loadAllData();
          broadcastCrossTabDomainEvent('accessControl:reload', undefined, currentUser.id);
        } catch (err: any) {
          if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status)) {
            void loadAllData();
          }
          throw err;
        }
      }
    );
  }

</script>

<div class="w-full space-y-3">
  <!-- BARRA SUPERIOR COMPACTA: PESTAÑAS + MÉTRICAS EN LÍNEA + ACCIONES -->
  <div
    class={`rounded-xl border px-3 py-2 flex flex-wrap items-center justify-between gap-2.5 ${
      isDarkMode ? 'bg-[#0c1324] border-slate-800/80' : 'bg-white border-slate-200 shadow-xs'
    }`}
  >
    <div class="flex items-center gap-1.5 flex-wrap">
      <button
        type="button"
        onclick={() => (activeSubtab = 'users')}
        class={`px-3 py-1.5 rounded-lg text-xs font-bold transition-all cursor-pointer flex items-center gap-1.5 ${
          activeSubtab === 'users'
            ? 'bg-[#0080FF] text-white shadow-sm shadow-blue-500/25'
            : isDarkMode
              ? 'text-slate-400 hover:bg-slate-800/60 hover:text-white'
              : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
        }`}
      >
        <span>Usuarios y Alcance de Bases</span>
        <span
          class={`text-[10px] px-1.5 py-0.5 rounded-full font-mono ${
            activeSubtab === 'users' ? 'bg-white/20 text-white' : 'bg-slate-500/20 text-slate-400'
          }`}
        >
          {users.length}
        </span>
      </button>

      <button
        type="button"
        onclick={() => (activeSubtab = 'levels')}
        class={`px-3 py-1.5 rounded-lg text-xs font-bold transition-all cursor-pointer flex items-center gap-1.5 ${
          activeSubtab === 'levels'
            ? 'bg-[#0080FF] text-white shadow-sm shadow-blue-500/25'
            : isDarkMode
              ? 'text-slate-400 hover:bg-slate-800/60 hover:text-white'
              : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
        }`}
      >
        <span>Niveles de Acceso (Modular)</span>
        <span
          class={`text-[10px] px-1.5 py-0.5 rounded-full font-mono ${
            activeSubtab === 'levels' ? 'bg-white/20 text-white' : 'bg-slate-500/20 text-slate-400'
          }`}
        >
          {levels.length}
        </span>
      </button>
    </div>

    <div class="flex items-center gap-2 flex-wrap">
      <!-- Píldoras KPI compactas -->
      <div class="hidden xl:flex items-center gap-1.5 text-[11px] font-medium">
        <span
          class={`px-2 py-1 rounded-md border flex items-center gap-1.5 ${
            isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-300' : 'bg-slate-50 border-slate-200 text-slate-700'
          }`}
        >
          <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
          <span>Activos: <strong class="font-mono">{activeUsersCount}/{users.length}</strong></span>
        </span>
        <span
          class={`px-2 py-1 rounded-md border ${
            isDarkMode ? 'bg-[#060a14] border-slate-800 text-amber-300' : 'bg-amber-50 border-amber-200 text-amber-700'
          }`}
          title="Cuentas limitadas a bases específicas"
        >
          Restringidas: <strong class="font-mono">{restrictedBaseUsersCount}</strong>
        </span>
        <span
          class={`px-2 py-1 rounded-md border ${
            isDarkMode ? 'bg-[#060a14] border-slate-800 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-700'
          }`}
        >
          Sesiones: <strong class="font-mono">{totalActiveSessions}</strong>
        </span>
      </div>

      <button
        type="button"
        onclick={loadAllData}
        disabled={loading}
        class={`px-2.5 py-1.5 rounded-lg text-xs font-medium border transition-colors cursor-pointer ${
          isDarkMode
            ? 'bg-slate-800/70 border-slate-700 text-slate-300 hover:bg-slate-800'
            : 'bg-slate-50 border-slate-300 text-slate-700 hover:bg-slate-100'
        }`}
      >
        {loading ? 'Actualizando...' : 'Actualizar'}
      </button>

      {#if activeSubtab === 'levels' && currentUser.can_manage_roles}
        <button
          type="button"
          onclick={openCreateLevelModal}
          class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shadow-sm shadow-blue-500/25 cursor-pointer flex items-center gap-1"
        >
          <span>+ Nuevo Nivel</span>
        </button>
      {:else if activeSubtab === 'users' && currentUser.can_manage_users}
        <button
          type="button"
          onclick={openCreateUserModal}
          class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shadow-sm shadow-blue-500/25 cursor-pointer flex items-center gap-1"
        >
          <span>+ Nuevo Usuario</span>
        </button>
      {/if}
    </div>
  </div>

  {#if activeSubtab === 'users'}
    <!-- BARRA DE FILTROS DE USUARIOS (HOMOGÉNEA CON CENTRO DE CONTROL) -->
    <div
      class={`rounded-xl border p-2.5 sm:p-3 space-y-2.5 ${
        isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'
      }`}
    >
      <div class="relative w-full">
        <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
        </svg>
        <input
          type="text"
          bind:value={userSearch}
          placeholder="Buscar por nombre, @usuario, puesto o área..."
          class={`w-full h-8 pl-8 pr-7 rounded-full border text-xs outline-none transition-colors ${
            isDarkMode
              ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
              : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
          }`}
        />
        {#if userSearch}
          <button
            type="button"
            onclick={() => (userSearch = '')}
            aria-label="Limpiar búsqueda"
            class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
          >
            ✕
          </button>
        {/if}
      </div>

      <div class={`flex flex-wrap items-center gap-1.5 pt-2 border-t ${isDarkMode ? 'border-white/[0.05]' : 'border-slate-200/80'}`}>
        <SmartFilterDropdown
          label="Niveles"
          items={roleFilterOptions}
          bind:selected={filterRoleIds}
          bind:mode={roleFilterMode}
          {isDarkMode}
          dropdownWidthClass="w-60"
          placeholder="Buscar nivel de acceso..."
          title="Filtrar usuarios por nivel de acceso (Incluir / Excluir)"
        />

        <SmartFilterDropdown
          label="Alcance Base"
          items={baseScopeFilterOptions}
          bind:selected={filterBaseScopes}
          bind:mode={baseScopeFilterMode}
          {isDarkMode}
          dropdownWidthClass="w-64"
          placeholder="Buscar alcance o base..."
          title="Filtrar usuarios por alcance territorial o base asignada (Incluir / Excluir)"
        />

        <SmartFilterDropdown
          label="Estado"
          items={STATUS_FILTER_OPTIONS}
          bind:selected={filterStatuses}
          bind:mode={statusFilterMode}
          {isDarkMode}
          dropdownWidthClass="w-56"
          placeholder="Buscar estado..."
          title="Filtrar cuentas por estado activo o desactivado (Incluir / Excluir)"
        />

        {#if userSearch.trim() || filterRoleIds.size > 0 || filterBaseScopes.size > 0 || filterStatuses.size > 0}
          <button
            type="button"
            onclick={() => {
              userSearch = '';
              filterRoleIds = new Set();
              roleFilterMode = 'include';
              filterBaseScopes = new Set();
              baseScopeFilterMode = 'include';
              filterStatuses = new Set();
              statusFilterMode = 'include';
            }}
            class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
              isDarkMode
                ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
            }`}
          >
            <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
            </svg>
            <span>Limpiar</span>
          </button>
        {/if}
      </div>
    </div>

    <!-- TABLA DE USUARIOS -->
    <div
      class={`rounded-xl border overflow-hidden ${
        isDarkMode ? 'bg-[#0c1324] border-slate-800/80' : 'bg-white border-slate-200 shadow-xs'
      }`}
    >
      <!-- Vista móvil en tarjetas (< md) -->
      <div class={`md:hidden divide-y ${isDarkMode ? 'divide-slate-800/70' : 'divide-slate-100'}`}>
        {#if filteredUsers.length === 0}
          <div class="py-8 px-4 text-center text-xs text-slate-400">
            No se encontraron cuentas con los filtros actuales.
          </div>
        {:else}
          {#each filteredUsers as u (u.id)}
            {@const safeRoleHex = sanitizeHexColor(u.role_color_hex, '#0080FF')}
            <div class={`p-3.5 space-y-2.5 text-xs ${!u.is_active ? 'opacity-65' : ''}`}>
              <div class="flex items-start justify-between gap-2">
                <div class="flex items-center gap-2.5 min-w-0">
                  <div
                    class="w-8 h-8 rounded-full flex items-center justify-center font-bold text-[11px] text-white flex-shrink-0"
                    style={`background-color: ${safeRoleHex};`}
                  >
                    {u.full_name
                      .split(' ')
                      .slice(0, 2)
                      .map(p => p[0] || '')
                      .join('')
                      .toUpperCase()}
                  </div>
                  <div class="min-w-0">
                    <div class={`font-bold flex flex-wrap items-center gap-1.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      <span class="truncate">{u.full_name}</span>
                      {#if u.id === currentUser.id}
                        <span class="px-1.5 py-0.5 rounded text-[9px] font-bold bg-[#0080FF]/20 text-sky-400">TÚ</span>
                      {/if}
                    </div>
                    <div class="text-[11px] text-slate-400 font-mono truncate">
                      @{u.username}{u.email ? ` · ${u.email}` : ''}
                    </div>
                    <div class="text-[10px] text-slate-500 truncate">
                      {u.job_title || u.role_name} · {u.department}
                    </div>
                  </div>
                </div>

                <span
                  class={`shrink-0 px-2 py-0.5 rounded-full text-[10px] font-bold ${
                    u.is_active ? 'bg-emerald-500/15 text-emerald-400' : 'bg-rose-500/15 text-rose-400'
                  }`}
                >
                  {u.is_active ? 'Activo' : 'Desactivado'}
                </span>
              </div>

              <div class="flex flex-wrap items-center justify-between gap-2">
                <span
                  class="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-semibold border whitespace-nowrap"
                  style={`background-color: ${safeRoleHex}20; border-color: ${safeRoleHex}55; color: ${safeRoleHex};`}
                >
                  <span class="w-1.5 h-1.5 rounded-full shrink-0" style={`background-color: ${safeRoleHex};`}></span>
                  {u.role_name}
                </span>
                <span class="text-[10px] font-mono text-slate-400">
                  Autoridad: {u.hierarchy_rank}/100
                  {#if u.active_sessions_count > 0}
                    · {u.active_sessions_count} sesión(es)
                  {/if}
                </span>
              </div>

              <div class="flex flex-wrap gap-1">
                {#if u.all_bases}
                  <span class="inline-flex items-center px-2 py-0.5 rounded-md text-[10px] font-semibold bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                    Todas las Bases
                  </span>
                {:else if u.assigned_bases.length > 0}
                  {#each u.assigned_bases as b (b.id)}
                    <span class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${isDarkMode ? 'bg-sky-500/15 border-sky-500/30 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-700'}`}>
                      {b.code} · {b.name}
                    </span>
                  {/each}
                {:else}
                  <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400 border border-rose-500/30">
                    Sin bases (Bloqueado)
                  </span>
                {/if}

                {#if u.all_systems}
                  <span class="inline-flex items-center px-2 py-0.5 rounded text-[10px] font-semibold bg-violet-500/15 text-violet-300 border border-violet-500/30">
                    Todos los Sistemas
                  </span>
                {:else if (u.assigned_systems || []).length > 0}
                  {#each u.assigned_systems as sys (sys.id)}
                    <span class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${isDarkMode ? 'bg-amber-500/15 border-amber-500/30 text-amber-300' : 'bg-amber-50 border-amber-200 text-amber-700'}`}>
                      Sys: {sys.code}
                    </span>
                  {/each}
                {:else}
                  <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400 border border-rose-500/30">
                    Sin sistemas (Bloqueado)
                  </span>
                {/if}
              </div>

              <div class="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-slate-800/40">
                <span class="text-[10px] text-slate-400 font-mono">
                  Últ. acceso: {formatLastLogin(u.last_login_at)}
                </span>
                {#if canEditUserRow(u)}
                  <div class="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      onclick={() => openEditUserModal(u)}
                      class={`px-2.5 py-1.5 rounded text-[11px] font-semibold border cursor-pointer ${
                        isDarkMode ? 'bg-slate-800 border-slate-700 text-sky-300' : 'bg-white border-slate-300 text-blue-600'
                      }`}
                    >
                      Editar / Bases
                    </button>
                    {#if u.id !== currentUser.id}
                      <button
                        type="button"
                        onclick={() => handleToggleUserActive(u)}
                        class={`px-2.5 py-1.5 rounded text-[11px] font-semibold border cursor-pointer ${
                          u.is_active
                            ? isDarkMode ? 'bg-amber-950/40 border-amber-500/30 text-amber-300' : 'bg-amber-50 border-amber-200 text-amber-700'
                            : isDarkMode ? 'bg-emerald-950/40 border-emerald-500/30 text-emerald-300' : 'bg-emerald-50 border-emerald-200 text-emerald-700'
                        }`}
                      >
                        {u.is_active ? 'Desactivar' : 'Activar'}
                      </button>
                      <button
                        type="button"
                        onclick={() => handleDeleteUser(u)}
                        class={`px-2.5 py-1.5 rounded text-[11px] font-semibold border cursor-pointer ${
                          isDarkMode ? 'bg-rose-950/40 border-rose-500/30 text-rose-300' : 'bg-rose-50 border-rose-200 text-rose-700'
                        }`}
                      >
                        Eliminar
                      </button>
                    {/if}
                  </div>
                {:else}
                  <span class="text-[10px] text-slate-500 italic">Jerarquía protegida</span>
                {/if}
              </div>
            </div>
          {/each}
        {/if}
      </div>

      <!-- Tabla escritorio (>= md) -->
      <div class="hidden md:block overflow-x-auto">
        <table class="w-full text-left border-collapse text-xs">
          <thead>
            <tr
              class={`border-b text-[11px] uppercase tracking-wider ${
                isDarkMode
                  ? 'bg-[#060a14] border-slate-800 text-slate-400'
                  : 'bg-slate-50 border-slate-200 text-slate-600'
              }`}
            >
              <th class="py-2.5 px-4 font-semibold">Usuario / Cargo</th>
              <th class="py-2.5 px-4 font-semibold">Nivel de Acceso</th>
              <th class="py-2.5 px-4 font-semibold">Alcance Bases y Sistemas (Anti-fuga)</th>
              <th class="py-2.5 px-4 font-semibold">Estado & Sesiones</th>
              <th class="py-2.5 px-4 font-semibold text-right">Acciones</th>
            </tr>
          </thead>
          <tbody class={`divide-y ${isDarkMode ? 'divide-slate-800/70' : 'divide-slate-100'}`}>
            {#if filteredUsers.length === 0}
              <tr>
                <td colspan="5" class="py-8 text-center text-slate-400">
                  No se encontraron cuentas con los filtros actuales.
                </td>
              </tr>
            {:else}
              {#each filteredUsers as u (u.id)}
                {@const safeRoleHex = sanitizeHexColor(u.role_color_hex, '#0080FF')}
                <tr
                  class={`${
                    isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'
                  } ${!u.is_active ? 'opacity-65' : ''}`}
                >
                  <td class="py-3 px-4">
                    <div class="flex items-center gap-2.5">
                      <div
                        class="w-8 h-8 rounded-full flex items-center justify-center font-bold text-[11px] text-white flex-shrink-0"
                        style={`background-color: ${safeRoleHex};`}
                      >
                        {u.full_name
                          .split(' ')
                          .slice(0, 2)
                          .map(p => p[0] || '')
                          .join('')
                          .toUpperCase()}
                      </div>
                      <div class="min-w-0">
                        <div class={`font-bold flex items-center gap-1.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                          <span>{u.full_name}</span>
                          {#if u.id === currentUser.id}
                            <span class="px-1.5 py-0.5 rounded text-[9px] font-bold bg-[#0080FF]/20 text-sky-400">
                              TÚ
                            </span>
                          {/if}
                        </div>
                        <div class="text-[11px] text-slate-400 font-mono">
                          @{u.username}{u.email ? ` · ${u.email}` : ''}
                        </div>
                        <div class="text-[10px] text-slate-500">
                          {u.job_title || u.role_name} · {u.department}
                        </div>
                      </div>
                    </div>
                  </td>

                  <td class="py-3 px-4">
                    <div class="flex flex-col items-start gap-1">
                      <span
                        class="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-semibold border whitespace-nowrap"
                        style={`background-color: ${safeRoleHex}20; border-color: ${safeRoleHex}55; color: ${safeRoleHex};`}
                      >
                        <span
                          class="w-1.5 h-1.5 rounded-full flex-shrink-0"
                          style={`background-color: ${safeRoleHex};`}
                        ></span>
                        {u.role_name}
                      </span>
                      <span
                        class="text-[10px] font-mono text-slate-400 cursor-help"
                        title="Orden de mando (1-100): quien tiene menor autoridad nunca puede editar ni desactivar cuentas de nivel igual o superior."
                      >
                        Autoridad: {u.hierarchy_rank}/100
                      </span>
                    </div>
                  </td>

                  <td class="py-3 px-4">
                    <div class="space-y-1.5">
                      {#if u.all_bases}
                        <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[10px] font-semibold bg-emerald-500/15 text-emerald-400 border border-emerald-500/30 whitespace-nowrap">
                          Todas las Bases
                        </span>
                      {:else if u.assigned_bases.length > 0}
                        <div class="flex flex-wrap gap-1">
                          {#each u.assigned_bases as b (b.id)}
                            <span
                              class={`px-2 py-0.5 rounded text-[10px] font-semibold border whitespace-nowrap ${
                                isDarkMode
                                  ? 'bg-sky-500/15 border-sky-500/30 text-sky-300'
                                  : 'bg-sky-50 border-sky-200 text-sky-700'
                              }`}
                            >
                              {b.code} · {b.name}
                            </span>
                          {/each}
                        </div>
                      {:else}
                        <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400 border border-rose-500/30 whitespace-nowrap">
                          Sin bases (Bloqueado)
                        </span>
                      {/if}

                      {#if u.all_systems}
                        <div class="flex flex-wrap gap-1">
                          <span class="inline-flex items-center px-2 py-0.5 rounded text-[10px] font-semibold bg-violet-500/15 text-violet-300 border border-violet-500/30 whitespace-nowrap">
                            Todos los Sistemas
                          </span>
                        </div>
                      {:else if (u.assigned_systems || []).length > 0}
                        <div class="flex flex-wrap gap-1">
                          {#each u.assigned_systems as sys (sys.id)}
                            <span
                              class={`px-2 py-0.5 rounded text-[10px] font-semibold border whitespace-nowrap ${
                                isDarkMode
                                  ? 'bg-amber-500/15 border-amber-500/30 text-amber-300'
                                  : 'bg-amber-50 border-amber-200 text-amber-700'
                              }`}
                            >
                              Sys: {sys.code}
                            </span>
                          {/each}
                        </div>
                      {:else}
                        <span class="px-2 py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 text-rose-400 border border-rose-500/30 whitespace-nowrap">
                          Sin sistemas (Bloqueado)
                        </span>
                      {/if}
                    </div>
                  </td>

                  <td class="py-3 px-4">
                    <div class="space-y-1">
                      <div class="flex items-center gap-1.5">
                        <span
                          class={`px-2 py-0.5 rounded-full text-[10px] font-bold ${
                            u.is_active
                              ? 'bg-emerald-500/15 text-emerald-400'
                              : 'bg-rose-500/15 text-rose-400'
                          }`}
                        >
                          {u.is_active ? 'Activo' : 'Desactivado'}
                        </span>
                        {#if u.active_sessions_count > 0}
                          <span class="text-[10px] font-mono text-sky-400">
                            · {u.active_sessions_count} sesión(es)
                          </span>
                        {/if}
                      </div>
                      <div class="text-[10px] text-slate-400 font-mono">
                        Últ. acceso: {formatLastLogin(u.last_login_at)}
                      </div>
                    </div>
                  </td>

                  <td class="py-3 px-4 text-right">
                    {#if canEditUserRow(u)}
                      <div class="inline-flex items-center gap-1.5">
                        <button
                          type="button"
                          onclick={() => openEditUserModal(u)}
                          class={`px-2.5 py-1 rounded text-[11px] font-semibold border cursor-pointer whitespace-nowrap ${
                            isDarkMode
                              ? 'bg-slate-800 border-slate-700 text-sky-300 hover:bg-slate-700'
                              : 'bg-white border-slate-300 text-blue-600 hover:bg-slate-100'
                          }`}
                        >
                          Editar / Bases
                        </button>

                        {#if u.id !== currentUser.id}
                          <button
                            type="button"
                            onclick={() => handleToggleUserActive(u)}
                            class={`px-2.5 py-1 rounded text-[11px] font-semibold border cursor-pointer ${
                              u.is_active
                                ? isDarkMode
                                  ? 'bg-amber-950/40 border-amber-500/30 text-amber-300 hover:bg-amber-900/50'
                                  : 'bg-amber-50 border-amber-200 text-amber-700 hover:bg-amber-100'
                                : isDarkMode
                                  ? 'bg-emerald-950/40 border-emerald-500/30 text-emerald-300 hover:bg-emerald-900/50'
                                  : 'bg-emerald-50 border-emerald-200 text-emerald-700 hover:bg-emerald-100'
                            }`}
                          >
                            {u.is_active ? 'Desactivar' : 'Activar'}
                          </button>

                          <button
                            type="button"
                            onclick={() => handleDeleteUser(u)}
                            class={`px-2 py-1 rounded text-[11px] font-semibold border cursor-pointer ${
                              isDarkMode
                                ? 'bg-rose-950/40 border-rose-500/30 text-rose-300 hover:bg-rose-900/50'
                                : 'bg-rose-50 border-rose-200 text-rose-700 hover:bg-rose-100'
                            }`}
                            title="Eliminar cuenta (solo si no tiene bitácoras ni importaciones)"
                          >
                            Eliminar
                          </button>
                        {/if}
                      </div>
                    {:else}
                      <span class="text-[10px] text-slate-500 italic">
                        Jerarquía protegida
                      </span>
                    {/if}
                  </td>
                </tr>
              {/each}
            {/if}
          </tbody>
        </table>
      </div>
    </div>
  {:else}
    <!-- SUBTAB 2: NIVELES DE ACCESO MODULARES -->
    <div class="flex items-center justify-between gap-2 px-1 text-[11px] text-slate-400">
      <span>
        Niveles adaptables por empresa/área. El número de <strong class={isDarkMode ? 'text-slate-200' : 'text-slate-700'}>Autoridad (1–100)</strong> define quién manda sobre quién.
      </span>
      <span class="hidden sm:inline text-slate-500">Permisos de ver/editar por módulo → Paso 2</span>
    </div>

    <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
      {#each levels as lvl (lvl.id)}
        {@const safeLvlHex = sanitizeHexColor(lvl.color_hex, '#0080FF')}
        <div
          class={`rounded-xl border p-3.5 flex flex-col justify-between gap-2.5 relative overflow-hidden ${
            isDarkMode ? 'bg-[#0c1324] border-slate-800/80' : 'bg-white border-slate-200 shadow-xs'
          } ${!lvl.is_active ? 'opacity-65' : ''}`}
        >
          <div
            class="absolute left-0 top-0 bottom-0 w-1.5"
            style={`background-color: ${safeLvlHex};`}
          ></div>

          <div class="pl-2 space-y-2">
            <div class="flex items-start justify-between gap-2">
              <div>
                <div class="flex items-center gap-2 flex-wrap">
                  <h3 class={`text-sm font-bold ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {lvl.name}
                  </h3>
                  <span
                    class="px-2 py-0.5 rounded-full text-[10px] font-bold font-mono cursor-help"
                    style={`background-color: ${safeLvlHex}22; color: ${safeLvlHex};`}
                    title="Orden de mando (1-100): un nivel inferior no puede editar ni eliminar niveles iguales o superiores."
                  >
                    Autoridad {lvl.hierarchy_rank}
                  </span>
                  {#if lvl.is_system}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-violet-500/15 text-violet-400 border border-violet-500/30">
                      Nivel Maestro
                    </span>
                  {/if}
                  {#if !lvl.is_active}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-rose-500/15 text-rose-400">
                      Inactivo
                    </span>
                  {/if}
                </div>
                <div class="text-[11px] text-slate-400 font-mono mt-0.5">
                  {lvl.code} · {lvl.department} · {lvl.company_scope}
                </div>
              </div>

              <span
                class={`px-2 py-0.5 rounded text-[11px] font-mono font-bold shrink-0 whitespace-nowrap ${
                  isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-100 text-slate-700'
                }`}
              >
                {lvl.users_count} usuario(s)
              </span>
            </div>

            {#if lvl.description}
              <p class={`text-xs leading-relaxed ${isDarkMode ? 'text-slate-300' : 'text-slate-600'}`}>
                {lvl.description}
              </p>
            {/if}

            <!-- Capacidades Modulares Paso 1 -->
            <div class="flex flex-wrap gap-1.5 pt-1">
              <span
                class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${
                  lvl.can_view_security_module
                    ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-400'
                    : isDarkMode
                      ? 'bg-slate-800/60 border-slate-700 text-slate-500'
                      : 'bg-slate-100 border-slate-200 text-slate-400'
                }`}
              >
                {lvl.can_view_security_module ? '✓ Ve módulo Niveles/Usuarios' : '✕ Módulo Niveles oculto'}
              </span>

              <span
                class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${
                  lvl.can_manage_roles
                    ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-400'
                    : isDarkMode
                      ? 'bg-slate-800/60 border-slate-700 text-slate-500'
                      : 'bg-slate-100 border-slate-200 text-slate-400'
                }`}
              >
                {lvl.can_manage_roles ? '✓ Crea/Edita Niveles' : '✕ No edita Niveles'}
              </span>

              <span
                class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${
                  lvl.can_manage_users
                    ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-400'
                    : isDarkMode
                      ? 'bg-slate-800/60 border-slate-700 text-slate-500'
                      : 'bg-slate-100 border-slate-200 text-slate-400'
                }`}
              >
                {lvl.can_manage_users ? '✓ Gestiona Usuarios' : '✕ No crea Usuarios'}
              </span>

              <span
                class={`px-2 py-0.5 rounded text-[10px] font-semibold border ${
                  lvl.can_assign_bases
                    ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-400'
                    : isDarkMode
                      ? 'bg-slate-800/60 border-slate-700 text-slate-500'
                      : 'bg-slate-100 border-slate-200 text-slate-400'
                }`}
              >
                {lvl.can_assign_bases ? '✓ Define Alcance de Bases' : '✕ No asigna Bases'}
              </span>
            </div>
          </div>

          <div
            class={`pl-2 pt-2.5 mt-1 border-t space-y-2 ${
              isDarkMode ? 'border-slate-800/80' : 'border-slate-100'
            }`}
          >
            <div class="flex flex-wrap gap-1">
              {#each CARD_SUMMARY_PERM_DEFS as def (def.key)}
                {@const extracted = extractLevelPerms(lvl)}
                {@const enabled = extracted[def.key]}
                {@const catSum = def.key === 'can_view_catalogs_masters' && enabled ? formatCatalogLevelSummary(extracted) : null}
                {@const chkSum = def.key === 'can_view_checklists' && enabled ? formatChecklistLevelSummary(extracted) : null}
                {@const ordSum = def.key === 'can_view_orders' && enabled ? formatOrdersLevelSummary(extracted) : null}
                {@const subCountText =
                  def.key === 'can_view_dashboard' && enabled
                    ? (() => {
                        const c = countEnabledPerms(extracted, DASHBOARD_TAB_KEYS);
                        return c < DASHBOARD_TAB_KEYS.length ? ` (${c}/${DASHBOARD_TAB_KEYS.length})` : '';
                      })()
                    : catSum
                      ? catSum.text
                      : chkSum
                        ? chkSum.text
                        : ordSum
                          ? ordSum.text
                          : ''}
                <span
                  title={catSum ? `${def.desc} · ${catSum.title}` : chkSum ? `${def.desc} · ${chkSum.title}` : ordSum ? `${def.desc} · ${ordSum.title}` : def.desc}
                  class={`px-1.5 py-0.5 rounded text-[10px] font-semibold border ${
                    enabled
                      ? def.group === 'admin'
                        ? isDarkMode
                          ? 'bg-sky-500/15 border-sky-500/30 text-sky-300'
                          : 'bg-sky-50 border-sky-300 text-sky-800'
                        : isDarkMode
                          ? 'bg-teal-500/15 border-teal-500/30 text-teal-300'
                          : 'bg-teal-50 border-teal-300 text-teal-800'
                      : isDarkMode
                        ? 'bg-slate-900/50 border-slate-800 text-slate-600 line-through'
                        : 'bg-slate-100 border-slate-200 text-slate-400 line-through'
                  }`}
                >
                  {def.short}{subCountText}
                </span>
              {/each}
            </div>

            {#if canEditLevelRow(lvl)}
              <div class="flex items-center justify-end gap-1.5">
                <button
                  type="button"
                  onclick={() => openEditLevelModal(lvl)}
                  class={`px-2.5 py-1 rounded text-[11px] font-semibold border cursor-pointer ${
                    isDarkMode
                      ? 'bg-slate-800 border-slate-700 text-sky-300 hover:bg-slate-700'
                      : 'bg-white border-slate-300 text-blue-600 hover:bg-slate-100'
                  }`}
                >
                  Editar Nivel
                </button>

                {#if !lvl.is_system}
                  <button
                    type="button"
                    disabled={lvl.users_count > 0}
                    onclick={() => handleDeleteLevel(lvl)}
                    title={lvl.users_count > 0
                      ? 'Reasigna los usuarios de este nivel antes de eliminarlo'
                      : 'Eliminar nivel'}
                    class={`px-2 py-1 rounded text-[11px] font-semibold border ${
                      lvl.users_count > 0
                        ? 'opacity-40 cursor-not-allowed border-slate-700 text-slate-500'
                        : isDarkMode
                          ? 'bg-rose-950/40 border-rose-500/30 text-rose-300 hover:bg-rose-900/50 cursor-pointer'
                          : 'bg-rose-50 border-rose-200 text-rose-700 hover:bg-rose-100 cursor-pointer'
                    }`}
                  >
                    Eliminar
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

<!-- MODAL: CREAR / EDITAR NIVEL DE ACCESO MODULAR -->
{#if isLevelModalOpen}
  <ModalShell
    zIndexClass="z-50"
    backdropClass="fixed inset-0 z-50 bg-black/60 backdrop-blur-xs flex items-center justify-center p-4"
    panelClass={`w-full max-w-xl rounded-2xl border shadow-2xl overflow-hidden ${
      isDarkMode ? 'bg-[#0c1324] border-slate-700 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
      <div class={`px-4 sm:px-5 py-3.5 border-b flex items-center justify-between gap-2 ${isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <h3 class="text-sm font-bold min-w-0 truncate">
          {editingLevel ? `Editar Nivel Modular: ${editingLevel.name}` : 'Crear Nuevo Nivel de Acceso Modular'}
        </h3>
        <button
          type="button"
          onclick={() => (isLevelModalOpen = false)}
          class="p-2 -m-1 sm:p-0 sm:m-0 text-slate-400 hover:text-white text-sm font-bold cursor-pointer shrink-0"
        >
          ✕
        </button>
      </div>

      <form onsubmit={handleSaveLevel} class="p-3.5 sm:p-5 space-y-3.5 max-h-[82vh] overflow-y-auto text-xs">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="lvl-name">Nombre del Puesto / Nivel *</label>
            <input
              id="lvl-name"
              type="text"
              bind:value={levelName}
              placeholder="Ej. Auditor de Operaciones"
              required
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="lvl-code">Código Interno (auto si se deja vacío)</label>
            <input
              id="lvl-code"
              type="text"
              bind:value={levelCode}
              disabled={Boolean(editingLevel?.is_system)}
              placeholder="Ej. AUDITOR_OPS"
              class={`w-full px-3 py-2 rounded-lg border font-mono uppercase outline-none disabled:opacity-60 ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="lvl-dept">Departamento / Área *</label>
            <input
              id="lvl-dept"
              type="text"
              bind:value={levelDepartment}
              placeholder="Operaciones / MCT / Auditoría / Otra..."
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="lvl-company">Empresa / Unidad Organizativa</label>
            <input
              id="lvl-company"
              type="text"
              bind:value={levelCompanyScope}
              placeholder="Empresa / Área Operativa"
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 items-center">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="lvl-rank">
              Orden de Mando (Autoridad): <span class="text-[#0080FF] font-mono">{levelRank}/100</span>
            </label>
            <input
              id="lvl-rank"
              type="range"
              min="1"
              max={currentUser.hierarchy_rank >= 100 ? 100 : Math.max(1, currentUser.hierarchy_rank - 1)}
              bind:value={levelRank}
              oninput={() => {
                if (Number(levelRank) < 100 && (levelPerms.can_manage_governance || levelPerms.can_delete_orders)) {
                  levelPerms = {
                    ...levelPerms,
                    can_manage_governance: false,
                    can_delete_orders: false,
                  };
                }
              }}
              disabled={Boolean(editingLevel?.is_system)}
              class="w-full accent-[#0080FF]"
            />
            <div class="text-[10px] text-slate-400 leading-snug">
              Oficial (30) &lt; Supervisor (50) &lt; Jefatura (80) &lt; Gerencia (100). Evita que alguien modifique puestos superiores al suyo.
            </div>
          </div>

          <div>
            <span class="block text-[11px] font-semibold mb-1">Color Identificador</span>
            <div class="flex items-center gap-1.5 flex-wrap">
              {#each COLOR_PRESETS as c}
                <button
                  type="button"
                  onclick={() => (levelColor = c)}
                  aria-label={`Color ${c}`}
                  class={`w-6 h-6 rounded-full border-2 cursor-pointer ${
                    levelColor.toUpperCase() === c ? 'border-white scale-110' : 'border-transparent opacity-80'
                  }`}
                  style={`background-color: ${c};`}
                ></button>
              {/each}
              <input type="color" bind:value={levelColor} class="w-7 h-6 rounded cursor-pointer bg-transparent" />
            </div>
          </div>
        </div>

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="lvl-desc">Descripción / Alcance del Puesto</label>
          <textarea
            id="lvl-desc"
            rows="2"
            bind:value={levelDesc}
            placeholder="Responsabilidades principales de este nivel..."
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          ></textarea>
        </div>

        <!-- Capacidades de Gobierno / Seguridad -->
        <div
          class={`p-3 rounded-xl border space-y-2 ${
            isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}
        >
          <div class="text-[11px] font-bold uppercase tracking-wider text-slate-400">
            Autoridad de Gobierno y Usuarios (Modular)
          </div>

          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={levelCanViewSecurity}
              disabled={!currentUser.can_view_security_module || Boolean(editingLevel?.is_system)}
              class="accent-[#0080FF]"
            />
            <span>Ver módulo <strong>Niveles y Usuarios</strong> en la barra lateral</span>
          </label>

          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={levelCanManageRoles}
              disabled={!currentUser.can_manage_roles || Boolean(editingLevel?.is_system)}
              class="accent-[#0080FF]"
            />
            <span>Crear y editar <strong>Niveles de Acceso</strong> modulares</span>
          </label>

          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={levelCanManageUsers}
              disabled={!currentUser.can_manage_users || Boolean(editingLevel?.is_system)}
              class="accent-[#0080FF]"
            />
            <span>Crear, editar y desactivar <strong>Usuarios</strong> (con menor nivel de autoridad)</span>
          </label>

          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={levelCanAssignBases}
              disabled={!currentUser.can_assign_bases || Boolean(editingLevel?.is_system)}
              class="accent-[#0080FF]"
            />
            <span>Definir qué <strong>Bases y Sistemas</strong> puede ver cada usuario</span>
          </label>
        </div>

        <!-- Matriz Modular de Permisos por Módulo y Acción -->
        <div
          class={`p-3 rounded-xl border space-y-3 ${
            isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}
        >
          <div class="flex items-center justify-between gap-2">
            <span class="text-[11px] font-bold uppercase tracking-wider text-sky-400">
              Permisos de Operación y Módulos (Modular)
            </span>
            <span class="text-[10px] text-slate-400">Aplica en Backend API y UI</span>
          </div>

          <!-- 1. Módulos Operativos -->
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold uppercase tracking-wider text-slate-400">
              1. Módulos Operativos
            </div>

            <!-- Control de Órdenes (3 modos: Sin acceso / Solo vista / Ver y gestionar) -->
            {#if levelPerms}
            {@const ordersMode = getOrdersAccessMode(levelPerms)}
            {@const callerCanViewOrders = Boolean(currentUser.permissions?.can_view_orders ?? true)}
            {@const callerCanManageOrders = callerCanViewOrders && Boolean(currentUser.permissions?.can_manage_orders ?? true)}
            {@const isOrdersLocked = Boolean(editingLevel?.is_system)}
            <div
              class={`p-2.5 rounded-lg border space-y-2 transition-colors ${
                ordersMode === 'manage'
                  ? isDarkMode
                    ? 'bg-[#0c1324] border-emerald-500/40 text-slate-100'
                    : 'bg-emerald-50/60 border-emerald-300 text-slate-900'
                  : ordersMode === 'view'
                    ? isDarkMode
                      ? 'bg-[#0c1324] border-sky-500/40 text-slate-100'
                      : 'bg-sky-50/70 border-sky-300 text-slate-900'
                    : isDarkMode
                      ? 'bg-[#080d1a] border-slate-800 text-slate-400'
                      : 'bg-slate-100 border-slate-200 text-slate-500'
              }`}
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5 flex-wrap">
                    <span class="font-semibold text-[11px]">Control de Órdenes de Trabajo</span>
                    <span
                      class={`px-1.5 py-0.5 rounded text-[9px] font-bold uppercase tracking-wide ${
                        ordersMode === 'manage'
                          ? 'bg-emerald-500/15 text-emerald-400 border border-emerald-500/30'
                          : ordersMode === 'view'
                            ? 'bg-sky-500/15 text-sky-400 border border-sky-500/30'
                            : isDarkMode
                              ? 'bg-slate-800 text-slate-500 border border-slate-700'
                              : 'bg-slate-200 text-slate-500 border border-slate-300'
                      }`}
                    >
                      {ordersMode === 'manage' ? 'Ver y gestionar' : ordersMode === 'view' ? 'Solo vista' : 'Sin acceso'}
                    </span>
                  </div>
                  <div class="text-[10px] text-slate-400 mt-0.5">
                    Controla si este nivel entra a Control de Órdenes (<strong class="text-slate-300">Sin acceso</strong>), consulta en <strong class="text-sky-400">Solo vista</strong> o puede <strong class="text-emerald-400">programar, priorizar y registrar gestiones</strong>.
                  </div>
                </div>

                <div
                  role="group"
                  aria-label="Modo de acceso a Control de Órdenes"
                  class={`grid grid-cols-3 gap-1 p-0.5 rounded-md border shrink-0 w-full sm:w-auto sm:min-w-[270px] ${
                    isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
                  }`}
                >
                  <button
                    type="button"
                    disabled={isOrdersLocked}
                    onclick={() => setOrdersAccessMode('none')}
                    class={`py-1.5 sm:py-1 px-2 rounded text-[10px] font-semibold transition-colors ${
                      isOrdersLocked ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'
                    } ${
                      ordersMode === 'none'
                        ? isDarkMode
                          ? 'bg-slate-700 text-white'
                          : 'bg-white text-slate-800 shadow-xs'
                        : 'text-slate-400 hover:text-slate-200'
                    }`}
                  >
                    Sin acceso
                  </button>
                  <button
                    type="button"
                    disabled={!callerCanViewOrders || isOrdersLocked}
                    onclick={() => setOrdersAccessMode('view')}
                    title={!callerCanViewOrders ? 'Tu nivel no tiene acceso a Control de Órdenes' : 'Permitir consultar órdenes sin editar programación'}
                    class={`py-1.5 sm:py-1 px-2 rounded text-[10px] font-semibold transition-colors ${
                      !callerCanViewOrders || isOrdersLocked ? 'opacity-50 cursor-not-allowed' : 'cursor-pointer'
                    } ${
                      ordersMode === 'view'
                        ? 'bg-[#0080FF] text-white shadow-xs'
                        : 'text-slate-400 hover:text-sky-300'
                    }`}
                  >
                    Solo vista
                  </button>
                  <button
                    type="button"
                    disabled={!callerCanManageOrders || isOrdersLocked}
                    onclick={() => setOrdersAccessMode('manage')}
                    title={!callerCanManageOrders ? 'Tu nivel solo tiene vista en Control de Órdenes' : 'Permitir programar técnicos, cambiar fechas, prioridad y bitácora'}
                    class={`py-1.5 sm:py-1 px-2 rounded text-[10px] font-semibold transition-colors ${
                      !callerCanManageOrders || isOrdersLocked ? 'opacity-50 cursor-not-allowed' : 'cursor-pointer'
                    } ${
                      ordersMode === 'manage'
                        ? 'bg-emerald-600 text-white shadow-xs'
                        : 'text-slate-400 hover:text-emerald-300'
                    }`}
                  >
                    Ver y gestionar
                  </button>
                </div>
              </div>
            </div>
            {/if}

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
              {#each OPERATIVE_ONLY_DEFS as def (def.key)}
                {@const ownerBlocked = Boolean(def.ownerOnly) && Number(levelRank) < 100}
                {@const callerAllowed = Boolean(currentUser.permissions?.[def.key]) && !ownerBlocked}
                <label
                  class={`p-2 rounded-lg border flex items-start gap-2 transition-colors ${
                    levelPerms[def.key] && !ownerBlocked
                      ? isDarkMode
                        ? 'bg-[#0c1324] border-sky-500/40 text-slate-100'
                        : 'bg-white border-sky-300 text-slate-900'
                      : isDarkMode
                        ? 'bg-[#080d1a] border-slate-800 text-slate-400'
                        : 'bg-slate-100 border-slate-200 text-slate-500'
                  } ${!callerAllowed || Boolean(editingLevel?.is_system) ? 'opacity-65 cursor-not-allowed' : 'cursor-pointer'}`}
                >
                  <input
                    type="checkbox"
                    checked={Boolean(levelPerms[def.key]) && !ownerBlocked}
                    disabled={!callerAllowed || Boolean(editingLevel?.is_system)}
                    onchange={(ev) => {
                      const checked = (ev.currentTarget as HTMLInputElement).checked;
                      levelPerms = {
                        ...levelPerms,
                        [def.key]: checked,
                        ...(def.key === 'can_edit_coverage_map' && checked ? { can_view_coverage_map: true } : {}),
                        ...(def.key === 'can_view_coverage_map' && !checked ? { can_edit_coverage_map: false } : {}),
                        ...(def.key === 'can_export_field_visibility' && checked ? { can_view_field_visibility: true } : {}),
                        ...(def.key === 'can_view_field_visibility' && !checked ? { can_export_field_visibility: false } : {}),
                      };
                    }}
                    class="mt-0.5 accent-[#0080FF]"
                  />
                  <div class="min-w-0 leading-tight">
                    <div class="font-semibold text-[11px] flex items-center gap-1.5 flex-wrap">
                      <span>{def.label}</span>
                      {#if def.ownerOnly}
                        <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-amber-500/15 text-amber-400">
                          Solo Gerencia
                        </span>
                      {/if}
                    </div>
                    <div class="text-[10px] text-slate-400">{def.desc}</div>
                  </div>
                </label>
              {/each}
            </div>
          </div>

          <!-- 2. Dashboard Estadístico (Pestañas Visibles por Nivel) -->
          <div class={`p-2.5 rounded-lg border space-y-2 ${isDarkMode ? 'bg-[#0a1020] border-slate-800' : 'bg-white border-slate-200'}`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <label class={`flex items-center gap-2 ${!Boolean(currentUser.permissions?.can_view_dashboard) || Boolean(editingLevel?.is_system) ? 'opacity-65 cursor-not-allowed' : 'cursor-pointer'}`}>
                <input
                  type="checkbox"
                  checked={Boolean(levelPerms.can_view_dashboard)}
                  disabled={!Boolean(currentUser.permissions?.can_view_dashboard) || Boolean(editingLevel?.is_system)}
                  onchange={(ev) => togglePermSubgroup('can_view_dashboard', DASHBOARD_TAB_KEYS, 'MASTER', (ev.currentTarget as HTMLInputElement).checked)}
                  class="accent-[#0080FF]"
                />
                <span class="font-semibold text-[11px]">2. Dashboard Estadístico — Pestañas habilitadas</span>
              </label>
              <span class="text-[10px] font-mono text-sky-400 font-semibold">
                {levelPerms.can_view_dashboard ? `${countEnabledPerms(levelPerms, DASHBOARD_TAB_KEYS)}/${DASHBOARD_TAB_KEYS.length} pestañas` : 'Oculto'}
              </span>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-1.5 pl-4">
              {#each DASHBOARD_TAB_PERM_DEFS as tabDef (tabDef.key)}
                {@const tabCaller = Boolean(currentUser.permissions?.can_view_dashboard) && Boolean(currentUser.permissions?.[tabDef.key] ?? true)}
                <label
                  title={tabDef.desc}
                  class={`px-2 py-1.5 rounded border flex items-start gap-1.5 transition-colors ${
                    levelPerms[tabDef.key] && levelPerms.can_view_dashboard
                      ? isDarkMode
                        ? 'bg-[#0c1324] border-sky-500/35 text-slate-100'
                        : 'bg-sky-50/70 border-sky-300 text-slate-900'
                      : isDarkMode
                        ? 'bg-[#060a14] border-slate-800/80 text-slate-400'
                        : 'bg-slate-50 border-slate-200 text-slate-500'
                  } ${!tabCaller || Boolean(editingLevel?.is_system) ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'}`}
                >
                  <input
                    type="checkbox"
                    checked={Boolean(levelPerms[tabDef.key]) && Boolean(levelPerms.can_view_dashboard)}
                    disabled={!tabCaller || Boolean(editingLevel?.is_system)}
                    onchange={(ev) => togglePermSubgroup('can_view_dashboard', DASHBOARD_TAB_KEYS, tabDef.key, (ev.currentTarget as HTMLInputElement).checked)}
                    class="mt-0.5 accent-[#0080FF]"
                  />
                  <div class="min-w-0 leading-tight">
                    <div class="font-semibold text-[11px]">{tabDef.label}</div>
                    <div class="text-[9px] text-slate-400">{tabDef.desc}</div>
                  </div>
                </label>
              {/each}
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-1.5 pl-4 pt-1">
              {#each [MODULAR_PERMISSION_DEFS.find(d => d.key === 'can_export_dashboard_excel')].filter(Boolean) as exportDef}
                {#if exportDef}
                  {@const exportCaller = Boolean(currentUser.permissions?.can_view_dashboard) && Boolean(currentUser.permissions?.can_export_dashboard_excel ?? (currentUser.hierarchy_rank >= 50))}
                  <label
                    class={`px-2.5 py-1.5 rounded border flex items-start gap-2 transition-colors ${
                      levelPerms.can_export_dashboard_excel && levelPerms.can_view_dashboard
                        ? isDarkMode
                          ? 'bg-emerald-950/35 border-emerald-500/40 text-emerald-100'
                          : 'bg-emerald-50 border-emerald-300 text-emerald-900'
                        : isDarkMode
                          ? 'bg-[#060a14] border-slate-800/80 text-slate-400'
                          : 'bg-slate-50 border-slate-200 text-slate-500'
                    } ${!levelPerms.can_view_dashboard || !exportCaller || Boolean(editingLevel?.is_system) ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'}`}
                  >
                    <input
                      type="checkbox"
                      checked={Boolean(levelPerms.can_export_dashboard_excel) && Boolean(levelPerms.can_view_dashboard)}
                      disabled={!levelPerms.can_view_dashboard || !exportCaller || Boolean(editingLevel?.is_system)}
                      onchange={(ev) => {
                        levelPerms = {
                          ...levelPerms,
                          can_export_dashboard_excel: (ev.currentTarget as HTMLInputElement).checked,
                        };
                      }}
                      class="mt-0.5 accent-emerald-500"
                    />
                    <div class="min-w-0 leading-tight">
                      <div class="font-semibold text-[11px]">{exportDef.label}</div>
                      <div class="text-[9px] text-slate-400">{exportDef.desc}</div>
                    </div>
                  </label>
                {/if}
              {/each}

              {#each [MODULAR_PERMISSION_DEFS.find(d => d.key === 'can_manage_dashboard_warranties')].filter(Boolean) as warrMgrDef}
                {#if warrMgrDef}
                  {@const warrViewOn = Boolean(levelPerms.can_view_dashboard) && Boolean(levelPerms.can_view_dashboard_warranties)}
                  {@const warrMgrCaller = Boolean(currentUser.permissions?.can_view_dashboard) && Boolean(currentUser.permissions?.can_view_dashboard_warranties ?? true) && Boolean(currentUser.permissions?.can_manage_dashboard_warranties ?? (currentUser.hierarchy_rank >= 50))}
                  {@const ordersModeForWarr = getOrdersAccessMode(levelPerms)}
                  <label
                    class={`px-2.5 py-1.5 rounded border flex items-start gap-2 transition-colors ${
                      Boolean(levelPerms.can_manage_dashboard_warranties) && warrViewOn
                        ? isDarkMode
                          ? 'bg-indigo-950/35 border-indigo-500/40 text-indigo-100'
                          : 'bg-indigo-50 border-indigo-300 text-indigo-900'
                        : isDarkMode
                          ? 'bg-[#060a14] border-slate-800/80 text-slate-400'
                          : 'bg-slate-50 border-slate-200 text-slate-500'
                    } ${!warrViewOn || !warrMgrCaller || Boolean(editingLevel?.is_system) ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'}`}
                  >
                    <input
                      type="checkbox"
                      checked={Boolean(levelPerms.can_manage_dashboard_warranties) && warrViewOn}
                      disabled={!warrViewOn || !warrMgrCaller || Boolean(editingLevel?.is_system)}
                      onchange={(ev) => {
                        levelPerms = {
                          ...levelPerms,
                          can_manage_dashboard_warranties: (ev.currentTarget as HTMLInputElement).checked,
                        };
                      }}
                      class="mt-0.5 accent-indigo-500"
                    />
                    <div class="min-w-0 leading-tight">
                      <div class="font-semibold text-[11px] flex items-center gap-1.5 flex-wrap">
                        <span>{warrMgrDef.label}</span>
                        {#if Boolean(levelPerms.can_manage_dashboard_warranties) && warrViewOn && ordersModeForWarr !== 'manage'}
                          <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-amber-500/15 text-amber-400">
                            En espera: Órdenes en {ordersModeForWarr === 'view' ? 'Solo vista' : 'Sin acceso'}
                          </span>
                        {/if}
                      </div>
                      <div class="text-[9px] text-slate-400">{warrMgrDef.desc}</div>
                    </div>
                  </label>
                {/if}
              {/each}
            </div>
          </div>

          <!-- 3. Checklists e Inspecciones de Técnicos (Acceso y Funciones) -->
          <div class={`p-2.5 rounded-lg border space-y-2 ${isDarkMode ? 'bg-[#0a1020] border-slate-800' : 'bg-white border-slate-200'}`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <label class={`flex items-center gap-2 ${!Boolean(currentUser.permissions?.can_view_checklists ?? (currentUser.hierarchy_rank >= 50)) || Boolean(editingLevel?.is_system) ? 'opacity-65 cursor-not-allowed' : 'cursor-pointer'}`}>
                <input
                  type="checkbox"
                  checked={Boolean(levelPerms.can_view_checklists)}
                  disabled={!Boolean(currentUser.permissions?.can_view_checklists ?? (currentUser.hierarchy_rank >= 50)) || Boolean(editingLevel?.is_system)}
                  onchange={(ev) => toggleChecklistMaster((ev.currentTarget as HTMLInputElement).checked)}
                  class="accent-[#0080FF]"
                />
                <span class="font-semibold text-[11px]">3. Checklists e Inspecciones — Ver módulo e Historial</span>
              </label>
              <span class="text-[10px] font-mono text-teal-400 font-semibold">
                {#if levelPerms.can_view_checklists}
                  {countEnabledPerms(levelPerms, CHECKLIST_CHILD_PERM_KEYS)}/{CHECKLIST_CHILD_PERM_KEYS.length} funciones activas
                {:else}
                  Oculto
                {/if}
              </span>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-1.5 pl-4">
              {#each CHECKLIST_PERM_DEFS as chkDef (chkDef.key)}
                {@const chkCaller = Boolean(currentUser.permissions?.can_view_checklists ?? (currentUser.hierarchy_rank >= 50)) && Boolean(currentUser.permissions?.[chkDef.key] ?? ((chkDef.key === 'can_manage_checklist_templates' || chkDef.key === 'can_approve_checklist_reopen') ? currentUser.hierarchy_rank >= 80 : currentUser.hierarchy_rank >= 50))}
                <label
                  title={chkDef.desc}
                  class={`px-2 py-1.5 rounded border flex items-start gap-1.5 transition-colors ${
                    levelPerms[chkDef.key] && levelPerms.can_view_checklists
                      ? isDarkMode
                        ? 'bg-[#0c1324] border-teal-500/40 text-slate-100'
                        : 'bg-teal-50/70 border-teal-300 text-slate-900'
                      : isDarkMode
                        ? 'bg-[#060a14] border-slate-800/80 text-slate-400'
                        : 'bg-slate-50 border-slate-200 text-slate-500'
                  } ${!chkCaller || Boolean(editingLevel?.is_system) ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'}`}
                >
                  <input
                    type="checkbox"
                    checked={Boolean(levelPerms[chkDef.key]) && Boolean(levelPerms.can_view_checklists)}
                    disabled={!chkCaller || Boolean(editingLevel?.is_system)}
                    onchange={(ev) => {
                      const c = (ev.currentTarget as HTMLInputElement).checked;
                      levelPerms = {
                        ...levelPerms,
                        [chkDef.key]: c,
                        ...(c ? { can_view_checklists: true } : {}),
                      };
                    }}
                    class="mt-0.5 accent-teal-500"
                  />
                  <div class="min-w-0 leading-tight">
                    <div class="font-semibold text-[11px]">{chkDef.label}</div>
                    <div class="text-[9px] text-slate-400">{chkDef.desc}</div>
                  </div>
                </label>
              {/each}
            </div>
          </div>

          <!-- 4. Catálogos Maestros (Acceso y Creación / Solo Vista por Pestaña) -->
          <div class={`p-2.5 rounded-lg border space-y-2.5 ${isDarkMode ? 'bg-[#0a1020] border-slate-800' : 'bg-white border-slate-200'}`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <label class={`flex items-center gap-2 ${!Boolean(currentUser.permissions?.can_view_catalogs_masters) || Boolean(editingLevel?.is_system) ? 'opacity-65 cursor-not-allowed' : 'cursor-pointer'}`}>
                <input
                  type="checkbox"
                  checked={Boolean(levelPerms.can_view_catalogs_masters)}
                  disabled={!Boolean(currentUser.permissions?.can_view_catalogs_masters) || Boolean(editingLevel?.is_system)}
                  onchange={(ev) => toggleCatalogMaster((ev.currentTarget as HTMLInputElement).checked)}
                  class="accent-[#0080FF]"
                />
                <span class="font-semibold text-[11px]">4. Catálogos Maestros — Acceso y permisos por pestaña</span>
              </label>
              <span class="text-[10px] font-mono text-sky-400 font-semibold">
                {#if levelPerms.can_view_catalogs_masters}
                  {countEnabledPerms(levelPerms, CATALOG_VIEW_KEYS)}/{CATALOG_SUB_PERM_DEFS.length} pestañas · {countEnabledPerms(levelPerms, CATALOG_MANAGE_KEYS)} con creación
                {:else}
                  Oculto
                {/if}
              </span>
            </div>

            <div class="text-[10px] text-slate-400 pl-4 leading-relaxed">
              Configura para cada pestaña si el nivel tiene <strong class="text-slate-300">Sin acceso</strong>, <strong class="text-sky-400">Solo vista</strong> (consulta sin botones de crear/editar/eliminar) o <strong class="text-emerald-400">Ver y crear</strong>.
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2 pl-4">
              {#each CATALOG_SUB_PERM_DEFS as catDef (catDef.id)}
                {@const canGrantView = callerCanCatalogView(catDef)}
                {@const canGrantManage = callerCanCatalogManage(catDef)}
                {@const curMode = getCatalogSubMode(levelPerms, catDef)}
                {@const isLocked = Boolean(editingLevel?.is_system)}
                <div
                  title={catDef.desc}
                  class={`p-2 rounded-lg border space-y-2 transition-colors ${
                    curMode === 'manage'
                      ? isDarkMode
                        ? 'bg-[#0c1324] border-emerald-500/40 text-slate-100'
                        : 'bg-emerald-50/60 border-emerald-300 text-slate-900'
                      : curMode === 'view'
                        ? isDarkMode
                          ? 'bg-[#0c1324] border-sky-500/40 text-slate-100'
                          : 'bg-sky-50/70 border-sky-300 text-slate-900'
                        : isDarkMode
                          ? 'bg-[#060a14] border-slate-800/80 text-slate-400'
                          : 'bg-slate-50 border-slate-200 text-slate-500'
                  }`}
                >
                  <div class="min-w-0 leading-tight">
                    <div class="flex items-center justify-between gap-1.5">
                      <span class="font-semibold text-[11px]">{catDef.label}</span>
                      <span
                        class={`px-1.5 py-0.5 rounded text-[9px] font-bold uppercase tracking-wide ${
                          curMode === 'manage'
                            ? 'bg-emerald-500/15 text-emerald-400 border border-emerald-500/30'
                            : curMode === 'view'
                              ? 'bg-sky-500/15 text-sky-400 border border-sky-500/30'
                              : isDarkMode
                                ? 'bg-slate-800 text-slate-500 border border-slate-700'
                                : 'bg-slate-200 text-slate-500 border border-slate-300'
                        }`}
                      >
                        {curMode === 'manage' ? 'Ver y crear' : curMode === 'view' ? 'Solo vista' : 'Sin acceso'}
                      </span>
                    </div>
                    <div class="text-[9px] text-slate-400 mt-0.5">{catDef.desc}</div>
                  </div>

                  <div
                    role="group"
                    aria-label={`Permiso para ${catDef.label}`}
                    class={`grid grid-cols-1 min-[420px]:grid-cols-3 gap-1 p-0.5 rounded-md border ${
                      isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
                    }`}
                  >
                    <button
                      type="button"
                      disabled={isLocked}
                      onclick={() => setCatalogSubMode(catDef, 'none')}
                      class={`py-1.5 sm:py-1 px-1.5 rounded text-[10px] font-semibold transition-colors ${
                        isLocked ? 'opacity-60 cursor-not-allowed' : 'cursor-pointer'
                      } ${
                        curMode === 'none'
                          ? isDarkMode
                            ? 'bg-slate-700 text-white'
                            : 'bg-white text-slate-800 shadow-xs'
                          : 'text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      Sin acceso
                    </button>
                    <button
                      type="button"
                      disabled={!canGrantView || isLocked}
                      onclick={() => setCatalogSubMode(catDef, 'view')}
                      title={!canGrantView ? 'Tu nivel no tiene acceso a esta pestaña' : 'Permitir entrar a la pestaña en modo lectura'}
                      class={`py-1.5 sm:py-1 px-1.5 rounded text-[10px] font-semibold transition-colors ${
                        !canGrantView || isLocked ? 'opacity-50 cursor-not-allowed' : 'cursor-pointer'
                      } ${
                        curMode === 'view'
                          ? 'bg-[#0080FF] text-white shadow-xs'
                          : 'text-slate-400 hover:text-sky-300'
                      }`}
                    >
                      Solo vista
                    </button>
                    <button
                      type="button"
                      disabled={!canGrantManage || isLocked}
                      onclick={() => setCatalogSubMode(catDef, 'manage')}
                      title={!canGrantManage ? 'Tu nivel solo tiene vista en esta pestaña' : 'Permitir consultar, crear, editar y eliminar'}
                      class={`py-1.5 sm:py-1 px-1.5 rounded text-[10px] font-semibold transition-colors ${
                        !canGrantManage || isLocked ? 'opacity-50 cursor-not-allowed' : 'cursor-pointer'
                      } ${
                        curMode === 'manage'
                          ? 'bg-emerald-600 text-white shadow-xs'
                          : 'text-slate-400 hover:text-emerald-300'
                      }`}
                    >
                      Ver y crear
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </div>

          <!-- 4. Administración Avanzada y Auditoría -->
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold uppercase tracking-wider text-slate-400">
              5. Administración Exclusiva y Logs
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
              {#each ADMIN_EXTRA_DEFS as def (def.key)}
                {@const ownerBlocked = Boolean(def.ownerOnly) && Number(levelRank) < 100}
                {@const callerAllowed = Boolean(currentUser.permissions?.[def.key]) && !ownerBlocked}
                <label
                  class={`p-2 rounded-lg border flex items-start gap-2 transition-colors ${
                    levelPerms[def.key] && !ownerBlocked
                      ? isDarkMode
                        ? 'bg-[#0c1324] border-sky-500/40 text-slate-100'
                        : 'bg-white border-sky-300 text-slate-900'
                      : isDarkMode
                        ? 'bg-[#080d1a] border-slate-800 text-slate-400'
                        : 'bg-slate-100 border-slate-200 text-slate-500'
                  } ${!callerAllowed || Boolean(editingLevel?.is_system) ? 'opacity-65 cursor-not-allowed' : 'cursor-pointer'}`}
                >
                  <input
                    type="checkbox"
                    checked={Boolean(levelPerms[def.key]) && !ownerBlocked}
                    disabled={!callerAllowed || Boolean(editingLevel?.is_system)}
                    onchange={(ev) => {
                      const checked = (ev.currentTarget as HTMLInputElement).checked;
                      levelPerms = {
                        ...levelPerms,
                        [def.key]: checked,
                        ...(def.key === 'can_manage_governance' && checked ? { can_view_governance: true } : {}),
                        ...(def.key === 'can_view_governance' && !checked ? { can_manage_governance: false } : {}),
                      };
                    }}
                    class="mt-0.5 accent-[#0080FF]"
                  />
                  <div class="min-w-0 leading-tight">
                    <div class="font-semibold text-[11px] flex items-center gap-1.5 flex-wrap">
                      <span>{def.label}</span>
                      {#if def.ownerOnly}
                        <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-amber-500/15 text-amber-400">
                          Solo Gerencia
                        </span>
                      {/if}
                    </div>
                    <div class="text-[10px] text-slate-400">{def.desc}</div>
                  </div>
                </label>
              {/each}
            </div>
          </div>
        </div>

        {#if !editingLevel?.is_system}
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={levelIsActive} class="accent-[#0080FF]" />
            <span>Nivel activo (si se desactiva, cierra sesiones de sus usuarios)</span>
          </label>
        {/if}

        <div class="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onclick={() => (isLevelModalOpen = false)}
            class={`px-4 py-2 rounded-lg font-semibold border cursor-pointer ${
              isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={savingLevel}
            class="px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-60 text-white font-bold cursor-pointer"
          >
            {savingLevel ? 'Guardando...' : editingLevel ? 'Guardar Cambios' : 'Crear Nivel'}
          </button>
        </div>
      </form>
  </ModalShell>
{/if}

<!-- MODAL: CREAR / EDITAR USUARIO Y ALCANCE DE BASES -->
{#if isUserModalOpen}
  <ModalShell
    zIndexClass="z-50"
    backdropClass="fixed inset-0 z-50 bg-black/60 backdrop-blur-xs flex items-center justify-center p-4"
    panelClass={`w-full max-w-2xl rounded-2xl border shadow-2xl overflow-hidden ${
      isDarkMode ? 'bg-[#0c1324] border-slate-700 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
      <div class={`px-4 sm:px-5 py-3.5 border-b flex items-center justify-between gap-2 ${isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <h3 class="text-sm font-bold min-w-0 truncate">
          {editingUser ? `Editar Cuenta: ${editingUser.full_name} (@${editingUser.username})` : 'Crear Nueva Cuenta de Usuario'}
        </h3>
        <button
          type="button"
          onclick={() => (isUserModalOpen = false)}
          class="p-2 -m-1 sm:p-0 sm:m-0 text-slate-400 hover:text-white text-sm font-bold cursor-pointer shrink-0"
        >
          ✕
        </button>
      </div>

      <form onsubmit={handleSaveUser} class="p-3.5 sm:p-5 space-y-4 max-h-[84vh] overflow-y-auto text-xs">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-fullname">Nombre Completo *</label>
            <input
              id="u-fullname"
              type="text"
              bind:value={uFullName}
              placeholder="Ej. María López"
              required
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-username">Usuario de Acceso *</label>
            <input
              id="u-username"
              type="text"
              value={uUsername}
              oninput={(e) => {
                const input = e.currentTarget as HTMLInputElement;
                const clean = sanitizeUsernameInput(input.value);
                uUsername = clean;
                if (input.value !== clean) input.value = clean;
              }}
              placeholder="Ej. MLOPEZ"
              maxlength={60}
              autocapitalize="characters"
              spellcheck={false}
              autocomplete="off"
              required
              class={`w-full px-3 py-2 rounded-lg border font-mono uppercase tracking-wide outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
            <p class={`mt-1 text-[10px] ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Solo letras mayúsculas (A–Z), mínimo 3 caracteres, sin números ni signos.
            </p>
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-email">Correo Electrónico (opcional)</label>
            <input
              id="u-email"
              type="email"
              bind:value={uEmail}
              placeholder="usuario@empresa.com"
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-phone">Teléfono (opcional)</label>
            <input
              id="u-phone"
              type="text"
              bind:value={uPhone}
              placeholder="+00 0000-0000"
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-role">Nivel de Acceso *</label>
            <OrdexaSelect
              id="u-role"
              options={assignableLevels.map((lvl) => ({
                value: lvl.id,
                label: `${lvl.name} (Autoridad ${lvl.hierarchy_rank})`,
              }))}
              value={uRoleId}
              disabled={editingUser?.id === currentUser.id}
              searchable={assignableLevels.length >= 6}
              searchPlaceholder="Buscar nivel..."
              size="md"
              {isDarkMode}
              triggerClass="px-3 py-2"
              onchange={(val) => handleRoleSelectChange(val)}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-jobtitle">Puesto Visible</label>
            <input
              id="u-jobtitle"
              type="text"
              bind:value={uJobTitle}
              placeholder="Ej. Operador de Despacho"
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>

          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-dept">Departamento</label>
            <input
              id="u-dept"
              type="text"
              bind:value={uDepartment}
              placeholder="Operaciones / Centro de Control"
              class={`w-full px-3 py-2 rounded-lg border outline-none ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>
        </div>

        <!-- ALCANCE DE BASES TERRITORIALES (ANTI-FUGA DE INFORMACIÓN) -->
        <div
          class={`p-3.5 rounded-xl border space-y-3 ${
            isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}
        >
          <div class="flex items-center justify-between gap-2 flex-wrap">
            <div>
              <div class="text-[11px] font-bold uppercase tracking-wider text-sky-400">
                Alcance Territorial de Bases (Control Anti-Fuga)
              </div>
              <p class="text-[11px] text-slate-400 mt-0.5">
                Define qué bases puede ver y operar esta cuenta en Centro de Control, Técnicos, Mapa y Dashboard.
              </p>
            </div>
          </div>

          {#if !currentUser.can_assign_bases}
            <div class="text-[11px] text-amber-400 font-medium">
              Tu nivel no tiene permiso para modificar asignación de bases. Solo Gerencia define este alcance.
            </div>
          {:else}
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <button
                type="button"
                onclick={() => (uAllBases = true)}
                disabled={!currentUser.all_bases}
                class={`p-2.5 rounded-lg border text-left transition-all cursor-pointer disabled:opacity-50 ${
                  uAllBases
                    ? 'bg-emerald-500/15 border-emerald-500 text-emerald-300 font-semibold'
                    : isDarkMode
                      ? 'bg-[#0c1324] border-slate-700 text-slate-300'
                      : 'bg-white border-slate-300 text-slate-700'
                }`}
              >
                <div class="text-xs font-bold">Todas las Bases (Global)</div>
                <div class="text-[10px] opacity-80">Acceso completo a toda la operación e importaciones sin asignar.</div>
              </button>

              <button
                type="button"
                onclick={() => (uAllBases = false)}
                class={`p-2.5 rounded-lg border text-left transition-all cursor-pointer ${
                  !uAllBases
                    ? 'bg-sky-500/15 border-sky-500 text-sky-300 font-semibold'
                    : isDarkMode
                      ? 'bg-[#0c1324] border-slate-700 text-slate-300'
                      : 'bg-white border-slate-300 text-slate-700'
                }`}
              >
                <div class="text-xs font-bold">Solo Bases Seleccionadas</div>
                <div class="text-[10px] opacity-80">Aislamiento estricto: cero visibilidad de otras plazas o bases.</div>
              </button>
            </div>

            {#if !uAllBases}
              <div class="space-y-2 pt-1">
                <div class="flex flex-wrap items-center justify-between gap-1.5 text-[11px]">
                  <span class="font-semibold text-slate-300">
                    Bases permitidas ({uSelectedBaseIds.length} seleccionadas):
                  </span>
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => (uSelectedBaseIds = effectiveBases.map(b => b.id))}
                      class="px-1.5 py-1 sm:p-0 text-sky-400 hover:underline cursor-pointer"
                    >
                      Marcar todas
                    </button>
                    <button
                      type="button"
                      onclick={() => (uSelectedBaseIds = [])}
                      class="px-1.5 py-1 sm:p-0 text-slate-400 hover:underline cursor-pointer"
                    >
                      Limpiar
                    </button>
                  </div>
                </div>

                {#if effectiveBases.length === 0}
                  <div class="text-[11px] text-amber-400">
                    No hay bases registradas en Catálogos Maestros aún.
                  </div>
                {:else}
                  <div class="grid grid-cols-2 sm:grid-cols-3 gap-2">
                    {#each effectiveBases as baseItem (baseItem.id)}
                      {@const selected = uSelectedBaseIds.includes(baseItem.id)}
                      <button
                        type="button"
                        onclick={() => toggleBaseSelection(baseItem.id)}
                        class={`px-2.5 py-2 rounded-lg border text-left text-[11px] flex items-center justify-between gap-1.5 transition-all cursor-pointer ${
                          selected
                            ? 'bg-[#0080FF]/20 border-[#0080FF] text-white font-semibold'
                            : isDarkMode
                              ? 'bg-[#0c1324] border-slate-700 text-slate-300 hover:border-slate-500'
                              : 'bg-white border-slate-300 text-slate-700 hover:border-slate-400'
                        }`}
                      >
                        <span class="truncate">{baseItem.code} · {baseItem.name}</span>
                        <span class="text-[10px]">{selected ? '✓' : ''}</span>
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          {/if}
        </div>

        <!-- ALCANCE DE SISTEMAS EXTERNOS (ANTI-FUGA POR SISTEMA) -->
        <div
          class={`p-3.5 rounded-xl border space-y-3 ${
            isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}
        >
          <div>
            <div class="text-[11px] font-bold uppercase tracking-wider text-violet-400">
              Alcance de Sistemas Externos (Multisistema)
            </div>
            <p class="text-[11px] text-slate-400 mt-0.5">
              Define de qué sistemas integrados (p. ej. CRM, ERP o sistema de tickets) puede consultar o importar órdenes este usuario.
            </p>
          </div>

          {#if !currentUser.can_assign_bases}
            <div class="text-[11px] text-amber-400 font-medium">
              Tu nivel no tiene permiso para modificar asignación de sistemas externos.
            </div>
          {:else}
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <button
                type="button"
                onclick={() => (uAllSystems = true)}
                disabled={!currentUser.all_systems}
                class={`p-2.5 rounded-lg border text-left transition-all cursor-pointer disabled:opacity-50 ${
                  uAllSystems
                    ? 'bg-emerald-500/15 border-emerald-500 text-emerald-300 font-semibold'
                    : isDarkMode
                      ? 'bg-[#0c1324] border-slate-700 text-slate-300'
                      : 'bg-white border-slate-300 text-slate-700'
                }`}
              >
                <div class="text-xs font-bold">Todos los Sistemas (Global)</div>
                <div class="text-[10px] opacity-80">Acceso a órdenes e importaciones de cualquier sistema activo.</div>
              </button>

              <button
                type="button"
                onclick={() => (uAllSystems = false)}
                class={`p-2.5 rounded-lg border text-left transition-all cursor-pointer ${
                  !uAllSystems
                    ? 'bg-violet-500/15 border-violet-500 text-violet-300 font-semibold'
                    : isDarkMode
                      ? 'bg-[#0c1324] border-slate-700 text-slate-300'
                      : 'bg-white border-slate-300 text-slate-700'
                }`}
              >
                <div class="text-xs font-bold">Solo Sistemas Seleccionados</div>
                <div class="text-[10px] opacity-80">Aísla las órdenes y métricas únicamente a los sistemas elegidos.</div>
              </button>
            </div>

            {#if !uAllSystems}
              <div class="space-y-2 pt-1">
                <div class="flex flex-wrap items-center justify-between gap-1.5 text-[11px]">
                  <span class="font-semibold text-slate-300">
                    Sistemas permitidos ({uSelectedSystemIds.length} seleccionados):
                  </span>
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => (uSelectedSystemIds = localSystems.map(s => s.id))}
                      class="px-1.5 py-1 sm:p-0 text-sky-400 hover:underline cursor-pointer"
                    >
                      Marcar todos
                    </button>
                    <button
                      type="button"
                      onclick={() => (uSelectedSystemIds = [])}
                      class="px-1.5 py-1 sm:p-0 text-slate-400 hover:underline cursor-pointer"
                    >
                      Limpiar
                    </button>
                  </div>
                </div>

                {#if localSystems.length === 0}
                  <div class="text-[11px] text-amber-400">
                    No hay sistemas externos activos disponibles para asignar.
                  </div>
                {:else}
                  <div class="grid grid-cols-2 sm:grid-cols-3 gap-2">
                    {#each localSystems as sysItem (sysItem.id)}
                      {@const selected = uSelectedSystemIds.includes(sysItem.id)}
                      <button
                        type="button"
                        onclick={() => toggleSystemSelection(sysItem.id)}
                        class={`px-2.5 py-2 rounded-lg border text-left text-[11px] flex items-center justify-between gap-1.5 transition-all cursor-pointer ${
                          selected
                            ? 'bg-violet-600/25 border-violet-500 text-white font-semibold'
                            : isDarkMode
                              ? 'bg-[#0c1324] border-slate-700 text-slate-300 hover:border-slate-500'
                              : 'bg-white border-slate-300 text-slate-700 hover:border-slate-400'
                        }`}
                      >
                        <span class="truncate">{sysItem.code} · {sysItem.name}</span>
                        <span class="text-[10px]">{selected ? '✓' : ''}</span>
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          {/if}
        </div>

        <!-- CONTRASEÑA Y ESTADO -->
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 items-end">
          <div>
            <label class="block text-[11px] font-semibold mb-1" for="u-password">
              {editingUser ? 'Nueva Contraseña (opcional, dejar vacío para mantener)' : 'Contraseña Inicial (mín. 8) *'}
            </label>
            <div class="relative">
              <input
                id="u-password"
                type={uShowPassword ? 'text' : 'password'}
                bind:value={uPassword}
                placeholder={editingUser ? '•••••••• (sin cambios)' : 'Mínimo 8 caracteres'}
                required={!editingUser}
                class={`w-full px-3 py-2 pr-14 rounded-lg border outline-none ${
                  isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
                }`}
              />
              <button
                type="button"
                onclick={() => (uShowPassword = !uShowPassword)}
                class="absolute right-2.5 top-1/2 -translate-y-1/2 text-[10px] text-slate-400 hover:text-white cursor-pointer"
                tabindex="-1"
              >
                {uShowPassword ? 'Ocultar' : 'Ver'}
              </button>
            </div>
          </div>

          <div class="flex flex-col gap-1.5 pb-1">
            {#if editingUser?.id !== currentUser.id}
              <label class="flex items-center gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={uIsActive} class="accent-[#0080FF]" />
                <span>Cuenta Activa (si se desactiva, cierra sesiones al instante)</span>
              </label>
            {/if}
            <label class="flex items-center gap-2 cursor-pointer">
              <input type="checkbox" bind:checked={uMustChangePassword} class="accent-[#0080FF]" />
              <span>Marcar solicitud de cambio de contraseña</span>
            </label>
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onclick={() => (isUserModalOpen = false)}
            class={`px-4 py-2 rounded-lg font-semibold border cursor-pointer ${
              isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={savingUser}
            class="px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-60 text-white font-bold cursor-pointer"
          >
            {savingUser ? 'Guardando...' : editingUser ? 'Guardar Cambios' : 'Crear Usuario'}
          </button>
        </div>
      </form>
  </ModalShell>
{/if}
