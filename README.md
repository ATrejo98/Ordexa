<div align="center">

# ORDEXA

**by JANTRAR**

### Plataforma integral de gestión de órdenes de trabajo y operaciones en campo

![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust)
![Svelte](https://img.shields.io/badge/Svelte-FF3E00?style=flat-square&logo=svelte&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-3178C6?style=flat-square&logo=typescript&logoColor=white)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL-4169E1?style=flat-square&logo=postgresql&logoColor=white)
![Tailwind CSS](https://img.shields.io/badge/Tailwind_CSS-06B6D4?style=flat-square&logo=tailwindcss&logoColor=white)
![Leaflet](https://img.shields.io/badge/Leaflet-199900?style=flat-square&logo=leaflet&logoColor=white)

*Cada orden. Cada recurso. Una sola plataforma.*

</div>

---

## Acerca de Ordexa

Ordexa es una plataforma multiusuario diseñada para centralizar
la gestión de órdenes de trabajo, optimizar la planificación de
recursos y facilitar el seguimiento y control de las operaciones
en tiempo real.

Nace con el propósito de transformar procesos manuales y
fragmentados en una gestión integrada, organizada, eficiente
y trazable, adaptable a diferentes estructuras organizacionales
y modelos operativos.

## Flujo operativo

```mermaid
flowchart LR
    A["Fuentes de información<br/>Excel · CSV"]
    B["Procesamiento de datos<br/>Validación y normalización"]
    C["Gestión de órdenes<br/>Estados y prioridades"]
    D["Planificación y despacho<br/>Recursos y capacidad"]
    E["Seguimiento operativo<br/>Avances y cierre"]
    F["Auditoría y trazabilidad<br/>Historial y control"]

    A --> B --> C --> D --> E --> F
```

## Capacidades principales

| Módulo | Descripción |
|---|---|
| **Integración de información** | Importación de archivos desde múltiples fuentes, reconocimiento de formatos y mapeo dinámico de datos. |
| **Gestión de órdenes de trabajo** | Entorno centralizado para administrar órdenes, estados, prioridades y tiempos de atención. |
| **Planificación y despacho** | Programación, distribución y asignación de órdenes según la disponibilidad de recursos operativos. |
| **Capacidad operativa** | Administración de cuotas, disponibilidad y distribución de carga de trabajo entre recursos internos y externos. |
| **Seguimiento operativo** | Consulta de avances, pendientes, incidencias y resultados de las órdenes de trabajo. |
| **Garantías y recurrencias** | Clasificación y seguimiento de garantías mediante reglas configurables e identificación de casos recurrentes. |
| **Gestión geográfica** | Visualización y administración de zonas de cobertura mediante herramientas cartográficas y formatos geoespaciales. |
| **Auditoría y trazabilidad** | Registro de actividades, modificaciones e historial de las operaciones. |
| **Seguridad y acceso** | Administración de usuarios, roles, permisos y ámbitos de acceso a la información. |
| **Personalización** | Configuración de vistas, preferencias y apariencia del entorno de trabajo por usuario. |

## Arquitectura

```mermaid
flowchart LR
    A["Fuentes de datos"] --> B["Procesamiento e integración"]
    B --> C["API · Rust"]
    C <--> D[("PostgreSQL")]
    C <--> E["Interfaz web · Svelte"]
    E <--> F["Usuarios"]
```

Ordexa cuenta con una arquitectura modular que separa
el procesamiento de información, la lógica operativa,
el almacenamiento de datos y la experiencia de usuario.

## Principios del proyecto

- **Centralización:** consolidar la información en un único entorno.
- **Eficiencia:** reducir la dependencia de procesos manuales.
- **Adaptabilidad:** responder a diferentes necesidades operativas.
- **Trazabilidad:** mantener un historial de las operaciones.
- **Seguridad:** proteger la información y controlar su acceso.
- **Escalabilidad:** facilitar la evolución continua de la plataforma.

## Propósito

Simplificar la complejidad de las operaciones mediante
tecnología que conecte personas, recursos e información,
facilitando la coordinación del trabajo y la toma de decisiones.

---

<div align="center">

### JANTRAR

*Desarrollo de soluciones tecnológicas.*

Ordexa es un proyecto creado y desarrollado por

**Juan Ángel Trejo**

Honduras · 2026

</div>