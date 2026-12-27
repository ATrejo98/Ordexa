use axum::http::StatusCode;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Executor, Postgres};
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, info};
use uuid::Uuid;

/// Extrae una referencia al pool de PostgreSQL o retorna `503 Service Unavailable` uniforme.
pub fn require_pool(pool: &Option<Arc<PgPool>>) -> Result<&Arc<PgPool>, (StatusCode, String)> {
    pool.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Base de datos no disponible".to_string(),
        )
    })
}

/// Valida y normaliza un color hexadecimal `#RRGGBB`, usando `default_hex` si viene vacío o inválido.
pub fn sanitize_hex_color(input: Option<&str>, default_hex: &str) -> String {
    let raw = input.unwrap_or(default_hex).trim();
    if raw.is_empty() {
        return default_hex.to_string();
    }
    let clean = raw.trim_start_matches('#');
    if clean.len() == 6 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", clean.to_uppercase())
    } else {
        default_hex.to_string()
    }
}

#[cfg(test)]
pub async fn try_connect_test_pool() -> Option<Arc<PgPool>> {
    dotenvy::dotenv().ok();
    let db_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()?;
    let pool = PgPoolOptions::new().max_connections(2).connect(&db_url).await.ok()?;
    Some(Arc::new(pool))
}

#[cfg(test)]
pub async fn create_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    create_pool_with_config(database_url, &crate::config::Config::from_env()).await
}

/// Crea el pool PostgreSQL aplicando los parámetros configurados (tamaño, timeouts y statement_timeout opcional).
pub async fn create_pool_with_config(
    database_url: &str,
    config: &crate::config::Config,
) -> Result<PgPool, sqlx::Error> {
    info!(
        max_connections = config.pg_pool_max_connections,
        min_connections = config.pg_pool_min_connections,
        acquire_timeout_secs = config.pg_pool_acquire_timeout_secs,
        idle_timeout_secs = config.pg_pool_idle_timeout_secs,
        max_lifetime_secs = config.pg_pool_max_lifetime_secs,
        statement_timeout_ms = config.pg_statement_timeout_ms,
        "Conectando a PostgreSQL..."
    );
    let stmt_ms = config.pg_statement_timeout_ms;
    let mut opts = PgPoolOptions::new()
        .max_connections(config.pg_pool_max_connections)
        .min_connections(config.pg_pool_min_connections)
        .acquire_timeout(Duration::from_secs(config.pg_pool_acquire_timeout_secs))
        .idle_timeout(Duration::from_secs(config.pg_pool_idle_timeout_secs))
        .max_lifetime(Duration::from_secs(config.pg_pool_max_lifetime_secs));

    if stmt_ms > 0 {
        opts = opts.after_connect(move |conn, _meta| {
            Box::pin(async move {
                sqlx::query("SELECT set_config('statement_timeout', $1, false)")
                    .bind(stmt_ms.to_string())
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        });
    }

    let pool = opts.connect(database_url).await?;

    info!("Conexión a PostgreSQL establecida exitosamente.");
    Ok(pool)
}

static EMBEDDED_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    info!("Ejecutando migraciones de base de datos...");
    EMBEDDED_MIGRATOR.run(pool).await?;
    info!("Migraciones ejecutadas exitosamente.");
    Ok(())
}

#[cfg(test)]
pub async fn run_migrations_up_to(
    pool: &PgPool,
    max_version: i64,
) -> Result<(), sqlx::migrate::MigrateError> {
    let filtered = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(
            EMBEDDED_MIGRATOR
                .iter()
                .filter(|m| m.version <= max_version)
                .cloned()
                .collect(),
        ),
        ignore_missing: EMBEDDED_MIGRATOR.ignore_missing,
        locking: EMBEDDED_MIGRATOR.locking,
        no_tx: EMBEDDED_MIGRATOR.no_tx,
    };
    filtered.run(pool).await
}

/// Verifica en modo solo lectura que el esquema contenga exactamente las migraciones
/// esperadas cuando `RUN_MIGRATIONS_ON_STARTUP=false`, evitando arrancar silenciosamente
/// con migraciones pendientes, incompletas o incompatibles.
pub async fn verify_migrations_applied(pool: &PgPool) -> Result<(), String> {
    let table_exists: bool = sqlx::query_scalar(
        "SELECT to_regclass('public._sqlx_migrations') IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| format!("No se pudo verificar la existencia de public._sqlx_migrations: {}", e))?;

    if !table_exists {
        return Err(
            "Base de datos sin inicializar (falta public._sqlx_migrations). Ejecuta `backend --migrate-only` con MIGRATION_DATABASE_URL antes de iniciar."
                .to_string(),
        );
    }

    let rows: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as(
        "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("No se pudo leer public._sqlx_migrations: {}", e))?;

    if let Some((dirty_ver, _, _)) = rows.iter().find(|(_, _, ok)| !ok) {
        return Err(format!(
            "Migración incompleta o fallida detectada en _sqlx_migrations (v{}). Corrige el esquema antes de operar.",
            dirty_ver
        ));
    }

    let applied: std::collections::HashMap<i64, Vec<u8>> = rows
        .into_iter()
        .map(|(ver, checksum, _)| (ver, checksum))
        .collect();

    let mut expected_versions = std::collections::HashSet::new();
    for mig in EMBEDDED_MIGRATOR.iter() {
        if !mig.migration_type.is_up_migration() {
            continue;
        }
        expected_versions.insert(mig.version);
        match applied.get(&mig.version) {
            None => {
                return Err(format!(
                    "Base de datos incompatible o desactualizada: falta aplicar la migración v{} ({}). Ejecuta `backend --migrate-only` con MIGRATION_DATABASE_URL antes de iniciar.",
                    mig.version, mig.description
                ));
            }
            Some(db_checksum) if db_checksum.as_slice() != mig.checksum.as_ref() => {
                return Err(format!(
                    "Migración incompatible en v{} ({}): el checksum en _sqlx_migrations difiere del compilado en este binario.",
                    mig.version, mig.description
                ));
            }
            _ => {}
        }
    }

    for db_ver in applied.keys() {
        if !expected_versions.contains(db_ver) {
            return Err(format!(
                "Base de datos incompatible: contiene la migración v{} no reconocida por esta versión del binario.",
                db_ver
            ));
        }
    }

    info!(
        applied_migrations = expected_versions.len(),
        "Esquema y migraciones verificados en modo solo lectura (RUN_MIGRATIONS_ON_STARTUP=false)."
    );
    Ok(())
}

/// Sincroniza `resolved_tab` en `work_orders` cuando cambia un mapeo de estado o estado JANTRAR.
pub async fn sync_resolved_tabs_all<'e, E>(executor: E) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        UPDATE work_orders wo
        SET resolved_tab = sub.new_tab
        FROM (
            SELECT
                w.id,
                COALESCE(
                    COALESCE(jos.target_tab, esm.operational_category),
                    CASE
                        WHEN UPPER(COALESCE(w.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') THEN 'EJECUTADA'
                        WHEN UPPER(COALESCE(w.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO') THEN 'ANULADA'
                        ELSE 'ABIERTA'
                    END
                ) AS new_tab
            FROM work_orders w
            LEFT JOIN external_status_mappings esm
                ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(w.source_system, 'JIREH_SPS')))
               AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(w.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        ) sub
        WHERE wo.id = sub.id
          AND wo.resolved_tab IS DISTINCT FROM sub.new_tab
        "#,
    )
    .execute(executor)
    .await
    .map_err(|e| {
        error!(error = ?e, "Error sincronizando resolved_tab en work_orders");
        crate::errors::db_err("sync_resolved_tabs_all", e)
    })?;
    Ok(())
}

/// Sincroniza `resolved_category` cuando cambia la categoría de un tipo de orden.
pub async fn sync_resolved_category_for_order_type<'e, E>(
    executor: E,
    order_type_name: &str,
    new_category: Option<&str>,
) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    let clean_cat = new_category
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());
    sqlx::query(
        r#"
        UPDATE work_orders
        SET resolved_category = $1
        WHERE UPPER(TRIM(order_type)) = UPPER(TRIM($2))
          AND resolved_category IS DISTINCT FROM $1
        "#,
    )
    .bind(&clean_cat)
    .bind(order_type_name)
    .execute(executor)
    .await
    .map_err(|e| {
        error!(order_type = %order_type_name, error = ?e, "Error sincronizando resolved_category en work_orders");
        crate::errors::db_err("sync_resolved_category_for_order_type", e)
    })?;
    Ok(())
}

/// Sincroniza `resolved_jireh_tech_id` cuando se vincula o desvincula un técnico de origen.
pub async fn sync_resolved_jireh_tech<'e, E>(
    executor: E,
    jireh_tech_name: &str,
    technician_id: Option<Uuid>,
) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        UPDATE work_orders
        SET resolved_jireh_tech_id = $1
        WHERE UPPER(TRIM(jireh_official_tech)) = UPPER(TRIM($2))
          AND resolved_jireh_tech_id IS DISTINCT FROM $1
        "#,
    )
    .bind(technician_id)
    .bind(jireh_tech_name)
    .execute(executor)
    .await
    .map_err(|e| {
        error!(jireh_tech_name = %jireh_tech_name, error = ?e, "Error sincronizando resolved_jireh_tech_id en work_orders");
        crate::errors::db_err("sync_resolved_jireh_tech", e)
    })?;
    Ok(())
}

/// Sincroniza `resolved_category` en todas las órdenes desde `order_type_configs`.
pub async fn sync_resolved_categories_all<'e, E>(executor: E) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        UPDATE work_orders wo
        SET resolved_category = sub.new_cat
        FROM (
            SELECT
                w.id,
                (
                    SELECT NULLIF(UPPER(TRIM(otc.operation_category)), '')
                    FROM order_type_configs otc
                    WHERE UPPER(TRIM(otc.name)) = UPPER(TRIM(w.order_type))
                    LIMIT 1
                ) AS new_cat
            FROM work_orders w
        ) sub
        WHERE wo.id = sub.id
          AND wo.resolved_category IS DISTINCT FROM sub.new_cat
        "#,
    )
    .execute(executor)
    .await
    .map_err(|e| {
        error!(error = ?e, "Error sincronizando resolved_category global en work_orders");
        crate::errors::db_err("sync_resolved_categories_all", e)
    })?;
    Ok(())
}

/// Sincroniza `resolved_jireh_tech_id` en todas las órdenes desde `jireh_technician_mappings`.
pub async fn sync_resolved_jireh_techs_all<'e, E>(executor: E) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        UPDATE work_orders wo
        SET resolved_jireh_tech_id = sub.new_tid
        FROM (
            SELECT
                w.id,
                (
                    SELECT jtm.technician_id
                    FROM jireh_technician_mappings jtm
                    WHERE UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(w.jireh_official_tech))
                    LIMIT 1
                ) AS new_tid
            FROM work_orders w
        ) sub
        WHERE wo.id = sub.id
          AND wo.resolved_jireh_tech_id IS DISTINCT FROM sub.new_tid
        "#,
    )
    .execute(executor)
    .await
    .map_err(|e| {
        error!(error = ?e, "Error sincronizando resolved_jireh_tech_id global en work_orders");
        crate::errors::db_err("sync_resolved_jireh_techs_all", e)
    })?;
    Ok(())
}

/// Sincroniza `resolved_sector_id` y `sectorization` en todas las órdenes desde `jireh_colonia_sectors` y `sectors`.
pub async fn sync_resolved_sectors_all<'e, E>(executor: E) -> Result<(), (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        UPDATE work_orders wo
        SET
            resolved_sector_id = sub.new_sector_id,
            sectorization = COALESCE(sub.new_sector_name, wo.sectorization)
        FROM (
            SELECT
                w.id,
                COALESCE(
                    (
                        SELECT jcs.sector_id
                        FROM jireh_colonia_sectors jcs
                        WHERE NULLIF(TRIM(w.colonia), '') IS NOT NULL
                          AND UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(w.colonia))
                        LIMIT 1
                    ),
                    (
                        SELECT s.id
                        FROM sectors s
                        WHERE NULLIF(TRIM(w.sectorization), '') IS NOT NULL
                          AND UPPER(TRIM(s.name)) = UPPER(TRIM(w.sectorization))
                        LIMIT 1
                    )
                ) AS new_sector_id,
                (
                    SELECT s2.name
                    FROM jireh_colonia_sectors jcs
                    JOIN sectors s2 ON s2.id = jcs.sector_id
                    WHERE NULLIF(TRIM(w.colonia), '') IS NOT NULL
                      AND UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(w.colonia))
                    LIMIT 1
                ) AS new_sector_name
            FROM work_orders w
        ) sub
        WHERE wo.id = sub.id
          AND (
              wo.resolved_sector_id IS DISTINCT FROM sub.new_sector_id
              OR (sub.new_sector_name IS NOT NULL AND wo.sectorization IS DISTINCT FROM sub.new_sector_name)
          )
        "#,
    )
    .execute(executor)
    .await
    .map_err(|e| {
        error!(error = ?e, "Error sincronizando resolved_sector_id global en work_orders");
        crate::errors::db_err("sync_resolved_sectors_all", e)
    })?;
    Ok(())
}

/// Escapa caracteres comodín de PostgreSQL `LIKE`/`ILIKE` (`\`, `%`, `_`) para búsquedas literales seguras.
pub fn escape_ilike_pattern(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Valida y normaliza fechas YYYY-MM-DD y meses YYYY-MM sin permitir texto arbitrario en SQL.
pub fn parse_strict_iso_date(raw: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()
}

pub fn parse_strict_year_month(raw: &str) -> Option<(chrono::NaiveDate, chrono::NaiveDate)> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 2 || parts[0].len() != 4 || parts[1].len() != 2 {
        return None;
    }
    let year: i32 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let start = chrono::NaiveDate::from_ymd_opt(year, month, 1)?;
    let next_month = if month == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    Some((start, next_month))
}

#[derive(Clone, Debug)]
pub enum DynBindVal {
    Text(String),
    TextVec(Vec<String>),
    Uuid(Uuid),
    UuidVec(Vec<Uuid>),
    I32Vec(Vec<i32>),
    I64(i64),
    Date(chrono::NaiveDate),
    DateTimeUtc(chrono::DateTime<chrono::Utc>),
}

#[derive(Clone, Debug)]
pub struct DynBindList {
    next_idx: usize,
    values: Vec<DynBindVal>,
}

impl DynBindList {
    pub fn starting_at(start_idx: usize) -> Self {
        Self {
            next_idx: start_idx,
            values: Vec::new(),
        }
    }

    pub fn push_text(&mut self, val: String) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::Text(val));
        ph
    }

    pub fn push_text_vec(&mut self, vals: Vec<String>) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::TextVec(vals));
        ph
    }

    pub fn push_uuid(&mut self, val: Uuid) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::Uuid(val));
        ph
    }

    pub fn push_uuid_vec(&mut self, vals: Vec<Uuid>) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::UuidVec(vals));
        ph
    }

    pub fn push_i32_vec(&mut self, vals: Vec<i32>) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::I32Vec(vals));
        ph
    }

    pub fn push_i64(&mut self, val: i64) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::I64(val));
        ph
    }

    pub fn push_date(&mut self, val: chrono::NaiveDate) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::Date(val));
        ph
    }

    pub fn push_timestamptz(&mut self, val: chrono::DateTime<chrono::Utc>) -> String {
        let ph = format!("${}", self.next_idx);
        self.next_idx += 1;
        self.values.push(DynBindVal::DateTimeUtc(val));
        ph
    }

    pub fn values(&self) -> &[DynBindVal] {
        &self.values
    }
}

pub fn apply_dyn_binds_scalar<'q, O>(
    mut q: sqlx::query::QueryScalar<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments>,
    binds: &'q [DynBindVal],
) -> sqlx::query::QueryScalar<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments> {
    for val in binds {
        q = match val {
            DynBindVal::Text(s) => q.bind(s.as_str()),
            DynBindVal::TextVec(v) => q.bind(v.as_slice()),
            DynBindVal::Uuid(u) => q.bind(*u),
            DynBindVal::UuidVec(v) => q.bind(v.as_slice()),
            DynBindVal::I32Vec(v) => q.bind(v.as_slice()),
            DynBindVal::I64(n) => q.bind(*n),
            DynBindVal::Date(d) => q.bind(*d),
            DynBindVal::DateTimeUtc(dt) => q.bind(*dt),
        };
    }
    q
}

pub fn apply_dyn_binds_as<'q, O>(
    mut q: sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments>,
    binds: &'q [DynBindVal],
) -> sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments> {
    for val in binds {
        q = match val {
            DynBindVal::Text(s) => q.bind(s.as_str()),
            DynBindVal::TextVec(v) => q.bind(v.as_slice()),
            DynBindVal::Uuid(u) => q.bind(*u),
            DynBindVal::UuidVec(v) => q.bind(v.as_slice()),
            DynBindVal::I32Vec(v) => q.bind(v.as_slice()),
            DynBindVal::I64(n) => q.bind(*n),
            DynBindVal::Date(d) => q.bind(*d),
            DynBindVal::DateTimeUtc(dt) => q.bind(*dt),
        };
    }
    q
}

/// Patrones activos de colas administrativas en origen precargados por solicitud HTTP.
#[derive(Debug, Clone, Default)]
pub struct AdminOriginPatterns {
    pub exact: Vec<String>,
    pub prefix_like: Vec<String>,
    pub contains: Vec<String>,
}

impl AdminOriginPatterns {
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.prefix_like.is_empty() && self.contains.is_empty()
    }
}

/// Carga los nombres normalizados (`UPPER(TRIM(name))`) de tipos de orden marcados con
/// `is_ense_applicable = FALSE` reutilizando cualquier ejecutor o transacción PostgreSQL abierta.
pub async fn load_non_ense_order_types_on<'e, E>(
    executor: E,
) -> Result<Vec<String>, (StatusCode, String)>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query_scalar::<_, String>(
        r#"
        SELECT DISTINCT UPPER(TRIM(name))
        FROM order_type_configs
        WHERE is_ense_applicable = FALSE
        "#,
    )
    .fetch_all(executor)
    .await
    .map_err(|e| crate::errors::db_err("load_non_ense_order_types", e))
}

/// Carga los nombres normalizados (`UPPER(TRIM(name))`) de tipos de orden marcados con `is_ense_applicable = FALSE`.
pub async fn load_non_ense_order_types(pool: &PgPool) -> Result<Vec<String>, (StatusCode, String)> {
    load_non_ense_order_types_on(pool).await
}

/// Construye un filtro SQL NULL-safe equivalente a `NOT EXISTS (SELECT 1 FROM order_type_configs ... WHERE is_ense_applicable = FALSE)`.
pub fn build_ense_catalog_clause(
    non_ense_order_types: Vec<String>,
    binds: &mut DynBindList,
    col_expr: &str,
) -> String {
    if non_ense_order_types.is_empty() {
        return String::new();
    }
    let ph = binds.push_text_vec(non_ense_order_types);
    format!(
        "AND ({col} IS NULL OR NOT (UPPER(TRIM({col})) = ANY({ph}::text[])))",
        col = col_expr,
        ph = ph
    )
}

/// Precarga patrones activos de `origin_admin_queue_patterns` para evitar llamadas PL/pgSQL por fila.
pub async fn load_admin_origin_patterns(pool: &PgPool) -> Result<AdminOriginPatterns, (StatusCode, String)> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT UPPER(TRIM(pattern)), match_mode
        FROM origin_admin_queue_patterns
        WHERE is_active = TRUE
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err("load_admin_origin_patterns", e))?;

    let mut out = AdminOriginPatterns::default();
    for (pat, mode) in rows {
        match mode.as_str() {
            "EXACT" => out.exact.push(pat),
            "PREFIX" => out.prefix_like.push(format!("{}%", pat)),
            "CONTAINS" => out.contains.push(pat),
            _ => {}
        }
    }
    Ok(out)
}

/// Construye una expresión SQL booleana estricta equivalente a `COALESCE(is_administrative_origin_tech(col_expr), FALSE)`.
/// Nota: los placeholders `$k` agregados a `binds` permiten reutilizar la cadena resultante múltiples veces en la misma consulta.
pub fn build_admin_origin_predicate_sql(
    patterns: &AdminOriginPatterns,
    binds: &mut DynBindList,
    col_expr: &str,
) -> String {
    if patterns.is_empty() {
        return "FALSE".to_string();
    }

    let norm_expr = format!("UPPER(TRIM({}))", col_expr);
    let mut or_parts: Vec<String> = Vec::new();

    if !patterns.exact.is_empty() {
        let ph = binds.push_text_vec(patterns.exact.clone());
        or_parts.push(format!("({} = ANY({}::text[]))", norm_expr, ph));
    }
    if !patterns.prefix_like.is_empty() {
        let ph = binds.push_text_vec(patterns.prefix_like.clone());
        or_parts.push(format!("({} LIKE ANY({}::text[]))", norm_expr, ph));
    }
    if !patterns.contains.is_empty() {
        if patterns.contains.len() <= 24 {
            for pat in &patterns.contains {
                let ph = binds.push_text(pat.clone());
                or_parts.push(format!("(POSITION({}::text IN {}) > 0)", ph, norm_expr));
            }
        } else {
            let ph = binds.push_text_vec(patterns.contains.clone());
            or_parts.push(format!(
                "EXISTS (SELECT 1 FROM unnest({}::text[]) cp WHERE POSITION(cp IN {}) > 0)",
                ph, norm_expr
            ));
        }
    }

    if or_parts.is_empty() {
        "FALSE".to_string()
    } else {
        format!(
            "(NULLIF(TRIM(COALESCE({}, '')), '') IS NOT NULL AND ({}))",
            col_expr,
            or_parts.join(" OR ")
        )
    }
}

