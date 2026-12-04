# keydata-cli

A Rust CLI (`keydata`) for running **Key Data Dashboard Rental Projections** by street address using a regular `app.keydatadashboard.com` account (no Enterprise API key required).

## How It Works

1. Authenticates against `app.keydatadashboard.com` via NextAuth (`POST /api/auth/callback/credentials`), including interactive 2FA (`ValidateGoogleAuthPinCode`) and Revenue Manager multi-account selection if enabled on your account.
2. Exchanges your web session for a Rental Projections PM Tools JWT via GraphQL `StartToolEmbedProcess(requestedTool: "RENTALPROJECTIONS")` and validates it against `pm-api.keydatadashboard.com/api/account/embedvalidatetoken`.
3. Geocodes street addresses automatically (US Census Geocoder -> OpenStreetMap Nominatim fallback, or Google Maps Geocoding API if `GOOGLE_MAPS_API_KEY` is set, or manual `--lat` / `--lng`).
4. Calls `POST https://pm-api.keydatadashboard.com/api/businessdevelopment/rentalprojection` (automatically performing the two-step initial -> refined flow when bedroom/property-type/date filters are supplied).

Session tokens are stored locally at your platform config directory (`~/Library/Application Support/com.keydata.keydata-cli/session.json` on macOS) with `0600` permissions and auto-refreshed when needed.

## Build & Install

### Linux (x86_64 & arm64 — static musl binary, no Rust required)

Public repo one-liner:

```bash
curl -fsSL https://raw.githubusercontent.com/zoppinator123/keydata-cli/main/install.sh | bash
```

If the repo is private (`gh` logged in or `GITHUB_TOKEN` / `GH_TOKEN` set):

```bash
gh api repos/zoppinator123/keydata-cli/contents/install.sh -H "Accept: application/vnd.github.raw" | bash
```

Or download directly with `gh`:

```bash
# x86_64 (Intel/AMD Linux)
gh release download --repo zoppinator123/keydata-cli -p keydata-linux-x86_64.tar.gz -O - | tar -xz -C ~/.local/bin
# aarch64 (ARM64 Linux)
gh release download --repo zoppinator123/keydata-cli -p keydata-linux-aarch64.tar.gz -O - | tar -xz -C ~/.local/bin
```

Or build from source on Linux/macOS (requires Rust):

```bash
cargo install --git https://github.com/zoppinator123/keydata-cli.git
```

### Local Build

```bash
cargo build --release
# Optional: install `keydata` onto your PATH (~/.cargo/bin/keydata)
cargo install --path .
```

## Quick Start

### 1. Authenticate

```bash
# Interactive login (prompts for email, password, and 2FA code if required)
keydata auth login

# Check session / auto-refresh PM token
keydata auth status

# Alternative: paste a PM API Bearer JWT directly
keydata auth set-token

# Clear stored session
keydata auth logout
```

### 2. Run a Rental Projection for an Address

```bash
# Basic projection table
keydata project "123 Scenic Hwy 98, Destin, FL 32541"

# Include monthly Revenue / Occupancy / ADR / Owner Nights breakdown
keydata project "123 Scenic Hwy 98, Destin, FL 32541" --monthly

# Filter by bedrooms, property type, tier, and 2-mile radius
keydata project "123 Scenic Hwy 98, Destin, FL 32541" \
  --bedrooms 3,4 \
  --property-type "Single Family" \
  --level Premium \
  --radius-miles 2

# Output JSON, raw Key Data API JSON, or CSV
keydata project "123 Scenic Hwy 98, Destin, FL 32541" -o json
keydata project "123 Scenic Hwy 98, Destin, FL 32541" -o raw
keydata project "123 Scenic Hwy 98, Destin, FL 32541" -o csv

# Provide coordinates directly (skip geocoding)
keydata project "123 Scenic Hwy 98, Destin, FL 32541" --lat 30.3887 --lng -86.4472
```

### 3. Batch Project a List or CSV of Addresses

Plain text file (one address per line) or CSV with an `address` header (optional columns: `bedrooms`, `property_type`, `level`, `lat`, `lng`):

```bash
keydata batch addresses.csv --format csv -O projections.csv
keydata batch addresses.txt --bedrooms 3 --format json -O projections.json
```

### 4. Inspect Available Filter Lookups & Past Logs

```bash
# View valid bedroom, property type, and date range values
keydata lookups

# List past rental projection searches
keydata logs list --page 1 --page-size 20

# Inspect or replay a previous projection
keydata logs show <UUID>
keydata logs replay <UUID> --monthly
```

## Environment Variables

- `KEYDATA_EMAIL` / `KEYDATA_PASSWORD` / `KEYDATA_TOTP_CODE` / `KEYDATA_ACCOUNT` — non-interactive login options
- `KEYDATA_PM_TOKEN` — override Bearer JWT directly without logging in
- `KEYDATA_SESSION_FILE` — custom path for `session.json`
- `GOOGLE_MAPS_API_KEY` — optional; uses Google Maps Geocoding API when set
