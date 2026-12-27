use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, StatusCode},
    response::Response,
    Extension, Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_governance_admin, AuthenticatedUser};
use crate::models::{ActiveBrandingResponse, BrandLogoSummary, BrandLogosGalleryResponse};
use crate::services::png_validator::{
    validate_png_dimensions, BRAND_LOGO_MAX_BYTES, BRAND_LOGO_PWA_192_DIM, BRAND_LOGO_REQUIRED_DIM,
};

const DEFAULT_VERSION_TAG: &str = "ordexa-default-v1";
const MAX_SAVED_BRAND_LOGOS: i64 = 20;
const BRAND_LOGO_ADVISORY_LOCK_KEY: i64 = 4815162342;

const DEFAULT_ORDEXA_192_PNG: &[u8] = include_bytes!("../../assets/ordexa-icon-192.png");
const DEFAULT_ORDEXA_512_PNG: &[u8] = include_bytes!("../../assets/ordexa-icon-512.png");
const DEFAULT_ORDEXA_MASKABLE_512_PNG: &[u8] =
    include_bytes!("../../assets/ordexa-icon-maskable-512.png");

#[derive(Debug, Deserialize, Default)]
pub struct BrandingIconQuery {
    pub v: Option<String>,
}

#[derive(sqlx::FromRow)]
struct BrandLogoRow {
    id: Uuid,
    name: String,
    mime_type: String,
    width_px: i32,
    height_px: i32,
    file_size_bytes: i32,
    sha256_hex: String,
    is_active: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct ActiveBrandMetaRow {
    id: Uuid,
    name: String,
    sha256_hex: String,
    has_192: bool,
}

#[derive(sqlx::FromRow)]
struct ActiveBrandIconRow {
    sha256_hex: String,
    image_data: Vec<u8>,
    icon_192_data: Option<Vec<u8>>,
    icon_maskable_512_data: Option<Vec<u8>>,
}

fn require_governance_read(auth_user: &AuthenticatedUser) -> Result<(), (StatusCode, String)> {
    require_any_perm(
        auth_user,
        &["can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar la configuración de marca y logos.",
    )
}

fn short_version_tag(sha256_hex: &str) -> String {
    sha256_hex.chars().take(16).collect()
}

fn build_active_branding_response(active: Option<&ActiveBrandMetaRow>) -> ActiveBrandingResponse {
    match active {
        Some(row) => {
            let v = short_version_tag(&row.sha256_hex);
            ActiveBrandingResponse {
                app_name: "ORDEXA".to_string(),
                brand_name: "JANTRAR".to_string(),
                subtitle: "by JANTRAR".to_string(),
                has_custom_logo: true,
                version_tag: v.clone(),
                active_logo_id: Some(row.id),
                active_logo_name: Some(row.name.clone()),
                corner_url: format!("/api/branding/icon/corner.png?v={}", v),
                tab_icon_url: format!("/api/branding/icon/tab.png?v={}", v),
                pwa_192_url: format!("/api/branding/icon/192.png?v={}", v),
                pwa_512_url: format!("/api/branding/icon/512.png?v={}", v),
                pwa_maskable_512_url: format!("/api/branding/icon/maskable-512.png?v={}", v),
                manifest_url: format!("/manifest.webmanifest?v={}", v),
            }
        }
        None => ActiveBrandingResponse {
            app_name: "ORDEXA".to_string(),
            brand_name: "JANTRAR".to_string(),
            subtitle: "by JANTRAR".to_string(),
            has_custom_logo: false,
            version_tag: DEFAULT_VERSION_TAG.to_string(),
            active_logo_id: None,
            active_logo_name: None,
            corner_url: format!("/api/branding/icon/corner.png?v={}", DEFAULT_VERSION_TAG),
            tab_icon_url: format!("/api/branding/icon/tab.png?v={}", DEFAULT_VERSION_TAG),
            pwa_192_url: format!("/api/branding/icon/192.png?v={}", DEFAULT_VERSION_TAG),
            pwa_512_url: format!("/api/branding/icon/512.png?v={}", DEFAULT_VERSION_TAG),
            pwa_maskable_512_url: format!(
                "/api/branding/icon/maskable-512.png?v={}",
                DEFAULT_VERSION_TAG
            ),
            manifest_url: format!("/manifest.webmanifest?v={}", DEFAULT_VERSION_TAG),
        },
    }
}

async fn fetch_active_meta<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
) -> Result<Option<ActiveBrandMetaRow>, (StatusCode, String)> {
    sqlx::query_as::<_, ActiveBrandMetaRow>(
        r#"
        SELECT id, name, sha256_hex, (icon_192_data IS NOT NULL) AS has_192
        FROM brand_logos
        WHERE is_active = TRUE
        LIMIT 1
        "#,
    )
    .fetch_optional(exec)
    .await
    .map_err(|e| crate::errors::db_err("fetch_active_brand_meta", e))
}

async fn build_gallery_response(
    conn: &mut sqlx::PgConnection,
) -> Result<BrandLogosGalleryResponse, (StatusCode, String)> {
    let rows = sqlx::query_as::<_, BrandLogoRow>(
        r#"
        SELECT id, name, mime_type, width_px, height_px, file_size_bytes,
               sha256_hex, is_active, created_at, updated_at
        FROM brand_logos
        ORDER BY is_active DESC, created_at DESC
        "#,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("list_brand_logos", e))?;

    let active_meta = fetch_active_meta(&mut *conn).await?;
    let active_branding = build_active_branding_response(active_meta.as_ref());

    let logos = rows
        .into_iter()
        .map(|r| {
            let v = short_version_tag(&r.sha256_hex);
            BrandLogoSummary {
                preview_url: format!("/api/branding/logos/{}/image?v={}", r.id, v),
                id: r.id,
                name: r.name,
                mime_type: r.mime_type,
                width_px: r.width_px,
                height_px: r.height_px,
                file_size_bytes: r.file_size_bytes,
                sha256_hex: r.sha256_hex,
                is_active: r.is_active,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect();

    Ok(BrandLogosGalleryResponse {
        required_format: "PNG".to_string(),
        required_width_px: BRAND_LOGO_REQUIRED_DIM as i32,
        required_height_px: BRAND_LOGO_REQUIRED_DIM as i32,
        max_size_bytes: BRAND_LOGO_MAX_BYTES as i32,
        max_saved_logos: MAX_SAVED_BRAND_LOGOS,
        active_branding,
        logos,
    })
}

fn png_response(bytes: Vec<u8>, cache_control: &'static str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, cache_control)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub async fn get_active_branding(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<( [(header::HeaderName, &'static str); 1], Json<ActiveBrandingResponse> ), (StatusCode, String)> {
    let active = if let Some(pool) = pool.as_ref() {
        fetch_active_meta(pool.as_ref()).await?
    } else {
        None
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")],
        Json(build_active_branding_response(active.as_ref())),
    ))
}

pub async fn get_branding_manifest(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Response, (StatusCode, String)> {
    let active = if let Some(pool) = pool.as_ref() {
        fetch_active_meta(pool.as_ref()).await?
    } else {
        None
    };
    let branding = build_active_branding_response(active.as_ref());
    let has_192 = active.as_ref().map(|a| a.has_192).unwrap_or(true);

    let mut icons = Vec::new();
    if has_192 {
        icons.push(serde_json::json!({
            "src": branding.pwa_192_url,
            "sizes": "192x192",
            "type": "image/png",
            "purpose": "any"
        }));
    }
    icons.push(serde_json::json!({
        "src": branding.pwa_512_url,
        "sizes": "512x512",
        "type": "image/png",
        "purpose": "any"
    }));
    icons.push(serde_json::json!({
        "src": branding.pwa_maskable_512_url,
        "sizes": "512x512",
        "type": "image/png",
        "purpose": "maskable"
    }));

    let manifest = serde_json::json!({
        "id": "/",
        "name": "ORDEXA · Control Operativo OT",
        "short_name": "ORDEXA",
        "description": "Plataforma integral de gestión de órdenes de trabajo, planificación y control operativo — by JANTRAR.",
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "orientation": "any",
        "background_color": "#060a14",
        "theme_color": "#060a14",
        "lang": "es-HN",
        "icons": icons,
    });

    let body = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| crate::errors::internal_err("get_branding_manifest serialize", e))?;

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/manifest+json; charset=utf-8")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty())))
}

pub async fn get_branding_icon(
    State(pool): State<Option<Arc<PgPool>>>,
    Path(variant): Path<String>,
    Query(query): Query<BrandingIconQuery>,
) -> Result<Response, (StatusCode, String)> {
    let variant_clean = variant.trim();
    if !matches!(
        variant_clean,
        "tab.png" | "corner.png" | "192.png" | "512.png" | "maskable-512.png"
    ) {
        return Err((
            StatusCode::NOT_FOUND,
            "Variante de ícono no encontrada.".to_string(),
        ));
    }

    let active_icon = if let Some(pool) = pool.as_ref() {
        sqlx::query_as::<_, ActiveBrandIconRow>(
            r#"
            SELECT sha256_hex, image_data, icon_192_data, icon_maskable_512_data
            FROM brand_logos
            WHERE is_active = TRUE
            LIMIT 1
            "#,
        )
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("get_branding_icon", e))?
    } else {
        None
    };

    let (bytes, current_v) = match active_icon {
        Some(row) => {
            let v = short_version_tag(&row.sha256_hex);
            let data = match variant_clean {
                "192.png" | "tab.png" | "corner.png" => {
                    row.icon_192_data.unwrap_or(row.image_data)
                }
                "maskable-512.png" => row.icon_maskable_512_data.unwrap_or(row.image_data),
                _ => row.image_data,
            };
            (data, v)
        }
        None => {
            let data = match variant_clean {
                "192.png" | "tab.png" | "corner.png" => DEFAULT_ORDEXA_192_PNG.to_vec(),
                "maskable-512.png" => DEFAULT_ORDEXA_MASKABLE_512_PNG.to_vec(),
                _ => DEFAULT_ORDEXA_512_PNG.to_vec(),
            };
            (data, DEFAULT_VERSION_TAG.to_string())
        }
    };

    let cache_control = if query.v.as_deref() == Some(current_v.as_str()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-store, no-cache, must-revalidate"
    };

    Ok(png_response(bytes, cache_control))
}

pub async fn list_brand_logos(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<BrandLogosGalleryResponse>, (StatusCode, String)> {
    require_governance_read(&auth_user)?;
    let pool = crate::db::require_pool(&pool)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| crate::errors::db_err("list_brand_logos acquire", e))?;
    let res = build_gallery_response(&mut conn).await?;
    Ok(Json(res))
}

pub async fn get_brand_logo_preview_image(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Response, (StatusCode, String)> {
    require_governance_read(&auth_user)?;
    let pool = crate::db::require_pool(&pool)?;

    let bytes: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT COALESCE(icon_192_data, image_data) FROM brand_logos WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_brand_logo_preview_image", e))?;

    let Some(bytes) = bytes else {
        return Err((StatusCode::NOT_FOUND, "Logo no encontrado.".to_string()));
    };

    Ok(png_response(bytes, "private, max-age=3600"))
}

pub async fn upload_brand_logo(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<BrandLogosGalleryResponse>), (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para subir logos personalizados en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut logo_name: Option<String> = None;
    let mut activate_now = true;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_name_hint: Option<String> = None;
    let mut icon_192_bytes: Option<Vec<u8>> = None;
    let mut icon_maskable_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        crate::errors::bad_request_err(
            "upload_brand_logo multipart",
            "Formato multipart inválido al subir el logo.",
            e,
        )
    })? {
        let field_name = field.name().unwrap_or_default().to_string();
        match field_name.as_str() {
            "name" => {
                let raw = field.text().await.map_err(|e| {
                    crate::errors::bad_request_err("upload_brand_logo name", "Nombre inválido.", e)
                })?;
                logo_name = Some(raw);
            }
            "activate_now" => {
                let raw = field.text().await.map_err(|e| {
                    crate::errors::bad_request_err(
                        "upload_brand_logo activate_now",
                        "Parámetro activate_now inválido.",
                        e,
                    )
                })?;
                activate_now = matches!(
                    raw.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "si"
                );
            }
            "file" => {
                if let Some(fname) = field.file_name() {
                    let clean_name = fname.trim();
                    if !clean_name.to_ascii_lowercase().ends_with(".png") {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            "Formato no permitido: selecciona únicamente una imagen .png."
                                .to_string(),
                        ));
                    }
                    file_name_hint = Some(clean_name.to_string());
                }
                let data = field.bytes().await.map_err(|e| {
                    crate::errors::bad_request_err(
                        "upload_brand_logo file",
                        "No se pudo leer el archivo del logo (máximo 2 MB).",
                        e,
                    )
                })?;
                file_bytes = Some(data.to_vec());
            }
            "icon_192" => {
                let data = field.bytes().await.map_err(|e| {
                    crate::errors::bad_request_err(
                        "upload_brand_logo icon_192",
                        "No se pudo leer la variante 192×192.",
                        e,
                    )
                })?;
                if !data.is_empty() {
                    icon_192_bytes = Some(data.to_vec());
                }
            }
            "icon_maskable_512" => {
                let data = field.bytes().await.map_err(|e| {
                    crate::errors::bad_request_err(
                        "upload_brand_logo icon_maskable_512",
                        "No se pudo leer la variante maskable 512×512.",
                        e,
                    )
                })?;
                if !data.is_empty() {
                    icon_maskable_bytes = Some(data.to_vec());
                }
            }
            _ => {}
        }
    }

    let raw_bytes = file_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Debes seleccionar una imagen PNG de exactamente 512 × 512 px.".to_string(),
        )
    })?;

    let validated_main = validate_png_dimensions(
        &raw_bytes,
        BRAND_LOGO_REQUIRED_DIM,
        BRAND_LOGO_REQUIRED_DIM,
        "logo principal",
    )?;

    if let Some(ref b192) = icon_192_bytes {
        validate_png_dimensions(
            b192,
            BRAND_LOGO_PWA_192_DIM,
            BRAND_LOGO_PWA_192_DIM,
            "ícono PWA 192×192",
        )?;
    }

    if let Some(ref bmask) = icon_maskable_bytes {
        validate_png_dimensions(
            bmask,
            BRAND_LOGO_REQUIRED_DIM,
            BRAND_LOGO_REQUIRED_DIM,
            "ícono maskable 512×512",
        )?;
    }

    let clean_name = logo_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            file_name_hint.as_deref().map(|f| {
                f.strip_suffix(".png")
                    .or_else(|| f.strip_suffix(".PNG"))
                    .unwrap_or(f)
                    .trim()
                    .to_string()
            })
        })
        .unwrap_or_else(|| "Logo personalizado".to_string());

    let final_name: String = clean_name.chars().take(80).collect();
    if final_name.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre del logo no puede estar vacío.".to_string(),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("upload_brand_logo begin tx", e))?;

    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(BRAND_LOGO_ADVISORY_LOCK_KEY)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("upload_brand_logo lock", e))?;

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM brand_logos")
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("upload_brand_logo count", e))?;

    if count >= MAX_SAVED_BRAND_LOGOS {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Has alcanzado el máximo de {} logos guardados. Elimina uno antes de subir otro.",
                MAX_SAVED_BRAND_LOGOS
            ),
        ));
    }

    if activate_now {
        sqlx::query("UPDATE brand_logos SET is_active = FALSE, updated_at = CURRENT_TIMESTAMP WHERE is_active = TRUE")
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("upload_brand_logo deactivate prev", e))?;
    }

    let inserted_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO brand_logos (
            name, mime_type, width_px, height_px, file_size_bytes,
            image_data, icon_192_data, icon_maskable_512_data,
            sha256_hex, is_active, uploaded_by
        )
        VALUES ($1, 'image/png', $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id
        "#,
    )
    .bind(&final_name)
    .bind(validated_main.width as i32)
    .bind(validated_main.height as i32)
    .bind(validated_main.size_bytes as i32)
    .bind(&raw_bytes)
    .bind(icon_192_bytes.as_deref())
    .bind(icon_maskable_bytes.as_deref())
    .bind(&validated_main.sha256_hex)
    .bind(activate_now)
    .bind(auth_user.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("upload_brand_logo insert", e))?;

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "LOGO_SUBIDO",
            title: &format!("Logo de marca guardado: {}", final_name),
            details: Some(if activate_now {
                "Subido en formato PNG 512×512 y activado inmediatamente"
            } else {
                "Subido en formato PNG 512×512 en galería de marca"
            }),
            target_label: Some(&final_name),
            after_data: Some(serde_json::json!({
                "id": inserted_id,
                "name": final_name,
                "width_px": validated_main.width,
                "height_px": validated_main.height,
                "file_size_bytes": validated_main.size_bytes,
                "is_active": activate_now,
                "sha256_hex": validated_main.sha256_hex
            })),
            ..Default::default()
        },
    )
    .await?;

    let gallery = build_gallery_response(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("upload_brand_logo commit", e))?;

    Ok((StatusCode::CREATED, Json(gallery)))
}

pub async fn activate_brand_logo(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<BrandLogosGalleryResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para activar logos de marca en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("activate_brand_logo begin tx", e))?;

    let target: Option<(String, bool)> =
        sqlx::query_as("SELECT name, is_active FROM brand_logos WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("activate_brand_logo select", e))?;

    let Some((target_name, already_active)) = target else {
        return Err((StatusCode::NOT_FOUND, "Logo no encontrado.".to_string()));
    };

    if !already_active {
        sqlx::query(
            "UPDATE brand_logos SET is_active = FALSE, updated_at = CURRENT_TIMESTAMP WHERE is_active = TRUE AND id <> $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("activate_brand_logo deactivate others", e))?;

        sqlx::query(
            "UPDATE brand_logos SET is_active = TRUE, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("activate_brand_logo set active", e))?;

        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "LOGO_ACTIVADO",
                title: &format!("Logo activado para ORDEXA: {}", target_name),
                target_label: Some(&target_name),
                after_data: Some(serde_json::json!({ "id": id, "name": target_name, "is_active": true })),
                ..Default::default()
            },
        )
        .await?;
    }

    let gallery = build_gallery_response(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("activate_brand_logo commit", e))?;

    Ok(Json(gallery))
}

pub async fn deactivate_brand_logos(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<BrandLogosGalleryResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para restablecer el logo predeterminado en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("deactivate_brand_logos begin tx", e))?;

    let prev: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE brand_logos SET is_active = FALSE, updated_at = CURRENT_TIMESTAMP WHERE is_active = TRUE RETURNING id, name",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("deactivate_brand_logos update", e))?;

    if let Some((prev_id, prev_name)) = prev {
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "LOGO_DESACTIVADO",
                title: "Restaurado logo predeterminado de ORDEXA",
                details: Some(&format!("Se desactivó el logo personalizado: {}", prev_name)),
                target_label: Some(&prev_name),
                before_data: Some(serde_json::json!({ "id": prev_id, "name": prev_name, "is_active": true })),
                after_data: Some(serde_json::json!({ "default_ordexa_logo": true })),
                ..Default::default()
            },
        )
        .await?;
    }

    let gallery = build_gallery_response(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("deactivate_brand_logos commit", e))?;

    Ok(Json(gallery))
}

pub async fn delete_brand_logo(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<BrandLogosGalleryResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para eliminar logos de marca en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_brand_logo begin tx", e))?;

    let removed: Option<(String, bool)> = sqlx::query_as(
        "DELETE FROM brand_logos WHERE id = $1 RETURNING name, is_active",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_brand_logo delete", e))?;

    let Some((removed_name, was_active)) = removed else {
        return Err((StatusCode::NOT_FOUND, "Logo no encontrado.".to_string()));
    };

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "LOGO_ELIMINADO",
            title: &format!("Logo eliminado: {}", removed_name),
            details: Some(if was_active {
                "El logo eliminado estaba activo; el sistema volvió al isotipo predeterminado ORDEXA."
            } else {
                "Logo eliminado de la galería."
            }),
            target_label: Some(&removed_name),
            before_data: Some(serde_json::json!({ "id": id, "name": removed_name, "was_active": was_active })),
            ..Default::default()
        },
    )
    .await?;

    let gallery = build_gallery_response(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_brand_logo commit", e))?;

    Ok(Json(gallery))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{normalized_permissions, AuthenticatedUser};

    fn make_user(rank: i32, all_bases: bool, all_systems: bool, perms: serde_json::Value) -> AuthenticatedUser {
        AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "TESTBRAND".to_string(),
            full_name: "Test Branding".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "TEST_ROLE".to_string(),
            role_name: "Test Role".to_string(),
            department: "ORDEXA".to_string(),
            hierarchy_rank: rank,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases,
            allowed_base_ids: Vec::new(),
            all_systems,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(rank, &perms),
            resolved_flags: None,
        }
    }

    #[tokio::test]
    async fn branding_fallback_defaults_without_pool_and_rejects_unknown_variant() {
        let (_hdrs, Json(active)) = get_active_branding(State(None)).await.expect("active fallback");
        assert_eq!(active.app_name, "ORDEXA");
        assert_eq!(active.brand_name, "JANTRAR");
        assert!(!active.has_custom_logo);

        let manifest_resp = get_branding_manifest(State(None))
            .await
            .expect("manifest fallback");
        assert_eq!(manifest_resp.status(), StatusCode::OK);

        let icon_resp = get_branding_icon(
            State(None),
            Path("512.png".to_string()),
            Query(BrandingIconQuery::default()),
        )
        .await
        .expect("512 fallback");
        assert_eq!(icon_resp.status(), StatusCode::OK);
        assert_eq!(
            icon_resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("image/png")
        );

        let bad_variant = get_branding_icon(
            State(None),
            Path("evil.svg".to_string()),
            Query(BrandingIconQuery::default()),
        )
        .await
        .expect_err("unknown variant must return 404");
        assert_eq!(bad_variant.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn branding_mutations_enforce_governance_admin_and_view_only_permissions() {
        let view_only = make_user(
            100,
            true,
            true,
            serde_json::json!({
                "can_view_governance": true,
                "can_manage_governance": false
            }),
        );
        let read_res = list_brand_logos(State(None), Extension(view_only.clone())).await;
        assert!(matches!(read_res, Err((StatusCode::SERVICE_UNAVAILABLE, _))));

        let act_denied = activate_brand_logo(State(None), Extension(view_only.clone()), Path(Uuid::new_v4())).await;
        assert!(matches!(act_denied, Err((StatusCode::FORBIDDEN, _))));

        let deact_denied = deactivate_brand_logos(State(None), Extension(view_only.clone())).await;
        assert!(matches!(deact_denied, Err((StatusCode::FORBIDDEN, _))));

        let del_denied = delete_brand_logo(State(None), Extension(view_only), Path(Uuid::new_v4())).await;
        assert!(matches!(del_denied, Err((StatusCode::FORBIDDEN, _))));

        let partial_admin = make_user(
            100,
            false,
            true,
            serde_json::json!({
                "can_view_governance": true,
                "can_manage_governance": true
            }),
        );
        let partial_denied = deactivate_brand_logos(State(None), Extension(partial_admin)).await;
        assert!(matches!(partial_denied, Err((StatusCode::FORBIDDEN, _))));
    }

    #[tokio::test]
    async fn db_brand_logos_lifecycle_and_single_active_invariant() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations must succeed");

        let existing_role: Option<Uuid> = sqlx::query_scalar("SELECT id FROM roles ORDER BY hierarchy_rank DESC LIMIT 1")
            .fetch_optional(pool.as_ref())
            .await
            .expect("query role");
        let role_id = if let Some(id) = existing_role {
            id
        } else {
            sqlx::query_scalar(
                "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('TEST_GOV', 'Gerencia Test', 100, '{}') RETURNING id",
            )
            .fetch_one(pool.as_ref())
            .await
            .expect("insert test role")
        };

        let raw_bytes = Uuid::new_v4().into_bytes();
        let alpha_suffix: String = raw_bytes[..4]
            .iter()
            .flat_map(|b| [((b >> 4) + b'A') as char, ((b & 0x0f) + b'A') as char])
            .collect();

        let gov_user_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems)
            VALUES ($1, 'Gerente Test Marca', 'hash', $2, TRUE, TRUE)
            RETURNING id
            "#,
        )
        .bind(format!("BRANDT{}", alpha_suffix))
        .bind(role_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert gov test user");

        let mut gov_user = make_user(
            100,
            true,
            true,
            serde_json::json!({
                "can_view_governance": true,
                "can_manage_governance": true
            }),
        );
        gov_user.user_id = gov_user_id;

        let valid_512 = validate_png_dimensions(DEFAULT_ORDEXA_512_PNG, 512, 512, "512")
            .expect("512 valid");
        let valid_192 = validate_png_dimensions(DEFAULT_ORDEXA_192_PNG, 192, 192, "192")
            .expect("192 valid");

        let logo_a_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO brand_logos (
                name, width_px, height_px, file_size_bytes,
                image_data, icon_192_data, icon_maskable_512_data,
                sha256_hex, is_active, uploaded_by
            )
            VALUES ('Logo Prueba A', $1, $2, $3, $4, $5, $6, $7, FALSE, $8)
            RETURNING id
            "#,
        )
        .bind(valid_512.width as i32)
        .bind(valid_512.height as i32)
        .bind(valid_512.size_bytes as i32)
        .bind(DEFAULT_ORDEXA_512_PNG)
        .bind(DEFAULT_ORDEXA_192_PNG)
        .bind(DEFAULT_ORDEXA_MASKABLE_512_PNG)
        .bind(&valid_512.sha256_hex)
        .bind(gov_user_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert logo A");

        let logo_b_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO brand_logos (
                name, width_px, height_px, file_size_bytes,
                image_data, icon_192_data, sha256_hex, is_active, uploaded_by
            )
            VALUES ('Logo Prueba B', 512, 512, $1, $2, $3, $4, FALSE, $5)
            RETURNING id
            "#,
        )
        .bind(valid_512.size_bytes as i32)
        .bind(DEFAULT_ORDEXA_512_PNG)
        .bind(DEFAULT_ORDEXA_192_PNG)
        .bind(&valid_192.sha256_hex)
        .bind(gov_user_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert logo B");

        // Activar A y luego cambiar a B -> solo B debe quedar activo
        let Json(after_a) = activate_brand_logo(State(Some(pool.clone())), Extension(gov_user.clone()), Path(logo_a_id))
            .await
            .expect("activate A");
        assert!(after_a.active_branding.has_custom_logo);
        assert_eq!(after_a.active_branding.active_logo_id, Some(logo_a_id));

        let Json(after_b) = activate_brand_logo(State(Some(pool.clone())), Extension(gov_user.clone()), Path(logo_b_id))
            .await
            .expect("activate B");
        assert_eq!(after_b.active_branding.active_logo_id, Some(logo_b_id));
        assert_eq!(after_b.logos.iter().filter(|l| l.is_active).count(), 1);

        // El índice único parcial debe impedir activar A directamente sin desactivar B
        let dup_active = sqlx::query("UPDATE brand_logos SET is_active = TRUE WHERE id = $1")
            .bind(logo_a_id)
            .execute(pool.as_ref())
            .await;
        assert!(dup_active.is_err(), "uq_brand_logos_single_active must reject two active logos");

        // Desactivar restaura predeterminado ORDEXA
        let Json(after_deact) = deactivate_brand_logos(State(Some(pool.clone())), Extension(gov_user.clone()))
            .await
            .expect("deactivate");
        assert!(!after_deact.active_branding.has_custom_logo);

        // Limpiar logos y usuario de prueba
        let _ = delete_brand_logo(State(Some(pool.clone())), Extension(gov_user.clone()), Path(logo_a_id)).await;
        let _ = delete_brand_logo(State(Some(pool.clone())), Extension(gov_user), Path(logo_b_id)).await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1").bind(gov_user_id).execute(pool.as_ref()).await;
    }
}
