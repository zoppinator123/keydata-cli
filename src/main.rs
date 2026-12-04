mod api;
mod auth;
mod cli;
mod config;
mod error;
mod geocode;
mod models;
mod output;

use crate::api::{KeyDataClient, LogsQuery, ProjectionFilters};
use crate::auth::LoginOptions;
use crate::cli::{AuthCommands, BatchArgs, BatchOutputFormat, Cli, Commands, LogsCommands, OutputFormat, ProjectArgs};
use crate::config::{
    DEFAULT_APP_BASE_URL, DEFAULT_PM_API_BASE_URL, StoredSession, clear_session,
    default_session_path, load_session, save_session,
};
use crate::error::{KeyDataError, Result};
use crate::geocode::Geocoder;
use crate::models::{BatchRowResult, Coordinates, GeocodedAddress, ProjectionOutput, RentalProjectionReport};
use chrono::Utc;
use clap::Parser;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

const METERS_PER_MILE: f64 = 1609.344;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let session_path = match cli.session_file.clone() {
        Some(p) => p,
        None => default_session_path()?,
    };

    match &cli.command {
        Commands::Auth { action } => handle_auth(&cli, action, &session_path).await,
        Commands::Project(args) => handle_project(&cli, args, &session_path).await,
        Commands::Batch(args) => handle_batch(&cli, args, &session_path).await,
        Commands::Lookups { json } => handle_lookups(&cli, *json, &session_path).await,
        Commands::Logs { action } => handle_logs(&cli, action, &session_path).await,
    }
}

async fn handle_auth(cli: &Cli, action: &AuthCommands, session_path: &PathBuf) -> Result<()> {
    let app_base = cli
        .app_url
        .clone()
        .unwrap_or_else(|| DEFAULT_APP_BASE_URL.to_string());
    let pm_base = cli
        .pm_api_url
        .clone()
        .unwrap_or_else(|| DEFAULT_PM_API_BASE_URL.to_string());

    match action {
        AuthCommands::Login {
            email,
            password_stdin,
            password,
            totp_code,
            account,
        } => {
            let interactive = io::stdin().is_terminal() && !password_stdin;

            let email_val = match email.clone() {
                Some(e) if !e.trim().is_empty() => e.trim().to_string(),
                _ if interactive => {
                    eprint!("Key Data email: ");
                    io::stderr().flush()?;
                    let mut buf = String::new();
                    io::stdin().read_line(&mut buf)?;
                    buf.trim().to_string()
                }
                _ => {
                    return Err(KeyDataError::AuthFailed(
                        "email required (pass --email or set KEYDATA_EMAIL)".into(),
                    ));
                }
            };

            let password_val = if *password_stdin {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf)?;
                buf.trim_end_matches(&['\r', '\n'][..]).to_string()
            } else if let Some(p) = password.clone() {
                p
            } else if interactive {
                rpassword::prompt_password("Key Data password: ")?
            } else {
                return Err(KeyDataError::AuthFailed(
                    "password required (use interactive prompt, --password-stdin, or KEYDATA_PASSWORD)".into(),
                ));
            };

            let session = auth::login(LoginOptions {
                email: email_val.clone(),
                password: password_val,
                totp_code: totp_code.clone(),
                account: account.clone(),
                app_base_url: app_base,
                pm_api_base_url: pm_base,
                interactive,
            })
            .await?;

            save_session(session_path, &session)?;
            println!(
                "Authenticated as {email_val}. Session saved to {}",
                session_path.display()
            );
            Ok(())
        }

        AuthCommands::SetToken { token_stdin } => {
            let token = if *token_stdin {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf)?;
                buf.trim().to_string()
            } else {
                rpassword::prompt_password("Paste PM API Bearer token: ")?
                    .trim()
                    .to_string()
            };

            if token.is_empty() {
                return Err(KeyDataError::AuthFailed("token was empty".into()));
            }

            let valid = auth::validate_pm_token(&pm_base, &token).await?;
            if !valid {
                return Err(KeyDataError::AuthFailed(
                    "token rejected by pm-api.keydatadashboard.com".into(),
                ));
            }

            let mut session = load_session(session_path)?.unwrap_or_default();
            session.pm_token = Some(token);
            session.app_base_url = Some(app_base);
            session.pm_api_base_url = Some(pm_base);
            session.updated_at = Some(Utc::now());
            save_session(session_path, &session)?;
            println!(
                "Validated and saved PM API token to {}",
                session_path.display()
            );
            Ok(())
        }

        AuthCommands::Status { json: as_json } => {
            let mut session = resolve_session(cli, session_path)?;
            let pm_base = session.pm_api_base_url().to_string();
            let mut token_valid = false;
            let mut refreshed = false;

            if let Some(tok) = session.pm_token.as_deref() {
                match auth::validate_pm_token(&pm_base, tok).await {
                    Ok(true) => token_valid = true,
                    _ => {
                        if let Ok(fresh) = auth::refresh_pm_token(&session).await {
                            session.pm_token = Some(fresh);
                            session.updated_at = Some(Utc::now());
                            let _ = save_session(session_path, &session);
                            token_valid = true;
                            refreshed = true;
                        }
                    }
                }
            }

            if *as_json {
                output::print_json(&json!({
                    "authenticated": token_valid,
                    "refreshed": refreshed,
                    "email": session.email,
                    "session_file": session_path.display().to_string(),
                    "app_base_url": session.app_base_url(),
                    "pm_api_base_url": session.pm_api_base_url(),
                    "has_app_cookies": session.app_cookies.is_some(),
                    "updated_at": session.updated_at,
                }))?;
            } else {
                println!(
                    "Status: {}",
                    if token_valid {
                        if refreshed {
                            "Authenticated (token auto-refreshed)"
                        } else {
                            "Authenticated"
                        }
                    } else {
                        "Expired / Invalid"
                    }
                );
                if let Some(email) = &session.email {
                    println!("Email: {email}");
                }
                println!("Session file: {}", session_path.display());
                println!("PM API: {}", session.pm_api_base_url());
            }
            if !token_valid {
                return Err(KeyDataError::SessionExpired);
            }
            Ok(())
        }

        AuthCommands::Logout => {
            if clear_session(session_path)? {
                println!("Cleared session at {}", session_path.display());
            } else {
                println!("No session stored at {}", session_path.display());
            }
            Ok(())
        }
    }
}

fn resolve_session(cli: &Cli, session_path: &PathBuf) -> Result<StoredSession> {
    let mut session = load_session(session_path)?.unwrap_or_default();

    if let Some(app_url) = &cli.app_url {
        session.app_base_url = Some(app_url.clone());
    }
    if let Some(pm_url) = &cli.pm_api_url {
        session.pm_api_base_url = Some(pm_url.clone());
    }
    if let Some(tok) = &cli.token {
        session.pm_token = Some(tok.clone());
    }

    if session.pm_token.is_none() && session.app_cookies.is_none() {
        return Err(KeyDataError::NotAuthenticated);
    }

    Ok(session)
}

async fn resolve_coordinates(
    geocoder: &Geocoder,
    address: &str,
    lat: Option<f64>,
    lng: Option<f64>,
    provider: crate::geocode::GeocoderProvider,
) -> Result<GeocodedAddress> {
    if let (Some(lat), Some(lng)) = (lat, lng) {
        return Ok(GeocodedAddress {
            query: address.to_string(),
            formatted_address: address.to_string(),
            coordinates: Coordinates { lat, lng },
            provider: "manual".to_string(),
        });
    }
    geocoder.geocode(address, provider).await
}

async fn handle_project(cli: &Cli, args: &ProjectArgs, session_path: &PathBuf) -> Result<()> {
    let session = resolve_session(cli, session_path)?;
    let mut client = KeyDataClient::new(session, Some(session_path.clone()))?;
    let geocoder = Geocoder::new(cli.google_api_key.clone())?;

    let geo = resolve_coordinates(&geocoder, &args.address, args.lat, args.lng, args.geocoder)
        .await?;

    let radius_meters = args
        .radius_meters
        .or_else(|| args.radius_miles.map(|mi| mi * METERS_PER_MILE));

    let force_initial = if args.initial {
        Some(true)
    } else if args.no_initial {
        Some(false)
    } else {
        None
    };

    let selected_histogram_bucket = args.histogram_bucket.as_deref().map(|s| {
        if let Ok(n) = s.parse::<i64>() {
            Value::from(n)
        } else {
            Value::String(s.to_string())
        }
    });

    let filters = ProjectionFilters {
        bedrooms: args.bedrooms.clone(),
        property_types: args.property_type.clone(),
        property_level: args.level.clone(),
        radius_meters,
        market_uuid: args.market.clone(),
        date_range_request_type: args.date_range.clone(),
        custom_date_month_start: args.start_month,
        custom_date_year_start: args.start_year,
        selected_histogram_bucket,
        name: args.name.clone(),
        force_initial,
    };

    let report = client
        .project_address(&geo.formatted_address, geo.coordinates, &filters)
        .await?;

    let out = ProjectionOutput {
        query_address: geo.query,
        formatted_address: geo.formatted_address,
        coordinates: geo.coordinates,
        geocoder: geo.provider,
        report,
    };

    match args.format {
        OutputFormat::Table => output::print_projection_table(&out, args.monthly),
        OutputFormat::Json => output::print_json(&out)?,
        OutputFormat::Raw => output::print_json(&out.report)?,
        OutputFormat::Csv => {
            let row = output::batch_row_from_projection(out, false);
            output::write_rows_csv(io::stdout(), &[row])?;
        }
    }

    Ok(())
}

#[derive(Debug)]
struct BatchInputRow {
    address: String,
    lat: Option<f64>,
    lng: Option<f64>,
    bedrooms: Vec<String>,
    property_types: Vec<String>,
    level: Option<String>,
}

fn parse_batch_input(input: &PathBuf) -> Result<Vec<BatchInputRow>> {
    let raw = if input.as_os_str() == "-" {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s)?;
        s
    } else {
        fs::read_to_string(input)?
    };

    let first_non_empty = raw.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let looks_like_csv_header = first_non_empty
        .split(',')
        .any(|h| h.trim().eq_ignore_ascii_case("address"));

    if looks_like_csv_header {
        let mut rdr = csv::ReaderBuilder::new()
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(raw.as_bytes());
        let headers: Vec<String> = rdr
            .headers()?
            .iter()
            .map(|h| h.trim().to_lowercase())
            .collect();

        let idx = |name: &str| headers.iter().position(|h| h == name);
        let addr_i = idx("address").ok_or_else(|| {
            KeyDataError::Other("CSV input is missing an `address` column".into())
        })?;
        let lat_i = idx("lat").or_else(|| idx("latitude"));
        let lng_i = idx("lng").or_else(|| idx("lon")).or_else(|| idx("longitude"));
        let beds_i = idx("bedrooms");
        let type_i = idx("property_type").or_else(|| idx("property_types"));
        let level_i = idx("level").or_else(|| idx("property_level"));

        let mut rows = Vec::new();
        for rec in rdr.records() {
            let rec = rec?;
            let address = rec.get(addr_i).unwrap_or("").trim().to_string();
            if address.is_empty() {
                continue;
            }
            let lat = lat_i.and_then(|i| rec.get(i)).and_then(|s| s.parse::<f64>().ok());
            let lng = lng_i.and_then(|i| rec.get(i)).and_then(|s| s.parse::<f64>().ok());
            let bedrooms = beds_i
                .and_then(|i| rec.get(i))
                .map(|s| {
                    s.split([';', '|', ','])
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let property_types = type_i
                .and_then(|i| rec.get(i))
                .map(|s| {
                    s.split([';', '|', ','])
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let level = level_i
                .and_then(|i| rec.get(i))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);

            rows.push(BatchInputRow {
                address,
                lat,
                lng,
                bedrooms,
                property_types,
                level,
            });
        }
        Ok(rows)
    } else {
        Ok(raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|line| BatchInputRow {
                address: line.to_string(),
                lat: None,
                lng: None,
                bedrooms: Vec::new(),
                property_types: Vec::new(),
                level: None,
            })
            .collect())
    }
}

async fn handle_batch(cli: &Cli, args: &BatchArgs, session_path: &PathBuf) -> Result<()> {
    let inputs = parse_batch_input(&args.input)?;
    if inputs.is_empty() {
        return Err(KeyDataError::Other("no addresses found in batch input".into()));
    }

    let session = resolve_session(cli, session_path)?;
    let mut client = KeyDataClient::new(session, Some(session_path.clone()))?;
    let geocoder = Geocoder::new(cli.google_api_key.clone())?;
    let radius_meters = args.radius_miles.map(|mi| mi * METERS_PER_MILE);

    let mut results = Vec::with_capacity(inputs.len());

    for (idx, item) in inputs.iter().enumerate() {
        if idx > 0 && args.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(args.delay_ms)).await;
        }
        eprintln!("[{}/{}] Projecting: {}", idx + 1, inputs.len(), item.address);

        let row_res: Result<ProjectionOutput> = async {
            let geo = resolve_coordinates(
                &geocoder,
                &item.address,
                item.lat,
                item.lng,
                args.geocoder,
            )
            .await?;

            let filters = ProjectionFilters {
                bedrooms: if item.bedrooms.is_empty() {
                    args.bedrooms.clone()
                } else {
                    item.bedrooms.clone()
                },
                property_types: if item.property_types.is_empty() {
                    args.property_type.clone()
                } else {
                    item.property_types.clone()
                },
                property_level: item.level.clone().unwrap_or_else(|| args.level.clone()),
                radius_meters,
                ..Default::default()
            };

            let report = client
                .project_address(&geo.formatted_address, geo.coordinates, &filters)
                .await?;

            Ok(ProjectionOutput {
                query_address: geo.query,
                formatted_address: geo.formatted_address,
                coordinates: geo.coordinates,
                geocoder: geo.provider,
                report,
            })
        }
        .await;

        match row_res {
            Ok(out) => results.push(output::batch_row_from_projection(out, args.full_report)),
            Err(e) => results.push(BatchRowResult {
                input_address: item.address.clone(),
                formatted_address: None,
                lat: item.lat,
                lng: item.lng,
                success: false,
                error: Some(e.to_string()),
                revenue: None,
                guest_occupancy: None,
                average_daily_rate: None,
                average_stay_revenue: None,
                length_of_stay: None,
                guest_nights: None,
                booking_window: None,
                owner_nights: None,
                owner_lost_opportunity: None,
                total_properties: None,
                market_uuid: None,
                report: None,
            }),
        }
    }

    match args.format {
        BatchOutputFormat::Table => {
            output::print_batch_table(&results);
        }
        BatchOutputFormat::Json => {
            let serialized = serde_json::to_string_pretty(&results)?;
            if let Some(out_path) = &args.output {
                fs::write(out_path, serialized)?;
                eprintln!("Wrote JSON results to {}", out_path.display());
            } else {
                println!("{serialized}");
            }
        }
        BatchOutputFormat::Csv => {
            if let Some(out_path) = &args.output {
                let file = fs::File::create(out_path)?;
                output::write_rows_csv(file, &results)?;
                eprintln!("Wrote CSV results to {}", out_path.display());
            } else {
                output::write_rows_csv(io::stdout(), &results)?;
            }
        }
    }

    Ok(())
}

async fn handle_lookups(cli: &Cli, as_json: bool, session_path: &PathBuf) -> Result<()> {
    let session = resolve_session(cli, session_path)?;
    let mut client = KeyDataClient::new(session, Some(session_path.clone()))?;

    let config = client.get_initial_config().await?;
    let lookups = client.get_lookups().await?;

    if as_json {
        output::print_json(&json!({
            "initialConfig": config,
            "lookups": lookups,
        }))?;
    } else {
        output::print_lookups_table(&config, &lookups);
    }
    Ok(())
}

async fn handle_logs(cli: &Cli, action: &LogsCommands, session_path: &PathBuf) -> Result<()> {
    let session = resolve_session(cli, session_path)?;
    let mut client = KeyDataClient::new(session, Some(session_path.clone()))?;

    match action {
        LogsCommands::List {
            page,
            page_size,
            address,
            succeeded,
            sort_by,
            sort_dir,
            json: as_json,
        } => {
            let data = client
                .get_logs_page(&LogsQuery {
                    page_number: *page,
                    page_size: *page_size,
                    succeeded: *succeeded,
                    address: address.clone(),
                    sort_by: Some(sort_by.clone()),
                    sort_dir: Some(sort_dir.clone()),
                })
                .await?;

            if *as_json {
                output::print_json(&data)?;
            } else {
                output::print_logs_table(&data);
            }
            Ok(())
        }

        LogsCommands::Show { uuid } => {
            let detail = client.get_log_detail(uuid).await?;
            output::print_raw_value(&detail)
        }

        LogsCommands::Replay {
            uuid,
            monthly,
            format,
        } => {
            let detail = client.get_log_detail(uuid).await?;
            let orig = detail
                .get("originalRequest")
                .cloned()
                .ok_or_else(|| {
                    KeyDataError::Other(format!(
                        "log {uuid} does not have a captured `originalRequest` to replay"
                    ))
                })?;

            let raw = client.post_rental_projection_raw(&orig).await?;
            let inner = raw.get("result").filter(|v| v.is_object()).cloned().unwrap_or_else(|| raw.clone());
            let report: RentalProjectionReport = serde_json::from_value(inner)?;

            let addr = report
                .address
                .clone()
                .or_else(|| {
                    orig.get("address")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                })
                .unwrap_or_else(|| uuid.clone());
            let coords = orig
                .get("addressCoordinates")
                .and_then(|v| serde_json::from_value::<Coordinates>(v.clone()).ok())
                .unwrap_or(Coordinates { lat: 0.0, lng: 0.0 });

            let out = ProjectionOutput {
                query_address: addr.clone(),
                formatted_address: addr,
                coordinates: coords,
                geocoder: "replay".to_string(),
                report,
            };

            match format {
                OutputFormat::Table => output::print_projection_table(&out, *monthly),
                OutputFormat::Json => output::print_json(&out)?,
                OutputFormat::Raw => output::print_raw_value(&raw)?,
                OutputFormat::Csv => {
                    let row = output::batch_row_from_projection(out, false);
                    output::write_rows_csv(io::stdout(), &[row])?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn parses_plain_text_and_csv_batch_inputs() {
        let mut txt = NamedTempFile::new().unwrap();
        writeln!(txt, "# comment").unwrap();
        writeln!(txt, "123 Scenic Hwy 98, Destin, FL").unwrap();
        writeln!(txt, "456 Gulf Blvd, Clearwater, FL").unwrap();

        let rows = parse_batch_input(&txt.path().to_path_buf()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].address, "123 Scenic Hwy 98, Destin, FL");

        let mut csv_f = NamedTempFile::new().unwrap();
        writeln!(csv_f, "address,bedrooms,property_type,level,lat,lng").unwrap();
        writeln!(
            csv_f,
            "\"100 Beach Blvd, Destin, FL\",3;4,House,Luxury,30.39,-86.49"
        )
        .unwrap();

        let csv_rows = parse_batch_input(&csv_f.path().to_path_buf()).unwrap();
        assert_eq!(csv_rows.len(), 1);
        assert_eq!(csv_rows[0].bedrooms, vec!["3", "4"]);
        assert_eq!(csv_rows[0].property_types, vec!["House"]);
        assert_eq!(csv_rows[0].level.as_deref(), Some("Luxury"));
        assert_eq!(csv_rows[0].lat, Some(30.39));
    }
}
