use chrono::{Datelike, NaiveDate, Utc};
use uuid::Uuid;
use crate::auth::AuthenticatedUser;


pub(super) fn build_scoped_base_clause(
    binds: &mut crate::db::DynBindList,
    bases: Option<&str>,
    base_mode: Option<&str>,
    base: Option<&str>,
    auth_user: &AuthenticatedUser,
) -> String {
    let filter_clause = build_base_clause(binds, bases, base_mode, base);
    let scope_clause = auth_user.sql_base_scope_clause("b.id");
    match (filter_clause.is_empty(), scope_clause.is_empty()) {
        (true, true) => String::new(),
        (false, true) => filter_clause,
        (true, false) => scope_clause,
        (false, false) => format!("{} {}", filter_clause, scope_clause),
    }
}

pub(super) fn build_scoped_wo_clause(
    binds: &mut crate::db::DynBindList,
    bases: Option<&str>,
    base_mode: Option<&str>,
    base: Option<&str>,
    auth_user: &AuthenticatedUser,
) -> String {
    let base_part = build_scoped_base_clause(binds, bases, base_mode, base, auth_user);
    let sys_part = auth_user.sql_system_scope_clause("wo.source_system");
    match (base_part.is_empty(), sys_part.is_empty()) {
        (true, true) => String::new(),
        (false, true) => base_part,
        (true, false) => sys_part,
        (false, false) => format!("{} {}", base_part, sys_part),
    }
}

pub(super) fn build_base_clause_for_expr(
    binds: &mut crate::db::DynBindList,
    bases: Option<&str>,
    base_mode: Option<&str>,
    base: Option<&str>,
    code_expr: &str,
    name_expr: &str,
) -> String {
    let bases_list: Vec<String> = bases
        .map(|s| s.split(',').map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect())
        .unwrap_or_default();
    let mode = base_mode.unwrap_or("include");
    let base_filter = base.filter(|b| *b != "TODAS" && !b.is_empty());

    if !bases_list.is_empty() {
        let ph = binds.push_text_vec(bases_list);
        if mode == "exclude" {
            format!("AND NOT ({code_expr} = ANY({ph}::text[]) OR {name_expr} = ANY({ph}::text[]))")
        } else {
            format!("AND ({code_expr} = ANY({ph}::text[]) OR {name_expr} = ANY({ph}::text[]))")
        }
    } else if let Some(b) = base_filter {
        let ph_eq = binds.push_text(b.to_string());
        let ph_il = binds.push_text(crate::db::escape_ilike_pattern(b));
        format!("AND ({code_expr} = {ph_eq} OR {name_expr} ILIKE {ph_il} ESCAPE '\\')")
    } else {
        String::new()
    }
}

pub(super) fn build_base_clause(
    binds: &mut crate::db::DynBindList,
    bases: Option<&str>,
    base_mode: Option<&str>,
    base: Option<&str>,
) -> String {
    build_base_clause_for_expr(
        binds,
        bases,
        base_mode,
        base,
        "COALESCE(b.code, '')",
        "COALESCE(b.name, '')",
    )
}

pub(super) fn normalize_filter_mode(mode: Option<&str>) -> &'static str {
    if mode.map(|m| m.trim().eq_ignore_ascii_case("exclude")).unwrap_or(false) {
        "exclude"
    } else {
        "include"
    }
}

pub(super) fn parse_csv_items(
    multi: Option<&str>,
    legacy_single: Option<&str>,
    ignore_tokens: &[&str],
) -> Vec<String> {
    let mut out: Vec<String> = multi
        .map(|s| {
            s.split(',')
                .map(|part| part.trim())
                .filter(|part| !part.is_empty() && !ignore_tokens.iter().any(|ig| part.eq_ignore_ascii_case(ig)))
                .map(|part| part.to_string())
                .collect()
        })
        .unwrap_or_default();

    if out.is_empty()
        && let Some(single) = legacy_single.map(str::trim)
            && !single.is_empty() && !ignore_tokens.iter().any(|ig| single.eq_ignore_ascii_case(ig)) {
                out.push(single.to_string());
            }
    out
}

pub(super) fn build_uuid_list_clause(
    binds: &mut crate::db::DynBindList,
    col: &str,
    nullable: bool,
    multi: Option<&str>,
    legacy_single: Option<Uuid>,
    mode: Option<&str>,
) -> String {
    let mut ids: Vec<Uuid> = multi
        .map(|s| {
            s.split(',')
                .filter_map(|p| Uuid::parse_str(p.trim()).ok())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty()
        && let Some(id) = legacy_single {
            ids.push(id);
        }
    if ids.is_empty() {
        return String::new();
    }
    let ph = binds.push_uuid_vec(ids);
    if normalize_filter_mode(mode) == "exclude" {
        if nullable {
            format!("AND ({col} IS NULL OR NOT ({col} = ANY({ph}::uuid[])))")
        } else {
            format!("AND NOT ({col} = ANY({ph}::uuid[]))")
        }
    } else {
        format!("AND {col} = ANY({ph}::uuid[])")
    }
}

pub(super) fn build_upper_text_list_clause(
    binds: &mut crate::db::DynBindList,
    expr: &str,
    multi: Option<&str>,
    legacy_single: Option<&str>,
    ignore_tokens: &[&str],
    mode: Option<&str>,
) -> String {
    let items = parse_csv_items(multi, legacy_single, ignore_tokens);
    if items.is_empty() {
        return String::new();
    }
    let upper_items: Vec<String> = items.into_iter().map(|it| it.to_uppercase()).collect();
    let ph = binds.push_text_vec(upper_items);
    if normalize_filter_mode(mode) == "exclude" {
        format!("AND NOT ({expr} = ANY({ph}::text[]))")
    } else {
        format!("AND {expr} = ANY({ph}::text[])")
    }
}

pub(super) fn build_categories_clause(
    binds: &mut crate::db::DynBindList,
    expr: &str,
    categories: Option<&str>,
    legacy_category: Option<&str>,
    mode: Option<&str>,
) -> String {
    build_upper_text_list_clause(
        binds,
        expr,
        categories,
        legacy_category,
        &["ALL", "TODAS", "TODOS"],
        mode,
    )
}

pub(super) fn matches_filter_set(value: &str, items: &[String], mode: &str) -> bool {
    if items.is_empty() {
        return true;
    }
    let val_upper = value.trim().to_uppercase();
    let matched = items.iter().any(|it| it.trim().eq_ignore_ascii_case(&val_upper));
    if mode.eq_ignore_ascii_case("exclude") {
        !matched
    } else {
        matched
    }
}

pub(super) fn build_date_clause(
    binds: &mut crate::db::DynBindList,
    date_from: Option<&str>,
    date_to: Option<&str>,
    month: Option<&str>,
) -> String {
    let mut clauses = Vec::new();
    let parsed_from = date_from.and_then(crate::db::parse_strict_iso_date);
    let parsed_to = date_to.and_then(crate::db::parse_strict_iso_date);

    if parsed_from.is_some() || parsed_to.is_some() {
        if let Some(df) = parsed_from {
            let ph = binds.push_date(df);
            clauses.push(format!("AND wo.order_date >= {ph}::date"));
        }
        if let Some(dt) = parsed_to {
            let ph = binds.push_date(dt);
            clauses.push(format!("AND wo.order_date <= {ph}::date"));
        }
    } else if let Some((start, next_month)) = month.and_then(crate::db::parse_strict_year_month) {
        let ph_start = binds.push_date(start);
        let ph_next = binds.push_date(next_month);
        clauses.push(format!(
            "AND wo.order_date >= {ph_start}::date AND wo.order_date < {ph_next}::date"
        ));
    }
    clauses.join(" ")
}

pub(super) fn resolve_month_or_range(
    month_param: Option<&str>,
    date_from_param: Option<&str>,
    date_to_param: Option<&str>,
) -> (String, NaiveDate, NaiveDate) {
    let today = Utc::now().date_naive();
    let d_from_opt = date_from_param.and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let d_to_opt = date_to_param.and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());

    if let (Some(df), Some(dt)) = (d_from_opt, d_to_opt) {
        let (start, end) = if df <= dt { (df, dt) } else { (dt, df) };
        return (format!("{:04}-{:02}", start.year(), start.month()), start, end);
    }

    let month_str = month_param
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() == 7 && s.chars().nth(4) == Some('-'))
        .unwrap_or_else(|| format!("{:04}-{:02}", today.year(), today.month()));

    let parts: Vec<&str> = month_str.split('-').collect();
    let y: i32 = parts.first().and_then(|p| p.parse().ok()).unwrap_or(today.year());
    let m: u32 = parts.get(1).and_then(|p| p.parse().ok()).filter(|m| *m >= 1 && *m <= 12).unwrap_or(today.month());

    let start = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(today);
    let next_month_first = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)
    };
    let end = next_month_first.and_then(|d| d.pred_opt()).unwrap_or(start);

    (format!("{:04}-{:02}", start.year(), start.month()), start, end)
}

pub(super) fn default_category_meta(code: &str) -> (String, String) {
    match code.trim().to_uppercase().as_str() {
        "REPARACION" => ("Reparación".to_string(), "#F59E0B".to_string()),
        "INSTALACION" => ("Instalación".to_string(), "#10B981".to_string()),
        "TRASLADO" => ("Traslado".to_string(), "#EC4899".to_string()),
        "ADICION" => ("Adición".to_string(), "#0080FF".to_string()),
        "GARANTIA_DE_SERVICIOS" => ("Garantía de Servicios".to_string(), "#EF4444".to_string()),
        "DESCONEXION_POR_RETIRO" => ("Desconexión por Retiro".to_string(), "#F43F5E".to_string()),
        "SIN_CATEGORIA" => ("Sin Subclasificar".to_string(), "#64748B".to_string()),
        other => (other.replace('_', " "), "#64748B".to_string()),
    }
}

pub(super) fn resolve_optional_period_bounds(
    date_from: Option<&str>,
    date_to: Option<&str>,
    month: Option<&str>,
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let df = date_from
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    let dt = date_to
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());

    if df.is_some() || dt.is_some() {
        return (df, dt);
    }

    if let Some(m) = month.map(str::trim).filter(|s| s.len() == 7 && s.chars().nth(4) == Some('-')) {
        let parts: Vec<&str> = m.split('-').collect();
        if let (Ok(y), Ok(mon)) = (parts[0].parse::<i32>(), parts[1].parse::<u32>())
            && let Some(start) = NaiveDate::from_ymd_opt(y, mon, 1) {
                let next_first = if mon == 12 {
                    NaiveDate::from_ymd_opt(y + 1, 1, 1)
                } else {
                    NaiveDate::from_ymd_opt(y, mon + 1, 1)
                };
                let end = next_first.and_then(|d| d.pred_opt()).unwrap_or(start);
                return (Some(start), Some(end));
            }
    }

    (None, None)
}
