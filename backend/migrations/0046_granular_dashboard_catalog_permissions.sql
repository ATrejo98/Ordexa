-- Permisos granulares por pestaña del Dashboard Estadístico y sub-catálogos de Catálogos Maestros,
-- además de restringir Gobernanza e Integraciones exclusivamente a Gerencia (rango >= 100 / dueño).

UPDATE roles
SET permissions = (
  COALESCE(permissions, '{}'::jsonb)
  || jsonb_build_object(
    'can_view_dashboard_general',
      COALESCE((permissions->>'can_view_dashboard_general')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_view_dashboard_order_types',
      COALESCE((permissions->>'can_view_dashboard_order_types')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_view_dashboard_zones',
      COALESCE((permissions->>'can_view_dashboard_zones')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_view_dashboard_technicians',
      COALESCE((permissions->>'can_view_dashboard_technicians')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_view_dashboard_recurrence',
      COALESCE((permissions->>'can_view_dashboard_recurrence')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_view_dashboard_warranties',
      COALESCE((permissions->>'can_view_dashboard_warranties')::boolean, COALESCE((permissions->>'can_view_dashboard')::boolean, hierarchy_rank >= 50)),
    'can_manage_catalog_technicians',
      COALESCE((permissions->>'can_manage_catalog_technicians')::boolean, COALESCE((permissions->>'can_view_catalogs_masters')::boolean, hierarchy_rank >= 80)),
    'can_manage_catalog_companies',
      COALESCE((permissions->>'can_manage_catalog_companies')::boolean, COALESCE((permissions->>'can_view_catalogs_masters')::boolean, hierarchy_rank >= 80)),
    'can_manage_catalog_order_types',
      COALESCE((permissions->>'can_manage_catalog_order_types')::boolean, COALESCE((permissions->>'can_view_catalogs_masters')::boolean, hierarchy_rank >= 80)),
    'can_manage_catalog_mct_statuses',
      COALESCE((permissions->>'can_manage_catalog_mct_statuses')::boolean, COALESCE((permissions->>'can_view_catalogs_masters')::boolean, hierarchy_rank >= 80)),
    'can_view_governance',
      CASE WHEN hierarchy_rank >= 100 THEN TRUE ELSE FALSE END,
    'can_delete_orders',
      CASE WHEN hierarchy_rank >= 100 THEN TRUE ELSE FALSE END
  )
);
