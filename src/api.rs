use crate::auth;
use crate::config::{StoredSession, save_session};
use crate::error::{KeyDataError, Result};
use crate::models::{
    AreaFilter, Coordinates, InitialRentalProjectionConfig, LookupsResponse, NamedOption,
    RentalProjectionLogDetailEnvelope, RentalProjectionLogsEnvelope, RentalProjectionLogsPage,
    RentalProjectionReport, RentalProjectionRequest, value_to_string,
};
use chrono::Utc;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct LogsQuery {
    pub page_number: u32,
    pub page_size: u32,
    pub succeeded: Option<bool>,
    pub address: Option<String>,
    pub sort_by: Option<String>,
    pub sort_dir: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProjectionFilters {
    pub bedrooms: Vec<String>,
    pub property_types: Vec<String>,
    pub property_level: String,
    pub radius_meters: Option<f64>,
    pub market_uuid: Option<String>,
    pub date_range_request_type: Option<String>,
    pub custom_date_month_start: Option<u32>,
    pub custom_date_year_start: Option<u32>,
    pub selected_histogram_bucket: Option<Value>,
    pub name: Option<String>,
    /// Override automatic initialQuery detection
    pub force_initial: Option<bool>,
}

impl Default for ProjectionFilters {
    fn default() -> Self {
        Self {
            bedrooms: Vec::new(),
            property_types: Vec::new(),
            property_level: "Premium".to_string(),
            radius_meters: None,
            market_uuid: None,
            date_range_request_type: None,
            custom_date_month_start: None,
            custom_date_year_start: None,
            selected_histogram_bucket: None,
            name: None,
            force_initial: None,
        }
    }
}

impl ProjectionFilters {
    pub fn has_refinements(&self) -> bool {
        !self.bedrooms.is_empty()
            || !self.property_types.is_empty()
            || self.radius_meters.is_some()
            || self.market_uuid.is_some()
            || self.date_range_request_type.is_some()
            || self.selected_histogram_bucket.is_some()
            || self.name.is_some()
    }
}

pub struct KeyDataClient {
    http: reqwest::Client,
    session: StoredSession,
    session_path: Option<PathBuf>,
    cached_lookups: Option<LookupsResponse>,
}

impl KeyDataClient {
    pub fn new(session: StoredSession, session_path: Option<PathBuf>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent("keydata-cli/0.1.0")
            .timeout(Duration::from_secs(60))
            .build()?;

        Ok(Self {
            http,
            session,
            session_path,
            cached_lookups: None,
        })
    }

    fn base_url(&self) -> &str {
        self.session.pm_api_base_url().trim_end_matches('/')
    }

    fn pm_token(&self) -> Result<&str> {
        self.session
            .pm_token
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .ok_or(KeyDataError::NotAuthenticated)
    }

    fn build_headers(&self, json_body: bool) -> Result<HeaderMap> {
        let token = self.pm_token()?;
        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| KeyDataError::Other(format!("invalid bearer token header: {e}")))?,
        );
        if json_body {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }
        if let Some(lang) = self.session.language_culture.as_deref()
            && let Ok(v) = HeaderValue::from_str(lang)
        {
            headers.insert("x-language-culture", v);
        }
        if let Some(date) = self.session.date_culture.as_deref()
            && let Ok(v) = HeaderValue::from_str(date)
        {
            headers.insert("x-date-culture", v);
        }
        if let Some(currency) = self.session.currency.as_deref()
            && let Ok(v) = HeaderValue::from_str(currency)
        {
            headers.insert("x-currency", v);
        }
        Ok(headers)
    }

    async fn try_refresh_token(&mut self) -> Result<bool> {
        if self.session.app_cookies.is_none() {
            return Ok(false);
        }
        let fresh = auth::refresh_pm_token(&self.session).await?;
        self.session.pm_token = Some(fresh);
        self.session.updated_at = Some(Utc::now());
        if let Some(path) = &self.session_path {
            let _ = save_session(path, &self.session);
        }
        Ok(true)
    }

    async fn send_get(&mut self, path_and_query: &str) -> Result<Value> {
        for attempt in 0..2 {
            let url = format!("{}{}", self.base_url(), path_and_query);
            let headers = self.build_headers(false)?;
            let resp = self.http.get(&url).headers(headers).send().await?;
            let status = resp.status();

            if (status.as_u16() == 401 || status.as_u16() == 403) && attempt == 0 {
                if self.try_refresh_token().await? {
                    continue;
                }
                return Err(KeyDataError::SessionExpired);
            }

            let text = resp.text().await.unwrap_or_default();
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(KeyDataError::SessionExpired);
            }
            if !status.is_success() {
                return Err(KeyDataError::Api {
                    status: status.as_u16(),
                    message: text,
                });
            }
            return Ok(serde_json::from_str(&text)?);
        }
        Err(KeyDataError::SessionExpired)
    }

    async fn send_post(&mut self, path: &str, body: &Value) -> Result<Value> {
        for attempt in 0..2 {
            let url = format!("{}{}", self.base_url(), path);
            let headers = self.build_headers(true)?;
            let resp = self
                .http
                .post(&url)
                .headers(headers)
                .json(body)
                .send()
                .await?;
            let status = resp.status();

            if (status.as_u16() == 401 || status.as_u16() == 403) && attempt == 0 {
                if self.try_refresh_token().await? {
                    continue;
                }
                return Err(KeyDataError::SessionExpired);
            }

            let text = resp.text().await.unwrap_or_default();
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(KeyDataError::SessionExpired);
            }
            if !status.is_success() {
                return Err(KeyDataError::Api {
                    status: status.as_u16(),
                    message: text,
                });
            }
            return Ok(serde_json::from_str(&text)?);
        }
        Err(KeyDataError::SessionExpired)
    }

    /// `GET /api/businessdevelopment/rentalprojection`
    pub async fn get_initial_config(&mut self) -> Result<InitialRentalProjectionConfig> {
        let v = self.send_get("/api/businessdevelopment/rentalprojection").await?;
        let inner = unwrap_result_envelope(v)?;
        Ok(serde_json::from_value(inner)?)
    }

    /// `GET /api/lookups/?filterByPropertyAndAreaSlicers=false`
    pub async fn get_lookups(&mut self) -> Result<LookupsResponse> {
        if let Some(cached) = &self.cached_lookups {
            return Ok(cached.clone());
        }
        let v = self
            .send_get("/api/lookups/?filterByPropertyAndAreaSlicers=false")
            .await?;
        let parsed: LookupsResponse = serde_json::from_value(v)?;
        self.cached_lookups = Some(parsed.clone());
        Ok(parsed)
    }

    /// Raw `POST /api/businessdevelopment/rentalprojection`
    pub async fn post_rental_projection_raw(&mut self, body: &Value) -> Result<Value> {
        self.send_post("/api/businessdevelopment/rentalprojection", body)
            .await
    }

    /// Typed `POST /api/businessdevelopment/rentalprojection`
    pub async fn post_rental_projection(
        &mut self,
        req: &RentalProjectionRequest,
    ) -> Result<RentalProjectionReport> {
        let body = serde_json::to_value(req)?;
        let raw = self.post_rental_projection_raw(&body).await?;
        let inner = unwrap_result_envelope(raw)?;
        let report: RentalProjectionReport = serde_json::from_value(inner)?;
        check_report_result(&report)?;
        Ok(report)
    }

    /// Run a complete address projection, automatically resolving lookup option names and
    /// performing Key Data's 2-step initial->refined flow when bedroom/type/date filters are set
    /// without an explicit `--market` or `--radius-*`.
    pub async fn project_address(
        &mut self,
        formatted_address: &str,
        coords: Coordinates,
        filters: &ProjectionFilters,
    ) -> Result<RentalProjectionReport> {
        let (resolved_bedrooms, resolved_property_types, resolved_level) = self
            .resolve_filter_values(
                &filters.bedrooms,
                &filters.property_types,
                &filters.property_level,
            )
            .await?;

        let explicit_area = filters.radius_meters.map(|radius| AreaFilter::Circle {
            center: coords,
            radius,
        });

        let should_initial_only = match filters.force_initial {
            Some(true) => true,
            Some(false) => false,
            None => !filters.has_refinements(),
        };

        if should_initial_only {
            let req = RentalProjectionRequest {
                address_coordinates: coords,
                address: formatted_address.to_string(),
                bedrooms: resolved_bedrooms,
                property_types: resolved_property_types,
                property_level: resolved_level.clone(),
                initial_query: true,
                area: explicit_area,
                market_uuid: filters.market_uuid.clone(),
                selected_histogram_bucket: filters.selected_histogram_bucket.clone(),
                location_request_type_history: None,
                date_range_request_type: filters.date_range_request_type.clone(),
                custom_date_month_start: filters.custom_date_month_start.map(Value::from),
                custom_date_year_start: filters.custom_date_year_start.map(Value::from),
                name: filters.name.clone(),
            };
            return self.post_rental_projection(&req).await;
        }

        // If the user gave an explicit area or marketUUID (or forced --no-initial), call directly.
        if explicit_area.is_some()
            || filters.market_uuid.is_some()
            || filters.force_initial == Some(false)
        {
            let req = RentalProjectionRequest {
                address_coordinates: coords,
                address: formatted_address.to_string(),
                bedrooms: resolved_bedrooms,
                property_types: resolved_property_types,
                property_level: resolved_level.clone(),
                initial_query: false,
                area: explicit_area,
                market_uuid: filters.market_uuid.clone(),
                selected_histogram_bucket: filters.selected_histogram_bucket.clone(),
                location_request_type_history: None,
                date_range_request_type: filters.date_range_request_type.clone(),
                custom_date_month_start: filters.custom_date_month_start.map(Value::from),
                custom_date_year_start: filters.custom_date_year_start.map(Value::from),
                name: filters.name.clone(),
            };
            return self.post_rental_projection(&req).await;
        }

        // Two-step web-UI flow:
        // 1. Run initialQuery=true to discover default marketUUID / filterAreas / history.
        let seed_req = RentalProjectionRequest {
            address_coordinates: coords,
            address: formatted_address.to_string(),
            bedrooms: Vec::new(),
            property_types: Vec::new(),
            property_level: resolved_level.clone(),
            initial_query: true,
            area: None,
            market_uuid: None,
            selected_histogram_bucket: None,
            location_request_type_history: None,
            date_range_request_type: None,
            custom_date_month_start: None,
            custom_date_year_start: None,
            name: None,
        };
        let seed_report = self.post_rental_projection(&seed_req).await?;

        let default_polygon = seed_report
            .filter_areas
            .iter()
            .find(|a| a.default_selected == Some(true))
            .or_else(|| seed_report.filter_areas.first())
            .and_then(|a| a.polygons.first())
            .filter(|p| !p.points.is_empty())
            .map(|p| AreaFilter::Polygon {
                path: p.points.clone(),
            });

        // 2. Run refined query with discovered market/polygon + requested filters.
        let refined_req = RentalProjectionRequest {
            address_coordinates: coords,
            address: formatted_address.to_string(),
            bedrooms: resolved_bedrooms,
            property_types: resolved_property_types,
            property_level: resolved_level.clone(),
            initial_query: false,
            area: default_polygon,
            market_uuid: seed_report.market_uuid.clone(),
            selected_histogram_bucket: filters.selected_histogram_bucket.clone(),
            location_request_type_history: seed_report.location_request_type_history.clone(),
            date_range_request_type: filters
                .date_range_request_type
                .clone()
                .or(seed_report.date_range_request_type.clone()),
            custom_date_month_start: filters.custom_date_month_start.map(Value::from),
            custom_date_year_start: filters.custom_date_year_start.map(Value::from),
            name: filters.name.clone(),
        };
        self.post_rental_projection(&refined_req).await
    }

    async fn resolve_filter_values(
        &mut self,
        bedrooms_in: &[String],
        property_types_in: &[String],
        level_in: &str,
    ) -> Result<(Vec<Value>, Vec<Value>, String)> {
        let level_needs_lookup = !matches!(level_in, "Exceptional" | "Premium" | "Standard");
        if bedrooms_in.is_empty() && property_types_in.is_empty() && !level_needs_lookup {
            return Ok((Vec::new(), Vec::new(), level_in.to_string()));
        }

        // Best-effort lookup resolution so users can pass either IDs or display names like "House" / "Top Performer" / "3".
        let lookups = self.get_lookups().await.ok();
        let filter_opts = lookups.as_ref().and_then(|l| l.filter_options.as_ref());

        let bedrooms = bedrooms_in
            .iter()
            .map(|raw| {
                if let Some(opts) = filter_opts
                    && let Some(v) = match_named_option(&opts.bedrooms, raw)
                {
                    return v;
                }
                parse_cli_scalar(raw)
            })
            .collect();

        let property_types = property_types_in
            .iter()
            .map(|raw| {
                if let Some(opts) = filter_opts
                    && let Some(v) = match_named_option(&opts.property_types, raw)
                {
                    return v;
                }
                parse_cli_scalar(raw)
            })
            .collect();

        let level = if let Some(opts) = filter_opts
            && let Some(v) = match_named_option(&opts.property_levels, level_in)
        {
            value_to_string(&v)
        } else {
            level_in.to_string()
        };

        Ok((bedrooms, property_types, level))
    }

    /// `GET /api/businessdevelopment/rentalprojectionlogs?...`
    pub async fn get_logs_page(&mut self, q: &LogsQuery) -> Result<RentalProjectionLogsPage> {
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        params.append_pair("pageNumber", &q.page_number.max(1).to_string());
        params.append_pair("pageSize", &q.page_size.max(1).to_string());
        if let Some(s) = q.succeeded {
            params.append_pair("succeeded", if s { "true" } else { "false" });
        }
        if let Some(addr) = q.address.as_deref()
            && !addr.trim().is_empty()
        {
            params.append_pair("address", addr);
        }
        if let Some(sb) = q.sort_by.as_deref() {
            params.append_pair("sortBy", sb);
        }
        if let Some(sd) = q.sort_dir.as_deref() {
            params.append_pair("sortDir", sd);
        }
        let qs = params.finish();
        let v = self
            .send_get(&format!("/api/businessdevelopment/rentalprojectionlogs?{qs}"))
            .await?;
        let env: RentalProjectionLogsEnvelope = serde_json::from_value(v)?;
        Ok(env.into_page())
    }

    /// `GET /api/businessdevelopment/rentalprojectionlog/<uuid>`
    pub async fn get_log_detail(&mut self, uuid: &str) -> Result<Value> {
        let v = self
            .send_get(&format!("/api/businessdevelopment/rentalprojectionlog/{uuid}"))
            .await?;
        let env: RentalProjectionLogDetailEnvelope = serde_json::from_value(v.clone())?;
        Ok(env.result.unwrap_or(v))
    }
}

fn match_named_option(options: &[NamedOption], input: &str) -> Option<Value> {
    let needle = input.trim().to_lowercase();
    // Exact value or display-name match first
    for opt in options {
        if value_to_string(&opt.value).to_lowercase() == needle
            || opt.display_name().to_lowercase() == needle
        {
            return Some(opt.value.clone());
        }
    }
    // Substring match on display name (e.g. "condo" -> "Condo/Apartment")
    for opt in options {
        if opt.display_name().to_lowercase().contains(&needle) {
            return Some(opt.value.clone());
        }
    }
    None
}

fn parse_cli_scalar(raw: &str) -> Value {
    let trimmed = raw.trim();
    if let Ok(n) = trimmed.parse::<i64>() {
        Value::from(n)
    } else {
        Value::String(trimmed.to_string())
    }
}

fn unwrap_result_envelope(raw: Value) -> Result<Value> {
    if raw.get("succeeded").and_then(Value::as_bool) == Some(false) {
        let msg = raw
            .get("error")
            .or_else(|| raw.get("generalResponseMessage"))
            .filter(|v| !v.is_null())
            .map(value_to_string)
            .unwrap_or_else(|| "Key Data API returned succeeded=false".into());
        return Err(KeyDataError::Other(msg));
    }
    if let Some(inner) = raw.get("result")
        && inner.is_object()
    {
        return Ok(inner.clone());
    }
    Ok(raw)
}

fn check_report_result(report: &RentalProjectionReport) -> Result<()> {
    if let Some(rt) = report.result_type.as_deref()
        && matches!(
            rt,
            "FailureForceSearchRestart" | "FailureNotEnoughData" | "NoCoordinates"
        )
    {
        let msg = report
            .errors
            .as_ref()
            .filter(|e| !e.is_empty())
            .map(|e| e.join("; "))
            .or_else(|| {
                report
                    .notices
                    .as_ref()
                    .filter(|n| !n.is_empty())
                    .map(|n| n.join("; "))
            })
            .unwrap_or_else(|| "Key Data could not generate a projection for this criteria".into());
        return Err(KeyDataError::ProjectionFailed {
            result_type: rt.to_string(),
            message: msg,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn two_step_projection_resolves_lookups_and_refines_filters() {
        let pm = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/api/lookups/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "filterOptions": {
                    "bedrooms": [{ "name": "3 Bedroom", "value": 3 }],
                    "propertyTypes": [{ "name": "Single Family Home", "value": "SFH" }]
                }
            })))
            .mount(&pm)
            .await;

        // Initial query returns marketUUID + polygon
        Mock::given(method("POST"))
            .and(path("/api/businessdevelopment/rentalprojection"))
            .and(header("authorization", "Bearer test_jwt"))
            .and(body_partial_json(json!({ "initialQuery": true })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "resultType": "Success",
                "marketUUID": "mkt-123",
                "revenue": "$85,000",
                "filterAreas": [{
                    "uuid": "mkt-123",
                    "defaultSelected": true,
                    "polygons": [{ "points": [{ "lat": 30.3, "lng": -86.4 }] }]
                }]
            })))
            .mount(&pm)
            .await;

        // Refined query receives resolved bedroom=3, propertyTypes=["SFH"], marketUUID="mkt-123"
        Mock::given(method("POST"))
            .and(path("/api/businessdevelopment/rentalprojection"))
            .and(body_partial_json(json!({
                "initialQuery": false,
                "marketUUID": "mkt-123",
                "bedrooms": [3],
                "propertyTypes": ["SFH"]
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "resultType": "Success",
                "address": "100 Beach Blvd, Destin, FL",
                "marketUUID": "mkt-123",
                "revenue": "$112,400",
                "guestOccupancy": "68%",
                "averageDailyRate": "$452",
                "totalProperties": 42
            })))
            .mount(&pm)
            .await;

        let session = StoredSession {
            pm_token: Some("test_jwt".into()),
            pm_api_base_url: Some(pm.uri()),
            ..Default::default()
        };
        let mut client = KeyDataClient::new(session, None).unwrap();

        let report = client
            .project_address(
                "100 Beach Blvd, Destin, FL",
                Coordinates {
                    lat: 30.39,
                    lng: -86.49,
                },
                &ProjectionFilters {
                    bedrooms: vec!["3".into()],
                    property_types: vec!["single family".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();

        assert_eq!(report.revenue, Some(json!("$112,400")));
        assert_eq!(report.total_properties, Some(42));
    }

    #[tokio::test]
    async fn projection_failure_result_type_returns_error() {
        let pm = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/api/businessdevelopment/rentalprojection"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "resultType": "FailureNotEnoughData",
                "errors": ["Not enough comparable properties in this area."]
            })))
            .mount(&pm)
            .await;

        let session = StoredSession {
            pm_token: Some("test_jwt".into()),
            pm_api_base_url: Some(pm.uri()),
            ..Default::default()
        };
        let mut client = KeyDataClient::new(session, None).unwrap();

        let err = client
            .project_address(
                "Remote Rd, AK",
                Coordinates {
                    lat: 64.8,
                    lng: -147.7,
                },
                &ProjectionFilters::default(),
            )
            .await
            .unwrap_err();

        assert!(matches!(err, KeyDataError::ProjectionFailed { .. }));
    }
}
