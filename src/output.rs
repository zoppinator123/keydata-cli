use crate::error::Result;
use crate::models::{
    BatchRowResult, InitialRentalProjectionConfig, LookupsResponse, ProjectionOutput,
    RentalProjectionLogsPage, RentalProjectionReport, TimeSeries, opt_value_to_string,
    value_to_string,
};
use comfy_table::{Cell, Table, presets::UTF8_FULL_CONDENSED};
use serde_json::Value;

pub fn print_projection_table(out: &ProjectionOutput, show_monthly: bool) {
    let r = &out.report;

    println!();
    println!(
        "Rental Projection: {}",
        r.address.as_deref().unwrap_or(&out.formatted_address)
    );
    println!(
        "Coordinates: {:.6}, {:.6} (via {})",
        out.coordinates.lat, out.coordinates.lng, out.geocoder
    );
    if let Some(mkt) = &r.market_uuid {
        println!("Market UUID: {mkt}");
    }
    if let Some(total) = r.total_properties {
        let pm_note = r
            .total_property_manager_properties
            .map(|pm| format!(" ({pm} PM-managed)"))
            .unwrap_or_default();
        println!("Comparable Properties: {total}{pm_note}");
    }
    if let Some(filters) = &r.filters {
        let beds = if filters.bedrooms.is_empty() {
            "Any".to_string()
        } else {
            filters
                .bedrooms
                .iter()
                .map(value_to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let types = if filters.property_types.is_empty() {
            "Any".to_string()
        } else {
            filters
                .property_types
                .iter()
                .map(value_to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let level = filters.property_level.as_deref().unwrap_or("Default");
        println!("Criteria: Level={level} | Bedrooms={beds} | Types={types}");
    }
    if let Some(pm_name) = &r.property_manager_name {
        println!("Account: {pm_name}");
    }
    if let Some(dr) = &r.date_range_request_type {
        let sourced = r
            .dates_sourced_from
            .as_deref()
            .map(|d| format!(" ({d})"))
            .unwrap_or_default();
        println!("Date Range: {dr}{sourced}");
    }
    println!();

    let mut summary = Table::new();
    summary.load_preset(UTF8_FULL_CONDENSED);
    summary.set_header(vec!["Metric", "Projected Value"]);

    let rows = [
        ("Projected Rent Revenue", r.revenue.as_ref()),
        ("Guest Occupancy", r.guest_occupancy.as_ref()),
        ("Average Daily Rate (ADR)", r.average_daily_rate.as_ref()),
        ("Average Stay Revenue", r.average_stay_revenue.as_ref()),
        ("Average Length of Stay", r.length_of_stay.as_ref()),
        ("Guest Nights", r.guest_nights.as_ref()),
        ("Booking Window", r.booking_window.as_ref()),
        ("Owner Nights", r.owner_nights.as_ref()),
        ("Owner Lost Opportunity", r.owner_lost_opportunity.as_ref()),
    ];

    for (label, val) in rows {
        if val.is_some() {
            summary.add_row(vec![Cell::new(label), Cell::new(opt_value_to_string(val))]);
        }
    }
    println!("{summary}");

    if let Some(notices) = &r.notices
        && !notices.is_empty()
    {
        println!("\nNotices:");
        for n in notices {
            println!("  - {n}");
        }
    }

    if show_monthly {
        print_monthly_table(r);
    }
}

fn format_series_point(ts: &TimeSeries, idx: usize) -> String {
    let val = ts
        .datasets
        .first()
        .and_then(|d| d.data.get(idx))
        .copied()
        .flatten();
    let Some(v) = val else {
        return "—".to_string();
    };
    match ts.number_format.as_deref() {
        Some("Currency") => {
            let sym = ts.currency_symbol.as_deref().unwrap_or("$");
            if v.abs() >= 1000.0 {
                format!("{sym}{:.0}", v)
            } else {
                format!("{sym}{:.2}", v)
            }
        }
        Some("Percent") => {
            let sym = ts.percent_symbol.as_deref().unwrap_or("%");
            // Key Data percent time series may be 0..1 or 0..100
            let pct = if v <= 1.0 && v >= 0.0 { v * 100.0 } else { v };
            format!("{pct:.1}{sym}")
        }
        _ => format!("{v:.1}"),
    }
}

fn print_monthly_table(r: &RentalProjectionReport) {
    let labels = r
        .revenue_time_series
        .as_ref()
        .or(r.occupancy_time_series.as_ref())
        .or(r.average_daily_rate_time_series.as_ref())
        .map(|ts| ts.labels.clone())
        .unwrap_or_default();

    if labels.is_empty() {
        return;
    }

    println!("\nMonthly Breakdown:");
    let mut table = Table::new();
    table.load_preset(UTF8_FULL_CONDENSED);
    table.set_header(vec!["Month", "Revenue", "Guest Nights", "ADR", "Owner Nights"]);

    for (i, label) in labels.iter().enumerate() {
        let rev = r
            .revenue_time_series
            .as_ref()
            .map(|ts| format_series_point(ts, i))
            .unwrap_or_else(|| "—".to_string());
        let occ = r
            .occupancy_time_series
            .as_ref()
            .map(|ts| format_series_point(ts, i))
            .unwrap_or_else(|| "—".to_string());
        let adr = r
            .average_daily_rate_time_series
            .as_ref()
            .map(|ts| format_series_point(ts, i))
            .unwrap_or_else(|| "—".to_string());
        let own = r
            .owner_nights_time_series
            .as_ref()
            .map(|ts| format_series_point(ts, i))
            .unwrap_or_else(|| "—".to_string());

        table.add_row(vec![label, &rev, &occ, &adr, &own]);
    }
    println!("{table}");
}

pub fn batch_row_from_projection(out: ProjectionOutput, include_report: bool) -> BatchRowResult {
    let r = &out.report;
    BatchRowResult {
        input_address: out.query_address,
        formatted_address: Some(r.address.clone().unwrap_or(out.formatted_address)),
        lat: Some(out.coordinates.lat),
        lng: Some(out.coordinates.lng),
        success: true,
        error: None,
        revenue: r.revenue.as_ref().map(value_to_string),
        guest_occupancy: r.guest_occupancy.as_ref().map(value_to_string),
        average_daily_rate: r.average_daily_rate.as_ref().map(value_to_string),
        average_stay_revenue: r.average_stay_revenue.as_ref().map(value_to_string),
        length_of_stay: r.length_of_stay.as_ref().map(value_to_string),
        guest_nights: r.guest_nights.as_ref().map(value_to_string),
        booking_window: r.booking_window.as_ref().map(value_to_string),
        owner_nights: r.owner_nights.as_ref().map(value_to_string),
        owner_lost_opportunity: r.owner_lost_opportunity.as_ref().map(value_to_string),
        total_properties: r.total_properties,
        market_uuid: r.market_uuid.clone(),
        report: if include_report {
            Some(out.report)
        } else {
            None
        },
    }
}

pub fn write_rows_csv<W: std::io::Write>(writer: W, rows: &[BatchRowResult]) -> Result<()> {
    let mut wtr = csv::Writer::from_writer(writer);
    wtr.write_record([
        "input_address",
        "formatted_address",
        "lat",
        "lng",
        "success",
        "revenue",
        "guest_occupancy",
        "average_daily_rate",
        "average_stay_revenue",
        "length_of_stay",
        "guest_nights",
        "booking_window",
        "owner_nights",
        "owner_lost_opportunity",
        "total_properties",
        "market_uuid",
        "error",
    ])?;

    for row in rows {
        wtr.write_record([
            row.input_address.as_str(),
            row.formatted_address.as_deref().unwrap_or(""),
            &row.lat.map(|v| format!("{v:.6}")).unwrap_or_default(),
            &row.lng.map(|v| format!("{v:.6}")).unwrap_or_default(),
            if row.success { "true" } else { "false" },
            row.revenue.as_deref().unwrap_or(""),
            row.guest_occupancy.as_deref().unwrap_or(""),
            row.average_daily_rate.as_deref().unwrap_or(""),
            row.average_stay_revenue.as_deref().unwrap_or(""),
            row.length_of_stay.as_deref().unwrap_or(""),
            row.guest_nights.as_deref().unwrap_or(""),
            row.booking_window.as_deref().unwrap_or(""),
            row.owner_nights.as_deref().unwrap_or(""),
            row.owner_lost_opportunity.as_deref().unwrap_or(""),
            &row.total_properties
                .map(|v| v.to_string())
                .unwrap_or_default(),
            row.market_uuid.as_deref().unwrap_or(""),
            row.error.as_deref().unwrap_or(""),
        ])?;
    }
    wtr.flush()?;
    Ok(())
}

pub fn print_batch_table(rows: &[BatchRowResult]) {
    let mut table = Table::new();
    table.load_preset(UTF8_FULL_CONDENSED);
    table.set_header(vec![
        "Address", "Status", "Revenue", "Occ", "ADR", "Avg Stay", "Comps", "Error",
    ]);

    for row in rows {
        table.add_row(vec![
            row.formatted_address
                .as_deref()
                .unwrap_or(&row.input_address),
            if row.success { "OK" } else { "ERR" },
            row.revenue.as_deref().unwrap_or("—"),
            row.guest_occupancy.as_deref().unwrap_or("—"),
            row.average_daily_rate.as_deref().unwrap_or("—"),
            row.average_stay_revenue.as_deref().unwrap_or("—"),
            &row.total_properties
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".to_string()),
            row.error.as_deref().unwrap_or(""),
        ]);
    }
    println!("{table}");
}

pub fn print_lookups_table(
    config: &InitialRentalProjectionConfig,
    lookups: &LookupsResponse,
) {
    if let Some(area) = &config.starting_area {
        println!("Starting Area: {area}");
    }
    if let Some(c) = config.resolved_coordinates() {
        println!("Default Map Center: {:.6}, {:.6}\n", c.lat, c.lng);
    }

    if let Some(opts) = &lookups.filter_options {
        if !opts.bedrooms.is_empty() {
            println!("Bedrooms:");
            let mut t = Table::new();
            t.load_preset(UTF8_FULL_CONDENSED);
            t.set_header(vec!["Name", "Value"]);
            for o in &opts.bedrooms {
                t.add_row(vec![o.display_name(), value_to_string(&o.value)]);
            }
            println!("{t}\n");
        }
        if !opts.property_types.is_empty() {
            println!("Property Types:");
            let mut t = Table::new();
            t.load_preset(UTF8_FULL_CONDENSED);
            t.set_header(vec!["Name", "Value"]);
            for o in &opts.property_types {
                t.add_row(vec![o.display_name(), value_to_string(&o.value)]);
            }
            println!("{t}\n");
        }
        if !opts.property_levels.is_empty() {
            println!("Property Performance Levels:");
            let mut t = Table::new();
            t.load_preset(UTF8_FULL_CONDENSED);
            t.set_header(vec!["Name", "Value"]);
            for o in &opts.property_levels {
                t.add_row(vec![o.display_name(), value_to_string(&o.value)]);
            }
            println!("{t}\n");
        }
    }

    if !config.date_range_request_options.is_empty() {
        println!("Date Range Options:");
        let mut t = Table::new();
        t.load_preset(UTF8_FULL_CONDENSED);
        t.set_header(vec!["Name", "Value"]);
        for o in &config.date_range_request_options {
            t.add_row(vec![o.display_name(), value_to_string(&o.value)]);
        }
        println!("{t}\n");
    }

    if !lookups.markets_for_select.is_empty() {
        println!("Subscribed Markets ({}):", lookups.markets_for_select.len());
        let mut t = Table::new();
        t.load_preset(UTF8_FULL_CONDENSED);
        t.set_header(vec!["Title", "Level", "UUID"]);
        for m in &lookups.markets_for_select {
            t.add_row(vec![
                m.title.as_deref().unwrap_or("—"),
                m.level.as_deref().unwrap_or("—"),
                m.uuid.as_deref().unwrap_or("—"),
            ]);
        }
        println!("{t}");
    }
}

pub fn print_logs_table(page: &RentalProjectionLogsPage) {
    println!(
        "Rental Projection Logs (page {}, {} total):",
        page.page_number, page.total_count
    );
    let mut table = Table::new();
    table.load_preset(UTF8_FULL_CONDENSED);
    table.set_header(vec![
        "UUID",
        "When",
        "OK",
        "Address",
        "ADR",
        "Avg Stay Rev",
        "Comps",
        "Replay",
    ]);

    for item in &page.items {
        table.add_row(vec![
            item.uuid.as_deref().unwrap_or("—").to_string(),
            item.created_on.as_deref().unwrap_or("—").to_string(),
            match item.succeeded {
                Some(true) => "Yes".into(),
                Some(false) => "No".into(),
                None => "—".into(),
            },
            item.address.as_deref().unwrap_or("—").to_string(),
            opt_value_to_string(item.average_daily_rate.as_ref()),
            opt_value_to_string(item.average_stay_revenue.as_ref()),
            item.total_properties
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into()),
            match item.can_replay {
                Some(true) => "Yes".into(),
                Some(false) => "No".into(),
                None => "—".into(),
            },
        ]);
    }
    println!("{table}");
}

pub fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub fn print_raw_value(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
