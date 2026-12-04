use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Coordinates {
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AreaFilter {
    Circle {
        center: Coordinates,
        radius: f64,
    },
    Polygon {
        path: Vec<Coordinates>,
    },
    Rectangle {
        bounds: Bounds,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Bounds {
    pub north: f64,
    pub south: f64,
    pub east: f64,
    pub west: f64,
}

/// Request payload for `POST /api/businessdevelopment/rentalprojection`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionRequest {
    pub address_coordinates: Coordinates,
    pub address: String,
    pub bedrooms: Vec<Value>,
    pub property_types: Vec<Value>,
    pub property_level: String,
    pub initial_query: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<AreaFilter>,
    #[serde(rename = "marketUUID", skip_serializing_if = "Option::is_none")]
    pub market_uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_histogram_bucket: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_request_type_history: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_range_request_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_date_month_start: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_date_year_start: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Response from `POST /api/businessdevelopment/rentalprojection` (unwrapped from `result`)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionReport {
    #[serde(default)]
    pub result_type: Option<String>,
    #[serde(default)]
    pub property_manager_name: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub report_date: Option<String>,
    #[serde(default)]
    pub dates_sourced_from: Option<String>,
    #[serde(default, rename = "marketUUID")]
    pub market_uuid: Option<String>,
    #[serde(default)]
    pub date_range_request_type: Option<String>,
    #[serde(default)]
    pub custom_date_month_start: Option<Value>,
    #[serde(default)]
    pub custom_date_year_start: Option<Value>,
    #[serde(default)]
    pub location_request_type_history: Option<Value>,

    // Summary KPIs
    #[serde(default)]
    pub revenue: Option<Value>,
    #[serde(default)]
    pub guest_occupancy: Option<Value>,
    #[serde(default)]
    pub average_daily_rate: Option<Value>,
    #[serde(default)]
    pub average_stay_revenue: Option<Value>,
    #[serde(default)]
    pub length_of_stay: Option<Value>,
    #[serde(default)]
    pub booking_window: Option<Value>,
    #[serde(default)]
    pub guest_nights: Option<Value>,
    #[serde(default)]
    pub owner_nights: Option<Value>,
    #[serde(default)]
    pub owner_lost_opportunity: Option<Value>,

    // Comp pool counts
    #[serde(default)]
    pub total_properties: Option<u64>,
    #[serde(default)]
    pub total_property_manager_properties: Option<u64>,

    // Applied filters & histogram
    #[serde(default)]
    pub filters: Option<ReportFilters>,
    #[serde(default)]
    pub filter_areas: Vec<FilterArea>,
    #[serde(default)]
    pub histogram: Option<Value>,
    #[serde(default)]
    pub histogram_calculation: Option<Value>,
    #[serde(default)]
    pub selected_histogram_bucket: Option<Value>,

    // Monthly time series
    #[serde(default)]
    pub revenue_time_series: Option<TimeSeries>,
    #[serde(default)]
    pub occupancy_time_series: Option<TimeSeries>,
    #[serde(default)]
    pub average_daily_rate_time_series: Option<TimeSeries>,
    #[serde(default)]
    pub owner_nights_time_series: Option<TimeSeries>,
    #[serde(default)]
    pub days_booked_in_advance_time_series: Option<TimeSeries>,
    #[serde(default)]
    pub average_length_of_stay_time_series: Option<TimeSeries>,

    // Errors / notices
    #[serde(default)]
    pub errors: Option<Vec<String>>,
    #[serde(default)]
    pub notices: Option<Vec<String>>,

    /// Preserve any additional fields returned by Key Data
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReportFilters {
    #[serde(default)]
    pub bedrooms: Vec<Value>,
    #[serde(default)]
    pub property_types: Vec<Value>,
    #[serde(default)]
    pub property_level: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FilterArea {
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub default_selected: Option<bool>,
    #[serde(default)]
    pub polygons: Vec<AreaPolygon>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AreaPolygon {
    #[serde(default)]
    pub points: Vec<Coordinates>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimeSeries {
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub datasets: Vec<TimeSeriesDataset>,
    #[serde(default)]
    pub number_format: Option<String>,
    #[serde(default)]
    pub percent_symbol: Option<String>,
    #[serde(default)]
    pub currency_symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimeSeriesDataset {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub data: Vec<Option<f64>>,
}

/// Response from `GET /api/businessdevelopment/rentalprojection` (unwrapped from `result`)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InitialRentalProjectionConfig {
    #[serde(default)]
    pub starting_area: Option<String>,
    #[serde(default)]
    pub default_latitude: Option<f64>,
    #[serde(default)]
    pub default_longitude: Option<f64>,
    #[serde(default)]
    pub default_coordinates: Option<Coordinates>,
    #[serde(default)]
    pub default_date_range_request_type: Option<String>,
    #[serde(default)]
    pub date_range_request_options: Vec<NamedOption>,
    #[serde(default)]
    pub month_options: Vec<NamedOption>,
    #[serde(default)]
    pub year_options: Vec<NamedOption>,
    #[serde(default)]
    pub allow_log_debugging: Option<bool>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl InitialRentalProjectionConfig {
    pub fn resolved_coordinates(&self) -> Option<Coordinates> {
        if let Some(c) = self.default_coordinates {
            return Some(c);
        }
        match (self.default_latitude, self.default_longitude) {
            (Some(lat), Some(lng)) => Some(Coordinates { lat, lng }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NamedOption {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub value: Value,
}

impl NamedOption {
    pub fn display_name(&self) -> String {
        self.name
            .as_deref()
            .or(self.text.as_deref())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| value_to_string(&self.value))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarketSelectItem {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub area_id: Option<u64>,
    #[serde(default)]
    pub uuid: Option<String>,
}

/// Response from `GET /api/lookups/?filterByPropertyAndAreaSlicers=false`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LookupsResponse {
    #[serde(default)]
    pub filter_options: Option<LookupFilterOptions>,
    #[serde(default)]
    pub markets_for_select: Vec<MarketSelectItem>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LookupFilterOptions {
    #[serde(default)]
    pub bedrooms: Vec<NamedOption>,
    #[serde(default)]
    pub property_types: Vec<NamedOption>,
    #[serde(default)]
    pub property_levels: Vec<NamedOption>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

/// Paginated logs response from `GET /api/businessdevelopment/rentalprojectionlogs`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionLogsEnvelope {
    #[serde(default)]
    pub result: Option<RentalProjectionLogsPage>,
    #[serde(default)]
    pub items: Vec<RentalProjectionLogItem>,
    #[serde(default)]
    pub total_count: Option<u64>,
    #[serde(default)]
    pub page_number: Option<u32>,
}

impl RentalProjectionLogsEnvelope {
    pub fn into_page(self) -> RentalProjectionLogsPage {
        if let Some(page) = self.result {
            page
        } else {
            RentalProjectionLogsPage {
                items: self.items,
                total_count: self.total_count.unwrap_or(0),
                page_number: self.page_number.unwrap_or(1),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionLogsPage {
    #[serde(default)]
    pub items: Vec<RentalProjectionLogItem>,
    #[serde(default)]
    pub total_count: u64,
    #[serde(default)]
    pub page_number: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionLogItem {
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub created_on: Option<String>,
    #[serde(default)]
    pub succeeded: Option<bool>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub revenue: Option<Value>,
    #[serde(default)]
    pub average_daily_rate: Option<Value>,
    #[serde(default)]
    pub average_stay_revenue: Option<Value>,
    #[serde(default)]
    pub total_properties: Option<u64>,
    #[serde(default)]
    pub total_property_manager_properties: Option<u64>,
    #[serde(default)]
    pub can_replay: Option<bool>,
    #[serde(default)]
    pub original_request: Option<Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RentalProjectionLogDetailEnvelope {
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbedValidateResponse {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub expiration: Option<String>,
    #[serde(default, rename = "requestedTool")]
    pub requested_tool: Option<String>,
    #[serde(default, rename = "defaultViewName")]
    pub default_view_name: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeocodedAddress {
    pub query: String,
    pub formatted_address: String,
    pub coordinates: Coordinates,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectionOutput {
    pub query_address: String,
    pub formatted_address: String,
    pub coordinates: Coordinates,
    pub geocoder: String,
    pub report: RentalProjectionReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRowResult {
    pub input_address: String,
    pub formatted_address: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub success: bool,
    pub error: Option<String>,
    pub revenue: Option<String>,
    pub guest_occupancy: Option<String>,
    pub average_daily_rate: Option<String>,
    pub average_stay_revenue: Option<String>,
    pub length_of_stay: Option<String>,
    pub guest_nights: Option<String>,
    pub booking_window: Option<String>,
    pub owner_nights: Option<String>,
    pub owner_lost_opportunity: Option<String>,
    pub total_properties: Option<u64>,
    pub market_uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<RentalProjectionReport>,
}

pub fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => "—".to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

pub fn opt_value_to_string(v: Option<&Value>) -> String {
    v.map(value_to_string).unwrap_or_else(|| "—".to_string())
}
