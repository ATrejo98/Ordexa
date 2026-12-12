# Estado del Proyecto JANTRAR

**Proyecto:** Control de Programación de OT - JANTRAR  
**Migración vigente:** `0048_user_tab_orders.sql`

---

## 1. Resumen Ejecutivo de Avance

Se encuentran implementados los módulos operativos, estadísticos, geográficos, de seguridad y de personalización hasta la **Migración `0048`**, dejando pendiente únicamente la fase final de **Reportes y Exportación Excel/PDF** ([solicitud-mensual-ense.md](./solicitud-mensual-ense.md)):

1. **Ingestión Multifuente (JIREH / ISP) y Mapeador Dinámico de Columnas:**
   * Límite HTTP de carga de `150 MB` en `backend/src/main.rs` y proxy de Vite en `frontend/vite.config.ts` con timeout de `300000 ms`.
   * Previsualización y commit transaccional por lote (`import_batches`), detección automática de esquemas/columnas por sistema externo y trazabilidad de último barrido por archivo en **Dashboard Estadístico** y **Control de Órdenes**.

2. **Mesa de Control de Trabajo (OT), Concurrencia y Reglas Operativas:**
   * 6 pestañas operativas reordenables por usuario con persistencia automática (`Todas las órdenes`, `Abiertas`, `OT con técnicos`, `OT ejecutadas`, `Anuladas`, `Fuera de área ENSE`), prioridades, semaforización SLA, ficha de información rediseñada y acciones masivas.
   * **Control de Concurrencia Optimista (`0043`):** Columna `work_orders.version` con trigger `trg_work_orders_bump_version` y respuesta `HTTP 409 Conflict` ante ediciones simultáneas.
   * **Auditoría y Motor de Reglas de Garantía (`0045`–`0047`):** Clasificación automática/manual de garantías (`Es Garantía` / `No es Garantía`), reglas configurables y detección de órdenes tipo `Garantía de servicios`.
   * **Validaciones Operativas:** Exclusión automática de colas administrativas de origen (`origin_admin_queue_patterns`) en mapeos de técnicos, auditoría de técnico programado vs. técnico liquidador y alerta preventiva por OTs abiertas de días anteriores.

3. **Módulos Complementarios Activos:**
   * **Dashboard Estadístico ENSE** con filtros homogéneos Incluir/Excluir estilo SmartOLT, análisis de reincidencia/garantías y drilldown interactivo.
   * **Monitoreo de Técnicos** (cuotas diarias, categorías exclusivas/mixtas, historial de ruta y disponibilidad).
   * **Mapa de Cobertura** (polígonos KML/GeoJSON importables desde upload o `docs/COBERTURA MCT CABLENET.kml` y pines de colonias).
   * **Solicitudes Fuera de Área ENSE**, **Niveles y Usuarios Modulares** (permisos granulares por módulo, temas visuales incluyendo **SmartOLT Claro/Oscuro**, orden personalizado de pestañas por cuenta) y **Logs de Actividad del Sistema**.
   * **Pendiente (Última Fase):** Exportación a Excel/PDF y reportes mensuales ENSE.

---

## 2. Instrucciones para Ejecutar el Proyecto

### Backend (Rust / Axum + PostgreSQL)

```powershell
cd backend
cargo run
```

Escucha por defecto en `http://127.0.0.1:8080` (configurable mediante `SERVER_HOST` y `SERVER_PORT` en `.env`, con migraciones automáticas `0001`–`0048`).

### Frontend (Svelte 5 / Vite)

```powershell
cd frontend
npm.cmd run dev
```

Acceso local en `http://localhost:5173` (con proxy `/api` dirigido a `http://127.0.0.1:8080`).
