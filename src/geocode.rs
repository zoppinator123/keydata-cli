use crate::error::{KeyDataError, Result};
use crate::models::{Coordinates, GeocodedAddress};
use clap::ValueEnum;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq, Default)]
pub enum GeocoderProvider {
    /// Try US Census Geocoder first, then fall back to OpenStreetMap Nominatim (or Google if GOOGLE_MAPS_API_KEY is set)
    #[default]
    Auto,
    /// US Census Bureau Geocoder (no API key, best for US street addresses)
    Census,
    /// OpenStreetMap Nominatim (no API key, worldwide)
    Nominatim,
    /// Google Maps Geocoding API (requires GOOGLE_MAPS_API_KEY / --google-api-key)
    Google,
}

#[derive(Debug, Deserialize)]
struct CensusResponse {
    result: Option<CensusResult>,
}

#[derive(Debug, Deserialize)]
struct CensusResult {
    #[serde(rename = "addressMatches", default)]
    address_matches: Vec<CensusMatch>,
}

#[derive(Debug, Deserialize)]
struct CensusMatch {
    #[serde(rename = "matchedAddress")]
    matched_address: String,
    coordinates: CensusCoordinates,
}

#[derive(Debug, Deserialize)]
struct CensusCoordinates {
    x: f64, // lng
    y: f64, // lat
}

#[derive(Debug, Deserialize)]
struct NominatimResult {
    lat: String,
    lon: String,
    display_name: String,
}

#[derive(Debug, Deserialize)]
struct GoogleGeocodeResponse {
    status: String,
    #[serde(default)]
    results: Vec<GoogleGeocodeResult>,
    error_message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleGeocodeResult {
    formatted_address: String,
    geometry: GoogleGeometry,
}

#[derive(Debug, Deserialize)]
struct GoogleGeometry {
    location: Coordinates,
}

pub struct Geocoder {
    client: reqwest::Client,
    google_api_key: Option<String>,
    census_url: String,
    nominatim_url: String,
    google_url: String,
}

impl Geocoder {
    pub fn new(google_api_key: Option<String>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent("keydata-cli/0.1.0 (rental-projections-cli)")
            .timeout(Duration::from_secs(15))
            .build()?;

        Ok(Self {
            client,
            google_api_key: google_api_key.filter(|k| !k.trim().is_empty()),
            census_url: "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress"
                .to_string(),
            nominatim_url: "https://nominatim.openstreetmap.org/search".to_string(),
            google_url: "https://maps.googleapis.com/maps/api/geocode/json".to_string(),
        })
    }

    pub async fn geocode(
        &self,
        address: &str,
        provider: GeocoderProvider,
    ) -> Result<GeocodedAddress> {
        let trimmed = address.trim();
        if trimmed.is_empty() {
            return Err(KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: "address is empty".into(),
            });
        }

        match provider {
            GeocoderProvider::Google => self.geocode_google(trimmed).await,
            GeocoderProvider::Census => self.geocode_census(trimmed).await,
            GeocoderProvider::Nominatim => self.geocode_nominatim(trimmed).await,
            GeocoderProvider::Auto => {
                if self.google_api_key.is_some()
                    && let Ok(hit) = self.geocode_google(trimmed).await
                {
                    return Ok(hit);
                }

                let census_err = match self.geocode_census(trimmed).await {
                    Ok(hit) => return Ok(hit),
                    Err(e) => e,
                };

                match self.geocode_nominatim(trimmed).await {
                    Ok(hit) => Ok(hit),
                    Err(nom_err) => Err(KeyDataError::GeocodeFailed {
                        address: trimmed.to_string(),
                        reason: format!("census: ({census_err}); nominatim: ({nom_err})"),
                    }),
                }
            }
        }
    }

    async fn geocode_census(&self, address: &str) -> Result<GeocodedAddress> {
        let resp = self
            .client
            .get(&self.census_url)
            .query(&[
                ("address", address),
                ("benchmark", "Public_AR_Current"),
                ("format", "json"),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: format!("US Census HTTP {}", resp.status().as_u16()),
            });
        }

        let body: CensusResponse = resp.json().await?;
        let first = body
            .result
            .and_then(|r| r.address_matches.into_iter().next())
            .ok_or_else(|| KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: "no US Census address match".into(),
            })?;

        Ok(GeocodedAddress {
            query: address.to_string(),
            formatted_address: first.matched_address,
            coordinates: Coordinates {
                lat: first.coordinates.y,
                lng: first.coordinates.x,
            },
            provider: "census".to_string(),
        })
    }

    async fn geocode_nominatim(&self, address: &str) -> Result<GeocodedAddress> {
        let resp = self
            .client
            .get(&self.nominatim_url)
            .query(&[("q", address), ("format", "jsonv2"), ("limit", "1")])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: format!("Nominatim HTTP {}", resp.status().as_u16()),
            });
        }

        let hits: Vec<NominatimResult> = resp.json().await?;
        let first = hits.into_iter().next().ok_or_else(|| KeyDataError::GeocodeFailed {
            address: address.to_string(),
            reason: "no Nominatim match".into(),
        })?;

        let lat: f64 = first.lat.parse().map_err(|_| KeyDataError::GeocodeFailed {
            address: address.to_string(),
            reason: format!("invalid latitude '{}'", first.lat),
        })?;
        let lng: f64 = first.lon.parse().map_err(|_| KeyDataError::GeocodeFailed {
            address: address.to_string(),
            reason: format!("invalid longitude '{}'", first.lon),
        })?;

        Ok(GeocodedAddress {
            query: address.to_string(),
            formatted_address: first.display_name,
            coordinates: Coordinates { lat, lng },
            provider: "nominatim".to_string(),
        })
    }

    async fn geocode_google(&self, address: &str) -> Result<GeocodedAddress> {
        let key = self.google_api_key.as_deref().ok_or_else(|| {
            KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: "GOOGLE_MAPS_API_KEY not configured".into(),
            }
        })?;

        let resp = self
            .client
            .get(&self.google_url)
            .query(&[("address", address), ("key", key)])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: format!("Google Geocoding HTTP {}", resp.status().as_u16()),
            });
        }

        let body: GoogleGeocodeResponse = resp.json().await?;
        if body.status != "OK" {
            return Err(KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: body.error_message.unwrap_or(body.status),
            });
        }

        let first = body
            .results
            .into_iter()
            .next()
            .ok_or_else(|| KeyDataError::GeocodeFailed {
                address: address.to_string(),
                reason: "no Google Geocoding results".into(),
            })?;

        Ok(GeocodedAddress {
            query: address.to_string(),
            formatted_address: first.formatted_address,
            coordinates: first.geometry.location,
            provider: "google".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn census_geocoder_parses_coordinates() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/census"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "result": {
                    "addressMatches": [{
                        "matchedAddress": "123 MAIN ST, TAMPA, FL, 33602",
                        "coordinates": { "x": -82.4572, "y": 27.9506 }
                    }]
                }
            })))
            .mount(&server)
            .await;

        let mut geocoder = Geocoder::new(None).unwrap();
        geocoder.census_url = format!("{}/census", server.uri());

        let hit = geocoder
            .geocode("123 Main St, Tampa, FL", GeocoderProvider::Census)
            .await
            .unwrap();

        assert_eq!(hit.provider, "census");
        assert_eq!(hit.formatted_address, "123 MAIN ST, TAMPA, FL, 33602");
        assert!((hit.coordinates.lat - 27.9506).abs() < 1e-6);
        assert!((hit.coordinates.lng - (-82.4572)).abs() < 1e-6);
    }

    #[tokio::test]
    async fn auto_falls_back_to_nominatim_when_census_has_no_match() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/census"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "result": { "addressMatches": [] } })),
            )
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/nominatim"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "lat": "30.3935",
                "lon": "-86.4958",
                "display_name": "Destin, Okaloosa County, Florida, United States"
            }])))
            .mount(&server)
            .await;

        let mut geocoder = Geocoder::new(None).unwrap();
        geocoder.census_url = format!("{}/census", server.uri());
        geocoder.nominatim_url = format!("{}/nominatim", server.uri());

        let hit = geocoder
            .geocode("Destin, FL", GeocoderProvider::Auto)
            .await
            .unwrap();

        assert_eq!(hit.provider, "nominatim");
        assert!((hit.coordinates.lat - 30.3935).abs() < 1e-6);
        assert!((hit.coordinates.lng - (-86.4958)).abs() < 1e-6);
    }
}
