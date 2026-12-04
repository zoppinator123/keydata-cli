use crate::config::{DEFAULT_APP_BASE_URL, DEFAULT_PM_API_BASE_URL, StoredSession};
use crate::error::{KeyDataError, Result};
use crate::models::EmbedValidateResponse;
use chrono::Utc;
use reqwest::cookie::{CookieStore, Jar};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use url::Url;

const START_TOOL_EMBED_QUERY: &str = r#"
query StartToolEmbedProcess($request: ToolsEmbedRequestInput!) {
  startToolEmbedProcess(request: $request) {
    success
    redirectUrl
    messages
  }
}
"#;

const VALIDATE_GA_PIN_QUERY: &str = r#"
query ValidateGoogleAuthPinCode($validateRequest: GoogleAuthValidateRequestInput!) {
  validateGoogleAuthPinCode(validateRequest: $validateRequest) {
    success
    token
    expiration
    postAuthenticationMode
  }
}
"#;

const RM_CUSTOMERS_QUERY: &str = r#"
query getRevenueManagerAssignedCustomers {
  revenueManagerAssignedCustomers {
    id
    name
  }
}
"#;

const RM_IMPERSONATE_QUERY: &str = r#"
query StartRevenueManagerImpersonateCustomerSession($id: UUID!) {
  startRevenueManagerImpersonateCustomerSession(id: $id) {
    success
    token
    expiration
  }
}
"#;

#[derive(Debug, Clone)]
pub struct LoginOptions {
    pub email: String,
    pub password: String,
    pub totp_code: Option<String>,
    pub account: Option<String>,
    pub app_base_url: String,
    pub pm_api_base_url: String,
    pub interactive: bool,
}

impl Default for LoginOptions {
    fn default() -> Self {
        Self {
            email: String::new(),
            password: String::new(),
            totp_code: None,
            account: None,
            app_base_url: DEFAULT_APP_BASE_URL.to_string(),
            pm_api_base_url: DEFAULT_PM_API_BASE_URL.to_string(),
            interactive: io::stdin().is_terminal(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CsrfResponse {
    #[serde(rename = "csrfToken")]
    csrf_token: String,
}

#[derive(Debug, Deserialize)]
struct CallbackResponse {
    url: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct NextAuthSession {
    user: Option<NextAuthUser>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct NextAuthUser {
    post_authentication_mode: Option<String>,
    #[allow(dead_code)]
    expiration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GraphQlErrorItem {
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartToolEmbedData {
    start_tool_embed_process: Option<StartToolEmbedResult>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartToolEmbedResult {
    success: bool,
    redirect_url: Option<String>,
    messages: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ValidateGaData {
    validate_google_auth_pin_code: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RmCustomersData {
    revenue_manager_assigned_customers: Option<Vec<RmCustomer>>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct RmCustomer {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RmImpersonateData {
    start_revenue_manager_impersonate_customer_session: Option<Value>,
}

fn build_http_client(jar: Arc<Jar>) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .cookie_provider(jar)
        .user_agent("keydata-cli/0.1.0")
        .build()?)
}

fn trim_trailing_slash(s: &str) -> &str {
    s.trim_end_matches('/')
}

async fn fetch_csrf(client: &reqwest::Client, app_base: &str) -> Result<String> {
    let url = format!("{}/api/auth/csrf", trim_trailing_slash(app_base));
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Err(KeyDataError::Api {
            status: resp.status().as_u16(),
            message: resp.text().await.unwrap_or_default(),
        });
    }
    let body: CsrfResponse = resp.json().await?;
    Ok(body.csrf_token)
}

async fn post_credentials_callback(
    client: &reqwest::Client,
    app_base: &str,
    form: &[(&str, &str)],
) -> Result<()> {
    let url = format!(
        "{}/api/auth/callback/credentials",
        trim_trailing_slash(app_base)
    );
    let resp = client.post(&url).form(form).send().await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();

    if !status.is_success() {
        return Err(KeyDataError::AuthFailed(format!(
            "HTTP {}: {}",
            status.as_u16(),
            text
        )));
    }

    if let Ok(cb) = serde_json::from_str::<CallbackResponse>(&text)
        && let Some(cb_url) = cb.url
        && let Ok(parsed) = Url::parse(&cb_url)
        && let Some((_, err)) = parsed.query_pairs().find(|(k, _)| k == "error")
        && !err.is_empty()
    {
        return Err(KeyDataError::AuthFailed(err.into_owned()));
    }

    Ok(())
}

async fn fetch_nextauth_session(
    client: &reqwest::Client,
    app_base: &str,
) -> Result<NextAuthSession> {
    let url = format!("{}/api/auth/session", trim_trailing_slash(app_base));
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Err(KeyDataError::Api {
            status: resp.status().as_u16(),
            message: resp.text().await.unwrap_or_default(),
        });
    }
    let session: NextAuthSession = resp.json().await?;
    Ok(session)
}

/// Calls `POST /api/graphql`.
/// Note: Key Data's Next.js GraphQL proxy unwraps `data` and returns the operation fields at
/// top level (`{"startToolEmbedProcess": ...}`), while standard GraphQL wraps them in `{"data": ...}`.
/// We support both shapes seamlessly.
async fn post_graphql<T: for<'de> Deserialize<'de>>(
    client: &reqwest::Client,
    app_base: &str,
    query: &str,
    variables: Value,
) -> Result<T> {
    let url = format!("{}/api/graphql", trim_trailing_slash(app_base));
    let resp = client
        .post(&url)
        .json(&json!({
            "query": query,
            "variables": variables,
        }))
        .send()
        .await?;

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(KeyDataError::SessionExpired);
    }
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(KeyDataError::Api {
            status: status.as_u16(),
            message: text,
        });
    }

    let raw: Value = serde_json::from_str(&text)?;
    if let Some(err_arr) = raw.get("errors")
        && let Ok(errors) = serde_json::from_value::<Vec<GraphQlErrorItem>>(err_arr.clone())
        && !errors.is_empty()
    {
        let msg = errors
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("; ");
        if msg.to_lowercase().contains("no access token") {
            return Err(KeyDataError::SessionExpired);
        }
        return Err(KeyDataError::GraphQl(msg));
    }

    let payload = match raw.get("data") {
        Some(data) if !data.is_null() => data.clone(),
        _ => raw,
    };

    Ok(serde_json::from_value(payload)?)
}

/// Extract the `?token=...` query parameter from a `startToolEmbedProcess` redirect URL.
pub fn extract_embed_token(redirect_url: &str) -> Result<String> {
    let parsed = Url::parse(redirect_url)?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            KeyDataError::AuthFailed(format!(
                "embed redirect URL did not contain a `token` query parameter: {redirect_url}"
            ))
        })
}

/// Exchange a short-lived `merlin-embed` start token for a full PM API Bearer JWT via
/// `GET /api/merlinembed/start`, or validate an `/embedimpersonate` token via
/// `GET /api/account/embedvalidatetoken`.
pub async fn exchange_embed_redirect(pm_api_base: &str, redirect_url: &str) -> Result<String> {
    let start_token = extract_embed_token(redirect_url)?;
    let parsed = Url::parse(redirect_url)?;
    let endpoint = if parsed.path().contains("merlin-embed") {
        "/api/merlinembed/start"
    } else if parsed.path().contains("embedimpersonate") {
        "/api/account/embedvalidatetoken"
    } else {
        "/api/account/validatetoken"
    };

    let client = reqwest::Client::builder()
        .user_agent("keydata-cli/0.1.0")
        .build()?;
    let url = format!("{}{}", trim_trailing_slash(pm_api_base), endpoint);
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {start_token}"))
        .header("Content-Type", "application/json")
        .send()
        .await?;

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(KeyDataError::SessionExpired);
    }
    if !status.is_success() {
        return Err(KeyDataError::Api {
            status: status.as_u16(),
            message: resp.text().await.unwrap_or_default(),
        });
    }

    let body: EmbedValidateResponse = resp.json().await?;
    if !body.success {
        return Err(KeyDataError::AuthFailed(format!(
            "embed token exchange at {endpoint} returned success=false"
        )));
    }

    Ok(body
        .token
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(start_token))
}

/// Verify an existing PM API Bearer token by checking `GET /api/businessdevelopment/rentalprojection`.
pub async fn validate_pm_token(pm_api_base: &str, token: &str) -> Result<bool> {
    let client = reqwest::Client::builder()
        .user_agent("keydata-cli/0.1.0")
        .build()?;
    let url = format!(
        "{}/api/businessdevelopment/rentalprojection",
        trim_trailing_slash(pm_api_base)
    );
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .send()
        .await?;

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Ok(false);
    }
    Ok(status.is_success())
}

async fn mint_rental_projections_token(
    client: &reqwest::Client,
    app_base: &str,
    pm_base: &str,
) -> Result<String> {
    let data: StartToolEmbedData = post_graphql(
        client,
        app_base,
        START_TOOL_EMBED_QUERY,
        json!({
            "request": {
                "requestedTool": "RENTALPROJECTIONS"
            }
        }),
    )
    .await?;

    let res = data.start_tool_embed_process.ok_or_else(|| {
        KeyDataError::GraphQl("startToolEmbedProcess returned null".into())
    })?;

    if !res.success {
        let msgs = res.messages.unwrap_or_default().join("; ");
        return Err(KeyDataError::AuthFailed(format!(
            "startToolEmbedProcess failed: {}",
            if msgs.is_empty() {
                "account may not have Rental Projections access".to_string()
            } else {
                msgs
            }
        )));
    }

    let redirect_url = res.redirect_url.ok_or_else(|| {
        KeyDataError::AuthFailed("startToolEmbedProcess succeeded without redirectUrl".into())
    })?;

    exchange_embed_redirect(pm_base, &redirect_url).await
}

fn prompt_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    io::stderr().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn select_rm_customer(
    customers: &[RmCustomer],
    requested: Option<&str>,
    interactive: bool,
) -> Result<String> {
    if customers.is_empty() {
        return Err(KeyDataError::AuthFailed(
            "no assigned customers found for this Revenue Manager account".into(),
        ));
    }

    if let Some(req) = requested {
        let req_lower = req.to_lowercase();
        if let Some(found) = customers.iter().find(|c| {
            c.id.eq_ignore_ascii_case(req)
                || c.name
                    .as_deref()
                    .map(|n| n.to_lowercase().contains(&req_lower))
                    .unwrap_or(false)
        }) {
            return Ok(found.id.clone());
        }
        return Err(KeyDataError::AuthFailed(format!(
            "no assigned customer matched '{req}'"
        )));
    }

    if customers.len() == 1 {
        return Ok(customers[0].id.clone());
    }

    if !interactive {
        return Err(KeyDataError::AccountSelectionRequired);
    }

    eprintln!("Select a customer account:");
    for (i, c) in customers.iter().enumerate() {
        eprintln!(
            "  [{}] {} ({})",
            i + 1,
            c.name.as_deref().unwrap_or("Unnamed"),
            c.id
        );
    }
    let choice = prompt_line("Account number or UUID: ")?;
    if let Ok(idx) = choice.parse::<usize>()
        && idx >= 1
        && idx <= customers.len()
    {
        return Ok(customers[idx - 1].id.clone());
    }
    select_rm_customer(customers, Some(&choice), false)
}

/// Complete email/password login against `app.keydatadashboard.com` (including optional 2FA &
/// Revenue Manager account impersonation) and exchange for a validated PM API Rental Projections JWT.
pub async fn login(opts: LoginOptions) -> Result<StoredSession> {
    let jar = Arc::new(Jar::default());
    let client = build_http_client(Arc::clone(&jar))?;
    let app_base = trim_trailing_slash(&opts.app_base_url);
    let pm_base = trim_trailing_slash(&opts.pm_api_base_url);
    let callback_url = format!("{app_base}/");

    // Step 1: CSRF token
    let csrf = fetch_csrf(&client, app_base).await?;

    // Step 2: Credentials sign-in
    post_credentials_callback(
        &client,
        app_base,
        &[
            ("email", opts.email.as_str()),
            ("password", opts.password.as_str()),
            ("csrfToken", csrf.as_str()),
            ("callbackUrl", callback_url.as_str()),
            ("json", "true"),
        ],
    )
    .await?;

    // Step 3: Check postAuthenticationMode (2FA / RM account selection)
    let mut session = fetch_nextauth_session(&client, app_base).await?;

    if session
        .user
        .as_ref()
        .and_then(|u| u.post_authentication_mode.as_deref())
        == Some("TwoFactorAuth")
    {
        let pin = match opts.totp_code.clone() {
            Some(c) if !c.trim().is_empty() => c,
            _ if opts.interactive => prompt_line("Enter 6-digit 2FA verification code: ")?,
            _ => return Err(KeyDataError::TwoFactorRequired),
        };

        let ga_data: ValidateGaData = post_graphql(
            &client,
            app_base,
            VALIDATE_GA_PIN_QUERY,
            json!({ "validateRequest": { "pinCode": pin } }),
        )
        .await?;

        let token_payload = ga_data.validate_google_auth_pin_code.ok_or_else(|| {
            KeyDataError::AuthFailed("2FA verification returned empty response".into())
        })?;
        if !token_payload
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(KeyDataError::AuthFailed(
                "2FA verification code was rejected".into(),
            ));
        }

        let token_json = serde_json::to_string(&token_payload)?;
        let csrf2 = fetch_csrf(&client, app_base).await?;
        post_credentials_callback(
            &client,
            app_base,
            &[
                ("token", token_json.as_str()),
                ("actionUrl", "replaceToken"),
                ("csrfToken", csrf2.as_str()),
                ("callbackUrl", callback_url.as_str()),
                ("json", "true"),
            ],
        )
        .await?;

        session = fetch_nextauth_session(&client, app_base).await?;
    }

    if session
        .user
        .as_ref()
        .and_then(|u| u.post_authentication_mode.as_deref())
        == Some("RevenueManagerInitialAccountSelect")
    {
        let customers_data: RmCustomersData =
            post_graphql(&client, app_base, RM_CUSTOMERS_QUERY, json!({})).await?;
        let customers = customers_data
            .revenue_manager_assigned_customers
            .unwrap_or_default();
        let chosen_id = select_rm_customer(&customers, opts.account.as_deref(), opts.interactive)?;

        let imp_data: RmImpersonateData = post_graphql(
            &client,
            app_base,
            RM_IMPERSONATE_QUERY,
            json!({ "id": chosen_id }),
        )
        .await?;

        let imp_payload = imp_data
            .start_revenue_manager_impersonate_customer_session
            .ok_or_else(|| {
                KeyDataError::AuthFailed("impersonate session returned empty response".into())
            })?;
        if !imp_payload
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(KeyDataError::AuthFailed(
                "failed to impersonate selected Revenue Manager customer".into(),
            ));
        }

        let imp_json = serde_json::to_string(&imp_payload)?;
        let csrf3 = fetch_csrf(&client, app_base).await?;
        post_credentials_callback(
            &client,
            app_base,
            &[
                ("token", imp_json.as_str()),
                ("actionUrl", "replaceToken"),
                ("csrfToken", csrf3.as_str()),
                ("callbackUrl", callback_url.as_str()),
                ("json", "true"),
            ],
        )
        .await?;
    }

    // Step 4: Mint & exchange PM Tools Rental Projections JWT
    let pm_token = mint_rental_projections_token(&client, app_base, pm_base).await?;

    // Capture NextAuth cookies so we can mint fresh PM tokens later without re-entering credentials
    let app_url = Url::parse(app_base)?;
    let app_cookies = jar
        .cookies(&app_url)
        .and_then(|hv| hv.to_str().ok().map(ToOwned::to_owned));

    Ok(StoredSession {
        email: Some(opts.email),
        app_cookies,
        pm_token: Some(pm_token),
        app_base_url: Some(app_base.to_string()),
        pm_api_base_url: Some(pm_base.to_string()),
        language_culture: Some("en-US".to_string()),
        date_culture: Some("en-US".to_string()),
        currency: Some("USD".to_string()),
        updated_at: Some(Utc::now()),
    })
}

/// Use stored `app_cookies` to mint a fresh PM API Rental Projections JWT.
pub async fn refresh_pm_token(session: &StoredSession) -> Result<String> {
    let cookies = session
        .app_cookies
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or(KeyDataError::SessionExpired)?;

    let app_base = trim_trailing_slash(session.app_base_url());
    let pm_base = trim_trailing_slash(session.pm_api_base_url());
    let app_url = Url::parse(app_base)?;

    let jar = Arc::new(Jar::default());
    for part in cookies.split(';') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            jar.add_cookie_str(trimmed, &app_url);
        }
    }

    let client = build_http_client(jar)?;
    mint_rental_projections_token(&client, app_base, pm_base).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn parses_embed_token_from_redirect_url() {
        let token = extract_embed_token(
            "https://pm.keydatadashboard.com/merlin-embed/?token=eyJhbGciOiJIUzI1NiJ9.abc.def",
        )
        .unwrap();
        assert_eq!(token, "eyJhbGciOiJIUzI1NiJ9.abc.def");
    }

    #[tokio::test]
    async fn full_login_and_merlin_embed_exchange_succeeds() {
        let app_server = MockServer::start().await;
        let pm_server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/api/auth/csrf"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("set-cookie", "next-auth.csrf-token=abc; Path=/")
                    .set_body_json(json!({ "csrfToken": "csrf123" })),
            )
            .mount(&app_server)
            .await;

        Mock::given(method("POST"))
            .and(path("/api/auth/callback/credentials"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("set-cookie", "next-auth.session-token=sess_xyz; Path=/")
                    .set_body_json(json!({ "url": format!("{}/", app_server.uri()) })),
            )
            .mount(&app_server)
            .await;

        Mock::given(method("GET"))
            .and(path("/api/auth/session"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "user": { "postAuthenticationMode": "LoadPortal" }
            })))
            .mount(&app_server)
            .await;

        // Mirrors real app.keydatadashboard.com/api/graphql (unwrapped data)
        Mock::given(method("POST"))
            .and(path("/api/graphql"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "startToolEmbedProcess": {
                    "success": true,
                    "redirectUrl": "https://pm.keydatadashboard.com/merlin-embed/?token=start_jwt_111",
                    "messages": []
                }
            })))
            .mount(&app_server)
            .await;

        Mock::given(method("GET"))
            .and(path("/api/merlinembed/start"))
            .and(header("authorization", "Bearer start_jwt_111"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "success": true,
                "token": "pm_jwt_999",
                "expiration": "2026-12-11T22:00:00Z",
                "requestedTool": "RENTALPROJECTIONS"
            })))
            .mount(&pm_server)
            .await;

        let session = login(LoginOptions {
            email: "jack@example.com".into(),
            password: "secret".into(),
            totp_code: None,
            account: None,
            app_base_url: app_server.uri(),
            pm_api_base_url: pm_server.uri(),
            interactive: false,
        })
        .await
        .unwrap();

        assert_eq!(session.pm_token.as_deref(), Some("pm_jwt_999"));
        assert!(session.app_cookies.as_deref().unwrap_or("").contains("sess_xyz"));
    }
}
