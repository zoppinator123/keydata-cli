use crate::geocode::GeocoderProvider;
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "keydata",
    version,
    about = "CLI for Key Data Dashboard rental projections by address"
)]
pub struct Cli {
    /// Override Key Data web app base URL
    #[arg(long, env = "KEYDATA_APP_URL", global = true)]
    pub app_url: Option<String>,

    /// Override Key Data PM API base URL
    #[arg(long, env = "KEYDATA_PM_API_URL", global = true)]
    pub pm_api_url: Option<String>,

    /// Override PM API Bearer JWT directly (bypasses stored session)
    #[arg(long, env = "KEYDATA_PM_TOKEN", global = true, hide_env_values = true)]
    pub token: Option<String>,

    /// Path to session JSON file (defaults to platform config dir)
    #[arg(long, env = "KEYDATA_SESSION_FILE", global = true)]
    pub session_file: Option<PathBuf>,

    /// Google Maps Geocoding API key (optional; used when --geocoder=google or auto)
    #[arg(long, env = "GOOGLE_MAPS_API_KEY", global = true, hide_env_values = true)]
    pub google_api_key: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Authenticate with Key Data Dashboard (regular app.keydatadashboard.com login)
    Auth {
        #[command(subcommand)]
        action: AuthCommands,
    },

    /// Run a rental projection for a street address
    Project(ProjectArgs),

    /// Run rental projections in batch from a text file (one address/line) or CSV
    Batch(BatchArgs),

    /// List available bedroom, property type, and date range filter values from Key Data
    Lookups {
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },

    /// Inspect and replay previous rental projection searches
    Logs {
        #[command(subcommand)]
        action: LogsCommands,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuthCommands {
    /// Sign in with your app.keydatadashboard.com email and password
    Login {
        /// Account email address
        #[arg(long, env = "KEYDATA_EMAIL")]
        email: Option<String>,

        /// Read password from stdin instead of interactive prompt
        #[arg(long)]
        password_stdin: bool,

        /// Password via environment variable (prefer interactive prompt or --password-stdin)
        #[arg(long, env = "KEYDATA_PASSWORD", hide_env_values = true)]
        password: Option<String>,

        /// 6-digit 2FA verification code (if 2FA is enabled on your account)
        #[arg(long, env = "KEYDATA_TOTP_CODE")]
        totp_code: Option<String>,

        /// Customer account UUID or name (for Revenue Manager multi-account logins)
        #[arg(long, env = "KEYDATA_ACCOUNT")]
        account: Option<String>,
    },

    /// Store a PM API Bearer JWT directly (e.g., copied from browser network tab)
    SetToken {
        /// Read Bearer JWT from stdin
        #[arg(long)]
        token_stdin: bool,
    },

    /// Check stored session and verify/refresh PM API token
    Status {
        /// Output JSON status
        #[arg(long)]
        json: bool,
    },

    /// Clear stored local session
    Logout,
}

#[derive(Debug, Clone, Copy, ValueEnum, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
    Csv,
    /// Unmodified JSON response directly from Key Data's API
    Raw,
}

#[derive(Debug, Args)]
pub struct ProjectArgs {
    /// Street address to project (e.g. "123 Scenic Hwy 98, Destin, FL 32541")
    pub address: String,

    /// Latitude override (skips geocoding when paired with --lng)
    #[arg(long, requires = "lng")]
    pub lat: Option<f64>,

    /// Longitude override (skips geocoding when paired with --lat)
    #[arg(long, requires = "lat")]
    pub lng: Option<f64>,

    /// Geocoder backend for turning address into coordinates
    #[arg(long, value_enum, default_value_t = GeocoderProvider::Auto)]
    pub geocoder: GeocoderProvider,

    /// Filter by bedroom count(s) (repeatable or comma-separated, e.g. --bedrooms 3,4)
    #[arg(long, value_delimiter = ',')]
    pub bedrooms: Vec<String>,

    /// Filter by property type ID or name (repeatable or comma-separated, e.g. --property-type House)
    #[arg(long, value_delimiter = ',')]
    pub property_type: Vec<String>,

    /// Property performance tier (Exceptional = Top Performer, Premium = Average Performer, Standard = Low Performer)
    #[arg(long, default_value = "Premium")]
    pub level: String,

    /// Filter comps within a circle radius in miles around the address
    #[arg(long, conflicts_with = "radius_meters")]
    pub radius_miles: Option<f64>,

    /// Filter comps within a circle radius in meters around the address
    #[arg(long, conflicts_with = "radius_miles")]
    pub radius_meters: Option<f64>,

    /// Specific Key Data market UUID
    #[arg(long)]
    pub market: Option<String>,

    /// Date range option (OneYearBack, TwoYearsBack, ThreeYearsBack, CustomDate; see `keydata lookups`)
    #[arg(long)]
    pub date_range: Option<String>,

    /// Start month (1-12) when --date-range=CustomDate
    #[arg(long)]
    pub start_month: Option<u32>,

    /// Start year (e.g. 2025) when --date-range=CustomDate
    #[arg(long)]
    pub start_year: Option<u32>,

    /// Select a specific histogram bucket index/key
    #[arg(long)]
    pub histogram_bucket: Option<String>,

    /// Custom report name
    #[arg(long)]
    pub name: Option<String>,

    /// Force single-call initialQuery=true
    #[arg(long, conflicts_with = "no_initial")]
    pub initial: bool,

    /// Force single-call initialQuery=false
    #[arg(long, conflicts_with = "initial")]
    pub no_initial: bool,

    /// Include monthly Revenue / Occupancy / ADR / Owner Nights breakdown in table output
    #[arg(long)]
    pub monthly: bool,

    /// Output format
    #[arg(long, short = 'o', value_enum, default_value_t = OutputFormat::Table)]
    pub format: OutputFormat,
}

#[derive(Debug, Args)]
pub struct BatchArgs {
    /// Input file path (CSV with `address` column, or plain text with one address per line; use `-` for stdin)
    pub input: PathBuf,

    /// Write output to file instead of stdout
    #[arg(long, short = 'O')]
    pub output: Option<PathBuf>,

    /// Output format (table, csv, json)
    #[arg(long, short = 'o', value_enum, default_value_t = BatchOutputFormat::Table)]
    pub format: BatchOutputFormat,

    /// Default geocoder backend
    #[arg(long, value_enum, default_value_t = GeocoderProvider::Auto)]
    pub geocoder: GeocoderProvider,

    /// Default bedroom filter applied when not overridden per CSV row
    #[arg(long, value_delimiter = ',')]
    pub bedrooms: Vec<String>,

    /// Default property type filter applied when not overridden per CSV row
    #[arg(long, value_delimiter = ',')]
    pub property_type: Vec<String>,

    /// Default property level
    #[arg(long, default_value = "Premium")]
    pub level: String,

    /// Default circle radius in miles around each address
    #[arg(long)]
    pub radius_miles: Option<f64>,

    /// Delay between addresses in milliseconds (polite rate limiting for geocoder & API)
    #[arg(long, default_value_t = 350)]
    pub delay_ms: u64,

    /// Include full nested report JSON per row when --format=json
    #[arg(long)]
    pub full_report: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum, Default, PartialEq, Eq)]
pub enum BatchOutputFormat {
    #[default]
    Table,
    Csv,
    Json,
}

#[derive(Debug, Subcommand)]
pub enum LogsCommands {
    /// List past rental projection searches
    List {
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value_t = 20)]
        page_size: u32,
        #[arg(long)]
        address: Option<String>,
        #[arg(long)]
        succeeded: Option<bool>,
        #[arg(long, default_value = "createdOn")]
        sort_by: String,
        #[arg(long, default_value = "desc")]
        sort_dir: String,
        #[arg(long)]
        json: bool,
    },

    /// Show full saved detail for a rental projection log UUID
    Show {
        /// Log UUID
        uuid: String,
    },

    /// Replay a saved rental projection using its captured originalRequest
    Replay {
        /// Log UUID
        uuid: String,
        /// Include monthly breakdown table
        #[arg(long)]
        monthly: bool,
        /// Output format
        #[arg(long, short = 'o', value_enum, default_value_t = OutputFormat::Table)]
        format: OutputFormat,
    },
}
