# Solicitud de Información Mensual ENSE — MCT (2026)

Especificación de indicadores y reportes mensuales solicitados por el **Departamento ENSE (Entrega de Servicios)** para la operación de **MCT (Mesa de Control de Trabajo)** en JANTRAR.

---

## A. Instalaciones: efectividad, demanda y órdenes en garantía

| Código | Indicador | Descripción |
|---|---|---|
| **A1** | Cantidad de O.T. de instalación generadas | Órdenes generadas de instalación en el mes actual (en el caso del sistema JIREH, no cuentan OT por migración de sistema). |
| **A2** | Cantidad de O.T. de instalación efectivas | Órdenes de instalación que sí se cumplieron en el mes. |
| **A3** | Cantidad de O.T. de instalación canceladas | Órdenes canceladas por diversos motivos (incumplimiento de ENSE, NAP llenas, fuera de cobertura, cliente canceló, etc.). |
| **A4** | Cantidad de O.T. de instalación pendientes | Órdenes pendientes por diversos motivos (cliente no responde, ampliaciones de PLEX no ejecutadas, cliente reprogramó para fechas fuera del mes, etc.). |
| **A5** | Zonas con mayor demanda de instalaciones | Lista de zonas con mayor cantidad de O.T. de instalación generadas durante el mes, indicando cantidad de órdenes y participación porcentual sobre el total. |
| **A6** | Días de espera por O.T. de instalación | Cálculo de días transcurridos entre generación y ejecución en tabla de `0` a `15` días. Para plazos `> 5` días, identificar y registrar el motivo del atraso. En reprogramaciones solicitadas por el cliente, calcular desde la fecha reprogramada hasta la ejecución real. |
| **A8** | Instalaciones en período de garantía por contratista | Órdenes de instalación ejecutadas por contratistas que requirieron segunda visita técnica en período de garantía por fallas/deficiencias de la instalación inicial, incluyendo proporción sobre instalaciones efectivas por contratista y tabla de motivos recurrentes. |

---

## B. Reparaciones: zonas y órdenes en garantía

| Código | Indicador | Descripción |
|---|---|---|
| **B1** | Cantidad de O.T. de reparación generadas | Cantidad de órdenes de reparación generadas durante el mes actual. |
| **B2** | Cantidad de O.T. de reparación efectivas | Cantidad de órdenes de reparación atendidas y finalizadas durante el mes. |
| **B3** | Cantidad de O.T. de reparación canceladas | Órdenes canceladas por diversos motivos (cliente ya no quiere visita, OT en falla general, tiempo SLA excedido, dependencia de otros departamentos, etc.). |
| **B4** | Cantidad de O.T. de reparación pendientes | Órdenes pendientes (cliente no responde, reparaciones PLEX no ejecutadas aún, cliente reprogramó fuera del mes, etc.). |
| **B5** | Días de espera por O.T. de reparación | Días transcurridos entre generación y ejecución en tabla de `0` a `15` días. Para plazos `> 5` días, registrar motivo de atraso. En reprogramaciones del cliente, calcular desde fecha reprogramada hasta ejecución real. |
| **B6** | Motivo reportado por el cliente vs. causa encontrada | En fallas por fuera de línea u otras reparaciones comunes, comparar el problema reportado inicialmente con la causa encontrada en la visita técnica. |
| **B7** | Motivos más recurrentes de reparación | Desglose en lista de las reparaciones más recurrentes del mes, sin recortar información. |
| **B8** | Zonas con mayor demanda de reparaciones | Lista de zonas, sectores o colonias con mayor cantidad de O.T. de reparación generadas en el mes, con cantidad y porcentaje sobre el total. |
| **B9** | Zona con mayor demanda de reparaciones y sus tipos de OT | Top 5 de zonas con mayor cantidad de O.T. de reparación y su desglose por tipo de orden. |
| **B10** | Reparaciones en período de garantía | Reparaciones que requirieron nueva visita porque la reparación anterior no resolvió el problema, registrando O.T. anterior, O.T. nueva, cuadrilla/empresa de la primera visita y motivo de reincidencia. |
| **B11** | Motivos recurrentes de reparaciones en garantía | Clasificación por motivo de reincidencia con cantidad y porcentaje. |

---

## C. Mantenimientos y mejoras de red

| Código | Indicador | Descripción |
|---|---|---|
| **C1** | Auditorías de NAP | Auditorías de NAPs realizadas durante el mes. |
| **C2** | Reportes realizados de NAPs a departamento PLEX | Cantidad y desglose de anomalías reportadas al departamento de Planta Externa (PLEX). |
| **C3** | Excedentes de metrajes de fibra DROP | Listado de clientes con excedentes de fibra DROP mayores a `300 mts`, con su colonia. |

---

## D. Personal interno y empresas contratistas

| Código | Indicador | Descripción |
|---|---|---|
| **D1** | Cantidad de cuadrillas activas durante el mes | Cantidad de cuadrillas internas y contratistas activas durante el mes. |
| **D2** | Desglose de proveedores en órdenes de instalación ejecutadas | Cantidad de órdenes de instalación ejecutadas por contratistas y cuadrillas internas. |
| **D3** | Desglose de proveedores en órdenes de reparación ejecutadas | Cantidad de órdenes de reparación ejecutadas por contratistas y cuadrillas internas. |
| **D4** | Porcentaje de distribución de trabajo | Porcentaje de distribución de instalaciones y reparaciones entre cuadrillas contratistas e internas. |
| **D5** | Motivos de órdenes | Motivos de las órdenes no ejecutadas por personal interno y por cada empresa contratista. |
| **D6** | Necesidades del área | Necesidades de personal, vehículos, materiales o herramientas identificadas en cada base. |
