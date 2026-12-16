mod excel_export;
mod general;
mod heatmap_png;
mod productivity;
mod recurrence;
mod zones;

pub use excel_export::export_dashboard_excel;
pub use general::{
    get_available_months, get_dashboard_categories_stats, get_dashboard_general_stats,
    get_dashboard_kpis, get_orders_drilldown, get_top_neighborhoods_repairs,
    get_top_oldest_orders, get_top_subcategory_types,
};
pub use productivity::{
    discard_technician_route_history, get_dashboard_technicians_productivity,
    get_technician_day_orders, justify_technician_day_shortage,
};
pub use recurrence::get_dashboard_customer_recurrence;
pub use zones::get_dashboard_zones_stats;

#[cfg(test)]
mod tests;
