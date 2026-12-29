use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Extension, Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_xlsxwriter::{
    Color, Format, FormatAlign, FormatBorder, Table, TableColumn, TableStyle, Workbook,
};
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::audit::{log_actor_event_tx, ActivityEvent};
use crate::auth::{require_global_scope, require_perm, AuthenticatedUser};
use crate::db::{
    apply_dyn_binds_as, escape_ilike_pattern, parse_strict_iso_date, sanitize_hex_color, DynBindList,
};
use crate::errors::db_err_with_conflict;
use crate::models::{
    AcknowledgeChecklistReopenDecisionsPayload, CheckExistingInspectionQuery,
    CheckExistingInspectionResponse, ChecklistAnswerInput, ChecklistAttachmentMeta,
    ChecklistAuditType, ChecklistAuditTypesQuery, ChecklistCategoryScoreView,
    ChecklistCategoryView, ChecklistInspectionAnswerView, ChecklistInspectionAssistantView,
    ChecklistInspectionDetail, ChecklistInspectionLogView, ChecklistInspectionSummary,
    ChecklistInspectionsKpis, ChecklistInspectionsListResponse, ChecklistInspectionsQuery,
    ChecklistItemView, ChecklistPhotoMetaInput, ChecklistReopenAlertItem,
    ChecklistTechnicianRankingRow, ChecklistTemplateView, ChecklistTemplatesQuery,
    CreateChecklistAuditTypeRequest, CreateChecklistCategoryRequest,
    CreateChecklistInspectionPayload, CreateChecklistItemRequest, CreateChecklistTemplateRequest,
    DeleteChecklistInspectionQuery, RequestReopenInspectionPayload, ReviewReopenInspectionPayload,
    SaveChecklistInspectionPayload, StartChecklistInspectionRequest,
    UpdateChecklistAuditTypeRequest, UpdateChecklistCategoryRequest, UpdateChecklistItemRequest,
    UpdateChecklistTemplateRequest,
};
use crate::routes::filters::build_scoped_base_clause;
use crate::routes::statuses::normalize_catalog_code;
use crate::services::export_security::{
    acquire_export_permit, check_export_not_cancelled, check_export_not_cancelled_http,
    map_blocking_export_result, sanitize_spreadsheet_cell, write_safe_excel_text, ExportCancelGuard,
};
use crate::services::image_validator::{validate_checklist_image, ValidatedChecklistImage};

const MAX_TEMPLATES_IMAGES_PER_INSPECTION: usize = 30;
const CHECKLIST_EXPORT_BATCH_SIZE: i64 = 2_000;
const MAX_CHECKLIST_EXPORT_INSPECTIONS: usize = 20_000;
const MAX_CHECKLIST_EXPORT_ANSWERS: usize = 250_000;

static CHECKLIST_EXCEL_EXPORT_SEMAPHORE: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(3)));

const INSPECTION_SUMMARY_SELECT: &str = r#"
    ci.id,
    ci.template_id,
    ci.template_name_snapshot AS template_name,
    COALESCE(cat.name, ci.template_category_tag) AS template_category_tag,
    ct.audit_type_id,
    cat.color AS audit_type_color,
    COALESCE(
        ct.track_quantities,
        EXISTS(
            SELECT 1
            FROM checklist_inspection_answers cia_q
            WHERE cia_q.inspection_id = ci.id AND cia_q.expected_quantity IS NOT NULL
        )
    ) AS track_quantities,
    COALESCE(
        ct.allow_assistants,
        EXISTS(
            SELECT 1
            FROM checklist_inspection_assistants cia_a
            WHERE cia_a.inspection_id = ci.id
        )
    ) AS allow_assistants,
    COALESCE(ct.allow_absent_zero, ci.allow_absent_zero_snapshot, FALSE) AS allow_absent_zero,
    ci.is_absent,
    ci.pass_score_snapshot,
    ci.technician_id,
    ci.technician_name_snapshot AS technician_name,
    COALESCE(t.crew_role, 'LIDER') AS technician_crew_role,
    COALESCE((SELECT COUNT(*) FROM checklist_inspection_assistants cia_cnt WHERE cia_cnt.inspection_id = ci.id), 0)::BIGINT AS assistants_count,
    COALESCE((SELECT COUNT(*) FROM checklist_inspection_assistants cia_abs WHERE cia_abs.inspection_id = ci.id AND cia_abs.attendance_status = 'AUSENTE'), 0)::BIGINT AS absent_assistants_count,
    (SELECT STRING_AGG(
        CASE
            WHEN cia_lbl.attendance_status = 'AUSENTE' THEN
                cia_lbl.technician_name_snapshot || CASE
                    WHEN NULLIF(TRIM(cia_lbl.absence_note), '') IS NOT NULL THEN ' [Ausente: ' || TRIM(cia_lbl.absence_note) || ']'
                    ELSE ' [Ausente]'
                END
            ELSE cia_lbl.technician_name_snapshot
        END,
        ', ' ORDER BY cia_lbl.created_at ASC, cia_lbl.technician_name_snapshot ASC
    ) FROM checklist_inspection_assistants cia_lbl WHERE cia_lbl.inspection_id = ci.id) AS assistants_summary,
    ci.base_id,
    COALESCE(b.name, ci.base_name_snapshot) AS base_name,
    ci.contractor_id,
    ci.contractor_name_snapshot AS contractor_name,
    ci.inspector_user_id,
    ci.inspector_name_snapshot AS inspector_name,
    ci.vehicle_plate,
    ci.inspection_date,
    ci.earned_points,
    ci.max_points,
    ci.score_pct::DOUBLE PRECISION AS score_pct,
    ci.result_status,
    ci.workflow_status,
    ci.started_at,
    ci.concluded_at,
    ci.concluded_by_name,
    ci.reopen_request_status,
    ci.reopen_requested_by_name,
    ci.reopen_requested_at,
    ci.reopen_request_reason,
    ci.reopen_reviewed_by_name,
    ci.reopen_reviewed_at,
    ci.reopen_review_note,
    ci.critical_failed_count,
    ci.minor_count,
    ci.obs_count,
    ci.fail_count,
    ci.pass_count,
    ci.na_count,
    COALESCE((SELECT COUNT(*) FROM checklist_attachments ca WHERE ca.inspection_id = ci.id), 0)::BIGINT AS attachments_count,
    ci.general_notes,
    ci.version,
    ci.created_at
"#;

const INSPECTION_SUMMARY_FROM: &str = r#"
    FROM checklist_inspections ci
    LEFT JOIN technicians t ON t.id = ci.technician_id
    LEFT JOIN bases b ON b.id = ci.base_id
    LEFT JOIN checklist_templates ct ON ct.id = ci.template_id
    LEFT JOIN checklist_audit_types cat ON cat.id = ct.audit_type_id
"#;

#[derive(sqlx::FromRow, Clone)]
struct TemplateSqlRow {
    id: Uuid,
    code: String,
    name: String,
    audit_type_id: Option<Uuid>,
    audit_type_name: Option<String>,
    audit_type_color: Option<String>,
    category_tag: String,
    description: Option<String>,
    pass_score_pct: i32,
    max_photos: i32,
    allow_na: bool,
    track_quantities: bool,
    allow_assistants: bool,
    allow_absent_zero: bool,
    is_active: bool,
    sort_order: i32,
    inspections_count: i64,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow, Clone)]
struct CategorySqlRow {
    id: Uuid,
    template_id: Uuid,
    name: String,
    sort_order: i32,
}

#[derive(sqlx::FromRow, Clone)]
struct TechnicianLookupRow {
    id: Uuid,
    full_name: String,
    is_active: bool,
    base_id: Option<Uuid>,
    base_name: Option<String>,
    contractor_id: Option<Uuid>,
    contractor_name: Option<String>,
}

#[derive(sqlx::FromRow)]
struct AttachmentBinaryRow {
    mime_type: String,
    sha256_hex: String,
    base_id: Option<Uuid>,
    image_data: Vec<u8>,
}

#[derive(sqlx::FromRow)]
struct KpiAggregateRow {
    total_inspections: i64,
    distinct_technicians: i64,
    avg_score_pct: f64,
    approved_count: i64,
    approved_obs_count: i64,
    below_goal_count: i64,
    critical_fail_count: i64,
    absent_count: i64,
    total_attachments: i64,
    in_progress_count: i64,
    pending_reopen_count: i64,
}

#[derive(sqlx::FromRow)]
struct ExportAnswerSqlRow {
    inspection_id: Uuid,
    inspection_date: NaiveDate,
    technician_name: String,
    base_name: Option<String>,
    template_name: String,
    category_name: String,
    item_label: String,
    points_possible: i32,
    points_earned: f64,
    expected_quantity: Option<i32>,
    actual_quantity: Option<i32>,
    quantity_diff: Option<i32>,
    is_critical: bool,
    state: String,
    note: Option<String>,
}

#[derive(Debug, Clone)]
struct ScoreTemplateItem {
    id: Uuid,
    category_key: String,
    category_name: String,
    label: String,
    points: i32,
    expected_quantity: i32,
    is_critical: bool,
    require_photo: bool,
}

#[derive(Debug, Clone)]
struct PreparedAnswer {
    item_id: Uuid,
    category_name: String,
    item_label: String,
    points_possible: i32,
    points_earned: i32,
    expected_quantity: Option<i32>,
    actual_quantity: Option<i32>,
    quantity_diff: Option<i32>,
    is_critical: bool,
    require_photo: bool,
    state: String,
    note: Option<String>,
    sort_order: i32,
}

#[derive(Debug, Clone)]
struct ComputedInspectionScore {
    earned_points: i32,
    max_points: i32,
    score_pct: f64,
    result_status: &'static str,
    critical_failed_count: i32,
    minor_count: i32,
    obs_count: i32,
    fail_count: i32,
    pass_count: i32,
    na_count: i32,
    required_photo_items: Vec<(Uuid, String)>,
    #[allow(dead_code)]
    category_scores: Vec<ChecklistCategoryScoreView>,
}

struct ParsedPhotoUpload {
    bytes: Vec<u8>,
    validated: ValidatedChecklistImage,
}

fn normalize_template_code(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.trim().chars() {
        let mapped = match ch {
            'á' | 'Á' => 'A',
            'é' | 'É' => 'E',
            'í' | 'Í' => 'I',
            'ó' | 'Ó' => 'O',
            'ú' | 'Ú' | 'ü' | 'Ü' => 'U',
            'ñ' | 'Ñ' => 'N',
            c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
            _ => '_',
        };
        if mapped == '_' {
            if !prev_underscore && !out.is_empty() {
                out.push('_');
                prev_underscore = true;
            }
        } else {
            out.push(mapped);
            prev_underscore = false;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        format!(
            "CHK_{}",
            Uuid::new_v4().simple().to_string()[..6].to_ascii_uppercase()
        )
    } else {
        trimmed.chars().take(54).collect()
    }
}

fn normalize_category_tag(raw: Option<&str>) -> String {
    let clean = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("GENERAL");
    let normalized = normalize_template_code(clean);
    normalized.chars().take(48).collect()
}

fn sanitize_optional_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(max_chars).collect())
}

fn compute_checklist_score(
    pass_score_pct: i32,
    allow_na: bool,
    track_quantities: bool,
    require_strict_quantities: bool,
    is_absent: bool,
    template_items: &[ScoreTemplateItem],
    submitted_answers: &[ChecklistAnswerInput],
) -> Result<(ComputedInspectionScore, Vec<PreparedAnswer>), (StatusCode, String)> {
    if template_items.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "La plantilla seleccionada no tiene ítems activos configurados.".to_string(),
        ));
    }

    let mut answer_map: HashMap<Uuid, &ChecklistAnswerInput> =
        HashMap::with_capacity(submitted_answers.len());
    for ans in submitted_answers {
        if answer_map.insert(ans.item_id, ans).is_some() {
            return Err((
                StatusCode::BAD_REQUEST,
                "Se recibieron respuestas duplicadas para un mismo ítem.".to_string(),
            ));
        }
    }

    let mut prepared = Vec::with_capacity(template_items.len());
    let mut earned_points: i32 = 0;
    let mut max_points: i32 = 0;
    let mut critical_failed_count: i32 = 0;
    let mut minor_count: i32 = 0;
    let mut obs_count: i32 = 0;
    let mut fail_count: i32 = 0;
    let mut pass_count: i32 = 0;
    let mut na_count: i32 = 0;
    let mut required_photo_items: Vec<(Uuid, String)> = Vec::new();

    let mut cat_order: Vec<String> = Vec::new();
    let mut cat_totals: HashMap<String, (String, i32, i32)> = HashMap::new();

    if is_absent {
        for (idx, item) in template_items.iter().enumerate() {
            max_points += item.points;
            if !cat_totals.contains_key(&item.category_key) {
                cat_order.push(item.category_key.clone());
                cat_totals.insert(
                    item.category_key.clone(),
                    (item.category_name.clone(), 0, 0),
                );
            }
            if let Some(entry) = cat_totals.get_mut(&item.category_key) {
                entry.2 += item.points;
            }
            prepared.push(PreparedAnswer {
                item_id: item.id,
                category_name: item.category_name.clone(),
                item_label: item.label.clone(),
                points_possible: item.points,
                points_earned: 0,
                expected_quantity: None,
                actual_quantity: None,
                quantity_diff: None,
                is_critical: item.is_critical,
                require_photo: item.require_photo,
                state: "absent".to_string(),
                note: None,
                sort_order: ((idx as i32) + 1) * 10,
            });
        }

        let mut category_scores = Vec::with_capacity(cat_order.len());
        for key in cat_order {
            if let Some((cat_name, _cat_earned, cat_max)) = cat_totals.remove(&key)
                && cat_max > 0
            {
                category_scores.push(ChecklistCategoryScoreView {
                    category_name: cat_name,
                    earned_points: 0,
                    max_points: cat_max,
                    score_pct: 0.0,
                });
            }
        }

        return Ok((
            ComputedInspectionScore {
                earned_points: 0,
                max_points,
                score_pct: 0.0,
                result_status: "AUSENTE",
                critical_failed_count: 0,
                minor_count: 0,
                obs_count: 0,
                fail_count: 0,
                pass_count: 0,
                na_count: 0,
                required_photo_items: Vec::new(),
                category_scores,
            },
            prepared,
        ));
    }

    for (idx, item) in template_items.iter().enumerate() {
        let Some(input) = answer_map.get(&item.id) else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Falta evaluar el ítem obligatorio: '{}'.", item.label),
            ));
        };
        let state = input.state.trim().to_ascii_lowercase();
        if state == "absent" {
            return Err((
                StatusCode::BAD_REQUEST,
                "El estado 'absent' solo aplica cuando la auditoría completa se registra como Ausente."
                    .to_string(),
            ));
        }
        if !matches!(state.as_str(), "pass" | "minor" | "obs" | "fail" | "na") {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Estado inválido '{}' en el ítem '{}'.",
                    input.state, item.label
                ),
            ));
        }
        if state == "na" && !allow_na {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Esta plantilla no permite marcar N/A (ítem '{}').",
                    item.label
                ),
            ));
        }

        if let Some(q) = input.actual_quantity
            && !(0..=9999).contains(&q)
        {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "La cantidad en campo para '{}' debe estar entre 0 y 9999.",
                    item.label
                ),
            ));
        }
        if track_quantities
            && require_strict_quantities
            && state != "na"
            && input.actual_quantity.is_none()
        {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Ingresa la cantidad verificada en campo para '{}' (cant. requerida: {}).",
                    item.label, item.expected_quantity
                ),
            ));
        }

        let (item_earned, item_possible) = match state.as_str() {
            "pass" => {
                pass_count += 1;
                (item.points, item.points)
            }
            "minor" => {
                let eighty = (item.points * 4 + 2) / 5;
                minor_count += 1;
                (eighty, item.points)
            }
            "obs" => {
                let half = (item.points + 1) / 2;
                obs_count += 1;
                (half, item.points)
            }
            "fail" => {
                fail_count += 1;
                if item.is_critical {
                    critical_failed_count += 1;
                }
                (0, item.points)
            }
            "na" => {
                na_count += 1;
                (0, 0)
            }
            _ => (0, 0),
        };

        earned_points += item_earned;
        max_points += item_possible;

        if !cat_totals.contains_key(&item.category_key) {
            cat_order.push(item.category_key.clone());
            cat_totals.insert(
                item.category_key.clone(),
                (item.category_name.clone(), 0, 0),
            );
        }
        if let Some(entry) = cat_totals.get_mut(&item.category_key) {
            entry.1 += item_earned;
            entry.2 += item_possible;
        }

        if state != "na" && item.require_photo {
            required_photo_items.push((item.id, item.label.clone()));
        }

        let (expected_quantity, actual_quantity, quantity_diff) =
            if track_quantities && state != "na" {
                let exp = item.expected_quantity;
                let act = input.actual_quantity;
                let diff = act.map(|a| a - exp);
                (Some(exp), act, diff)
            } else {
                (None, None, None)
            };

        prepared.push(PreparedAnswer {
            item_id: item.id,
            category_name: item.category_name.clone(),
            item_label: item.label.clone(),
            points_possible: item.points,
            points_earned: item_earned,
            expected_quantity,
            actual_quantity,
            quantity_diff,
            is_critical: item.is_critical,
            require_photo: item.require_photo,
            state,
            note: sanitize_optional_text(input.note.as_deref(), 500),
            sort_order: ((idx as i32) + 1) * 10,
        });
    }

    if max_points <= 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes evaluar al menos un ítem aplicable (no todos pueden quedar en N/A)."
                .to_string(),
        ));
    }

    let mut category_scores = Vec::with_capacity(cat_order.len());
    let mut sum_cat_pcts: f64 = 0.0;
    for key in cat_order {
        if let Some((cat_name, cat_earned, cat_max)) = cat_totals.remove(&key)
            && cat_max > 0
        {
            let raw_pct = (f64::from(cat_earned) * 100.0) / f64::from(cat_max);
            sum_cat_pcts += raw_pct;
            category_scores.push(ChecklistCategoryScoreView {
                category_name: cat_name,
                earned_points: cat_earned,
                max_points: cat_max,
                score_pct: (raw_pct * 10.0).round() / 10.0,
            });
        }
    }

    let raw_global = if category_scores.is_empty() {
        0.0
    } else {
        sum_cat_pcts / (category_scores.len() as f64)
    };
    let score_pct = (raw_global * 10.0).round() / 10.0;

    let result_status = if critical_failed_count > 0 {
        "REPROBADO_CRITICO"
    } else if score_pct >= f64::from(pass_score_pct)
        && minor_count == 0
        && obs_count == 0
        && fail_count == 0
    {
        "APROBADO"
    } else if score_pct >= f64::from(pass_score_pct) {
        "APROBADO_OBS"
    } else {
        "BAJO_META"
    };

    Ok((
        ComputedInspectionScore {
            earned_points,
            max_points,
            score_pct,
            result_status,
            critical_failed_count,
            minor_count,
            obs_count,
            fail_count,
            pass_count,
            na_count,
            required_photo_items,
            category_scores,
        },
        prepared,
    ))
}

fn validate_required_item_photos(
    required_items: &[(Uuid, String)],
    covered_item_ids: &HashSet<Uuid>,
    valid_item_ids: &HashSet<Uuid>,
    max_photos: i32,
    total_photos_after: usize,
) -> Result<(), (StatusCode, String)> {
    if required_items.is_empty() {
        return Ok(());
    }
    if max_photos <= 0 || required_items.len() > max_photos as usize {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Esta plantilla tiene {} ítem(s) con fotografía obligatoria pero Máx. Fotos es {}. Ajusta Máx. Fotos en Plantillas o marca N/A donde aplique.",
                required_items.len(),
                max_photos
            ),
        ));
    }

    let mut missing_labels: Vec<&str> = Vec::new();
    for (item_id, label) in required_items {
        if valid_item_ids.contains(item_id) {
            if !covered_item_ids.contains(item_id) {
                missing_labels.push(label.as_str());
            }
        } else if total_photos_after == 0 {
            missing_labels.push(label.as_str());
        }
    }

    if missing_labels.is_empty() {
        return Ok(());
    }
    if missing_labels.len() == 1 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "No puedes concluir: el ítem '{}' requiere fotografía específica adjunta.",
                missing_labels[0]
            ),
        ));
    }
    let preview = missing_labels
        .iter()
        .take(3)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    Err((
        StatusCode::BAD_REQUEST,
        format!(
            "Faltan {} fotografías obligatorias por ítem para concluir ({}{}).",
            missing_labels.len(),
            preview,
            if missing_labels.len() > 3 { "..." } else { "" }
        ),
    ))
}

fn build_category_scores_from_answers(
    answers: &[ChecklistInspectionAnswerView],
) -> Vec<ChecklistCategoryScoreView> {
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, (i32, i32)> = HashMap::new();
    for a in answers {
        if a.state == "na" {
            continue;
        }
        if !map.contains_key(&a.category_name) {
            order.push(a.category_name.clone());
            map.insert(a.category_name.clone(), (0, 0));
        }
        if let Some(entry) = map.get_mut(&a.category_name) {
            entry.0 += a.points_earned.round() as i32;
            entry.1 += a.points_possible;
        }
    }
    let mut out = Vec::with_capacity(order.len());
    for name in order {
        if let Some((earned, max_pts)) = map.remove(&name)
            && max_pts > 0
        {
            let raw = (f64::from(earned) * 100.0) / f64::from(max_pts);
            out.push(ChecklistCategoryScoreView {
                category_name: name,
                earned_points: earned,
                max_points: max_pts,
                score_pct: (raw * 10.0).round() / 10.0,
            });
        }
    }
    out
}

fn validate_template_categories_base100(
    tpl: &ChecklistTemplateView,
) -> Result<(), (StatusCode, String)> {
    let mut active_cat_count = 0;
    for cat in &tpl.categories {
        let active_sum: i32 = cat
            .items
            .iter()
            .filter(|i| i.is_active)
            .map(|i| i.points)
            .sum();
        let has_active = cat.items.iter().any(|i| i.is_active);
        if has_active {
            active_cat_count += 1;
            if active_sum != 100 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Cada categoría debe sumar exactamente 100 pts (actualmente '{}' suma {} pts en '{}').",
                        cat.name, active_sum, tpl.name
                    ),
                ));
            }
        }
    }
    if active_cat_count == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("La plantilla '{}' no tiene categorías con ítems activos.", tpl.name),
        ));
    }
    Ok(())
}

async fn insert_inspection_log_tx<'e>(
    tx: &mut Transaction<'e, Postgres>,
    inspection_id: Uuid,
    action_type: &str,
    title: &str,
    details: Option<&str>,
    auth_user: &AuthenticatedUser,
) -> Result<(), (StatusCode, String)> {
    sqlx::query(
        r#"
        INSERT INTO checklist_inspection_logs (
            inspection_id, action_type, title, details, actor_user_id, actor_name
        )
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(inspection_id)
    .bind(action_type)
    .bind(title)
    .bind(details)
    .bind(auth_user.user_id)
    .bind(&auth_user.full_name)
    .execute(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("insert checklist_inspection_log", e))?;
    Ok(())
}

async fn resolve_audit_type_tx<'e>(
    tx: &mut Transaction<'e, Postgres>,
    audit_type_id: Option<Uuid>,
) -> Result<Option<(Uuid, String)>, (StatusCode, String)> {
    let Some(at_id) = audit_type_id else {
        return Ok(None);
    };
    let row = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, name FROM checklist_audit_types WHERE id = $1",
    )
    .bind(at_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("resolve_checklist_audit_type", e))?;

    let Some(found) = row else {
        return Err((
            StatusCode::BAD_REQUEST,
            "El tipo de auditoría seleccionado no existe en el catálogo.".to_string(),
        ));
    };
    Ok(Some(found))
}

fn resolve_template_category_label(
    resolved_audit: &Option<(Uuid, String)>,
    fallback_raw: Option<&str>,
) -> String {
    if let Some((_, audit_name)) = resolved_audit {
        audit_name.chars().take(48).collect()
    } else if fallback_raw
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        normalize_category_tag(fallback_raw)
    } else {
        "Sin clasificar".to_string()
    }
}

pub async fn list_audit_types(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<ChecklistAuditTypesQuery>,
) -> Result<Json<Vec<ChecklistAuditType>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para consultar el catálogo de Tipos de Auditoría.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let include_inactive = params.include_inactive.unwrap_or(false)
        && auth_user.has_perm("can_manage_checklist_templates");

    let sql = if include_inactive {
        r#"
        SELECT
            cat.id, cat.code, cat.name, cat.color, cat.description,
            cat.is_active, cat.sort_order,
            COALESCE((SELECT COUNT(*) FROM checklist_templates ct WHERE ct.audit_type_id = cat.id), 0)::BIGINT AS templates_count,
            cat.created_at, cat.updated_at
        FROM checklist_audit_types cat
        ORDER BY cat.is_active DESC, cat.sort_order ASC, cat.name ASC
        "#
    } else {
        r#"
        SELECT
            cat.id, cat.code, cat.name, cat.color, cat.description,
            cat.is_active, cat.sort_order,
            COALESCE((SELECT COUNT(*) FROM checklist_templates ct WHERE ct.audit_type_id = cat.id), 0)::BIGINT AS templates_count,
            cat.created_at, cat.updated_at
        FROM checklist_audit_types cat
        WHERE cat.is_active = TRUE
        ORDER BY cat.sort_order ASC, cat.name ASC
        "#
    };

    let rows = sqlx::query_as::<_, ChecklistAuditType>(sql)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_checklist_audit_types", e))?;

    Ok(Json(rows))
}

pub async fn create_audit_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateChecklistAuditTypeRequest>,
) -> Result<Json<ChecklistAuditType>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para crear Tipos de Auditoría.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden gestionar Tipos de Auditoría.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 100 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre del tipo de auditoría debe tener entre 2 y 100 caracteres.".to_string(),
        ));
    }

    let raw_code = payload
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    let code: String = normalize_catalog_code(raw_code, "AUDITORIA")
        .chars()
        .take(64)
        .collect();
    let color = sanitize_hex_color(payload.color.as_deref(), "#0080FF");
    let description = sanitize_optional_text(payload.description.as_deref(), 400);
    let is_active = payload.is_active.unwrap_or(true);
    let sort_order = payload.sort_order.unwrap_or(50);

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_checklist_audit_type begin", e))?;

    let created = sqlx::query_as::<_, ChecklistAuditType>(
        r#"
        INSERT INTO checklist_audit_types (
            code, name, color, description, is_active, sort_order, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
        RETURNING
            id, code, name, color, description, is_active, sort_order,
            0::BIGINT AS templates_count, created_at, updated_at
        "#,
    )
    .bind(&code)
    .bind(name)
    .bind(&color)
    .bind(&description)
    .bind(is_active)
    .bind(sort_order)
    .bind(auth_user.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        db_err_with_conflict(
            "create_checklist_audit_type",
            "Ya existe un tipo de auditoría con ese nombre o código.",
            e,
        )
    })?;

    let detail = format!("Código: {} · Color: {}", created.code, created.color);
    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "TIPO_AUDITORIA_CREADO",
            title: &format!("Tipo de auditoría creado: {}", created.name),
            details: Some(&detail),
            target_label: Some(&created.name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_checklist_audit_type commit", e))?;

    Ok(Json(created))
}

pub async fn update_audit_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateChecklistAuditTypeRequest>,
) -> Result<Json<ChecklistAuditType>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para modificar Tipos de Auditoría.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden gestionar Tipos de Auditoría.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 100 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre del tipo de auditoría debe tener entre 2 y 100 caracteres.".to_string(),
        ));
    }

    let code = payload
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            normalize_catalog_code(raw, "AUDITORIA")
                .chars()
                .take(64)
                .collect::<String>()
        });
    let color = payload
        .color
        .as_deref()
        .map(|c| sanitize_hex_color(Some(c), "#0080FF"));
    let description = sanitize_optional_text(payload.description.as_deref(), 400);

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_checklist_audit_type begin", e))?;

    let updated = sqlx::query_as::<_, ChecklistAuditType>(
        r#"
        UPDATE checklist_audit_types cat
        SET
            name = $1,
            code = COALESCE($2, cat.code),
            color = COALESCE($3, cat.color),
            description = $4,
            is_active = COALESCE($5, cat.is_active),
            sort_order = COALESCE($6, cat.sort_order),
            updated_by = $7,
            updated_at = CURRENT_TIMESTAMP
        WHERE cat.id = $8
        RETURNING
            cat.id, cat.code, cat.name, cat.color, cat.description,
            cat.is_active, cat.sort_order,
            COALESCE((SELECT COUNT(*) FROM checklist_templates ct WHERE ct.audit_type_id = cat.id), 0)::BIGINT AS templates_count,
            cat.created_at, cat.updated_at
        "#,
    )
    .bind(name)
    .bind(code)
    .bind(color)
    .bind(&description)
    .bind(payload.is_active)
    .bind(payload.sort_order)
    .bind(auth_user.user_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        db_err_with_conflict(
            "update_checklist_audit_type",
            "Ya existe otro tipo de auditoría con ese nombre o código.",
            e,
        )
    })?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Tipo de auditoría no encontrado.".to_string(),
        )
    })?;

    let synced_label: String = updated.name.chars().take(48).collect();
    sqlx::query(
        "UPDATE checklist_templates SET category_tag = $2, updated_at = CURRENT_TIMESTAMP WHERE audit_type_id = $1",
    )
    .bind(id)
    .bind(&synced_label)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_checklist_audit_type sync templates", e))?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "TIPO_AUDITORIA_EDITADO",
            title: &format!("Tipo de auditoría actualizado: {}", updated.name),
            target_label: Some(&updated.name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_checklist_audit_type commit", e))?;

    Ok(Json(updated))
}

pub async fn delete_audit_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para eliminar Tipos de Auditoría.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden gestionar Tipos de Auditoría.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_checklist_audit_type begin", e))?;

    sqlx::query(
        "UPDATE checklist_templates SET audit_type_id = NULL, category_tag = 'Sin clasificar', updated_at = CURRENT_TIMESTAMP WHERE audit_type_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_checklist_audit_type unlink", e))?;

    let deleted_name: Option<String> = sqlx::query_scalar(
        "DELETE FROM checklist_audit_types WHERE id = $1 RETURNING name",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_checklist_audit_type", e))?;

    let Some(name) = deleted_name else {
        return Err((
            StatusCode::NOT_FOUND,
            "Tipo de auditoría no encontrado.".to_string(),
        ));
    };

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "TIPO_AUDITORIA_ELIMINADO",
            title: &format!("Tipo de auditoría eliminado: {}", name),
            target_label: Some(&name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_checklist_audit_type commit", e))?;

    Ok(Json(serde_json::json!({ "deleted": true, "id": id })))
}

async fn load_templates_tree(
    conn: &mut sqlx::PgConnection,
    include_inactive: bool,
    only_template_id: Option<Uuid>,
) -> Result<Vec<ChecklistTemplateView>, (StatusCode, String)> {
    let tpls = if let Some(tid) = only_template_id {
        sqlx::query_as::<_, TemplateSqlRow>(
            r#"
            SELECT
                t.id, t.code, t.name,
                t.audit_type_id,
                atp.name AS audit_type_name,
                atp.color AS audit_type_color,
                COALESCE(atp.name, t.category_tag) AS category_tag,
                t.description,
                t.pass_score_pct, t.max_photos, t.allow_na, t.track_quantities, t.allow_assistants, t.allow_absent_zero, t.is_active, t.sort_order,
                COALESCE((SELECT COUNT(*) FROM checklist_inspections ci WHERE ci.template_id = t.id), 0)::BIGINT AS inspections_count,
                t.created_at, t.updated_at
            FROM checklist_templates t
            LEFT JOIN checklist_audit_types atp ON atp.id = t.audit_type_id
            WHERE t.id = $1
            ORDER BY t.sort_order ASC, t.name ASC
            "#,
        )
        .bind(tid)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("load_checklist_templates", e))?
    } else {
        sqlx::query_as::<_, TemplateSqlRow>(
            r#"
            SELECT
                t.id, t.code, t.name,
                t.audit_type_id,
                atp.name AS audit_type_name,
                atp.color AS audit_type_color,
                COALESCE(atp.name, t.category_tag) AS category_tag,
                t.description,
                t.pass_score_pct, t.max_photos, t.allow_na, t.track_quantities, t.allow_assistants, t.allow_absent_zero, t.is_active, t.sort_order,
                COALESCE((SELECT COUNT(*) FROM checklist_inspections ci WHERE ci.template_id = t.id), 0)::BIGINT AS inspections_count,
                t.created_at, t.updated_at
            FROM checklist_templates t
            LEFT JOIN checklist_audit_types atp ON atp.id = t.audit_type_id
            WHERE ($1 OR t.is_active = TRUE)
            ORDER BY t.is_active DESC, t.sort_order ASC, t.name ASC
            "#,
        )
        .bind(include_inactive)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("load_checklist_templates", e))?
    };

    if tpls.is_empty() {
        return Ok(Vec::new());
    }

    let tpl_ids: Vec<Uuid> = tpls.iter().map(|t| t.id).collect();
    let cats = sqlx::query_as::<_, CategorySqlRow>(
        r#"
        SELECT id, template_id, name, sort_order
        FROM checklist_categories
        WHERE template_id = ANY($1::uuid[])
        ORDER BY sort_order ASC, created_at ASC, name ASC
        "#,
    )
    .bind(&tpl_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("load_checklist_categories", e))?;

    let items = sqlx::query_as::<_, ChecklistItemView>(
        r#"
        SELECT id, template_id, category_id, label, points, expected_quantity, is_critical, require_photo,
               is_active, sort_order, created_at, updated_at
        FROM checklist_items
        WHERE template_id = ANY($1::uuid[])
        ORDER BY sort_order ASC, created_at ASC, label ASC
        "#,
    )
    .bind(&tpl_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("load_checklist_items", e))?;

    let mut items_by_cat: HashMap<Uuid, Vec<ChecklistItemView>> = HashMap::new();
    for item in items {
        if !include_inactive && !item.is_active {
            continue;
        }
        items_by_cat.entry(item.category_id).or_default().push(item);
    }

    let mut cats_by_tpl: HashMap<Uuid, Vec<ChecklistCategoryView>> = HashMap::new();
    for cat in cats {
        let cat_items = items_by_cat.remove(&cat.id).unwrap_or_default();
        let cat_pts: i64 = cat_items
            .iter()
            .filter(|i| i.is_active)
            .map(|i| i64::from(i.points))
            .sum();
        cats_by_tpl
            .entry(cat.template_id)
            .or_default()
            .push(ChecklistCategoryView {
                id: cat.id,
                template_id: cat.template_id,
                name: cat.name,
                sort_order: cat.sort_order,
                total_points: cat_pts,
                items: cat_items,
            });
    }

    let mut out = Vec::with_capacity(tpls.len());
    for tpl in tpls {
        let tpl_cats = cats_by_tpl.remove(&tpl.id).unwrap_or_default();
        let total_points: i64 = tpl_cats.iter().map(|c| c.total_points).sum();
        let active_items_count: i64 = tpl_cats
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.is_active)
            .count() as i64;
        let critical_items_count: i64 = tpl_cats
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.is_active && i.is_critical)
            .count() as i64;
        out.push(ChecklistTemplateView {
            id: tpl.id,
            code: tpl.code,
            name: tpl.name,
            audit_type_id: tpl.audit_type_id,
            audit_type_name: tpl.audit_type_name,
            audit_type_color: tpl.audit_type_color,
            category_tag: tpl.category_tag,
            description: tpl.description,
            pass_score_pct: tpl.pass_score_pct,
            max_photos: tpl.max_photos,
            allow_na: tpl.allow_na,
            track_quantities: tpl.track_quantities,
            allow_assistants: tpl.allow_assistants,
            allow_absent_zero: tpl.allow_absent_zero,
            is_active: tpl.is_active,
            sort_order: tpl.sort_order,
            total_points,
            active_items_count,
            critical_items_count,
            inspections_count: tpl.inspections_count,
            categories: tpl_cats,
            created_at: tpl.created_at,
            updated_at: tpl.updated_at,
        });
    }

    Ok(out)
}

pub async fn list_templates(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<ChecklistTemplatesQuery>,
) -> Result<Json<Vec<ChecklistTemplateView>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para consultar el módulo de Checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let include_inactive = params.include_inactive.unwrap_or(false)
        && auth_user.has_perm("can_manage_checklist_templates");
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| crate::errors::db_err("list_templates acquire", e))?;
    let templates = load_templates_tree(&mut conn, include_inactive, None).await?;
    Ok(Json(templates))
}

pub async fn create_template(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateChecklistTemplateRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para crear o configurar plantillas de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden configurar plantillas globales de Checklist.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 120 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la plantilla debe tener entre 2 y 120 caracteres.".to_string(),
        ));
    }
    let pass_score = payload.pass_score_pct.unwrap_or(85);
    if !(1..=100).contains(&pass_score) {
        return Err((
            StatusCode::BAD_REQUEST,
            "El puntaje mínimo aprobatorio debe estar entre 1% y 100%.".to_string(),
        ));
    }
    let max_photos = payload.max_photos.unwrap_or(6);
    if !(0..=30).contains(&max_photos) {
        return Err((
            StatusCode::BAD_REQUEST,
            "El máximo de fotografías por inspección debe estar entre 0 y 30.".to_string(),
        ));
    }
    let description = sanitize_optional_text(payload.description.as_deref(), 500);
    let allow_na = payload.allow_na.unwrap_or(true);
    let track_quantities = payload.track_quantities.unwrap_or(false);
    let allow_assistants = payload.allow_assistants.unwrap_or(true);
    let allow_absent_zero = payload.allow_absent_zero.unwrap_or(false);
    let is_active = payload.is_active.unwrap_or(true);
    let sort_order = payload.sort_order.unwrap_or(50);

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_checklist_template begin", e))?;

    let resolved_audit = resolve_audit_type_tx(&mut tx, payload.audit_type_id).await?;
    let category_tag = resolve_template_category_label(&resolved_audit, payload.category_tag.as_deref());
    let audit_type_id = resolved_audit.as_ref().map(|(aid, _)| *aid);

    let base_code = normalize_template_code(name);
    let code_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM checklist_templates WHERE code = $1)")
            .bind(&base_code)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("create_checklist_template check code", e))?;

    let final_code = if code_exists {
        let suffix = Uuid::new_v4().simple().to_string();
        format!(
            "{}_{}",
            base_code.chars().take(46).collect::<String>(),
            suffix[..6].to_ascii_uppercase()
        )
    } else {
        base_code
    };

    let tpl_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO checklist_templates (
            code, name, audit_type_id, category_tag, description, pass_score_pct, max_photos,
            allow_na, track_quantities, allow_assistants, allow_absent_zero, is_active, sort_order, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)
        RETURNING id
        "#,
    )
    .bind(&final_code)
    .bind(name)
    .bind(audit_type_id)
    .bind(&category_tag)
    .bind(&description)
    .bind(pass_score)
    .bind(max_photos)
    .bind(allow_na)
    .bind(track_quantities)
    .bind(allow_assistants)
    .bind(allow_absent_zero)
    .bind(is_active)
    .bind(sort_order)
    .bind(auth_user.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_checklist_template insert", e))?;

    if let Some(starter_cat) = sanitize_optional_text(payload.starter_category_name.as_deref(), 120)
    {
        sqlx::query(
            "INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, $2, 10)",
        )
        .bind(tpl_id)
        .bind(starter_cat)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("create_checklist_template starter category", e))?;
    }

    let detail = format!("Categoría: {} · Mínimo: {}%", category_tag, pass_score);
    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "PLANTILLA_CHECKLIST_CREADA",
            title: &format!("Plantilla checklist creada: {}", name),
            details: Some(&detail),
            target_label: Some(name),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(tpl_id)).await?;
    let created = list.pop().ok_or_else(|| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "No se pudo recuperar la plantilla recién creada.".to_string(),
        )
    })?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_checklist_template commit", e))?;

    Ok(Json(created))
}

pub async fn update_template(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateChecklistTemplateRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para modificar plantillas de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden modificar plantillas globales de Checklist.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 120 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la plantilla debe tener entre 2 y 120 caracteres.".to_string(),
        ));
    }
    if let Some(p) = payload.pass_score_pct
        && !(1..=100).contains(&p)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "El puntaje mínimo aprobatorio debe estar entre 1% y 100%.".to_string(),
        ));
    }
    if let Some(m) = payload.max_photos
        && !(0..=30).contains(&m)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "El máximo de fotografías debe estar entre 0 y 30.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_checklist_template begin", e))?;

    let resolved_audit = resolve_audit_type_tx(&mut tx, payload.audit_type_id).await?;
    let category_tag = resolve_template_category_label(&resolved_audit, payload.category_tag.as_deref());
    let audit_type_id = resolved_audit.as_ref().map(|(aid, _)| *aid);
    let description = sanitize_optional_text(payload.description.as_deref(), 500);

    let updated: Option<Uuid> = sqlx::query_scalar(
        r#"
        UPDATE checklist_templates
        SET
            name = $1,
            audit_type_id = $2,
            category_tag = $3,
            description = $4,
            pass_score_pct = COALESCE($5, pass_score_pct),
            max_photos = COALESCE($6, max_photos),
            allow_na = COALESCE($7, allow_na),
            track_quantities = COALESCE($8, track_quantities),
            allow_assistants = COALESCE($9, allow_assistants),
            allow_absent_zero = COALESCE($10, allow_absent_zero),
            is_active = COALESCE($11, is_active),
            sort_order = COALESCE($12, sort_order),
            updated_by = $13,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $14
        RETURNING id
        "#,
    )
    .bind(name)
    .bind(audit_type_id)
    .bind(&category_tag)
    .bind(&description)
    .bind(payload.pass_score_pct)
    .bind(payload.max_photos)
    .bind(payload.allow_na)
    .bind(payload.track_quantities)
    .bind(payload.allow_assistants)
    .bind(payload.allow_absent_zero)
    .bind(payload.is_active)
    .bind(payload.sort_order)
    .bind(auth_user.user_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_checklist_template", e))?;

    if updated.is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        ));
    }

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "PLANTILLA_CHECKLIST_EDITADA",
            title: &format!("Plantilla checklist actualizada: {}", name),
            target_label: Some(name),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_checklist_template commit", e))?;

    Ok(Json(view))
}

pub async fn delete_template(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para eliminar plantillas de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden eliminar plantillas globales de Checklist.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_checklist_template begin", e))?;

    let deleted_name: Option<String> =
        sqlx::query_scalar("DELETE FROM checklist_templates WHERE id = $1 RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("delete_checklist_template", e))?;

    let Some(name) = deleted_name else {
        return Err((
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        ));
    };

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "PLANTILLA_CHECKLIST_ELIMINADA",
            title: &format!("Plantilla checklist eliminada: {}", name),
            target_label: Some(&name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_checklist_template commit", e))?;

    Ok(Json(serde_json::json!({ "deleted": true, "id": id })))
}

pub async fn create_category(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(template_id): Path<Uuid>,
    Json(payload): Json<CreateChecklistCategoryRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para modificar categorías de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden configurar categorías de Checklist.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 120 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la categoría debe tener entre 2 y 120 caracteres.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_category begin", e))?;
    let tpl_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM checklist_templates WHERE id = $1)")
            .bind(template_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("create_category check tpl", e))?;
    if !tpl_exists {
        return Err((
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        ));
    }

    let next_order: i32 = match payload.sort_order {
        Some(o) => o,
        None => sqlx::query_scalar::<_, i32>(
            "SELECT COALESCE(MAX(sort_order), 0) + 10 FROM checklist_categories WHERE template_id = $1",
        )
        .bind(template_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("create_category sort_order", e))?,
    };

    sqlx::query(
        "INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, $2, $3)",
    )
    .bind(template_id)
    .bind(name)
    .bind(next_order)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_category insert", e))?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "CATEGORIA_CHECKLIST_CREADA",
            title: &format!("Categoría checklist creada: {}", name),
            target_label: Some(name),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_category commit", e))?;
    Ok(Json(view))
}

pub async fn update_category(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateChecklistCategoryRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para modificar categorías de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden configurar categorías de Checklist.",
    )?;
    let name = payload.name.trim();
    if name.len() < 2 || name.len() > 120 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la categoría debe tener entre 2 y 120 caracteres.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_category begin", e))?;
    let tpl_id: Option<Uuid> = sqlx::query_scalar(
        r#"
        UPDATE checklist_categories
        SET name = $1, sort_order = COALESCE($2, sort_order), updated_at = CURRENT_TIMESTAMP
        WHERE id = $3
        RETURNING template_id
        "#,
    )
    .bind(name)
    .bind(payload.sort_order)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_category", e))?;

    let Some(template_id) = tpl_id else {
        return Err((
            StatusCode::NOT_FOUND,
            "Categoría de checklist no encontrada.".to_string(),
        ));
    };

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "CATEGORIA_CHECKLIST_EDITADA",
            title: &format!("Categoría checklist actualizada: {}", name),
            target_label: Some(name),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_category commit", e))?;
    Ok(Json(view))
}

pub async fn delete_category(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para eliminar categorías de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden eliminar categorías de Checklist.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_category begin", e))?;
    let deleted: Option<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM checklist_categories WHERE id = $1 RETURNING template_id, name",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_category", e))?;

    let Some((template_id, deleted_name)) = deleted else {
        return Err((
            StatusCode::NOT_FOUND,
            "Categoría de checklist no encontrada.".to_string(),
        ));
    };

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "CATEGORIA_CHECKLIST_ELIMINADA",
            title: &format!("Categoría checklist eliminada: {}", deleted_name),
            target_label: Some(&deleted_name),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_category commit", e))?;
    Ok(Json(view))
}

pub async fn create_item(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(category_id): Path<Uuid>,
    Json(payload): Json<CreateChecklistItemRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para crear ítems de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden configurar ítems de Checklist.",
    )?;
    let label = payload.label.trim();
    if label.len() < 2 || label.len() > 220 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La descripción del ítem debe tener entre 2 y 220 caracteres.".to_string(),
        ));
    }
    let points = payload.points.unwrap_or(10);
    if !(1..=100).contains(&points) {
        return Err((
            StatusCode::BAD_REQUEST,
            "El puntaje del ítem debe estar entre 1 y 100 puntos (sobre base 100 de la categoría)."
                .to_string(),
        ));
    }
    let expected_quantity = payload.expected_quantity.unwrap_or(1);
    if !(0..=9999).contains(&expected_quantity) {
        return Err((
            StatusCode::BAD_REQUEST,
            "La cantidad requerida debe estar entre 0 y 9999.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_item begin", e))?;

    let cat_row = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT template_id, name FROM checklist_categories WHERE id = $1",
    )
    .bind(category_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_item check category", e))?;
    let Some((template_id, cat_name)) = cat_row else {
        return Err((
            StatusCode::NOT_FOUND,
            "Categoría de checklist no encontrada.".to_string(),
        ));
    };

    let item_is_active = payload.is_active.unwrap_or(true);
    if item_is_active {
        let current_sum: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(points), 0)::BIGINT FROM checklist_items WHERE category_id = $1 AND is_active = TRUE",
        )
        .bind(category_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("create_item sum category", e))?;
        let next_sum = current_sum + i64::from(points);
        if next_sum > 100 {
            let available = (100 - current_sum).max(0);
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "La categoría '{}' sumaría {} pts. El total máximo por categoría es 100 pts (disponibles: {} pts).",
                    cat_name, next_sum, available
                ),
            ));
        }
    }

    let next_order: i32 = match payload.sort_order {
        Some(o) => o,
        None => sqlx::query_scalar::<_, i32>(
            "SELECT COALESCE(MAX(sort_order), 0) + 10 FROM checklist_items WHERE category_id = $1",
        )
        .bind(category_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("create_item sort_order", e))?,
    };

    sqlx::query(
        r#"
        INSERT INTO checklist_items (
            template_id, category_id, label, points, expected_quantity, is_critical, require_photo, is_active, sort_order
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
    )
    .bind(template_id)
    .bind(category_id)
    .bind(label)
    .bind(points)
    .bind(expected_quantity)
    .bind(payload.is_critical.unwrap_or(false))
    .bind(payload.require_photo.unwrap_or(false))
    .bind(item_is_active)
    .bind(next_order)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_item insert", e))?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "ITEM_CHECKLIST_CREADO",
            title: &format!("Ítem checklist creado: {}", label),
            target_label: Some(label),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_item commit", e))?;

    Ok(Json(view))
}

pub async fn update_item(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateChecklistItemRequest>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para modificar ítems de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden configurar ítems de Checklist.",
    )?;
    let label = payload.label.trim();
    if label.len() < 2 || label.len() > 220 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La descripción del ítem debe tener entre 2 y 220 caracteres.".to_string(),
        ));
    }
    if let Some(p) = payload.points
        && !(1..=100).contains(&p)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "El puntaje del ítem debe estar entre 1 y 100 puntos (sobre base 100 de la categoría)."
                .to_string(),
        ));
    }
    if let Some(q) = payload.expected_quantity
        && !(0..=9999).contains(&q)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "La cantidad requerida debe estar entre 0 y 9999.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_item begin", e))?;

    let item_meta = sqlx::query_as::<_, (Uuid, Uuid, String, i32, bool)>(
        r#"
        SELECT ci.template_id, ci.category_id, cc.name, ci.points, ci.is_active
        FROM checklist_items ci
        JOIN checklist_categories cc ON cc.id = ci.category_id
        WHERE ci.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_item lookup", e))?;
    let Some((template_id, category_id, cat_name, old_points, old_active)) = item_meta else {
        return Err((
            StatusCode::NOT_FOUND,
            "Ítem de checklist no encontrado.".to_string(),
        ));
    };

    let target_points = payload.points.unwrap_or(old_points);
    let target_active = payload.is_active.unwrap_or(old_active);
    if target_active {
        let other_sum: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(points), 0)::BIGINT FROM checklist_items WHERE category_id = $1 AND id <> $2 AND is_active = TRUE",
        )
        .bind(category_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("update_item sum category", e))?;
        let current_total = other_sum + if old_active { i64::from(old_points) } else { 0 };
        let next_total = other_sum + i64::from(target_points);
        if next_total > 100 && next_total >= current_total {
            let available = (100 - other_sum).max(0);
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "La categoría '{}' sumaría {} pts. El máximo por categoría es 100 pts (disponibles para este ítem: {} pts).",
                    cat_name, next_total, available
                ),
            ));
        }
    }

    sqlx::query(
        r#"
        UPDATE checklist_items
        SET
            label = $1,
            points = COALESCE($2, points),
            expected_quantity = COALESCE($3, expected_quantity),
            is_critical = COALESCE($4, is_critical),
            require_photo = COALESCE($5, require_photo),
            is_active = COALESCE($6, is_active),
            sort_order = COALESCE($7, sort_order),
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $8
        "#,
    )
    .bind(label)
    .bind(payload.points)
    .bind(payload.expected_quantity)
    .bind(payload.is_critical)
    .bind(payload.require_photo)
    .bind(payload.is_active)
    .bind(payload.sort_order)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_item", e))?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "ITEM_CHECKLIST_EDITADO",
            title: &format!("Ítem checklist actualizado: {}", label),
            target_label: Some(label),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_item commit", e))?;

    Ok(Json(view))
}

pub async fn delete_item(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<ChecklistTemplateView>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_checklist_templates",
        "No tienes permiso para eliminar ítems de Checklist.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo perfiles con alcance global (todas las bases y sistemas) pueden eliminar ítems de Checklist.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_item begin", e))?;
    let deleted: Option<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM checklist_items WHERE id = $1 RETURNING template_id, label",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_item", e))?;

    let Some((template_id, deleted_label)) = deleted else {
        return Err((
            StatusCode::NOT_FOUND,
            "Ítem de checklist no encontrado.".to_string(),
        ));
    };

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "ITEM_CHECKLIST_ELIMINADO",
            title: &format!("Ítem checklist eliminado: {}", deleted_label),
            target_label: Some(&deleted_label),
            ..Default::default()
        },
    )
    .await?;

    let mut list = load_templates_tree(&mut tx, true, Some(template_id)).await?;
    let view = list.pop().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_item commit", e))?;
    Ok(Json(view))
}

fn build_inspections_filter_sql(
    binds: &mut DynBindList,
    auth_user: &AuthenticatedUser,
    params: &ChecklistInspectionsQuery,
) -> Result<String, (StatusCode, String)> {
    let mut parts: Vec<String> = Vec::new();

    let base_clause = build_scoped_base_clause(
        binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
        auth_user,
    );
    if !base_clause.is_empty() {
        parts.push(base_clause);
    }

    if let Some(tech_id) = params.technician_id {
        let ph = binds.push_uuid(tech_id);
        parts.push(format!(
            "AND (ci.technician_id = {ph} OR EXISTS (SELECT 1 FROM checklist_inspection_assistants cia_f WHERE cia_f.inspection_id = ci.id AND cia_f.technician_id = {ph}))"
        ));
    }
    if let Some(contractor_id) = params.contractor_id {
        let ph = binds.push_uuid(contractor_id);
        parts.push(format!("AND ci.contractor_id = {ph}"));
    }
    if let Some(audit_type_id) = params.audit_type_id {
        let ph = binds.push_uuid(audit_type_id);
        parts.push(format!(
            "AND EXISTS (SELECT 1 FROM checklist_templates ct WHERE ct.id = ci.template_id AND ct.audit_type_id = {ph})"
        ));
    }
    if let Some(template_id) = params.template_id {
        let ph = binds.push_uuid(template_id);
        parts.push(format!("AND ci.template_id = {ph}"));
    }
    if let Some(status_raw) = params.result_status.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        let upper = status_raw.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "APROBADO" | "APROBADO_OBS" | "BAJO_META" | "REPROBADO_CRITICO" | "AUSENTE"
        ) {
            let ph = binds.push_text(upper);
            parts.push(format!("AND ci.result_status = {ph}"));
        }
    }
    if let Some(wf_raw) = params.workflow_status.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        let upper = wf_raw.to_ascii_uppercase();
        if upper == "PENDIENTE_REAPERTURA" {
            parts.push("AND ci.reopen_request_status = 'PENDIENTE'".to_string());
        } else if matches!(upper.as_str(), "EN_CURSO" | "FINALIZADA" | "REABIERTA") {
            let ph = binds.push_text(upper);
            parts.push(format!("AND ci.workflow_status = {ph}"));
        }
    }
    if let Some(df_raw) = params.date_from.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let parsed = parse_strict_iso_date(df_raw).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Fecha inicial inválida (usa formato YYYY-MM-DD).".to_string(),
            )
        })?;
        let ph = binds.push_date(parsed);
        parts.push(format!("AND ci.inspection_date >= {ph}"));
    }
    if let Some(dt_raw) = params.date_to.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let parsed = parse_strict_iso_date(dt_raw).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Fecha final inválida (usa formato YYYY-MM-DD).".to_string(),
            )
        })?;
        let ph = binds.push_date(parsed);
        parts.push(format!("AND ci.inspection_date <= {ph}"));
    }
    if let Some(search_raw) = params.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", escape_ilike_pattern(search_raw));
        let ph = binds.push_text(pat);
        parts.push(format!(
            "AND (ci.technician_name_snapshot ILIKE {ph} ESCAPE '\\' OR ci.template_name_snapshot ILIKE {ph} ESCAPE '\\' OR COALESCE(ci.contractor_name_snapshot, '') ILIKE {ph} ESCAPE '\\' OR ci.inspector_name_snapshot ILIKE {ph} ESCAPE '\\' OR COALESCE(ci.general_notes, '') ILIKE {ph} ESCAPE '\\' OR EXISTS (SELECT 1 FROM checklist_inspection_assistants cia_s WHERE cia_s.inspection_id = ci.id AND cia_s.technician_name_snapshot ILIKE {ph} ESCAPE '\\'))"
        ));
    }

    Ok(parts.join(" "))
}

pub async fn list_inspections(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<ChecklistInspectionsQuery>,
) -> Result<Json<ChecklistInspectionsListResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para consultar el historial de Checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let page = params.page.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(25).clamp(5, 100);
    let offset = (page - 1) * page_size;

    let mut filter_binds = DynBindList::starting_at(1);
    let filter_sql = build_inspections_filter_sql(&mut filter_binds, &auth_user, &params)?;

    let kpi_sql = format!(
        r#"
        SELECT
            COUNT(*)::BIGINT AS total_inspections,
            COUNT(DISTINCT ci.technician_id) FILTER (WHERE ci.workflow_status = 'FINALIZADA')::BIGINT AS distinct_technicians,
            COALESCE(ROUND(AVG(ci.score_pct) FILTER (WHERE ci.workflow_status = 'FINALIZADA'), 1), 0)::DOUBLE PRECISION AS avg_score_pct,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'FINALIZADA' AND ci.result_status = 'APROBADO')::BIGINT AS approved_count,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'FINALIZADA' AND ci.result_status = 'APROBADO_OBS')::BIGINT AS approved_obs_count,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'FINALIZADA' AND ci.result_status = 'BAJO_META')::BIGINT AS below_goal_count,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'FINALIZADA' AND ci.result_status = 'REPROBADO_CRITICO')::BIGINT AS critical_fail_count,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'FINALIZADA' AND ci.result_status = 'AUSENTE')::BIGINT AS absent_count,
            COALESCE((
                SELECT COUNT(*)::BIGINT
                FROM checklist_attachments ca
                JOIN checklist_inspections ci2 ON ci2.id = ca.inspection_id
                LEFT JOIN bases b ON b.id = ci2.base_id
                WHERE ci2.id IN (
                    SELECT ci.id FROM checklist_inspections ci
                    LEFT JOIN bases b ON b.id = ci.base_id
                    WHERE 1=1 {filter_sql}
                )
            ), 0)::BIGINT AS total_attachments,
            COUNT(*) FILTER (WHERE ci.workflow_status = 'EN_CURSO')::BIGINT AS in_progress_count,
            COUNT(*) FILTER (WHERE ci.reopen_request_status = 'PENDIENTE')::BIGINT AS pending_reopen_count
        FROM checklist_inspections ci
        LEFT JOIN bases b ON b.id = ci.base_id
        WHERE 1=1 {filter_sql}
        "#
    );

    let kpi_row = apply_dyn_binds_as::<KpiAggregateRow>(
        sqlx::query_as(&kpi_sql),
        filter_binds.values(),
    )
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_inspections kpis", e))?;

    let total_count = kpi_row.total_inspections;
    let total_pages = if total_count == 0 {
        1
    } else {
        (total_count + page_size - 1) / page_size
    };

    let mut page_binds = filter_binds.clone();
    let lim_ph = page_binds.push_i64(page_size);
    let off_ph = page_binds.push_i64(offset);

    let items_sql = format!(
        r#"
        SELECT {INSPECTION_SUMMARY_SELECT}
        {INSPECTION_SUMMARY_FROM}
        WHERE 1=1 {filter_sql}
        ORDER BY
            CASE ci.workflow_status WHEN 'EN_CURSO' THEN 0 WHEN 'REABIERTA' THEN 1 ELSE 2 END ASC,
            ci.inspection_date DESC,
            ci.created_at DESC
        LIMIT {lim_ph} OFFSET {off_ph}
        "#
    );

    let items = apply_dyn_binds_as::<ChecklistInspectionSummary>(
        sqlx::query_as(&items_sql),
        page_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_inspections items", e))?;

    let ranking_sql = format!(
        r#"
        SELECT
            ci.technician_id,
            MAX(ci.technician_name_snapshot) AS technician_name,
            MAX(COALESCE(b.name, ci.base_name_snapshot)) AS base_name,
            MAX(ci.contractor_name_snapshot) AS contractor_name,
            COUNT(*)::BIGINT AS inspections_count,
            COALESCE(ROUND(AVG(ci.score_pct), 1), 0)::DOUBLE PRECISION AS avg_score_pct,
            COUNT(*) FILTER (WHERE ci.result_status IN ('APROBADO', 'APROBADO_OBS'))::BIGINT AS approved_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'REPROBADO_CRITICO')::BIGINT AS critical_fail_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'BAJO_META')::BIGINT AS below_goal_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'AUSENTE')::BIGINT AS absent_count,
            MAX(ci.inspection_date) AS last_inspection_date
        FROM checklist_inspections ci
        LEFT JOIN bases b ON b.id = ci.base_id
        WHERE 1=1 {filter_sql}
          AND ci.workflow_status = 'FINALIZADA'
        GROUP BY ci.technician_id
        ORDER BY avg_score_pct DESC, inspections_count DESC, technician_name ASC
        LIMIT 50
        "#
    );

    let ranking = apply_dyn_binds_as::<ChecklistTechnicianRankingRow>(
        sqlx::query_as(&ranking_sql),
        filter_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_inspections ranking", e))?;

    Ok(Json(ChecklistInspectionsListResponse {
        items,
        total_count,
        page,
        page_size,
        total_pages,
        kpis: ChecklistInspectionsKpis {
            total_inspections: kpi_row.total_inspections,
            distinct_technicians: kpi_row.distinct_technicians,
            avg_score_pct: kpi_row.avg_score_pct,
            approved_count: kpi_row.approved_count,
            approved_obs_count: kpi_row.approved_obs_count,
            below_goal_count: kpi_row.below_goal_count,
            critical_fail_count: kpi_row.critical_fail_count,
            absent_count: kpi_row.absent_count,
            total_attachments: kpi_row.total_attachments,
            in_progress_count: kpi_row.in_progress_count,
            pending_reopen_count: kpi_row.pending_reopen_count,
        },
        ranking,
    }))
}

struct NormalizedAssistantInput {
    technician_id: Uuid,
    attendance_status: &'static str,
    absence_note: Option<String>,
}

fn normalize_assistant_inputs(
    primary_tech_id: Uuid,
    assistant_ids: &[Uuid],
    structured: Option<&[crate::models::ChecklistInspectionAssistantInput]>,
) -> Result<Vec<NormalizedAssistantInput>, (StatusCode, String)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(items) = structured {
        for item in items {
            if item.technician_id == primary_tech_id || !seen.insert(item.technician_id) {
                continue;
            }
            let att_raw = item
                .attendance_status
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("PRESENTE");
            let attendance_status = match att_raw.to_ascii_uppercase().as_str() {
                "PRESENTE" => "PRESENTE",
                "AUSENTE" => "AUSENTE",
                _ => {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        format!("Estado de asistencia inválido '{}' para auxiliar.", att_raw),
                    ));
                }
            };
            let absence_note = if attendance_status == "AUSENTE" {
                sanitize_optional_text(item.absence_note.as_deref(), 250)
            } else {
                None
            };
            out.push(NormalizedAssistantInput {
                technician_id: item.technician_id,
                attendance_status,
                absence_note,
            });
        }
        return Ok(out);
    }

    for raw_id in assistant_ids {
        if *raw_id != primary_tech_id && seen.insert(*raw_id) {
            out.push(NormalizedAssistantInput {
                technician_id: *raw_id,
                attendance_status: "PRESENTE",
                absence_note: None,
            });
        }
    }
    Ok(out)
}

async fn sync_inspection_assistants_tx<'e>(
    tx: &mut Transaction<'e, Postgres>,
    auth_user: &AuthenticatedUser,
    inspection_id: Uuid,
    primary_tech_id: Uuid,
    allow_assistants: bool,
    assistant_ids: &[Uuid],
    structured_assistants: Option<&[crate::models::ChecklistInspectionAssistantInput]>,
) -> Result<Vec<String>, (StatusCode, String)> {
    let entries = normalize_assistant_inputs(primary_tech_id, assistant_ids, structured_assistants)?;

    if !allow_assistants && !entries.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla está configurada como individual y no permite agregar auxiliares de cuadrilla."
                .to_string(),
        ));
    }

    sqlx::query("DELETE FROM checklist_inspection_assistants WHERE inspection_id = $1")
        .bind(inspection_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("sync_inspection_assistants delete", e))?;

    if entries.is_empty() {
        return Ok(Vec::new());
    }

    #[derive(sqlx::FromRow)]
    struct AssistTechRow {
        id: Uuid,
        full_name: String,
        base_id: Option<Uuid>,
        crew_role: String,
        is_active: bool,
    }

    let unique_ids: Vec<Uuid> = entries.iter().map(|e| e.technician_id).collect();
    let fetched = sqlx::query_as::<_, AssistTechRow>(
        r#"
        SELECT id, full_name, base_id, crew_role, is_active
        FROM technicians
        WHERE id = ANY($1::uuid[])
        "#,
    )
    .bind(&unique_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("sync_inspection_assistants fetch", e))?;

    let by_id: HashMap<Uuid, AssistTechRow> = fetched.into_iter().map(|r| (r.id, r)).collect();
    let mut names = Vec::with_capacity(entries.len());

    for entry in entries {
        let Some(row) = by_id.get(&entry.technician_id) else {
            return Err((
                StatusCode::BAD_REQUEST,
                "Uno de los auxiliares seleccionados ya no existe en el catálogo.".to_string(),
            ));
        };
        if !row.is_active {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("El técnico '{}' está inactivo y no puede agregarse como auxiliar.", row.full_name),
            ));
        }
        if !auth_user.all_bases && !auth_user.can_access_base(row.base_id) {
            return Err((
                StatusCode::FORBIDDEN,
                format!(
                    "No tienes acceso a la base del técnico '{}' para incluirlo como auxiliar.",
                    row.full_name
                ),
            ));
        }

        sqlx::query(
            r#"
            INSERT INTO checklist_inspection_assistants (
                inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot,
                attendance_status, absence_note
            )
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(inspection_id)
        .bind(row.id)
        .bind(&row.full_name)
        .bind(&row.crew_role)
        .bind(entry.attendance_status)
        .bind(&entry.absence_note)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("sync_inspection_assistants insert", e))?;

        let log_label = if entry.attendance_status == "AUSENTE" {
            match entry.absence_note.as_deref() {
                Some(note) => format!("{} [Ausente: {}]", row.full_name, note),
                None => format!("{} [Ausente]", row.full_name),
            }
        } else {
            row.full_name.clone()
        };
        names.push(log_label);
    }

    Ok(names)
}

async fn insert_validated_attachments<'e>(
    tx: &mut Transaction<'e, Postgres>,
    inspection_id: Uuid,
    uploads: &[ParsedPhotoUpload],
    meta_list: &[ChecklistPhotoMetaInput],
    valid_item_ids: &HashSet<Uuid>,
) -> Result<(), (StatusCode, String)> {
    for (idx, upload) in uploads.iter().enumerate() {
        let meta = meta_list.get(idx);
        let caption = sanitize_optional_text(meta.and_then(|m| m.caption.as_deref()), 160);
        let item_id = meta
            .and_then(|m| m.item_id)
            .filter(|id| valid_item_ids.contains(id));
        let original_size = meta
            .and_then(|m| m.original_size_bytes)
            .filter(|&v| v > 0);

        sqlx::query(
            r#"
            INSERT INTO checklist_attachments (
                inspection_id, item_id, caption, mime_type, width_px, height_px,
                file_size_bytes, original_size_bytes, sha256_hex, image_data
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(inspection_id)
        .bind(item_id)
        .bind(caption)
        .bind(&upload.validated.mime_type)
        .bind(upload.validated.width_px)
        .bind(upload.validated.height_px)
        .bind(upload.validated.file_size_bytes)
        .bind(original_size)
        .bind(&upload.validated.sha256_hex)
        .bind(&upload.bytes)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("insert checklist attachment", e))?;
    }
    Ok(())
}

async fn parse_multipart_inspection(
    mut multipart: Multipart,
) -> Result<(String, Vec<ParsedPhotoUpload>), (StatusCode, String)> {
    let mut payload_raw: Option<String> = None;
    let mut uploads: Vec<ParsedPhotoUpload> = Vec::new();

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Error leyendo formulario de inspección: {}", e),
        )
    })? {
        let name = field.name().unwrap_or_default().to_string();
        if name == "payload" {
            payload_raw = Some(field.text().await.map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("No se pudo leer el payload JSON de la inspección: {}", e),
                )
            })?);
        } else if name == "photos" || name == "file" || name == "photo" {
            if uploads.len() >= MAX_TEMPLATES_IMAGES_PER_INSPECTION {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Se superó el límite máximo absoluto de {} fotografías por envío.",
                        MAX_TEMPLATES_IMAGES_PER_INSPECTION
                    ),
                ));
            }
            let bytes = field.bytes().await.map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Error leyendo fotografía adjunta: {}", e),
                )
            })?;
            let idx = uploads.len() + 1;
            let validated = validate_checklist_image(&bytes, &format!("evidencia #{}", idx))?;
            uploads.push(ParsedPhotoUpload {
                bytes: bytes.to_vec(),
                validated,
            });
        }
    }

    let payload_str = payload_raw.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Falta el campo 'payload' con los datos de la inspección.".to_string(),
        )
    })?;
    Ok((payload_str, uploads))
}

async fn resolve_inspection_target_tx<'e>(
    tx: &mut Transaction<'e, Postgres>,
    auth_user: &AuthenticatedUser,
    technician_id: Uuid,
    req_base_id: Option<Uuid>,
) -> Result<(TechnicianLookupRow, Option<Uuid>, Option<String>), (StatusCode, String)> {
    let tech: TechnicianLookupRow = sqlx::query_as(
        r#"
        SELECT
            t.id,
            t.full_name,
            t.is_active,
            t.base_id,
            b.name AS base_name,
            t.contractor_id,
            c.name AS contractor_name
        FROM technicians t
        LEFT JOIN bases b ON b.id = t.base_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE t.id = $1
        "#,
    )
    .bind(technician_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("inspection tech lookup", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "El técnico seleccionado no existe en el catálogo.".to_string(),
        )
    })?;

    if !tech.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El técnico '{}' está inactivo y no puede ser evaluado en una nueva auditoría.",
                tech.full_name
            ),
        ));
    }

    if !auth_user.all_bases && !auth_user.can_access_base(tech.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización de base operativa para registrar inspecciones sobre este técnico."
                .to_string(),
        ));
    }

    let (resolved_base_id, resolved_base_name) = if let Some(req_base) = req_base_id {
        if let Some(tech_bid) = tech.base_id
            && tech_bid != req_base
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "La base operativa seleccionada no coincide con la base asignada al técnico."
                    .to_string(),
            ));
        }
        let b_name: Option<String> = sqlx::query_scalar("SELECT name FROM bases WHERE id = $1")
            .bind(req_base)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("inspection base lookup", e))?;
        let Some(name) = b_name else {
            return Err((
                StatusCode::BAD_REQUEST,
                "La base operativa seleccionada no existe.".to_string(),
            ));
        };
        (Some(req_base), Some(name))
    } else {
        (tech.base_id, tech.base_name.clone())
    };

    if !auth_user.all_bases && !auth_user.can_access_base(resolved_base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización de base operativa para registrar inspecciones en este técnico/base."
                .to_string(),
        ));
    }

    Ok((tech, resolved_base_id, resolved_base_name))
}

#[derive(sqlx::FromRow)]
struct DuplicateInspectionRow {
    id: Uuid,
    base_id: Option<Uuid>,
    workflow_status: String,
    reopen_request_status: Option<String>,
    inspector_name_snapshot: String,
}

async fn find_duplicate_inspection_tx<'e>(
    tx: &mut Transaction<'e, Postgres>,
    technician_id: Uuid,
    template_id: Uuid,
    inspection_date: NaiveDate,
    lock_before_check: bool,
) -> Result<Option<DuplicateInspectionRow>, (StatusCode, String)> {
    if lock_before_check {
        let lock_key = format!("chk:{technician_id}:{template_id}:{inspection_date}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(&lock_key)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("checklist dedup advisory lock", e))?;
    }

    let row = sqlx::query_as::<_, DuplicateInspectionRow>(
        r#"
        SELECT id, base_id, workflow_status, reopen_request_status, inspector_name_snapshot
        FROM checklist_inspections
        WHERE technician_id = $1 AND template_id = $2 AND inspection_date = $3
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(technician_id)
    .bind(template_id)
    .bind(inspection_date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("check existing inspection", e))?;

    Ok(row)
}

pub async fn check_existing_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<CheckExistingInspectionQuery>,
) -> Result<Json<CheckExistingInspectionResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para consultar Checklists.",
    )?;
    let inspection_date = match params
        .inspection_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => parse_strict_iso_date(raw).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Fecha de inspección inválida (usa formato YYYY-MM-DD).".to_string(),
            )
        })?,
        None => chrono::Local::now().date_naive(),
    };

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("check_existing_inspection begin", e))?;

    #[derive(sqlx::FromRow)]
    struct TechAccessRow {
        base_id: Option<Uuid>,
        full_name: String,
    }
    let tech = sqlx::query_as::<_, TechAccessRow>(
        "SELECT base_id, full_name FROM technicians WHERE id = $1",
    )
    .bind(params.technician_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("check_existing_inspection tech", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "El técnico seleccionado no existe en el catálogo.".to_string(),
        )
    })?;

    if !auth_user.all_bases && !auth_user.can_access_base(tech.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "No tienes autorización de base operativa para consultar auditorías de '{}'.",
                tech.full_name
            ),
        ));
    }

    let dup = find_duplicate_inspection_tx(
        &mut tx,
        params.technician_id,
        params.template_id,
        inspection_date,
        false,
    )
    .await?;
    if let Some(ref d) = dup
        && !auth_user.all_bases
        && !auth_user.can_access_base(d.base_id)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización para consultar auditorías de otra base.".to_string(),
        ));
    }
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("check_existing_inspection commit", e))?;

    Ok(Json(match dup {
        Some(r) => CheckExistingInspectionResponse {
            exists: true,
            existing_id: Some(r.id),
            workflow_status: Some(r.workflow_status),
            reopen_request_status: r.reopen_request_status,
            inspector_name: Some(r.inspector_name_snapshot),
        },
        None => CheckExistingInspectionResponse {
            exists: false,
            existing_id: None,
            workflow_status: None,
            reopen_request_status: None,
            inspector_name: None,
        },
    }))
}

pub async fn start_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<StartChecklistInspectionRequest>,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_apply_checklists",
        "No tienes permiso para iniciar auditorías de Checklist.",
    )?;

    let inspection_date = match payload
        .inspection_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => parse_strict_iso_date(raw).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Fecha de inspección inválida (usa formato YYYY-MM-DD).".to_string(),
            )
        })?,
        None => chrono::Local::now().date_naive(),
    };

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("start_inspection begin", e))?;
    let tpl_tree = load_templates_tree(&mut tx, true, Some(payload.template_id)).await?;
    let tpl = tpl_tree.into_iter().next().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    if !tpl.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla está inactiva y no admite nuevas auditorías.".to_string(),
        ));
    }

    let (tech, resolved_base_id, resolved_base_name) =
        resolve_inspection_target_tx(&mut tx, &auth_user, payload.technician_id, payload.base_id)
            .await?;

    validate_template_categories_base100(&tpl)?;

    if let Some(existing) = find_duplicate_inspection_tx(
        &mut tx,
        tech.id,
        tpl.id,
        inspection_date,
        true,
    )
    .await?
    {
        let status_lbl = match existing.workflow_status.as_str() {
            "EN_CURSO" => "EN CURSO",
            "REABIERTA" => "REABIERTA",
            _ => "FINALIZADA",
        };
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Ya existe una auditoría para {} con '{}' en la fecha {} (Estado: {}, Responsable: {}). No se permite duplicar auditorías en la misma fecha.",
                tech.full_name,
                tpl.name,
                inspection_date.format("%d/%m/%Y"),
                status_lbl,
                existing.inspector_name_snapshot
            ),
        ));
    }

    let mut template_items = Vec::new();
    let mut default_answers = Vec::new();
    for cat in &tpl.categories {
        for item in &cat.items {
            if !item.is_active {
                continue;
            }
            template_items.push(ScoreTemplateItem {
                id: item.id,
                category_key: cat.id.to_string(),
                category_name: cat.name.clone(),
                label: item.label.clone(),
                points: item.points,
                expected_quantity: item.expected_quantity,
                is_critical: item.is_critical,
                require_photo: item.require_photo,
            });
            default_answers.push(ChecklistAnswerInput {
                item_id: item.id,
                state: "pass".to_string(),
                note: None,
                actual_quantity: None,
            });
        }
    }

    let is_absent = payload.is_absent.unwrap_or(false);
    if is_absent && !tpl.allow_absent_zero {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla no califica ausencias con 0%. Activa 'Ausente = 0%' en Plantillas solo donde aplique."
                .to_string(),
        ));
    }

    let (computed, prepared_answers) = compute_checklist_score(
        tpl.pass_score_pct,
        tpl.allow_na,
        tpl.track_quantities,
        false,
        is_absent,
        &template_items,
        &default_answers,
    )?;

    let vehicle_plate = sanitize_optional_text(payload.vehicle_plate.as_deref(), 80);

    let inspection_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO checklist_inspections (
            template_id, template_name_snapshot, template_category_tag, pass_score_snapshot,
            technician_id, technician_name_snapshot, base_id, base_name_snapshot,
            contractor_id, contractor_name_snapshot, inspector_user_id, inspector_name_snapshot,
            vehicle_plate, inspection_date, earned_points, max_points, score_pct, result_status,
            workflow_status, started_at,
            critical_failed_count, minor_count, obs_count, fail_count, pass_count, na_count,
            allow_absent_zero_snapshot, is_absent
        )
        VALUES (
            $1, $2, $3, $4,
            $5, $6, $7, $8,
            $9, $10, $11, $12,
            $13, $14, $15, $16, $17, $18,
            'EN_CURSO', CURRENT_TIMESTAMP,
            $19, $20, $21, $22, $23, $24,
            $25, $26
        )
        RETURNING id
        "#,
    )
    .bind(tpl.id)
    .bind(&tpl.name)
    .bind(tpl.audit_type_name.as_deref().unwrap_or(&tpl.category_tag))
    .bind(tpl.pass_score_pct)
    .bind(tech.id)
    .bind(&tech.full_name)
    .bind(resolved_base_id)
    .bind(&resolved_base_name)
    .bind(tech.contractor_id)
    .bind(&tech.contractor_name)
    .bind(auth_user.user_id)
    .bind(&auth_user.full_name)
    .bind(&vehicle_plate)
    .bind(inspection_date)
    .bind(computed.earned_points)
    .bind(computed.max_points)
    .bind(computed.score_pct)
    .bind(computed.result_status)
    .bind(computed.critical_failed_count)
    .bind(computed.minor_count)
    .bind(computed.obs_count)
    .bind(computed.fail_count)
    .bind(computed.pass_count)
    .bind(computed.na_count)
    .bind(tpl.allow_absent_zero)
    .bind(is_absent)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("start_inspection insert", e))?;

    for ans in &prepared_answers {
        sqlx::query(
            r#"
            INSERT INTO checklist_inspection_answers (
                inspection_id, category_name, item_id, item_label,
                points_possible, points_earned, expected_quantity, actual_quantity, quantity_diff,
                is_critical, require_photo, state, note, sort_order
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(inspection_id)
        .bind(&ans.category_name)
        .bind(ans.item_id)
        .bind(&ans.item_label)
        .bind(ans.points_possible)
        .bind(f64::from(ans.points_earned))
        .bind(ans.expected_quantity)
        .bind(ans.actual_quantity)
        .bind(ans.quantity_diff)
        .bind(ans.is_critical)
        .bind(ans.require_photo)
        .bind(&ans.state)
        .bind(&ans.note)
        .bind(ans.sort_order)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("start_inspection insert answer", e))?;
    }

    let assistant_names = sync_inspection_assistants_tx(
        &mut tx,
        &auth_user,
        inspection_id,
        tech.id,
        tpl.allow_assistants,
        &payload.assistant_ids,
        payload.assistants.as_deref(),
    )
    .await?;

    let start_detail = if assistant_names.is_empty() {
        format!(
            "Plantilla: {} · Fecha auditoría: {}",
            tpl.name,
            inspection_date.format("%d/%m/%Y")
        )
    } else {
        format!(
            "Plantilla: {} · Fecha auditoría: {} · Auxiliares ({}): {}",
            tpl.name,
            inspection_date.format("%d/%m/%Y"),
            assistant_names.len(),
            assistant_names.join(", ")
        )
    };
    insert_inspection_log_tx(
        &mut tx,
        inspection_id,
        "AUDITORIA_INICIADA",
        "Auditoría iniciada y desbloqueada en campo",
        Some(&start_detail),
        &auth_user,
    )
    .await?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "AUDITORIA_INICIADA",
            title: &format!("Auditoría iniciada: {}", tech.full_name),
            details: Some(&start_detail),
            base_id: resolved_base_id,
            target_label: Some(&tech.full_name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("start_inspection commit", e))?;

    load_inspection_detail(pool.as_ref(), &auth_user, inspection_id)
        .await
        .map(Json)
}

fn require_checklist_expected_version(
    expected_version: Option<i32>,
) -> Result<i32, (StatusCode, String)> {
    expected_version.ok_or_else(|| {
        (
            StatusCode::PRECONDITION_REQUIRED,
            "Se requiere la versión actual de la auditoría (expected_version). Actualiza la vista e inténtalo de nuevo."
                .to_string(),
        )
    })
}

fn check_checklist_version(expected: i32, current: i32) -> Result<(), (StatusCode, String)> {
    if expected != current {
        return Err((
            StatusCode::CONFLICT,
            "Esta auditoría fue modificada por otro usuario o pestaña. Actualiza el detalle para ver los cambios más recientes."
                .to_string(),
        ));
    }
    Ok(())
}

pub async fn save_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    multipart: Multipart,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_apply_checklists",
        "No tienes permiso para editar o concluir auditorías.",
    )?;

    let (payload_str, uploads) = parse_multipart_inspection(multipart).await?;
    let payload: SaveChecklistInspectionPayload =
        serde_json::from_str(&payload_str).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Payload JSON inválido al guardar auditoría: {}", e),
            )
        })?;
    let exp_version = require_checklist_expected_version(payload.expected_version)?;

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("save_inspection begin", e))?;

    #[derive(sqlx::FromRow)]
    struct InspHeaderLockRow {
        id: Uuid,
        template_name_snapshot: String,
        pass_score_snapshot: i32,
        technician_id: Uuid,
        technician_name_snapshot: String,
        base_id: Option<Uuid>,
        workflow_status: String,
        version: i32,
        allow_na: bool,
        max_photos: i32,
        track_quantities: bool,
        allow_assistants: bool,
        allow_absent_zero: bool,
        is_absent: bool,
    }

    let hdr = sqlx::query_as::<_, InspHeaderLockRow>(
        r#"
        SELECT
            ci.id,
            ci.template_name_snapshot,
            ci.pass_score_snapshot,
            ci.technician_id,
            ci.technician_name_snapshot,
            ci.base_id,
            ci.workflow_status,
            ci.version,
            COALESCE(ct.allow_na, TRUE) AS allow_na,
            COALESCE(ct.max_photos, 12) AS max_photos,
            COALESCE(
                ct.track_quantities,
                EXISTS(
                    SELECT 1 FROM checklist_inspection_answers cia_q
                    WHERE cia_q.inspection_id = ci.id AND cia_q.expected_quantity IS NOT NULL
                )
            ) AS track_quantities,
            COALESCE(
                ct.allow_assistants,
                EXISTS(
                    SELECT 1 FROM checklist_inspection_assistants cia_a
                    WHERE cia_a.inspection_id = ci.id
                )
            ) AS allow_assistants,
            COALESCE(ct.allow_absent_zero, ci.allow_absent_zero_snapshot, FALSE) AS allow_absent_zero,
            ci.is_absent
        FROM checklist_inspections ci
        LEFT JOIN checklist_templates ct ON ct.id = ci.template_id
        WHERE ci.id = $1
        FOR UPDATE OF ci
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_inspection header lock", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Auditoría de checklist no encontrada.".to_string(),
        )
    })?;

    if !auth_user.all_bases && !auth_user.can_access_base(hdr.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para modificar auditorías de otra base operativa.".to_string(),
        ));
    }

    check_checklist_version(exp_version, hdr.version)?;

    if hdr.workflow_status == "FINALIZADA" {
        return Err((
            StatusCode::CONFLICT,
            "Esta auditoría ya está FINALIZADA. Solicita autorización de reapertura a Jefatura o Gerencia antes de editarla.".to_string(),
        ));
    }

    #[derive(sqlx::FromRow)]
    struct SnapshotAnswerMetaRow {
        id: Uuid,
        category_name: String,
        item_id: Option<Uuid>,
        item_label: String,
        points_possible: i32,
        expected_quantity: Option<i32>,
        is_critical: bool,
        require_photo: bool,
    }

    let snap_rows = sqlx::query_as::<_, SnapshotAnswerMetaRow>(
        r#"
        SELECT id, category_name, item_id, item_label, points_possible,
               expected_quantity, is_critical, require_photo
        FROM checklist_inspection_answers
        WHERE inspection_id = $1
        ORDER BY sort_order ASC, category_name ASC
        "#,
    )
    .bind(hdr.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_inspection answers snapshot", e))?;

    let mut template_items = Vec::with_capacity(snap_rows.len());
    let mut row_id_by_item_key: HashMap<Uuid, Uuid> = HashMap::with_capacity(snap_rows.len());
    let mut valid_item_ids = HashSet::new();

    for sr in &snap_rows {
        let key_id = sr.item_id.unwrap_or(sr.id);
        row_id_by_item_key.insert(key_id, sr.id);
        if let Some(orig_item_id) = sr.item_id {
            valid_item_ids.insert(orig_item_id);
        }
        template_items.push(ScoreTemplateItem {
            id: key_id,
            category_key: sr.category_name.clone(),
            category_name: sr.category_name.clone(),
            label: sr.item_label.clone(),
            points: sr.points_possible,
            expected_quantity: sr.expected_quantity.unwrap_or(1),
            is_critical: sr.is_critical,
            require_photo: sr.require_photo,
        });
    }

    let target_is_absent = payload.is_absent.unwrap_or(hdr.is_absent);
    if target_is_absent && !hdr.allow_absent_zero && !hdr.is_absent {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla está configurada para no calificar ausencias con 0%."
                .to_string(),
        ));
    }

    let (computed, prepared_answers) = compute_checklist_score(
        hdr.pass_score_snapshot,
        hdr.allow_na,
        hdr.track_quantities,
        payload.conclude,
        target_is_absent,
        &template_items,
        &payload.answers,
    )?;

    let mut removed_count: u64 = 0;
    if !payload.removed_attachment_ids.is_empty() {
        let del = sqlx::query(
            "DELETE FROM checklist_attachments WHERE inspection_id = $1 AND id = ANY($2::uuid[])",
        )
        .bind(hdr.id)
        .bind(&payload.removed_attachment_ids)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection remove attachments", e))?;
        removed_count = del.rows_affected();
    }

    for upd in &payload.attachment_item_updates {
        let valid_target = upd.item_id.filter(|iid| valid_item_ids.contains(iid));
        sqlx::query(
            "UPDATE checklist_attachments SET item_id = $1 WHERE id = $2 AND inspection_id = $3",
        )
        .bind(valid_target)
        .bind(upd.attachment_id)
        .bind(hdr.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection update attachment item", e))?;
    }

    let existing_att_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::BIGINT FROM checklist_attachments WHERE inspection_id = $1",
    )
    .bind(hdr.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_inspection count attachments", e))?;

    let total_photos_after = (existing_att_count as usize) + uploads.len();
    if total_photos_after > hdr.max_photos as usize {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Esta plantilla permite máximo {} fotografías en total (quedarían {}).",
                hdr.max_photos, total_photos_after
            ),
        ));
    }

    let mut covered_item_ids: HashSet<Uuid> = if payload.conclude {
        let kept_item_ids: Vec<Option<Uuid>> = sqlx::query_scalar(
            "SELECT item_id FROM checklist_attachments WHERE inspection_id = $1 AND item_id IS NOT NULL",
        )
        .bind(hdr.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection kept item ids", e))?;
        kept_item_ids.into_iter().flatten().collect()
    } else {
        HashSet::new()
    };
    if payload.conclude {
        for idx in 0..uploads.len() {
            if let Some(iid) = payload
                .photo_meta
                .get(idx)
                .and_then(|m| m.item_id)
                .filter(|id| valid_item_ids.contains(id))
            {
                covered_item_ids.insert(iid);
            }
        }
        validate_required_item_photos(
            &computed.required_photo_items,
            &covered_item_ids,
            &valid_item_ids,
            hdr.max_photos,
            total_photos_after,
        )?;
    }

    for ans in &prepared_answers {
        let Some(&answer_row_id) = row_id_by_item_key.get(&ans.item_id) else {
            continue;
        };
        sqlx::query(
            r#"
            UPDATE checklist_inspection_answers
            SET
                points_earned = $2,
                expected_quantity = $3,
                actual_quantity = $4,
                quantity_diff = $5,
                state = $6,
                note = $7
            WHERE id = $1
            "#,
        )
        .bind(answer_row_id)
        .bind(f64::from(ans.points_earned))
        .bind(ans.expected_quantity)
        .bind(ans.actual_quantity)
        .bind(ans.quantity_diff)
        .bind(&ans.state)
        .bind(&ans.note)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection update answer", e))?;
    }

    insert_validated_attachments(
        &mut tx,
        hdr.id,
        &uploads,
        &payload.photo_meta,
        &valid_item_ids,
    )
    .await?;

    let synced_assistants = if payload.assistants.is_some() || payload.assistant_ids.is_some() {
        Some(
            sync_inspection_assistants_tx(
                &mut tx,
                &auth_user,
                hdr.id,
                hdr.technician_id,
                hdr.allow_assistants,
                payload.assistant_ids.as_deref().unwrap_or(&[]),
                payload.assistants.as_deref(),
            )
            .await?,
        )
    } else {
        None
    };

    let general_notes = sanitize_optional_text(payload.general_notes.as_deref(), 1500);
    let update_vehicle_plate = payload.vehicle_plate.is_some();
    let vehicle_plate_val = payload
        .vehicle_plate
        .as_deref()
        .and_then(|raw| sanitize_optional_text(Some(raw), 80));
    let next_workflow = if payload.conclude {
        "FINALIZADA"
    } else {
        hdr.workflow_status.as_str()
    };

    if payload.conclude {
        sqlx::query(
            r#"
            UPDATE checklist_inspections
            SET
                earned_points = $2,
                max_points = $3,
                score_pct = $4,
                result_status = $5,
                critical_failed_count = $6,
                minor_count = $7,
                obs_count = $8,
                fail_count = $9,
                pass_count = $10,
                na_count = $11,
                general_notes = $12,
                vehicle_plate = CASE WHEN $15 THEN $16 ELSE vehicle_plate END,
                is_absent = $17,
                workflow_status = 'FINALIZADA',
                concluded_at = CURRENT_TIMESTAMP,
                concluded_by = $13,
                concluded_by_name = $14,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(hdr.id)
        .bind(computed.earned_points)
        .bind(computed.max_points)
        .bind(computed.score_pct)
        .bind(computed.result_status)
        .bind(computed.critical_failed_count)
        .bind(computed.minor_count)
        .bind(computed.obs_count)
        .bind(computed.fail_count)
        .bind(computed.pass_count)
        .bind(computed.na_count)
        .bind(&general_notes)
        .bind(auth_user.user_id)
        .bind(&auth_user.full_name)
        .bind(update_vehicle_plate)
        .bind(&vehicle_plate_val)
        .bind(target_is_absent)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection conclude header", e))?;
    } else {
        sqlx::query(
            r#"
            UPDATE checklist_inspections
            SET
                earned_points = $2,
                max_points = $3,
                score_pct = $4,
                result_status = $5,
                critical_failed_count = $6,
                minor_count = $7,
                obs_count = $8,
                fail_count = $9,
                pass_count = $10,
                na_count = $11,
                general_notes = $12,
                vehicle_plate = CASE WHEN $13 THEN $14 ELSE vehicle_plate END,
                is_absent = $15,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(hdr.id)
        .bind(computed.earned_points)
        .bind(computed.max_points)
        .bind(computed.score_pct)
        .bind(computed.result_status)
        .bind(computed.critical_failed_count)
        .bind(computed.minor_count)
        .bind(computed.obs_count)
        .bind(computed.fail_count)
        .bind(computed.pass_count)
        .bind(computed.na_count)
        .bind(&general_notes)
        .bind(update_vehicle_plate)
        .bind(&vehicle_plate_val)
        .bind(target_is_absent)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_inspection draft header", e))?;
    }

    let action_code = if payload.conclude {
        if hdr.workflow_status == "REABIERTA" {
            "AUDITORIA_RECONCLUIDA"
        } else {
            "AUDITORIA_CONCLUIDA"
        }
    } else {
        "AVANCE_GUARDADO"
    };
    let action_title = if payload.conclude {
        if hdr.workflow_status == "REABIERTA" {
            "Auditoría re-concluida tras reapertura"
        } else {
            "Auditoría concluida y cerrada"
        }
    } else {
        "Avance y evidencias guardadas en curso"
    };
    let detail_msg = match synced_assistants.as_ref() {
        Some(names) if !names.is_empty() => format!(
            "{} · Global: {:.1}% ({}) · Fotos: +{} / -{} (total {}) · Auxiliares ({}): {}",
            hdr.template_name_snapshot,
            computed.score_pct,
            computed.result_status,
            uploads.len(),
            removed_count,
            total_photos_after,
            names.len(),
            names.join(", ")
        ),
        _ => format!(
            "{} · Global: {:.1}% ({}) · Fotos: +{} / -{} (total {})",
            hdr.template_name_snapshot,
            computed.score_pct,
            computed.result_status,
            uploads.len(),
            removed_count,
            total_photos_after
        ),
    };
    insert_inspection_log_tx(
        &mut tx,
        hdr.id,
        action_code,
        action_title,
        Some(&detail_msg),
        &auth_user,
    )
    .await?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: action_code,
            title: &format!("{}: {}", action_title, hdr.technician_name_snapshot),
            details: Some(&format!("Flujo: {} · {}", next_workflow, detail_msg)),
            base_id: hdr.base_id,
            target_label: Some(&hdr.technician_name_snapshot),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("save_inspection commit", e))?;

    load_inspection_detail(pool.as_ref(), &auth_user, hdr.id)
        .await
        .map(Json)
}

pub async fn request_reopen_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<RequestReopenInspectionPayload>,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_apply_checklists",
        "No tienes permiso para solicitar la reapertura de auditorías.",
    )?;
    if auth_user.has_perm("can_approve_checklist_reopen") {
        return Err((
            StatusCode::BAD_REQUEST,
            "Tu nivel cuenta con autorización directa para reabrir auditorías; utiliza Reabrir Auditoría directamente."
                .to_string(),
        ));
    }
    let reason = payload.reason.trim();
    if reason.len() < 5 || reason.len() > 500 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Indica el motivo de la reapertura (mínimo 5 caracteres, ej. foto faltante)."
                .to_string(),
        ));
    }

    let exp_version = require_checklist_expected_version(payload.expected_version)?;

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("request_reopen begin", e))?;

    let row = sqlx::query_as::<_, (Uuid, Option<Uuid>, String, String, Option<String>, i32)>(
        r#"
        SELECT id, base_id, technician_name_snapshot, workflow_status, reopen_request_status, version
        FROM checklist_inspections
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("request_reopen lookup", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Auditoría de checklist no encontrada.".to_string(),
        )
    })?;

    if !auth_user.all_bases && !auth_user.can_access_base(row.1) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para gestionar auditorías de otra base.".to_string(),
        ));
    }
    check_checklist_version(exp_version, row.5)?;
    if row.3 != "FINALIZADA" {
        return Err((
            StatusCode::BAD_REQUEST,
            "Solo se puede solicitar reapertura de auditorías que ya están FINALIZADAS."
                .to_string(),
        ));
    }
    if row.4.as_deref() == Some("PENDIENTE") {
        return Err((
            StatusCode::CONFLICT,
            "Ya existe una solicitud de reapertura pendiente para esta auditoría.".to_string(),
        ));
    }

    sqlx::query(
        r#"
        UPDATE checklist_inspections
        SET
            reopen_request_status = 'PENDIENTE',
            reopen_requested_by = $2,
            reopen_requested_by_name = $3,
            reopen_requested_at = CURRENT_TIMESTAMP,
            reopen_request_reason = $4,
            reopen_reviewed_by = NULL,
            reopen_reviewed_by_name = NULL,
            reopen_reviewed_at = NULL,
            reopen_review_note = NULL,
            reopen_requester_seen_at = NULL,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(auth_user.user_id)
    .bind(&auth_user.full_name)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("request_reopen update", e))?;

    insert_inspection_log_tx(
        &mut tx,
        id,
        "REAPERTURA_SOLICITADA",
        "Solicitud de reapertura enviada a Jefatura / Gerencia",
        Some(reason),
        &auth_user,
    )
    .await?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "REAPERTURA_SOLICITADA",
            title: &format!("Solicitud reapertura auditoría: {}", row.2),
            details: Some(reason),
            base_id: row.1,
            target_label: Some(&row.2),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("request_reopen commit", e))?;

    load_inspection_detail(pool.as_ref(), &auth_user, id)
        .await
        .map(Json)
}

pub async fn review_reopen_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<ReviewReopenInspectionPayload>,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_approve_checklist_reopen",
        "Solo Jefatura, Gerencia o usuarios autorizados pueden aprobar/reabrir auditorías finalizadas.",
    )?;

    let decision = payload.decision.trim().to_ascii_uppercase();
    let approve = match decision.as_str() {
        "APPROVE" | "APPROVED" | "APROBAR" => true,
        "REJECT" | "REJECTED" | "RECHAZAR" => false,
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "Decisión inválida. Usa APPROVE o REJECT.".to_string(),
            ));
        }
    };
    let note = sanitize_optional_text(payload.note.as_deref(), 500);

    let exp_version = require_checklist_expected_version(payload.expected_version)?;

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("review_reopen begin", e))?;

    let row = sqlx::query_as::<_, (Uuid, Option<Uuid>, String, String, Option<String>, Option<String>, i32)>(
        r#"
        SELECT id, base_id, technician_name_snapshot, workflow_status,
               reopen_request_status, reopen_request_reason, version
        FROM checklist_inspections
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("review_reopen lookup", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Auditoría de checklist no encontrada.".to_string(),
        )
    })?;

    if !auth_user.all_bases && !auth_user.can_access_base(row.1) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para autorizar reaperturas fuera de tus bases.".to_string(),
        ));
    }
    check_checklist_version(exp_version, row.6)?;
    if row.3 != "FINALIZADA" {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta auditoría ya se encuentra abierta o en curso.".to_string(),
        ));
    }
    let has_pending = row.4.as_deref() == Some("PENDIENTE");
    if !approve && !has_pending {
        return Err((
            StatusCode::BAD_REQUEST,
            "No hay ninguna solicitud de reapertura pendiente para rechazar.".to_string(),
        ));
    }
    if approve && !has_pending && note.as_deref().map(str::len).unwrap_or(0) < 5 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Indica el motivo de reapertura directa (mínimo 5 caracteres).".to_string(),
        ));
    }

    if approve {
        let effective_reason = row.5.clone().or_else(|| note.clone());
        sqlx::query(
            r#"
            UPDATE checklist_inspections
            SET
                workflow_status = 'REABIERTA',
                reopen_request_status = 'APROBADA',
                reopen_requested_by = CASE WHEN $6 THEN reopen_requested_by ELSE NULL END,
                reopen_requested_by_name = CASE WHEN $6 THEN reopen_requested_by_name ELSE NULL END,
                reopen_requested_at = CASE WHEN $6 THEN reopen_requested_at ELSE NULL END,
                reopen_request_reason = CASE WHEN $6 THEN COALESCE(reopen_request_reason, $2) ELSE $2 END,
                reopen_reviewed_by = $3,
                reopen_reviewed_by_name = $4,
                reopen_reviewed_at = CURRENT_TIMESTAMP,
                reopen_review_note = $5,
                reopen_requester_seen_at = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(id)
        .bind(&effective_reason)
        .bind(auth_user.user_id)
        .bind(&auth_user.full_name)
        .bind(&note)
        .bind(has_pending)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("review_reopen approve", e))?;

        let log_title = if has_pending {
            "Reapertura autorizada por Jefatura / Gerencia"
        } else {
            "Auditoría reabierta directamente por autorización"
        };
        let log_detail = note.clone().or(effective_reason);
        insert_inspection_log_tx(
            &mut tx,
            id,
            "REAPERTURA_APROBADA",
            log_title,
            log_detail.as_deref(),
            &auth_user,
        )
        .await?;

        log_actor_event_tx(
            &mut tx,
            &auth_user,
            ActivityEvent {
                module: "CHECKLISTS",
                action_type: "REAPERTURA_APROBADA",
                title: &format!("{}: {}", log_title, row.2),
                details: log_detail.as_deref(),
                base_id: row.1,
                target_label: Some(&row.2),
                ..Default::default()
            },
        )
        .await?;
    } else {
        sqlx::query(
            r#"
            UPDATE checklist_inspections
            SET
                reopen_request_status = 'RECHAZADA',
                reopen_reviewed_by = $2,
                reopen_reviewed_by_name = $3,
                reopen_reviewed_at = CURRENT_TIMESTAMP,
                reopen_review_note = $4,
                reopen_requester_seen_at = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(id)
        .bind(auth_user.user_id)
        .bind(&auth_user.full_name)
        .bind(&note)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("review_reopen reject", e))?;

        insert_inspection_log_tx(
            &mut tx,
            id,
            "REAPERTURA_RECHAZADA",
            "Solicitud de reapertura rechazada",
            note.as_deref(),
            &auth_user,
        )
        .await?;

        log_actor_event_tx(
            &mut tx,
            &auth_user,
            ActivityEvent {
                module: "CHECKLISTS",
                action_type: "REAPERTURA_RECHAZADA",
                title: &format!("Reapertura rechazada: {}", row.2),
                details: note.as_deref(),
                base_id: row.1,
                target_label: Some(&row.2),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("review_reopen commit", e))?;

    load_inspection_detail(pool.as_ref(), &auth_user, id)
        .await
        .map(Json)
}

pub async fn create_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_apply_checklists",
        "No tienes permiso para aplicar inspecciones o guardar checklists.",
    )?;

    let (payload_str, uploads) = parse_multipart_inspection(multipart).await?;
    let payload: CreateChecklistInspectionPayload =
        serde_json::from_str(&payload_str).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Payload JSON de inspección inválido: {}", e),
            )
        })?;

    let inspection_date = match payload
        .inspection_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => parse_strict_iso_date(raw).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Fecha de inspección inválida (usa formato YYYY-MM-DD).".to_string(),
            )
        })?,
        None => chrono::Local::now().date_naive(),
    };

    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_inspection begin", e))?;
    let tpl_tree = load_templates_tree(&mut tx, true, Some(payload.template_id)).await?;
    let tpl = tpl_tree.into_iter().next().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Plantilla de checklist no encontrada.".to_string(),
        )
    })?;
    if !tpl.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla está inactiva y no admite nuevas inspecciones.".to_string(),
        ));
    }

    let (tech, resolved_base_id, resolved_base_name) =
        resolve_inspection_target_tx(&mut tx, &auth_user, payload.technician_id, payload.base_id)
            .await?;

    validate_template_categories_base100(&tpl)?;
    if uploads.len() > tpl.max_photos as usize {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Esta plantilla permite máximo {} fotografías (se enviaron {}).",
                tpl.max_photos,
                uploads.len()
            ),
        ));
    }

    if let Some(existing) = find_duplicate_inspection_tx(
        &mut tx,
        tech.id,
        tpl.id,
        inspection_date,
        true,
    )
    .await?
    {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Ya existe una auditoría para {} con '{}' en la fecha {} (Estado: {}, Responsable: {}).",
                tech.full_name,
                tpl.name,
                inspection_date.format("%d/%m/%Y"),
                existing.workflow_status,
                existing.inspector_name_snapshot
            ),
        ));
    }

    let mut template_items = Vec::new();
    let mut valid_item_ids = HashSet::new();
    for cat in &tpl.categories {
        for item in &cat.items {
            if !item.is_active {
                continue;
            }
            valid_item_ids.insert(item.id);
            template_items.push(ScoreTemplateItem {
                id: item.id,
                category_key: cat.id.to_string(),
                category_name: cat.name.clone(),
                label: item.label.clone(),
                points: item.points,
                expected_quantity: item.expected_quantity,
                is_critical: item.is_critical,
                require_photo: item.require_photo,
            });
        }
    }

    let is_absent = payload.is_absent.unwrap_or(false);
    if is_absent && !tpl.allow_absent_zero {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta plantilla está configurada para no calificar ausencias con 0%. Activa 'Ausente = 0%' en Plantillas solo donde aplique."
                .to_string(),
        ));
    }

    let (computed, prepared_answers) = compute_checklist_score(
        tpl.pass_score_pct,
        tpl.allow_na,
        tpl.track_quantities,
        true,
        is_absent,
        &template_items,
        &payload.answers,
    )?;

    let mut create_covered_item_ids: HashSet<Uuid> = HashSet::new();
    for idx in 0..uploads.len() {
        if let Some(iid) = payload
            .photo_meta
            .get(idx)
            .and_then(|m| m.item_id)
            .filter(|id| valid_item_ids.contains(id))
        {
            create_covered_item_ids.insert(iid);
        }
    }
    validate_required_item_photos(
        &computed.required_photo_items,
        &create_covered_item_ids,
        &valid_item_ids,
        tpl.max_photos,
        uploads.len(),
    )?;

    let general_notes = sanitize_optional_text(payload.general_notes.as_deref(), 1500);
    let vehicle_plate = sanitize_optional_text(payload.vehicle_plate.as_deref(), 80);

    let inspection_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO checklist_inspections (
            template_id, template_name_snapshot, template_category_tag, pass_score_snapshot,
            technician_id, technician_name_snapshot, base_id, base_name_snapshot,
            contractor_id, contractor_name_snapshot, inspector_user_id, inspector_name_snapshot,
            vehicle_plate, inspection_date, earned_points, max_points, score_pct, result_status,
            workflow_status, started_at, concluded_at, concluded_by, concluded_by_name,
            critical_failed_count, minor_count, obs_count, fail_count, pass_count, na_count, general_notes,
            allow_absent_zero_snapshot, is_absent
        )
        VALUES (
            $1, $2, $3, $4,
            $5, $6, $7, $8,
            $9, $10, $11, $12,
            $13, $14, $15, $16, $17, $18,
            'FINALIZADA', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, $11, $12,
            $19, $20, $21, $22, $23, $24, $25,
            $26, $27
        )
        RETURNING id
        "#,
    )
    .bind(tpl.id)
    .bind(&tpl.name)
    .bind(tpl.audit_type_name.as_deref().unwrap_or(&tpl.category_tag))
    .bind(tpl.pass_score_pct)
    .bind(tech.id)
    .bind(&tech.full_name)
    .bind(resolved_base_id)
    .bind(&resolved_base_name)
    .bind(tech.contractor_id)
    .bind(&tech.contractor_name)
    .bind(auth_user.user_id)
    .bind(&auth_user.full_name)
    .bind(&vehicle_plate)
    .bind(inspection_date)
    .bind(computed.earned_points)
    .bind(computed.max_points)
    .bind(computed.score_pct)
    .bind(computed.result_status)
    .bind(computed.critical_failed_count)
    .bind(computed.minor_count)
    .bind(computed.obs_count)
    .bind(computed.fail_count)
    .bind(computed.pass_count)
    .bind(computed.na_count)
    .bind(&general_notes)
    .bind(tpl.allow_absent_zero)
    .bind(is_absent)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_inspection insert header", e))?;

    for ans in &prepared_answers {
        sqlx::query(
            r#"
            INSERT INTO checklist_inspection_answers (
                inspection_id, category_name, item_id, item_label,
                points_possible, points_earned, expected_quantity, actual_quantity, quantity_diff,
                is_critical, require_photo, state, note, sort_order
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(inspection_id)
        .bind(&ans.category_name)
        .bind(ans.item_id)
        .bind(&ans.item_label)
        .bind(ans.points_possible)
        .bind(f64::from(ans.points_earned))
        .bind(ans.expected_quantity)
        .bind(ans.actual_quantity)
        .bind(ans.quantity_diff)
        .bind(ans.is_critical)
        .bind(ans.require_photo)
        .bind(&ans.state)
        .bind(&ans.note)
        .bind(ans.sort_order)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("create_inspection insert answer", e))?;
    }

    insert_validated_attachments(
        &mut tx,
        inspection_id,
        &uploads,
        &payload.photo_meta,
        &valid_item_ids,
    )
    .await?;

    let assistant_names = sync_inspection_assistants_tx(
        &mut tx,
        &auth_user,
        inspection_id,
        tech.id,
        tpl.allow_assistants,
        &payload.assistant_ids,
        payload.assistants.as_deref(),
    )
    .await?;

    let audit_detail = if assistant_names.is_empty() {
        format!(
            "{} · Global: {:.1}% · Estado: {} · Fotos: {}",
            tpl.name,
            computed.score_pct,
            computed.result_status,
            uploads.len()
        )
    } else {
        format!(
            "{} · Global: {:.1}% · Estado: {} · Fotos: {} · Auxiliares: {}",
            tpl.name,
            computed.score_pct,
            computed.result_status,
            uploads.len(),
            assistant_names.join(", ")
        )
    };
    insert_inspection_log_tx(
        &mut tx,
        inspection_id,
        "AUDITORIA_CONCLUIDA",
        "Auditoría aplicada y concluida",
        Some(&audit_detail),
        &auth_user,
    )
    .await?;

    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "INSPECCION_REGISTRADA",
            title: &format!("Inspección aplicada a {}", tech.full_name),
            details: Some(&audit_detail),
            base_id: resolved_base_id,
            target_label: Some(&tech.full_name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_inspection commit", e))?;

    load_inspection_detail(pool.as_ref(), &auth_user, inspection_id).await.map(Json)
}

async fn load_inspection_detail(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    id: Uuid,
) -> Result<ChecklistInspectionDetail, (StatusCode, String)> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("get_inspection_detail begin tx", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("get_inspection_detail isolation", e))?;

    let detail = load_inspection_detail_on_conn(&mut tx, auth_user, id).await?;
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("get_inspection_detail commit", e))?;
    Ok(detail)
}

async fn load_inspection_detail_on_conn(
    conn: &mut sqlx::PgConnection,
    auth_user: &AuthenticatedUser,
    id: Uuid,
) -> Result<ChecklistInspectionDetail, (StatusCode, String)> {
    let detail_sql = format!(
        r#"
        SELECT {INSPECTION_SUMMARY_SELECT}
        {INSPECTION_SUMMARY_FROM}
        WHERE ci.id = $1
        "#
    );
    let summary = sqlx::query_as::<_, ChecklistInspectionSummary>(&detail_sql)
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("get_inspection_detail summary", e))?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            "Inspección de checklist no encontrada.".to_string(),
        )
    })?;

    if !auth_user.all_bases && !auth_user.can_access_base(summary.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para consultar inspecciones fuera de tus bases asignadas."
                .to_string(),
        ));
    }

    let answers = sqlx::query_as::<_, ChecklistInspectionAnswerView>(
        r#"
        SELECT
            id, category_name, item_id, item_label, points_possible,
            points_earned::DOUBLE PRECISION AS points_earned,
            expected_quantity, actual_quantity, quantity_diff,
            is_critical, require_photo, state, note, sort_order
        FROM checklist_inspection_answers
        WHERE inspection_id = $1
        ORDER BY sort_order ASC, category_name ASC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("get_inspection_detail answers", e))?;

    let category_scores = build_category_scores_from_answers(&answers);

    let logs = sqlx::query_as::<_, ChecklistInspectionLogView>(
        r#"
        SELECT id, inspection_id, action_type, title, details, actor_user_id, actor_name, created_at
        FROM checklist_inspection_logs
        WHERE inspection_id = $1
        ORDER BY created_at DESC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("get_inspection_detail logs", e))?;

    let assistants = sqlx::query_as::<_, ChecklistInspectionAssistantView>(
        r#"
        SELECT
            id,
            technician_id,
            technician_name_snapshot AS technician_name,
            crew_role_snapshot AS crew_role,
            attendance_status,
            absence_note
        FROM checklist_inspection_assistants
        WHERE inspection_id = $1
        ORDER BY created_at ASC, technician_name_snapshot ASC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("get_inspection_detail assistants", e))?;

    #[derive(sqlx::FromRow)]
    struct AttachMetaSql {
        id: Uuid,
        item_id: Option<Uuid>,
        caption: Option<String>,
        mime_type: String,
        width_px: i32,
        height_px: i32,
        file_size_bytes: i32,
        original_size_bytes: Option<i32>,
        sha256_hex: String,
        created_at: DateTime<Utc>,
    }

    let raw_att = sqlx::query_as::<_, AttachMetaSql>(
        r#"
        SELECT id, item_id, caption, mime_type, width_px, height_px,
               file_size_bytes, original_size_bytes, sha256_hex, created_at
        FROM checklist_attachments
        WHERE inspection_id = $1
        ORDER BY created_at ASC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("get_inspection_detail attachments", e))?;

    let attachments = raw_att
        .into_iter()
        .map(|a| {
            let v: String = a.sha256_hex.chars().take(12).collect();
            ChecklistAttachmentMeta {
                id: a.id,
                item_id: a.item_id,
                caption: a.caption,
                mime_type: a.mime_type,
                width_px: a.width_px,
                height_px: a.height_px,
                file_size_bytes: a.file_size_bytes,
                original_size_bytes: a.original_size_bytes,
                preview_url: format!("/api/checklists/attachments/{}?v={}", a.id, v),
                created_at: a.created_at,
            }
        })
        .collect();

    Ok(ChecklistInspectionDetail {
        inspection: summary,
        answers,
        attachments,
        assistants,
        category_scores,
        logs,
    })
}

pub async fn get_inspection_detail(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<ChecklistInspectionDetail>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para ver el detalle de inspecciones.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let detail = load_inspection_detail(pool.as_ref(), &auth_user, id).await?;
    Ok(Json(detail))
}

pub async fn delete_inspection(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Query(query): Query<DeleteChecklistInspectionQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para eliminar registros de inspección.",
    )?;
    let exp_version = require_checklist_expected_version(query.expected_version)?;
    let pool = crate::db::require_pool(&pool)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_inspection begin", e))?;

    #[derive(sqlx::FromRow)]
    struct DeletedInspRow {
        base_id: Option<Uuid>,
        inspector_user_id: Option<Uuid>,
        workflow_status: String,
        version: i32,
        technician_name_snapshot: String,
        template_name_snapshot: String,
        score_pct: f64,
    }

    let row: Option<DeletedInspRow> = sqlx::query_as(
        r#"
        SELECT base_id, inspector_user_id, workflow_status, version,
               technician_name_snapshot, template_name_snapshot,
               score_pct::DOUBLE PRECISION AS score_pct
        FROM checklist_inspections
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_inspection check", e))?;

    let Some(existing) = row else {
        return Err((
            StatusCode::NOT_FOUND,
            "Inspección de checklist no encontrada.".to_string(),
        ));
    };

    if !auth_user.all_bases && !auth_user.can_access_base(existing.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No puedes eliminar inspecciones de una base fuera de tu alcance.".to_string(),
        ));
    }

    let can_cancel_own_draft = existing.workflow_status == "EN_CURSO"
        && existing.inspector_user_id == Some(auth_user.user_id)
        && auth_user.has_perm("can_apply_checklists");
    if !can_cancel_own_draft && !auth_user.has_perm("can_manage_checklist_templates") {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para eliminar auditorías finalizadas o de otro supervisor."
                .to_string(),
        ));
    }

    check_checklist_version(exp_version, existing.version)?;

    sqlx::query("DELETE FROM checklist_inspections WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_inspection delete", e))?;

    let detail = format!(
        "{} · Puntaje previo: {:.0}%",
        existing.template_name_snapshot, existing.score_pct
    );
    log_actor_event_tx(
        &mut tx,
        &auth_user,
        ActivityEvent {
            module: "CHECKLISTS",
            action_type: "INSPECCION_ELIMINADA",
            title: &format!("Inspección eliminada: {}", existing.technician_name_snapshot),
            details: Some(&detail),
            base_id: existing.base_id,
            target_label: Some(&existing.technician_name_snapshot),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_inspection commit", e))?;

    Ok(Json(serde_json::json!({ "deleted": true, "id": id })))
}

pub async fn get_attachment_image(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_checklists",
        "No tienes permiso para ver fotografías de Checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let row = sqlx::query_as::<_, AttachmentBinaryRow>(
        r#"
        SELECT ca.mime_type, ca.sha256_hex, ci.base_id, ca.image_data
        FROM checklist_attachments ca
        JOIN checklist_inspections ci ON ci.id = ca.inspection_id
        WHERE ca.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_checklist_attachment_image", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Fotografía no encontrada.".to_string()))?;

    if !auth_user.all_bases && !auth_user.can_access_base(row.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para ver evidencias fuera de tus bases asignadas.".to_string(),
        ));
    }

    let safe_mime = match row.mime_type.as_str() {
        "image/webp" => "image/webp",
        "image/jpeg" => "image/jpeg",
        _ => "image/png",
    };

    let mut response = Response::new(Body::from(row.image_data));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(safe_mime));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    let _ = &row.sha256_hex;
    Ok(response)
}

fn result_status_label(status: &str) -> &'static str {
    match status {
        "APROBADO" => "Aprobado",
        "APROBADO_OBS" => "Aprobado c/ Obs.",
        "BAJO_META" => "Bajo Meta",
        "REPROBADO_CRITICO" => "Reprobado (Crítico)",
        "AUSENTE" => "Ausente (0%)",
        _ => "Evaluado",
    }
}

fn workflow_status_label(status: &str) -> &'static str {
    match status {
        "EN_CURSO" => "En Curso",
        "REABIERTA" => "Reabierta",
        "FINALIZADA" => "Finalizada",
        _ => "Finalizada",
    }
}

fn answer_state_label(state: &str) -> &str {
    match state {
        "pass" => "Cumple",
        "minor" => "Obs. leve",
        "obs" => "Cumple parcial",
        "fail" => "No cumple",
        "na" => "N/A",
        "absent" => "Ausente",
        _ => state,
    }
}

pub async fn export_checklists_excel(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<ChecklistInspectionsQuery>,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_export_checklists",
        "No tienes permiso para exportar el reporte Excel de Checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let _permit = acquire_export_permit(
        &CHECKLIST_EXCEL_EXPORT_SEMAPHORE,
        Duration::from_secs(4),
        "Checklists",
    )
    .await?;
    let (mut cancel_guard, cancel_flag) = ExportCancelGuard::new();

    let mut binds = DynBindList::starting_at(1);
    let filter_sql = build_inspections_filter_sql(&mut binds, &auth_user, &params)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel begin snapshot", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel isolation", e))?;

    let mut inspections: Vec<ChecklistInspectionSummary> = Vec::new();
    let mut cursor: Option<(NaiveDate, DateTime<Utc>, Uuid)> = None;
    loop {
        check_export_not_cancelled_http(&cancel_flag)?;
        let mut batch_binds = binds.clone();
        let keyset_clause = if let Some((c_date, c_created, c_id)) = cursor {
            let p1 = batch_binds.push_date(c_date);
            let p2 = batch_binds.push_timestamptz(c_created);
            let p3 = batch_binds.push_uuid(c_id);
            format!(
                "AND (ci.inspection_date, ci.created_at, ci.id) < ({p1}::date, {p2}::timestamptz, {p3}::uuid)"
            )
        } else {
            String::new()
        };
        let lim_ph = batch_binds.push_i64(CHECKLIST_EXPORT_BATCH_SIZE);
        let inspections_sql = format!(
            r#"
            SELECT {INSPECTION_SUMMARY_SELECT}
            {INSPECTION_SUMMARY_FROM}
            WHERE 1=1 {filter_sql}
              {keyset_clause}
            ORDER BY ci.inspection_date DESC, ci.created_at DESC, ci.id DESC
            LIMIT {lim_ph}
            "#
        );

        let batch = apply_dyn_binds_as::<ChecklistInspectionSummary>(
            sqlx::query_as(&inspections_sql),
            batch_binds.values(),
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel inspections batch", e))?;

        let batch_len = batch.len();
        if batch_len == 0 {
            break;
        }
        if inspections.len() + batch_len > MAX_CHECKLIST_EXPORT_INSPECTIONS {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "El consolidado de Checklists supera el máximo permitido de {} inspecciones por libro Excel. Filtra por técnico, base o fechas.",
                    MAX_CHECKLIST_EXPORT_INSPECTIONS
                ),
            ));
        }
        cursor = batch
            .last()
            .map(|r| (r.inspection_date, r.created_at, r.id));
        inspections.extend(batch);
        if (batch_len as i64) < CHECKLIST_EXPORT_BATCH_SIZE {
            break;
        }
    }

    let ranking_sql = format!(
        r#"
        SELECT
            ci.technician_id,
            MAX(ci.technician_name_snapshot) AS technician_name,
            MAX(COALESCE(b.name, ci.base_name_snapshot)) AS base_name,
            MAX(ci.contractor_name_snapshot) AS contractor_name,
            COUNT(*)::BIGINT AS inspections_count,
            COALESCE(ROUND(AVG(ci.score_pct), 1), 0)::DOUBLE PRECISION AS avg_score_pct,
            COUNT(*) FILTER (WHERE ci.result_status IN ('APROBADO', 'APROBADO_OBS'))::BIGINT AS approved_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'REPROBADO_CRITICO')::BIGINT AS critical_fail_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'BAJO_META')::BIGINT AS below_goal_count,
            COUNT(*) FILTER (WHERE ci.result_status = 'AUSENTE')::BIGINT AS absent_count,
            MAX(ci.inspection_date) AS last_inspection_date
        FROM checklist_inspections ci
        LEFT JOIN bases b ON b.id = ci.base_id
        WHERE 1=1 {filter_sql}
          AND ci.workflow_status = 'FINALIZADA'
        GROUP BY ci.technician_id
        ORDER BY avg_score_pct DESC, inspections_count DESC, technician_name ASC
        "#
    );

    let ranking = apply_dyn_binds_as::<ChecklistTechnicianRankingRow>(
        sqlx::query_as(&ranking_sql),
        binds.values(),
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("export_checklists_excel ranking", e))?;

    let insp_ids: Vec<Uuid> = inspections.iter().map(|i| i.id).collect();
    let mut answer_rows: Vec<ExportAnswerSqlRow> = Vec::new();
    for id_chunk in insp_ids.chunks(2_000) {
        check_export_not_cancelled_http(&cancel_flag)?;
        let chunk_rows = sqlx::query_as::<_, ExportAnswerSqlRow>(
            r#"
            SELECT
                cia.inspection_id,
                ci.inspection_date,
                ci.technician_name_snapshot AS technician_name,
                COALESCE(b.name, ci.base_name_snapshot) AS base_name,
                ci.template_name_snapshot AS template_name,
                cia.category_name,
                cia.item_label,
                cia.points_possible,
                cia.points_earned::DOUBLE PRECISION AS points_earned,
                cia.expected_quantity,
                cia.actual_quantity,
                cia.quantity_diff,
                cia.is_critical,
                cia.state,
                cia.note
            FROM checklist_inspection_answers cia
            JOIN checklist_inspections ci ON ci.id = cia.inspection_id
            LEFT JOIN bases b ON b.id = ci.base_id
            WHERE cia.inspection_id = ANY($1::uuid[])
            ORDER BY ci.inspection_date DESC, ci.created_at DESC, ci.id DESC, cia.sort_order ASC
            "#,
        )
        .bind(id_chunk)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel answers", e))?;

        if answer_rows.len() + chunk_rows.len() > MAX_CHECKLIST_EXPORT_ANSWERS {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "El detalle por ítem supera el máximo de {} respuestas por libro Excel. Filtra por fechas o plantilla.",
                    MAX_CHECKLIST_EXPORT_ANSWERS
                ),
            ));
        }
        answer_rows.extend(chunk_rows);
    }

    #[derive(sqlx::FromRow)]
    struct ConsolidatedPhotoSqlRow {
        inspection_date: NaiveDate,
        technician_name: String,
        template_name: String,
        item_label: Option<String>,
        caption: Option<String>,
        mime_type: String,
        image_data: Vec<u8>,
    }

    let (total_filtered_photos, mut consolidated_photos) = if insp_ids.is_empty() {
        (0i64, Vec::new())
    } else {
        check_export_not_cancelled_http(&cancel_flag)?;
        let total_cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::BIGINT FROM checklist_attachments WHERE inspection_id = ANY($1::uuid[])",
        )
        .bind(&insp_ids)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel photos count", e))?;

        let raw_photos = sqlx::query_as::<_, ConsolidatedPhotoSqlRow>(
            r#"
            SELECT
                ci.inspection_date,
                ci.technician_name_snapshot AS technician_name,
                ci.template_name_snapshot AS template_name,
                (
                    SELECT cia.item_label
                    FROM checklist_inspection_answers cia
                    WHERE cia.inspection_id = ca.inspection_id AND cia.item_id = ca.item_id
                    ORDER BY cia.sort_order ASC
                    LIMIT 1
                ) AS item_label,
                ca.caption,
                ca.mime_type,
                ca.image_data
            FROM checklist_attachments ca
            JOIN checklist_inspections ci ON ci.id = ca.inspection_id
            WHERE ca.inspection_id = ANY($1::uuid[])
            ORDER BY ci.inspection_date DESC, ci.created_at DESC, ca.created_at ASC
            LIMIT 48
            "#,
        )
        .bind(&insp_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel photos", e))?;

        let mapped = raw_photos
            .into_iter()
            .map(|r| crate::services::checklist_excel::ConsolidatedChecklistPhoto {
                inspection_date: r.inspection_date,
                technician_name: r.technician_name,
                template_name: r.template_name,
                item_label: r.item_label,
                caption: r.caption,
                mime_type: r.mime_type,
                image_data: r.image_data,
            })
            .collect();
        (total_cnt, mapped)
    };
    drop(insp_ids);

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("export_checklists_excel commit snapshot", e))?;

    let generated_at = chrono::Local::now().format("%d/%m/%Y %H:%M").to_string();
    let exporter_name = auth_user.full_name.clone();

    let cancel_blocking = cancel_flag.clone();
    let xlsx_bytes = map_blocking_export_result(
        tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
            let mut ranking = ranking;
            let mut inspections = inspections;
            let mut answer_rows = answer_rows;
            check_export_not_cancelled(&cancel_blocking)?;
            let mut workbook = Workbook::new();

        let title_fmt = Format::new()
            .set_bold()
            .set_font_size(14)
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x0B2D4D))
            .set_align(FormatAlign::VerticalCenter);
        let subtitle_fmt = Format::new()
            .set_font_size(10)
            .set_font_color(Color::RGB(0xCBD5E1))
            .set_background_color(Color::RGB(0x0B2D4D));
        let kpi_label_fmt = Format::new()
            .set_bold()
            .set_font_size(10)
            .set_border(FormatBorder::Thin)
            .set_background_color(Color::RGB(0xF1F5F9))
            .set_font_color(Color::RGB(0x334155));
        let kpi_val_fmt = Format::new()
            .set_bold()
            .set_font_size(12)
            .set_border(FormatBorder::Thin)
            .set_align(FormatAlign::Center);
        let cell_fmt = Format::new().set_font_size(10).set_text_wrap();
        let center_fmt = Format::new().set_font_size(10).set_align(FormatAlign::Center);
        let pct_fmt = Format::new()
            .set_font_size(10)
            .set_align(FormatAlign::Center)
            .set_num_format("0.0\"%\"");

        // HOJA 1: Resumen y Ranking de Técnicos
        let ws1 = workbook.add_worksheet();
        ws1.set_name("Resumen y Ranking")
            .map_err(|e| e.to_string())?;
        ws1.set_row_height(0, 26).map_err(|e| e.to_string())?;
        ws1.merge_range(
            0,
            0,
            0,
            9,
            &sanitize_spreadsheet_cell("ORDEXA · Reporte de Checklists e Inspecciones de Técnicos"),
            &title_fmt,
        )
        .map_err(|e| e.to_string())?;
        ws1.merge_range(
            1,
            0,
            1,
            9,
            &sanitize_spreadsheet_cell(&format!(
                "Generado: {} · Responsable: {}",
                generated_at, exporter_name
            )),
            &subtitle_fmt,
        )
        .map_err(|e| e.to_string())?;

        let total_cnt = inspections.len() as i64;
        let avg_score = if inspections.is_empty() {
            0.0
        } else {
            inspections.iter().map(|i| i.score_pct).sum::<f64>() / (inspections.len() as f64)
        };
        let approved_tot = inspections
            .iter()
            .filter(|i| i.result_status == "APROBADO" || i.result_status == "APROBADO_OBS")
            .count() as i64;
        let critical_tot = inspections
            .iter()
            .filter(|i| i.result_status == "REPROBADO_CRITICO")
            .count() as i64;
        let absent_tot = inspections
            .iter()
            .filter(|i| i.result_status == "AUSENTE")
            .count() as i64;

        let kpis = [
            ("Total Inspecciones", total_cnt as f64, false),
            ("Técnicos Evaluados", ranking.len() as f64, false),
            ("Promedio Cumplimiento (%)", (avg_score * 10.0).round() / 10.0, true),
            ("Aprobadas", approved_tot as f64, false),
            ("Con Falla Crítica", critical_tot as f64, false),
            ("Ausentes (0%)", absent_tot as f64, false),
        ];
        for (idx, (lbl, val, is_pct)) in kpis.iter().enumerate() {
            let col = idx as u16;
            ws1.write_string_with_format(3, col, *lbl, &kpi_label_fmt)
                .map_err(|e| e.to_string())?;
            if *is_pct {
                ws1.write_number_with_format(4, col, *val, &pct_fmt)
                    .map_err(|e| e.to_string())?;
            } else {
                ws1.write_number_with_format(4, col, *val, &kpi_val_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }

        let rank_start_row = 6u32;
        if ranking.is_empty() {
            ws1.write_string(rank_start_row, 0, "Sin inspecciones registradas para los filtros actuales.")
                .map_err(|e| e.to_string())?;
        } else {
            let rank_end_row = rank_start_row + ranking.len() as u32;
            for (i, r) in ranking.iter().enumerate() {
                let row_idx = rank_start_row + 1 + i as u32;
                ws1.write_number_with_format(row_idx, 0, (i + 1) as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                write_safe_excel_text(ws1, row_idx, 1, &r.technician_name, &cell_fmt)?;
                write_safe_excel_text(
                    ws1,
                    row_idx,
                    2,
                    r.base_name.as_deref().unwrap_or("Sin base"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(
                    ws1,
                    row_idx,
                    3,
                    r.contractor_name.as_deref().unwrap_or("Interno"),
                    &cell_fmt,
                )?;
                ws1.write_number_with_format(row_idx, 4, r.inspections_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                ws1.write_number_with_format(row_idx, 5, r.avg_score_pct, &pct_fmt)
                    .map_err(|e| e.to_string())?;
                ws1.write_number_with_format(row_idx, 6, r.approved_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                ws1.write_number_with_format(row_idx, 7, r.below_goal_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                ws1.write_number_with_format(row_idx, 8, r.critical_fail_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                ws1.write_number_with_format(row_idx, 9, r.absent_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
            }
            let mut rank_table = Table::new();
            rank_table = rank_table.set_style(TableStyle::Medium2).set_columns(&[
                TableColumn::new().set_header("#"),
                TableColumn::new().set_header("Técnico"),
                TableColumn::new().set_header("Base"),
                TableColumn::new().set_header("Empresa"),
                TableColumn::new().set_header("Inspecciones"),
                TableColumn::new().set_header("Promedio (%)"),
                TableColumn::new().set_header("Aprobadas"),
                TableColumn::new().set_header("Bajo Meta"),
                TableColumn::new().set_header("Fallas Críticas"),
                TableColumn::new().set_header("Ausencias"),
            ]);
            ws1.add_table(rank_start_row, 0, rank_end_row, 9, &rank_table)
                .map_err(|e| e.to_string())?;
        }
        ws1.set_column_width(0, 10).map_err(|e| e.to_string())?;
        ws1.set_column_width(1, 34).map_err(|e| e.to_string())?;
        ws1.set_column_width(2, 20).map_err(|e| e.to_string())?;
        ws1.set_column_width(3, 28).map_err(|e| e.to_string())?;
        ws1.set_column_width(4, 15).map_err(|e| e.to_string())?;
        ws1.set_column_width(5, 16).map_err(|e| e.to_string())?;
        ws1.set_column_width(6, 13).map_err(|e| e.to_string())?;
        ws1.set_column_width(7, 13).map_err(|e| e.to_string())?;
        ws1.set_column_width(8, 16).map_err(|e| e.to_string())?;
        ws1.set_column_width(9, 13).map_err(|e| e.to_string())?;
        ranking.clear();
        ranking.shrink_to_fit();
        check_export_not_cancelled(&cancel_blocking)?;

        // HOJA 2: Historial de Inspecciones
        let ws2 = workbook.add_worksheet();
        ws2.set_name("Historial Inspecciones")
            .map_err(|e| e.to_string())?;
        if inspections.is_empty() {
            ws2.write_string(0, 0, "No hay inspecciones para los filtros seleccionados.")
                .map_err(|e| e.to_string())?;
        } else {
            let end_row = inspections.len() as u32;
            for (i, item) in inspections.iter().enumerate() {
                if i & 255 == 0 {
                    check_export_not_cancelled(&cancel_blocking)?;
                }
                let row_idx = 1 + i as u32;
                ws2.write_string_with_format(
                    row_idx,
                    0,
                    item.inspection_date.format("%Y-%m-%d").to_string(),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                write_safe_excel_text(ws2, row_idx, 1, &item.technician_name, &cell_fmt)?;
                write_safe_excel_text(
                    ws2,
                    row_idx,
                    2,
                    item.assistants_summary.as_deref().unwrap_or("Individual (0)"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(
                    ws2,
                    row_idx,
                    3,
                    item.base_name.as_deref().unwrap_or("Sin base"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(
                    ws2,
                    row_idx,
                    4,
                    item.contractor_name.as_deref().unwrap_or("Interno"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(
                    ws2,
                    row_idx,
                    5,
                    item.vehicle_plate.as_deref().unwrap_or("—"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(ws2, row_idx, 6, &item.template_name, &cell_fmt)?;
                write_safe_excel_text(ws2, row_idx, 7, &item.template_category_tag, &cell_fmt)?;
                write_safe_excel_text(ws2, row_idx, 8, &item.inspector_name, &cell_fmt)?;
                ws2.write_string_with_format(
                    row_idx,
                    9,
                    format!("{}/{}", item.earned_points, item.max_points),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws2.write_number_with_format(row_idx, 10, item.score_pct, &pct_fmt)
                    .map_err(|e| e.to_string())?;
                ws2.write_string_with_format(
                    row_idx,
                    11,
                    result_status_label(&item.result_status),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws2.write_string_with_format(
                    row_idx,
                    12,
                    workflow_status_label(&item.workflow_status),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws2.write_number_with_format(row_idx, 13, item.attachments_count as f64, &center_fmt)
                    .map_err(|e| e.to_string())?;
                write_safe_excel_text(
                    ws2,
                    row_idx,
                    14,
                    item.general_notes.as_deref().unwrap_or(""),
                    &cell_fmt,
                )?;
            }
            let mut tbl = Table::new();
            tbl = tbl.set_style(TableStyle::Medium2).set_columns(&[
                TableColumn::new().set_header("Fecha"),
                TableColumn::new().set_header("Técnico"),
                TableColumn::new().set_header("Auxiliares en Cuadrilla"),
                TableColumn::new().set_header("Base"),
                TableColumn::new().set_header("Empresa"),
                TableColumn::new().set_header("Vehículo / Placa"),
                TableColumn::new().set_header("Plantilla Checklist"),
                TableColumn::new().set_header("Tipo Auditoría"),
                TableColumn::new().set_header("Supervisor / Inspector"),
                TableColumn::new().set_header("Puntos"),
                TableColumn::new().set_header("Puntaje (%)"),
                TableColumn::new().set_header("Resultado"),
                TableColumn::new().set_header("Flujo"),
                TableColumn::new().set_header("Fotos"),
                TableColumn::new().set_header("Observación General"),
            ]);
            ws2.add_table(0, 0, end_row, 14, &tbl)
                .map_err(|e| e.to_string())?;
        }
        for (col, w) in [
            (0u16, 13.0),
            (1, 32.0),
            (2, 34.0),
            (3, 18.0),
            (4, 24.0),
            (5, 20.0),
            (6, 30.0),
            (7, 22.0),
            (8, 24.0),
            (9, 12.0),
            (10, 13.0),
            (11, 22.0),
            (12, 14.0),
            (13, 10.0),
            (14, 42.0),
        ] {
            ws2.set_column_width(col, w).map_err(|e| e.to_string())?;
        }
        inspections.clear();
        inspections.shrink_to_fit();
        check_export_not_cancelled(&cancel_blocking)?;

        // HOJA 3: Detalle Ítem por Ítem
        let ws3 = workbook.add_worksheet();
        ws3.set_name("Detalle por Ítem")
            .map_err(|e| e.to_string())?;
        if answer_rows.is_empty() {
            ws3.write_string(0, 0, "Sin respuestas de ítems registradas.")
                .map_err(|e| e.to_string())?;
        } else {
            let end_row = answer_rows.len() as u32;
            for (i, a) in answer_rows.iter().enumerate() {
                if i & 255 == 0 {
                    check_export_not_cancelled(&cancel_blocking)?;
                }
                let row_idx = 1 + i as u32;
                ws3.write_string_with_format(
                    row_idx,
                    0,
                    a.inspection_date.format("%Y-%m-%d").to_string(),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                write_safe_excel_text(ws3, row_idx, 1, &a.technician_name, &cell_fmt)?;
                write_safe_excel_text(
                    ws3,
                    row_idx,
                    2,
                    a.base_name.as_deref().unwrap_or("Sin base"),
                    &cell_fmt,
                )?;
                write_safe_excel_text(ws3, row_idx, 3, &a.template_name, &cell_fmt)?;
                write_safe_excel_text(ws3, row_idx, 4, &a.category_name, &cell_fmt)?;
                write_safe_excel_text(ws3, row_idx, 5, &a.item_label, &cell_fmt)?;
                ws3.write_string_with_format(
                    row_idx,
                    6,
                    if a.is_critical { "Sí" } else { "No" },
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws3.write_string_with_format(
                    row_idx,
                    7,
                    answer_state_label(&a.state),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws3.write_string_with_format(
                    row_idx,
                    8,
                    format!("{:.0}/{}", a.points_earned, a.points_possible),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws3.write_string_with_format(
                    row_idx,
                    9,
                    a.expected_quantity.map(|v| v.to_string()).unwrap_or_else(|| "—".to_string()),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws3.write_string_with_format(
                    row_idx,
                    10,
                    a.actual_quantity.map(|v| v.to_string()).unwrap_or_else(|| "—".to_string()),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                ws3.write_string_with_format(
                    row_idx,
                    11,
                    a.quantity_diff.map(|v| if v > 0 { format!("+{v}") } else { v.to_string() }).unwrap_or_else(|| "—".to_string()),
                    &center_fmt,
                )
                .map_err(|e| e.to_string())?;
                write_safe_excel_text(
                    ws3,
                    row_idx,
                    12,
                    a.note.as_deref().unwrap_or(""),
                    &cell_fmt,
                )?;
                let _ = a.inspection_id;
            }
            let mut tbl = Table::new();
            tbl = tbl.set_style(TableStyle::Medium2).set_columns(&[
                TableColumn::new().set_header("Fecha"),
                TableColumn::new().set_header("Técnico"),
                TableColumn::new().set_header("Base"),
                TableColumn::new().set_header("Plantilla"),
                TableColumn::new().set_header("Categoría"),
                TableColumn::new().set_header("Ítem Evaluado"),
                TableColumn::new().set_header("Crítico"),
                TableColumn::new().set_header("Estado"),
                TableColumn::new().set_header("Puntos"),
                TableColumn::new().set_header("Cant. Req."),
                TableColumn::new().set_header("Cant. Real"),
                TableColumn::new().set_header("Dif. Cant."),
                TableColumn::new().set_header("Hallazgo / Nota"),
            ]);
            ws3.add_table(0, 0, end_row, 12, &tbl)
                .map_err(|e| e.to_string())?;
        }
        for (col, w) in [
            (0u16, 13.0),
            (1, 30.0),
            (2, 18.0),
            (3, 28.0),
            (4, 24.0),
            (5, 42.0),
            (6, 10.0),
            (7, 16.0),
            (8, 12.0),
            (9, 11.0),
            (10, 11.0),
            (11, 11.0),
            (12, 36.0),
        ] {
            ws3.set_column_width(col, w).map_err(|e| e.to_string())?;
        }
        answer_rows.clear();
        answer_rows.shrink_to_fit();

        // HOJA 4: Evidencias Fotográficas Consolidadas
        crate::services::checklist_excel::append_consolidated_photos_sheet_with_cancel(
            &mut workbook,
            &consolidated_photos,
            total_filtered_photos,
            Some(&cancel_blocking),
        )?;
        consolidated_photos.clear();
        consolidated_photos.shrink_to_fit();
        check_export_not_cancelled(&cancel_blocking)?;

        workbook.save_to_buffer().map_err(|e| e.to_string())
    })
    .await,
        "No fue posible generar el Excel consolidado de Checklists",
    )?;
    cancel_guard.mark_completed();

    let filename = format!(
        "Consolidado_Checklists_{}.xlsx",
        chrono::Local::now().format("%Y-%m-%d_%H%M%S")
    );
    let mut response = Response::new(Body::from(xlsx_bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename)) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache"),
    );
    Ok(response)
}

fn slug_for_filename(raw: &str, max_len: usize) -> String {
    let mut normalized = String::with_capacity(raw.len());
    let mut prev_sep = false;
    for ch in raw.trim().chars() {
        let mapped = match ch {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => Some('a'),
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => Some('e'),
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => Some('i'),
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => Some('o'),
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => Some('u'),
            'ñ' | 'Ñ' => Some('n'),
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        };
        if let Some(c) = mapped {
            let final_c = if ch.is_ascii_uppercase() || "ÁÀÄÂÉÈËÊÍÌÏÎÓÒÖÔÚÙÜÛÑ".contains(ch) {
                c.to_ascii_uppercase()
            } else {
                c
            };
            normalized.push(final_c);
            prev_sep = false;
        } else if !prev_sep && !normalized.is_empty() {
            normalized.push('_');
            prev_sep = true;
        }
    }
    let trimmed = normalized.trim_matches('_');
    if trimmed.len() <= max_len {
        return trimmed.to_string();
    }
    let mut chosen: Vec<&str> = Vec::new();
    let mut len_so_far = 0usize;
    for word in trimmed.split('_').filter(|w| !w.is_empty()) {
        let needed = if chosen.is_empty() { word.len() } else { len_so_far + 1 + word.len() };
        if needed <= max_len {
            len_so_far = needed;
            chosen.push(word);
        } else {
            break;
        }
    }
    while chosen.len() > 1 {
        let last_lc = chosen.last().map(|w| w.to_ascii_lowercase()).unwrap_or_default();
        if matches!(last_lc.as_str(), "de" | "del" | "la" | "las" | "los" | "y" | "e" | "en" | "por" | "para" | "con") {
            chosen.pop();
        } else {
            break;
        }
    }
    if chosen.is_empty() {
        trimmed.chars().take(max_len).collect()
    } else {
        chosen.join("_")
    }
}

fn build_individual_excel_filename(
    template_name: &str,
    technician_name: &str,
    inspection_date: NaiveDate,
    inspection_id: Uuid,
) -> String {
    let mut tpl_slug = slug_for_filename(template_name, 28);
    if tpl_slug.is_empty() {
        tpl_slug = "Checklist".to_string();
    }
    let mut tech_slug = slug_for_filename(technician_name, 24);
    if tech_slug.is_empty() {
        tech_slug = "Tecnico".to_string();
    }
    let date_tag = inspection_date.format("%Y-%m-%d");
    let folio: String = inspection_id
        .to_string()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(4)
        .collect::<String>()
        .to_ascii_uppercase();
    format!("{}_{}_{}_{}.xlsx", tpl_slug, tech_slug, date_tag, folio)
}

pub async fn export_inspection_excel(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_export_checklists",
        "No tienes permiso para exportar el reporte Excel de Checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let _permit = acquire_export_permit(
        &CHECKLIST_EXCEL_EXPORT_SEMAPHORE,
        Duration::from_secs(4),
        "Ficha Checklist",
    )
    .await?;
    let (mut cancel_guard, cancel_flag) = ExportCancelGuard::new();
    check_export_not_cancelled_http(&cancel_flag)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("export_inspection_excel begin snapshot", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_inspection_excel isolation", e))?;

    let detail = load_inspection_detail_on_conn(&mut tx, &auth_user, id).await?;
    if detail.inspection.workflow_status != "FINALIZADA" {
        return Err((
            StatusCode::CONFLICT,
            "Solo puedes descargar la ficha Excel cuando la auditoría esté finalizada."
                .to_string(),
        ));
    }

    let technician_code: Option<String> = sqlx::query_scalar(
        "SELECT code FROM technicians WHERE id = $1",
    )
    .bind(detail.inspection.technician_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("export_inspection_excel tech code", e))?
    .flatten();

    let assistant_ids: Vec<Uuid> = detail
        .assistants
        .iter()
        .filter_map(|a| a.technician_id)
        .collect();
    let mut assistant_codes: HashMap<Uuid, String> = HashMap::new();
    if !assistant_ids.is_empty() {
        let rows: Vec<(Uuid, Option<String>)> = sqlx::query_as(
            "SELECT id, code FROM technicians WHERE id = ANY($1::uuid[]) AND code IS NOT NULL",
        )
        .bind(&assistant_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_inspection_excel assistant codes", e))?;
        for (tid, code_opt) in rows {
            if let Some(c) = code_opt {
                assistant_codes.insert(tid, c);
            }
        }
    }

    #[derive(sqlx::FromRow)]
    struct ExportIndivPhotoRow {
        item_id: Option<Uuid>,
        caption: Option<String>,
        mime_type: String,
        created_at: DateTime<Utc>,
        image_data: Vec<u8>,
    }

    let raw_photos = sqlx::query_as::<_, ExportIndivPhotoRow>(
        r#"
        SELECT item_id, caption, mime_type, created_at, image_data
        FROM checklist_attachments
        WHERE inspection_id = $1
        ORDER BY created_at ASC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("export_inspection_excel attachments", e))?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("export_inspection_excel commit snapshot", e))?;

    let attachments = raw_photos
        .into_iter()
        .map(|a| crate::services::checklist_excel::ChecklistExcelAttachment {
            item_id: a.item_id,
            caption: a.caption,
            mime_type: a.mime_type,
            created_at: a.created_at,
            image_data: a.image_data,
        })
        .collect();

    let filename = build_individual_excel_filename(
        &detail.inspection.template_name,
        &detail.inspection.technician_name,
        detail.inspection.inspection_date,
        detail.inspection.id,
    );

    let excel_input = crate::services::checklist_excel::IndividualChecklistExcelInput {
        detail,
        technician_code,
        assistant_codes,
        attachments,
    };

    let cancel_blocking = cancel_flag.clone();
    let xlsx_bytes = map_blocking_export_result(
        tokio::task::spawn_blocking(move || {
            crate::services::checklist_excel::build_individual_checklist_xlsx_with_cancel(
                excel_input,
                &cancel_blocking,
            )
        })
        .await,
        "No fue posible generar la ficha Excel del checklist",
    )?;
    cancel_guard.mark_completed();

    let mut response = Response::new(Body::from(xlsx_bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename)) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache"),
    );
    Ok(response)
}

const CHECKLIST_REOPEN_ALERT_SELECT: &str = r#"
    SELECT
        ci.id,
        ci.inspection_date,
        ci.technician_name_snapshot AS technician_name,
        ci.template_name_snapshot AS template_name,
        ci.base_id,
        COALESCE(b.name, ci.base_name_snapshot) AS base_name,
        ci.workflow_status,
        ci.reopen_request_status,
        ci.reopen_requested_by_name,
        ci.reopen_requested_at,
        ci.reopen_request_reason,
        ci.reopen_reviewed_by_name,
        ci.reopen_reviewed_at,
        ci.reopen_review_note,
        ci.version
    FROM checklist_inspections ci
    LEFT JOIN bases b ON b.id = ci.base_id
"#;

pub(crate) async fn fetch_checklist_reopen_alert_feed(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
) -> (
    i64,
    Vec<ChecklistReopenAlertItem>,
    i64,
    Vec<ChecklistReopenAlertItem>,
) {
    if !auth_user.has_perm("can_view_checklists") {
        return (0, Vec::new(), 0, Vec::new());
    }

    let base_scope = auth_user.sql_base_scope_clause("ci.base_id");
    let can_approve = auth_user.has_perm("can_approve_checklist_reopen");
    let can_apply = auth_user.has_perm("can_apply_checklists");

    let (pending_count, pending_items) = if can_approve {
        let count_sql = format!(
            r#"
            SELECT COUNT(*)
            FROM checklist_inspections ci
            WHERE ci.workflow_status = 'FINALIZADA'
              AND ci.reopen_request_status = 'PENDIENTE'
              {}
            "#,
            base_scope
        );
        let cnt = sqlx::query_scalar::<_, i64>(&count_sql)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let items_sql = format!(
            r#"
            {}
            WHERE ci.workflow_status = 'FINALIZADA'
              AND ci.reopen_request_status = 'PENDIENTE'
              {}
            ORDER BY ci.reopen_requested_at DESC NULLS LAST, ci.updated_at DESC
            LIMIT 50
            "#,
            CHECKLIST_REOPEN_ALERT_SELECT, base_scope
        );
        let items = sqlx::query_as::<_, ChecklistReopenAlertItem>(&items_sql)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
        (cnt, items)
    } else {
        (0, Vec::new())
    };

    let (unseen_count, my_decisions) = if can_apply && !can_approve {
        let unseen_sql = format!(
            r#"
            SELECT COUNT(*)
            FROM checklist_inspections ci
            WHERE ci.reopen_requested_by = $1
              AND ci.reopen_requester_seen_at IS NULL
              AND ci.reopen_request_status IN ('APROBADA', 'RECHAZADA')
              AND ci.reopen_reviewed_at IS NOT NULL
              {}
            "#,
            base_scope
        );
        let cnt = sqlx::query_scalar::<_, i64>(&unseen_sql)
            .bind(auth_user.user_id)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let decisions_sql = format!(
            r#"
            {}
            WHERE ci.reopen_requested_by = $1
              AND ci.reopen_requester_seen_at IS NULL
              AND ci.reopen_request_status IN ('APROBADA', 'RECHAZADA')
              AND ci.reopen_reviewed_at IS NOT NULL
              {}
            ORDER BY ci.reopen_reviewed_at DESC
            LIMIT 30
            "#,
            CHECKLIST_REOPEN_ALERT_SELECT, base_scope
        );
        let items = sqlx::query_as::<_, ChecklistReopenAlertItem>(&decisions_sql)
            .bind(auth_user.user_id)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
        (cnt, items)
    } else {
        (0, Vec::new())
    };

    (pending_count, pending_items, unseen_count, my_decisions)
}

pub async fn acknowledge_checklist_reopen_decisions(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    payload: Option<Json<AcknowledgeChecklistReopenDecisionsPayload>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_apply_checklists",
        "No tienes permiso para confirmar notificaciones de reapertura de checklists.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let request_ids = payload.map(|Json(p)| p.request_ids).unwrap_or_default();
    let base_scope = auth_user.sql_base_scope_clause("base_id");
    let res = if request_ids.is_empty() {
        let sql = format!(
            r#"
            UPDATE checklist_inspections
            SET reopen_requester_seen_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            WHERE reopen_requested_by = $1
              AND reopen_requester_seen_at IS NULL
              AND reopen_request_status IN ('APROBADA', 'RECHAZADA')
              {}
            "#,
            base_scope
        );
        sqlx::query(&sql)
            .bind(auth_user.user_id)
            .execute(pool.as_ref())
            .await
    } else {
        let sql = format!(
            r#"
            UPDATE checklist_inspections
            SET reopen_requester_seen_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            WHERE reopen_requested_by = $1
              AND reopen_requester_seen_at IS NULL
              AND reopen_request_status IN ('APROBADA', 'RECHAZADA')
              AND id = ANY($2)
              {}
            "#,
            base_scope
        );
        sqlx::query(&sql)
            .bind(auth_user.user_id)
            .bind(&request_ids)
            .execute(pool.as_ref())
            .await
    }
    .map_err(|e| crate::errors::db_err("acknowledge_checklist_reopen_decisions", e))?;

    Ok(Json(serde_json::json!({
        "success": true,
        "updated_count": res.rows_affected(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_items() -> Vec<ScoreTemplateItem> {
        vec![
            ScoreTemplateItem {
                id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
                category_key: "cat-epp".to_string(),
                category_name: "EPP".to_string(),
                label: "Casco dieléctrico".to_string(),
                points: 60,
                expected_quantity: 1,
                is_critical: true,
                require_photo: true,
            },
            ScoreTemplateItem {
                id: Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap(),
                category_key: "cat-epp".to_string(),
                category_name: "EPP".to_string(),
                label: "Guantes".to_string(),
                points: 40,
                expected_quantity: 2,
                is_critical: false,
                require_photo: false,
            },
            ScoreTemplateItem {
                id: Uuid::parse_str("33333333-3333-3333-3333-333333333333").unwrap(),
                category_key: "cat-her".to_string(),
                category_name: "Herramienta".to_string(),
                label: "Cleaver".to_string(),
                points: 100,
                expected_quantity: 1,
                is_critical: false,
                require_photo: false,
            },
        ]
    }

    #[test]
    fn computes_checklist_scores_and_critical_failures_accurately() {
        let items = sample_items();

        // Caso 1: 100% en ambas categorías => promedio 100.0%
        let ans_all_pass = items
            .iter()
            .map(|i| ChecklistAnswerInput {
                item_id: i.id,
                state: "pass".to_string(),
                note: None,
                actual_quantity: Some(i.expected_quantity),
            })
            .collect::<Vec<_>>();
        let (sc, prepped) =
            compute_checklist_score(85, true, true, true, false, &items, &ans_all_pass).unwrap();
        assert_eq!(sc.score_pct, 100.0);
        assert_eq!(sc.category_scores.len(), 2);
        assert_eq!(sc.category_scores[0].score_pct, 100.0);
        assert_eq!(sc.category_scores[1].score_pct, 100.0);
        assert_eq!(sc.result_status, "APROBADO");
        assert_eq!(sc.required_photo_items.len(), 1);
        assert_eq!(sc.required_photo_items[0].1, "Casco dieléctrico");
        assert_eq!(prepped[1].quantity_diff, Some(0));

        let mut valid_ids = HashSet::new();
        for it in &items {
            valid_ids.insert(it.id);
        }
        assert!(validate_required_item_photos(
            &sc.required_photo_items,
            &HashSet::new(),
            &valid_ids,
            6,
            0,
        )
        .is_err());
        let mut covered = HashSet::new();
        covered.insert(items[0].id);
        assert!(validate_required_item_photos(
            &sc.required_photo_items,
            &covered,
            &valid_ids,
            6,
            1,
        )
        .is_ok());

        // Caso 2: EPP: Guantes obs (40 -> half = 20 => cat EPP 80/100 = 80%); Herramienta 100% => global (80+100)/2 = 90.0% (APROBADO_OBS)
        // Además falta 1 guante => quantity_diff = -1 sin alterar puntaje
        let ans_obs = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "pass".to_string(), note: None, actual_quantity: Some(1) },
            ChecklistAnswerInput { item_id: items[1].id, state: "obs".to_string(), note: Some("Solo trae 1 guante".to_string()), actual_quantity: Some(1) },
            ChecklistAnswerInput { item_id: items[2].id, state: "pass".to_string(), note: None, actual_quantity: Some(1) },
        ];
        let (sc2, prepped2) =
            compute_checklist_score(85, true, true, true, false, &items, &ans_obs).unwrap();
        assert_eq!(sc2.category_scores[0].score_pct, 80.0);
        assert_eq!(sc2.category_scores[1].score_pct, 100.0);
        assert_eq!(sc2.score_pct, 90.0);
        assert_eq!(sc2.result_status, "APROBADO_OBS");
        assert_eq!(prepped2[1].quantity_diff, Some(-1));

        // Caso 2b: Nivel intermedio 'minor' (Obs. leve = 80%): Guantes (40 -> 32 => cat EPP 92%), Herramienta Cleaver 100 -> 80 => global (92+80)/2 = 86.0% (APROBADO_OBS)
        let ans_minor = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "pass".to_string(), note: None, actual_quantity: Some(1) },
            ChecklistAnswerInput { item_id: items[1].id, state: "minor".to_string(), note: Some("Sin funda".to_string()), actual_quantity: Some(2) },
            ChecklistAnswerInput { item_id: items[2].id, state: "minor".to_string(), note: Some("Sin tapón".to_string()), actual_quantity: Some(1) },
        ];
        let (sc_minor, prepped_minor) =
            compute_checklist_score(85, true, true, true, false, &items, &ans_minor).unwrap();
        assert_eq!(sc_minor.minor_count, 2);
        assert_eq!(sc_minor.category_scores[0].score_pct, 92.0);
        assert_eq!(sc_minor.category_scores[1].score_pct, 80.0);
        assert_eq!(sc_minor.score_pct, 86.0);
        assert_eq!(sc_minor.result_status, "APROBADO_OBS");
        assert_eq!(prepped_minor[1].points_earned, 32);
        assert_eq!(prepped_minor[2].points_earned, 80);

        // Caso 3: Si una categoría cae (Cleaver fail => 0%, EPP 100%) => promedio (100+0)/2 = 50% < 85% (BAJO_META)
        let ans_low = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[1].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[2].id, state: "fail".to_string(), note: Some("Sin cleaver".to_string()), actual_quantity: None },
        ];
        let (sc_low, _) =
            compute_checklist_score(85, true, false, true, false, &items, &ans_low).unwrap();
        assert_eq!(sc_low.score_pct, 50.0);
        assert_eq!(sc_low.result_status, "BAJO_META");

        // Caso 4: Falla crítica siempre marca REPROBADO_CRITICO aunque meta sea 50%
        let ans_crit = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "fail".to_string(), note: Some("Sin casco".to_string()), actual_quantity: None },
            ChecklistAnswerInput { item_id: items[1].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[2].id, state: "pass".to_string(), note: None, actual_quantity: None },
        ];
        let (sc3, _) = compute_checklist_score(50, true, false, true, false, &items, &ans_crit).unwrap();
        assert_eq!(sc3.category_scores[0].score_pct, 40.0);
        assert_eq!(sc3.category_scores[1].score_pct, 100.0);
        assert_eq!(sc3.score_pct, 70.0);
        assert_eq!(sc3.critical_failed_count, 1);
        assert_eq!(sc3.result_status, "REPROBADO_CRITICO");

        // Caso 5: Categoría completa en N/A se excluye del promedio global (solo cuenta EPP 100%)
        let ans_na = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[1].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[2].id, state: "na".to_string(), note: None, actual_quantity: None },
        ];
        let (sc4, _) = compute_checklist_score(85, true, false, true, false, &items, &ans_na).unwrap();
        assert_eq!(sc4.category_scores.len(), 1);
        assert_eq!(sc4.score_pct, 100.0);
        assert_eq!(sc4.result_status, "APROBADO");

        // Estricto en cantidades al concluir rechaza missing actual_quantity
        assert!(compute_checklist_score(85, true, true, true, false, &items, &ans_low).is_err());

        // N/A bloqueado cuando allow_na = false
        assert!(compute_checklist_score(85, false, false, true, false, &items, &ans_na).is_err());

        // Estado 'absent' rechazado si la inspección completa no es ausente
        let ans_bad_absent = vec![
            ChecklistAnswerInput { item_id: items[0].id, state: "absent".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[1].id, state: "pass".to_string(), note: None, actual_quantity: None },
            ChecklistAnswerInput { item_id: items[2].id, state: "pass".to_string(), note: None, actual_quantity: None },
        ];
        assert!(compute_checklist_score(85, true, false, true, false, &items, &ans_bad_absent).is_err());

        // Caso 6: is_absent = true -> 0%, result_status AUSENTE, state 'absent' y sin exigir fotos ni cantidades
        let (sc_abs, prepped_abs) =
            compute_checklist_score(85, false, true, true, true, &items, &[]).unwrap();
        assert_eq!(sc_abs.score_pct, 0.0);
        assert_eq!(sc_abs.earned_points, 0);
        assert_eq!(sc_abs.max_points, 200);
        assert_eq!(sc_abs.result_status, "AUSENTE");
        assert!(sc_abs.required_photo_items.is_empty());
        assert_eq!(sc_abs.category_scores.len(), 2);
        assert_eq!(sc_abs.category_scores[0].score_pct, 0.0);
        assert_eq!(prepped_abs.len(), 3);
        assert!(prepped_abs.iter().all(|a| a.state == "absent" && a.points_earned == 0 && a.actual_quantity.is_none()));
    }

    #[test]
    fn normalizes_crew_assistant_attendance_and_rejects_invalid_status() {
        let lead = Uuid::new_v4();
        let aux1 = Uuid::new_v4();
        let aux2 = Uuid::new_v4();
        let structured = vec![
            crate::models::ChecklistInspectionAssistantInput {
                technician_id: lead,
                attendance_status: Some("AUSENTE".to_string()),
                absence_note: Some("Debe ignorarse por ser el principal".to_string()),
            },
            crate::models::ChecklistInspectionAssistantInput {
                technician_id: aux1,
                attendance_status: Some("ausente".to_string()),
                absence_note: Some("  Incapacidad médica  ".to_string()),
            },
            crate::models::ChecklistInspectionAssistantInput {
                technician_id: aux1,
                attendance_status: Some("PRESENTE".to_string()),
                absence_note: None,
            },
            crate::models::ChecklistInspectionAssistantInput {
                technician_id: aux2,
                attendance_status: Some("PRESENTE".to_string()),
                absence_note: Some("Nota debe limpiarse si está presente".to_string()),
            },
        ];
        let norm = normalize_assistant_inputs(lead, &[], Some(&structured)).unwrap();
        assert_eq!(norm.len(), 2);
        assert_eq!(norm[0].technician_id, aux1);
        assert_eq!(norm[0].attendance_status, "AUSENTE");
        assert_eq!(norm[0].absence_note.as_deref(), Some("Incapacidad médica"));
        assert_eq!(norm[1].technician_id, aux2);
        assert_eq!(norm[1].attendance_status, "PRESENTE");
        assert_eq!(norm[1].absence_note, None);

        let bad = vec![crate::models::ChecklistInspectionAssistantInput {
            technician_id: aux1,
            attendance_status: Some("TARDANZA".to_string()),
            absence_note: None,
        }];
        assert!(normalize_assistant_inputs(lead, &[], Some(&bad)).is_err());
    }

    #[test]
    fn resolves_template_category_label_without_hardcoded_enum() {
        let aid = Uuid::new_v4();
        let with_audit = Some((aid, "Auditoría de Cajas NAP".to_string()));
        assert_eq!(
            resolve_template_category_label(&with_audit, None),
            "Auditoría de Cajas NAP"
        );
        assert_eq!(resolve_template_category_label(&None, None), "Sin clasificar");
        assert_eq!(
            resolve_template_category_label(&None, Some("  fibra óptica  ")),
            "FIBRA_OPTICA"
        );
    }

    #[test]
    fn builds_clean_distinct_excel_filenames_per_template_and_inspection() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let id1 = Uuid::parse_str("9d6a97f4-1111-2222-3333-444444444444").unwrap();
        let id2 = Uuid::parse_str("f2277e1e-1111-2222-3333-444444444444").unwrap();

        let f1 = build_individual_excel_filename(
            "Inventario de Herramientas y Equipos",
            "USUARIO DE PRUEBA",
            d,
            id1,
        );
        let f2 = build_individual_excel_filename(
            "Limpieza y Orden Vehicular",
            "USUARIO DE PRUEBA",
            d,
            id2,
        );

        assert_ne!(f1, f2);
        assert_eq!(
            f1,
            "Inventario_de_Herramientas_USUARIO_DE_PRUEBA_2026-12-23_9D6A.xlsx"
        );
        assert_eq!(
            f2,
            "Limpieza_y_Orden_Vehicular_USUARIO_DE_PRUEBA_2026-12-23_F227.xlsx"
        );
    }

    #[tokio::test]
    async fn wave7_blk3_checklist_exports_single_tx_semaphore_and_cancel() {
        dotenvy::dotenv().ok();
        let url = match std::env::var("TEST_DATABASE_URL").or_else(|_| std::env::var("DATABASE_URL")) {
            Ok(v) if !v.trim().is_empty() => v,
            _ => return,
        };

        let admin_pool = Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(5)
                .connect(&url)
                .await
                .expect("connect admin pool"),
        );
        crate::db::run_migrations(admin_pool.as_ref())
            .await
            .expect("migrations ok");

        let tag = Uuid::new_v4().simple().to_string()[..8].to_uppercase();
        let b_id = Uuid::new_v4();
        let c_id = Uuid::new_v4();
        let t_id = Uuid::new_v4();
        let tpl_id = Uuid::new_v4();
        let cat_id = Uuid::new_v4();
        let item_id = Uuid::new_v4();
        let mut insp_ids: Vec<Uuid> = Vec::new();

        let res: Result<(), String> = async {
            sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE)")
                .bind(b_id)
                .bind(format!("CB{}", &tag[..4]))
                .bind(format!("Base Check {}", tag))
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit, warranty_category_codes) VALUES ($1, $2, TRUE, 10, ARRAY[]::text[])")
                .bind(c_id)
                .bind(format!("Emp Check {}", tag))
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, $5, TRUE)")
                .bind(t_id)
                .bind(format!("CT{}", &tag[..4]))
                .bind(format!("Tech Check {}", tag))
                .bind(b_id)
                .bind(c_id)
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO checklist_templates (id, code, name, category_tag, pass_score_pct, max_photos, allow_na, is_active) VALUES ($1, $2, $3, 'HERRAMIENTAS', 85, 6, TRUE, TRUE)")
                .bind(tpl_id)
                .bind(format!("TPL_{}", tag))
                .bind(format!("Plantilla Check {}", tag))
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO checklist_categories (id, template_id, name, sort_order) VALUES ($1, $2, 'Medición', 1)")
                .bind(cat_id)
                .bind(tpl_id)
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO checklist_items (id, template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order) VALUES ($1, $2, $3, 'Power Meter', 100, TRUE, FALSE, TRUE, 1)")
                .bind(item_id)
                .bind(tpl_id)
                .bind(cat_id)
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            // Insertar 3 inspecciones FINALIZADAS con respuestas y 1 foto PNG válida
            let tiny_png: Vec<u8> = {
                let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 128, 255, 255]));
                let mut buf = Vec::new();
                image::DynamicImage::ImageRgba8(img)
                    .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                buf
            };
            for day_off in 0..3i64 {
                let iid = Uuid::new_v4();
                insp_ids.push(iid);
                let dt = NaiveDate::from_ymd_opt(2026, 11, (10 + day_off) as u32).unwrap();
                sqlx::query(
                    r#"
                    INSERT INTO checklist_inspections (
                        id, template_id, template_name_snapshot, template_category_tag, pass_score_snapshot,
                        technician_id, technician_name_snapshot, base_id, base_name_snapshot,
                        contractor_id, contractor_name_snapshot, inspector_name_snapshot,
                        inspection_date, earned_points, max_points, score_pct, result_status,
                        workflow_status, concluded_at
                    ) VALUES (
                        $1, $2, $3, 'HERRAMIENTAS', 85,
                        $4, $5, $6, $7,
                        $8, $9, 'Supervisor Check',
                        $10, 100, 100, 100.00, 'APROBADO',
                        'FINALIZADA', NOW()
                    )
                    "#,
                )
                .bind(iid)
                .bind(tpl_id)
                .bind(format!("Plantilla Check {}", tag))
                .bind(t_id)
                .bind(format!("Tech Check {}", tag))
                .bind(b_id)
                .bind(format!("Base Check {}", tag))
                .bind(c_id)
                .bind(format!("Emp Check {}", tag))
                .bind(dt)
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

                sqlx::query(
                    r#"
                    INSERT INTO checklist_inspection_answers (
                        inspection_id, category_name, item_id, item_label,
                        points_possible, points_earned, is_critical, require_photo, state, sort_order
                    ) VALUES ($1, 'Medición', $2, 'Power Meter', 100, 100.0, TRUE, FALSE, 'pass', 1)
                    "#,
                )
                .bind(iid)
                .bind(item_id)
                .execute(admin_pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

                if day_off == 0 {
                    sqlx::query(
                        r#"
                        INSERT INTO checklist_attachments (
                            inspection_id, item_id, caption, mime_type,
                            width_px, height_px, file_size_bytes, sha256_hex, image_data
                        ) VALUES ($1, $2, 'Evidencia', 'image/png', 16, 16, $3, $4, $5)
                        "#,
                    )
                    .bind(iid)
                    .bind(item_id)
                    .bind(tiny_png.len() as i32)
                    .bind(format!("sha{}", tag))
                    .bind(&tiny_png)
                    .execute(admin_pool.as_ref())
                    .await
                    .map_err(|e| e.to_string())?;
                }
            }

            let user = AuthenticatedUser {
                session_id: Uuid::new_v4(),
                user_id: Uuid::new_v4(),
                username: "check_bench".to_string(),
                full_name: "Supervisor Check".to_string(),
                role_id: Uuid::new_v4(),
                role_code: "SUPERVISOR_MCT".to_string(),
                role_name: "Supervisor".to_string(),
                department: "OPERACIONES".to_string(),
                hierarchy_rank: 50,
                can_view_security_module: false,
                can_manage_roles: false,
                can_manage_users: false,
                can_assign_bases: false,
                all_bases: false,
                allowed_base_ids: vec![b_id],
                all_systems: true,
                allowed_system_ids: vec![],
                allowed_system_codes: vec![],
                must_change_password: false,
                permissions: serde_json::json!({
                    "can_view_checklists": true,
                    "can_export_checklists": true
                }),
                resolved_flags: None,
            };

            let pool_1 = Arc::new(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(1)
                    .acquire_timeout(std::time::Duration::from_millis(1200))
                    .connect(&url)
                    .await
                    .expect("connect pool_1"),
            );

            // 1) Consolidado Checklists Excel sobre max_connections = 1
            let q_params = ChecklistInspectionsQuery {
                page: None,
                page_size: None,
                search: None,
                bases: Some(format!("Base Check {}", tag)),
                base_mode: Some("include".to_string()),
                technician_id: None,
                contractor_id: None,
                audit_type_id: None,
                template_id: Some(tpl_id),
                result_status: None,
                workflow_status: None,
                date_from: None,
                date_to: None,
            };
            let cons_resp = export_checklists_excel(
                State(Some(pool_1.clone())),
                Extension(user.clone()),
                Query(q_params),
            )
            .await
            .map_err(|(_, m)| m)?;
            assert_eq!(cons_resp.status(), StatusCode::OK);
            let cons_bytes = axum::body::to_bytes(cons_resp.into_body(), 20 * 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            let mut cons_wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(
                std::io::Cursor::new(cons_bytes.as_ref()),
            )
            .map_err(|e: calamine::XlsxError| e.to_string())?;
            let hist_range = calamine::Reader::worksheet_range(&mut cons_wb, "Historial Inspecciones")
                .map_err(|e| e.to_string())?;
            // 1 encabezado + 3 filas = 4 filas
            assert_eq!(hist_range.height(), 4, "expected 3 inspections in consolidated sheet");

            // 2) Ficha Individual Excel sobre max_connections = 1
            let indiv_resp = export_inspection_excel(
                State(Some(pool_1.clone())),
                Extension(user),
                Path(insp_ids[0]),
            )
            .await
            .map_err(|(_, m)| m)?;
            assert_eq!(indiv_resp.status(), StatusCode::OK);
            let indiv_bytes = axum::body::to_bytes(indiv_resp.into_body(), 20 * 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            let mut indiv_wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(
                std::io::Cursor::new(indiv_bytes.as_ref()),
            )
            .map_err(|e: calamine::XlsxError| e.to_string())?;
            assert!(calamine::Reader::worksheet_range(&mut indiv_wb, "Ficha Auditoría").is_ok());

            // 3) Saturación de semáforo CHECKLIST_EXCEL_EXPORT_SEMAPHORE -> 429
            let held = CHECKLIST_EXCEL_EXPORT_SEMAPHORE
                .clone()
                .acquire_many_owned(3)
                .await
                .unwrap();
            let overloaded = crate::services::export_security::acquire_export_permit(
                &CHECKLIST_EXCEL_EXPORT_SEMAPHORE,
                std::time::Duration::from_millis(40),
                "Checklists",
            )
            .await;
            drop(held);
            assert_eq!(overloaded.err().map(|(s, _)| s), Some(StatusCode::TOO_MANY_REQUESTS));

            pool_1.close().await;
            Ok(())
        }
        .await;

        for iid in insp_ids {
            let _ = sqlx::query("DELETE FROM checklist_inspections WHERE id = $1")
                .bind(iid)
                .execute(admin_pool.as_ref())
                .await;
        }
        let _ = sqlx::query("DELETE FROM checklist_templates WHERE id = $1")
            .bind(tpl_id)
            .execute(admin_pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM technicians WHERE id = $1")
            .bind(t_id)
            .execute(admin_pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM contractors WHERE id = $1")
            .bind(c_id)
            .execute(admin_pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM bases WHERE id = $1")
            .bind(b_id)
            .execute(admin_pool.as_ref())
            .await;

        res.expect("wave7_blk3_checklist_exports_single_tx_semaphore_and_cancel failed");
    }
}
