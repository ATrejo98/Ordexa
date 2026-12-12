# JANTRAR — Definición funcional y directrices de desarrollo

## 1. Contexto del proyecto

Se requiere desarrollar una aplicación web denominada **JANTRAR**, destinada al Departamento de ENSE (Entrega de Servicios) de Cablenet/Multicables, Honduras, específicamente para la operación de MCT (Mesa de Control de Trabajo).

MCT es responsable de organizar, programar, distribuir y dar seguimiento a las órdenes de trabajo domiciliarias relacionadas con instalaciones, reinstalaciones, reparaciones y demás servicios correspondientes a ENSE.

La operación comprende las bases de San Pedro Sula, Cofradía, Choloma, Puerto Cortés y Bijao, con personal técnico interno y contratistas.

Actualmente, MCT utiliza un archivo Excel compartido que se alimenta mediante descargas de información del sistema JIREH.

JANTRAR deberá sustituir este Excel por una aplicación web centralizada, eficiente, escalable, segura y preparada para el trabajo simultáneo de múltiples usuarios.

## 2. Arquitectura tecnológica

El proyecto utilizará las siguientes tecnologías:

- Frontend: Svelte y TypeScript.
- Backend: Rust.
- Base de datos: PostgreSQL.
- Arquitectura modular, mantenible y escalable.
- Interfaz web adaptable a diferentes resoluciones, orientada principalmente al trabajo de escritorio.

Revisar la estructura y configuración existente del proyecto antes de realizar modificaciones. No sustituir tecnologías ni configuraciones previamente establecidas sin justificación y autorización.

## 3. Problemática actual

La operación presenta las siguientes dificultades:

- Lentitud del Excel debido al volumen de información.
- Conflictos cuando varios usuarios trabajan simultáneamente.
- Pérdida o modificación accidental de información.
- Dificultad para incorporar las actualizaciones descargadas de JIREH.
- Errores humanos durante la programación.
- Falta de trazabilidad sobre las modificaciones.
- Dificultad para generar indicadores y reportes.
- Exceso de procesos administrativos manuales.
- Capacidad limitada de personal para realizar seguimiento individual a los técnicos.
- Incumplimiento de prioridades de atención.
- Ausencia de alertas preventivas sobre órdenes pendientes.
- Cierre tardío de órdenes por parte de los técnicos.
- Dificultad para controlar el cumplimiento de la programación diaria.

## 4. Objetivo general

Desarrollar una aplicación web que permita centralizar, organizar, programar, distribuir y controlar las órdenes de trabajo gestionadas por MCT, reduciendo la carga administrativa, mejorando la integridad de la información y facilitando la supervisión de la operación técnica domiciliaria.

JANTRAR no será un sistema de tickets ni un sustituto de JIREH. Será una herramienta especializada en planificación y control operativo de órdenes de trabajo.

Tampoco deberá limitarse a reproducir las hojas del Excel actual como pantallas de una aplicación.

## 5. Modelo operativo aprobado

JANTRAR será la herramienta principal de planificación, programación, distribución y control operativo de las órdenes de trabajo gestionadas por MCT.

JIREH continuará siendo el sistema oficial de registro, asignación efectiva y cierre de las órdenes.

La distribución de responsabilidades será la siguiente:

| Responsabilidad | Sistema |
|---|---|
| Registro oficial de OT | JIREH |
| Organización de pendientes | JANTRAR |
| Programación diaria | JANTRAR |
| Priorización operativa | JANTRAR |
| Asignación efectiva | JIREH |
| Seguimiento operativo | JANTRAR |
| Cierre oficial | JIREH |
| Redistribución de pendientes | JANTRAR |
| Historial de gestiones | JANTRAR |

Inicialmente, no existe una integración directa confirmada con JIREH. La fuente de información disponible es el archivo descargado de dicho sistema.

No asumir la existencia de API, acceso directo a bases de datos ni mecanismos autorizados de integración.

## 6. Funcionamiento de la operación

Actualmente, los agentes de MCT descargan las órdenes de JIREH, revisan los pendientes y distribuyen el trabajo entre los técnicos utilizando Excel.

La programación normalmente se realiza un día antes de la atención.

Al inicio de la jornada, las órdenes programadas se asignan efectivamente en JIREH. Debido a las limitaciones de personal de MCT, generalmente se entregan todas las órdenes programadas al técnico.

Durante la jornada se realiza seguimiento mediante consultas, nuevas descargas de JIREH y comunicación con los técnicos.

Una orden se verifica como terminada mediante la información de JIREH, considerando su estado, fecha de finalización y técnico registrado. El técnico que finaliza la orden debe coincidir con el asignado efectivamente, conforme al procedimiento operativo actual.

En ocasiones, los técnicos solicitan nuevas órdenes sin haber cerrado las anteriores. La aplicación deberá facilitar el control de estas situaciones sin detener innecesariamente la operación.

Al finalizar la jornada, aproximadamente a las 6:00 p. m., las órdenes no atendidas normalmente se redistribuyen al mismo técnico o a otro para su atención al día siguiente.

JANTRAR deberá facilitar este flujo de trabajo y reducir la dependencia del seguimiento manual.

## 7. Alcance funcional inicial propuesto

Los siguientes módulos representan la base funcional esperada. Sus reglas específicas deberán validarse progresivamente durante el desarrollo.

### 7.1. Inicio y dashboard

Presentar una visión general de la operación mediante indicadores como:

- Órdenes pendientes.
- Órdenes programadas para la jornada.
- Órdenes terminadas según la última actualización.
- Órdenes pendientes de atención.
- Distribución de trabajo por técnico.
- Órdenes atrasadas.
- Antigüedad de las órdenes.
- Cumplimiento de la programación.
- Resultados por base y contratista.
- Fecha y hora de la última actualización de JIREH.

Los indicadores deberán permitir identificar situaciones que requieren intervención de MCT.

### 7.2. Gestión de órdenes de trabajo

Desarrollar un espacio central de trabajo que permita:

- Consultar órdenes.
- Buscar por diferentes criterios.
- Aplicar filtros individuales y combinados.
- Ordenar información.
- Seleccionar múltiples registros.
- Consultar el detalle de una OT.
- Realizar acciones individuales y masivas autorizadas.
- Consultar el historial de gestiones.
- Identificar prioridades, pendientes e inconsistencias.

Como punto de partida, considerar las siguientes columnas:

- Identificación de OT.
- Código de cliente.
- Secuencial.
- Nombre del cliente.
- Tipo de orden.
- Motivo.
- Base.
- Zona o sector.
- Colonia.
- Fecha de registro.
- Fecha programada.
- Técnico programado.
- Técnico registrado en JIREH.
- Estado oficial de JIREH.
- Situación de seguimiento de MCT.
- Antigüedad.
- Última gestión.
- Fecha de finalización.

La disponibilidad y denominación definitiva de los campos provenientes de JIREH deberán verificarse utilizando archivos reales.

### 7.3. Programación y distribución de trabajo

Permitir organizar las órdenes de acuerdo con:

- Fecha prevista de atención.
- Base operativa.
- Técnico o cuadrilla.
- Sector geográfico.
- Tipo de trabajo.
- Prioridad.
- Disponibilidad y carga de trabajo.

Facilitar la programación, desprogramación, redistribución y reprogramación de órdenes, incluyendo operaciones masivas.

Diferenciar claramente entre el técnico programado en JANTRAR y el técnico asignado oficialmente en JIREH.

La programación interna no deberá interpretarse como una modificación efectiva en JIREH.

### 7.4. Seguimiento operativo

Permitir registrar y consultar:

- Gestiones realizadas por MCT.
- Contactos con clientes.
- Observaciones.
- Impedimentos.
- Compromisos de atención.
- Reprogramaciones.
- Próximas acciones.
- Atención reportada por el técnico.
- Pendientes de confirmación de cierre.

Evaluar mecanismos de alerta para identificar órdenes prioritarias, atrasadas, pendientes de atención o con cierre pendiente de confirmación.

Las advertencias deberán facilitar el trabajo del agente sin establecer restricciones innecesarias que paralicen la operación.

### 7.5. Técnicos y cuadrillas

Mantener un catálogo de recursos operativos que permita identificar:

- Técnicos.
- Cuadrillas.
- Base operativa.
- Empresa o contratista.
- Disponibilidad.
- Condición activa o inactiva.
- Carga de trabajo programada.
- Resultados de atención.

La aplicación deberá permitir visualizar la distribución de trabajo por recurso operativo.

### 7.6. Importación y actualización de información

Desarrollar un mecanismo de importación de los archivos descargados de JIREH.

El proceso deberá contemplar:

1. Selección del archivo.
2. Validación de estructura y encabezados.
3. Validación de registros.
4. Identificación de nuevas órdenes.
5. Identificación de órdenes existentes.
6. Detección de cambios en información de origen.
7. Identificación de duplicados e inconsistencias.
8. Presentación de un resumen previo a la actualización.
9. Aplicación controlada de los cambios.
10. Registro del resultado de la importación.

Se deberá conservar un historial que permita identificar el usuario responsable, fecha, archivo procesado, registros incorporados, registros actualizados y errores encontrados.

La actualización no deberá eliminar ni sobrescribir las observaciones, programaciones y gestiones internas de MCT.

Una orden que no aparezca en una nueva descarga no deberá eliminarse ni considerarse terminada automáticamente.

### 7.7. Catálogos y administración

Contemplar la administración de:

- Bases operativas.
- Técnicos y cuadrillas.
- Contratistas.
- Sectores y colonias.
- Tipos de órdenes.
- Motivos.
- Prioridades.
- Usuarios.
- Roles y permisos.
- Parámetros operativos.

Evitar incorporar valores de negocio directamente en el código cuando puedan administrarse mediante catálogos o configuraciones.

### 7.8. Reportes e indicadores

Facilitar la consulta y exportación de información relacionada con:

- Productividad.
- Cumplimiento de programación.
- Antigüedad de pendientes.
- Órdenes atendidas y no atendidas.
- Reprogramaciones.
- Distribución de trabajo.
- Resultados por técnico.
- Resultados por contratista.
- Resultados por base.
- Gestiones realizadas por MCT.

Las fórmulas y criterios de cada indicador deberán documentarse y validarse antes de considerarlos definitivos.

## 8. Reglas de información y propiedad de datos

La aplicación deberá diferenciar los datos provenientes de JIREH de aquellos generados internamente por JANTRAR.

Como criterio inicial:

| Información | Fuente propuesta |
|---|---|
| Identificación de OT y cliente | JIREH |
| Tipo, motivo y fecha de registro | JIREH |
| Dirección y datos de contacto | JIREH |
| Estado oficial de OT | JIREH |
| Fecha de finalización | JIREH |
| Técnico registrado oficialmente | JIREH |
| Técnico programado | JANTRAR |
| Fecha prevista de atención | JANTRAR |
| Observaciones internas | JANTRAR |
| Gestiones y seguimiento | JANTRAR |
| Historial de programación | JANTRAR |
| Sectorización operativa | Catálogo local |

Históricamente, las órdenes se identifican mediante la combinación de Código de cliente y Secuencial.

Validar la unicidad de esta combinación utilizando datos reales antes de establecerla como llave definitiva del sistema de origen.

Cada OT deberá contar con un identificador interno propio, independiente de JIREH.

No utilizar el código de cliente como identificador único de una orden, debido a que un cliente puede tener múltiples OT.

Las asignaciones administrativas a mesa de control no deberán interpretarse automáticamente como asignaciones efectivas a técnicos de campo.

Ejemplos históricos:

- MCT CNB COFRADIA.
- SAN PEDRO SULA MESA DE CONTROL.

## 9. Estados y seguimiento

Mantener separados los estados oficiales provenientes de JIREH y las situaciones de seguimiento operativo de JANTRAR.

Por ejemplo, una orden puede aparecer pendiente en JIREH y encontrarse internamente programada, con el cliente contactado o con algún impedimento identificado.

Estos conceptos no deberán confundirse ni sobrescribirse entre sí.

Los catálogos definitivos de situaciones, estados y transiciones deberán validarse con el responsable funcional del proyecto.

JANTRAR deberá indicar claramente la fecha y hora de la última actualización de información de JIREH. No presentar los datos importados como información sincronizada en tiempo real.

## 10. Seguridad, usuarios y trazabilidad

La aplicación deberá contemplar autenticación y control de acceso basado en roles y permisos.

Considerar inicialmente los siguientes perfiles:

- Administrador.
- Gerencia de ENSE.
- Jefatura de ENSE.
- Supervisor de MCT.
- Agente de MCT.
- Usuario de consulta.

Los permisos específicos deberán definirse posteriormente.

Registrar las acciones relevantes realizadas por los usuarios, incluyendo:

- Usuario responsable.
- Fecha y hora.
- Acción realizada.
- Registro afectado.
- Valor anterior.
- Nuevo valor.

Implementar mecanismos adecuados para evitar la sobrescritura silenciosa de cambios cuando varios usuarios modifican simultáneamente una misma orden.

Las operaciones críticas deberán garantizar la integridad de la información mediante validaciones y transacciones de base de datos.

Proteger los datos personales de los clientes y evitar exponer información innecesaria.

## 11. Diseño de interfaz y experiencia de usuario

Desarrollar una interfaz moderna, profesional, limpia y orientada a la productividad operativa.

La aplicación será utilizada durante jornadas completas por agentes que trabajan con grandes volúmenes de información, por lo que deberá priorizar rapidez, legibilidad y facilidad de uso.

Considerar como diseño inicial del espacio principal:

- Menú lateral de navegación.
- Encabezado con información contextual.
- Indicadores resumidos.
- Barra de búsqueda y filtros.
- Tabla central de órdenes.
- Panel de detalle de la OT seleccionada.
- Historial de gestiones.
- Acciones individuales y masivas.

Las tablas deberán estar optimizadas para grandes cantidades de registros mediante paginación del lado del servidor, filtros eficientes y otras técnicas apropiadas.

Evitar exceso de elementos decorativos, ventanas emergentes innecesarias y procedimientos que requieran demasiados clics.

Utilizar componentes reutilizables y mantener consistencia visual en toda la aplicación.

Los colores y logotipos corporativos deberán incorporarse cuando sean proporcionados oficialmente. No inventar elementos de identidad corporativa.

## 12. Preparación para la transición de JIREH a ISP

JIREH será sustituido posteriormente por ISP.

JANTRAR deberá diseñarse de manera que el cambio del sistema de origen no implique reconstruir completamente la aplicación.

Separar la recepción y transformación de los datos externos de la lógica operativa interna.

Mantener identificadores internos y referencias externas independientes.

La migración deberá contemplar mecanismos de conciliación de registros que permitan relacionar las órdenes existentes con las provenientes de ISP, evitando duplicidades y pérdida de historial.

No asumir que ISP utilizará los mismos identificadores, estructuras de información o mecanismos de integración que JIREH.

## 13. Directrices para el desarrollo

Trabajar progresivamente y por módulos.

Antes de implementar funcionalidades:

1. Revisar el estado actual del repositorio.
2. Identificar la arquitectura existente.
3. Proponer la estructura funcional de la aplicación.
4. Presentar el modelo preliminar de datos.
5. Identificar dependencias y decisiones pendientes.
6. Elaborar un plan de implementación por etapas.
7. Solicitar validación antes de introducir decisiones estructurales o reglas de negocio no confirmadas.

No desarrollar todos los módulos simultáneamente.

No inventar procesos operativos, campos de JIREH, estados oficiales, reglas de asignación ni fórmulas de indicadores.

No presentar datos ficticios como información real. Si se requieren datos de prueba, identificarlos claramente como tales.

Evitar dependencias innecesarias, duplicidad de código y acoplamiento directo con el sistema de origen.

Cada módulo deberá contar con validaciones, manejo de errores, pruebas y documentación suficiente para su mantenimiento.

Mantener documentación técnica y funcional actualizada dentro del repositorio.

## 14. Primera instrucción de ejecución

Con base en esta definición funcional, analiza el repositorio actual de JANTRAR y elabora una propuesta de arquitectura, estructura de módulos, navegación, modelo preliminar de base de datos y plan de desarrollo.

Identifica claramente:

- Lo que ya se encuentra implementado.
- Lo que se requiere implementar.
- Las decisiones técnicas necesarias.
- Las reglas funcionales pendientes de validación.
- Los riesgos y dependencias.
- El orden recomendado de implementación.

No comiences una implementación masiva antes de presentar y validar la propuesta.

Actúa como arquitecto de software y desarrollador full stack, manteniendo un enfoque práctico, escalable y orientado a resolver las necesidades reales de MCT y ENSE.

---

## 15. Estado de Implementación en el Proyecto

**Migración vigente:** `0048_user_tab_orders.sql`

| Módulo / Requerimiento | Estado | Detalle de Implementación |
|---|---|---|
| **Ingestión Multifuente y Mapeador Dinámico Excel** | Completado | Carga de archivos Excel/CSV (hasta 150 MB) con previsualización/commit, detección flexible de encabezados (`Mapeo Dinámico de Columnas`) adaptable a `JIREH` e `ISP`, filtrado automático de órdenes no aplicables a ENSE y registro histórico de barridos por sistema origen (`import_batches`). |
| **Mesa de Control de Trabajo (OT)** | Completado | 6 pestañas operativas reordenables por usuario con persistencia automática (`Todas las órdenes`, `Abiertas`, `OT con técnicos`, `OT ejecutadas`, `Anuladas`, `Fuera de área ENSE`), búsqueda avanzada por alcance, prioridades operativas, semaforización SLA, ficha de información rediseñada, acciones masivas en lote, indicador visible de última actualización JIREH/ISP por archivo e historial inmutable por OT. |
| **Reglas Operativas, Garantías y Validaciones** | Completado | Cuotas diarias y bolsas exclusivas/mixtas por técnico y contratista (`daily_capacity`), auditoría y motor configurable de reglas de garantías (`0045`–`0047`), detección directa de tipo `Garantía de servicios`, alerta preventiva no bloqueante de OTs abiertas de días anteriores (`prior_open_orders_count`) al programar y auditoría de coincidencia/discrepancia entre técnico programado vs. técnico que liquidó en origen (`OT ejecutadas`). |
| **Concurrencia Optimista Multiusuario** | Completado | Control de versión optimista por registro (`work_orders.version` con trigger `trg_work_orders_bump_version` en migración `0043`) en programación/desasignación masiva, gestión individual (`update_order_mct_status`), bitácora, prioridades y exclusión ENSE (`HTTP 409 Conflict` con recarga automática de la versión vigente). |
| **Gobernanza, Catálogos e Integración** | Completado | Gestión de Bases, Contratistas, Técnicos, Categorías/Subcategorías, Prioridades, SLA, Homologación de Estados (`status_mappings`) y Colonias/Sucursales, con exclusión automática de colas administrativas de origen (`origin_admin_queue_patterns` — e.g. `MESA DE CONTROL`, `MCT CNB`) del mapeo de técnicos de campo. |
| **Dashboard Estadístico ENSE** | Completado | Vistas General, Tipos de Orden, Zonas/Bases, Productividad de Técnicos, Reincidencia y Garantías; filtros homogéneos Incluir/Excluir estilo SmartOLT; drilldown interactivo y fecha/hora visible del último corte por archivo. |
| **Monitoreo de Técnicos** | Completado | Seguimiento diario y en tiempo real de carga operativa por técnico, cuotas disponibles, historial de ruta y justificaciones operativas. |
| **Mapa de Cobertura Geográfica** | Completado | Visualización y edición de polígonos de sectores (soporte KML/GeoJSON e importación desde upload o `docs/COBERTURA MCT CABLENET.kml`) y georreferenciación de colonias homologadas. |
| **Niveles Modulares y Seguridad de Usuarios** | Completado | Autenticación, niveles de acceso modulares con permisos granulares por módulo (incluyendo dashboard, catálogos y eliminación de OT) y alcance de sistemas/bases, usuarios en mayúsculas alfabéticas y preferencias persistentes por usuario (temas visuales incluyendo **SmartOLT Claro/Oscuro** y orden de pestañas). |
| **Solicitudes Fuera de Área ENSE** | Completado | Flujo de solicitud con aprobación/rechazo por Supervisión para aislar órdenes ajenas a ENSE con trazabilidad completa, avisos de decisión y métricas aisladas de la operación ENSE. |
| **Logs de Actividad del Sistema** | Completado | Auditoría global consultable estilo SmartOLT para sesiones, importaciones y movimientos operativos con referencia de Código de Cliente y Ticket. |
| **Exportación y Reportes Operativos** | Pendiente (Última Fase) | Exportación a Excel/PDF y generación de reportes gerenciales para ENSE según [`solicitud-mensual-ense.md`](./solicitud-mensual-ense.md). |
