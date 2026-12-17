use std::str::FromStr;
use bytes::Bytes;
use reqwest::{Error};

pub type ApiResponse = (u16, serde_json::Value);

pub fn is_auth_error(status: u16) -> bool {
    (400..=403).contains(&status)
}

// local connection method
pub async fn local_get(port: u32, basic_auth: &str, path: &str) -> Result<ApiResponse, Error> {
    let url = format!("https://127.0.0.1:{}{}", port, path);

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("Authorization", basic_auth.parse().unwrap());

    let client = reqwest::Client::builder().tls_danger_accept_invalid_certs(true).build()?;

    let res = client.get(url).headers(headers).send().await?;
    println!("Status: {}", res.status());
    let status = res.status().as_u16();

    let json: serde_json::Value = res.json().await?;

    Ok((status, json))
}

// remote connection methods
pub const PLATFORM: &str = "ew0KCSJwbGF0Zm9ybVR5cGUiOiAiUEMiLA0KCSJwbGF0Zm9ybU9TIjogIldpbmRvd3MiLA0KCSJwbGF0Zm9ybU9TVmVyc2lvbiI6ICIxMC4wLjE5MDQyLjEuMjU2LjY0Yml0IiwNCgkicGxhdGZvcm1DaGlwc2V0IjogIlVua25vd24iDQp9";

pub async fn glz_get(
    region: &str, 
    shard: &str, 
    path: &str, 
    auth_token: &str, 
    entitlement_token: &str, 
    version: &str
) -> Result<ApiResponse, Error> {
    let url = format!("https://glz-{}-1.{}.a.pvp.net{}", region, shard, path);

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("X-Riot-ClientPlatform", PLATFORM.parse().unwrap());
    headers.insert("X-Riot-ClientVersion", version.parse().unwrap());
    headers.insert("X-Riot-Entitlements-JWT", entitlement_token.parse().unwrap());
    let mut bearer = "Bearer ".to_string();
    bearer.push_str(auth_token);
    headers.insert("Authorization", bearer.parse().unwrap());

    let client = reqwest::Client::new();
    
    let res = client.get(url).headers(headers).send().await?;
    let status = res.status().as_u16();
    let json: serde_json::Value = res.json().await?;

    Ok((status, json))
}

pub async fn pd_put(
    shard: &str, 
    path: &str, 
    body: Vec<String>, 
    auth_token: &str, 
    entitlement_token: &str, 
    version: &str
) -> Result<ApiResponse, Error> {
    let url = format!("https://pd.{}.a.pvp.net{}", shard, path);

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("Content-Type", "application/json".parse().unwrap());
    headers.insert("X-Riot-ClientPlatform", PLATFORM.parse().unwrap());
    headers.insert("X-Riot-ClientVersion", version.parse().unwrap());
    headers.insert("X-Riot-Entitlements-JWT", entitlement_token.parse().unwrap());
    let mut bearer = "Bearer ".to_string();
    bearer.push_str(auth_token);
    headers.insert("Authorization", bearer.parse().unwrap());

    let client = reqwest::Client::new();

    let res = client.request(reqwest::Method::from_str("PUT").unwrap(), url)
        .headers(headers)
        .json(&body)
        .send()
        .await?;

    let status = res.status().as_u16();
    let json: serde_json::Value = res.json().await?;

    Ok((status, json))
}

pub async fn pd_get(
    shard: &str,
    path: &str,
    query: Vec<(&str, &str)>,
    auth_token: &str, 
    entitlement_token: &str, 
    version: &str
) -> Result<ApiResponse, Error> {
    let url = format!("https://pd.{}.a.pvp.net{}", shard, path);

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("X-Riot-ClientPlatform", PLATFORM.parse().unwrap());
    headers.insert("X-Riot-ClientVersion", version.parse().unwrap());
    headers.insert("X-Riot-Entitlements-JWT", entitlement_token.parse().unwrap());
    let mut bearer = "Bearer ".to_string();
    bearer.push_str(auth_token);
    headers.insert("Authorization", bearer.parse().unwrap());

    let client = reqwest::Client::new();

    let res = client.get(url).query(&query).headers(headers).send().await?;
    let status = res.status().as_u16();
    let json: serde_json::Value = res.json().await?;

    Ok((status, json))
}

// valorant-api.com get full response
pub async fn val_api_get(path: &str) -> Result<serde_json::Value, Error> {
    let url = format!("https://valorant-api.com/v1{}", path);

    let json: serde_json::Value = reqwest::get(&url).await?.json().await?;

    Ok(json)
}

// fetch image in bytes
pub async fn fetch_image(url: &str) -> Option<Bytes> {
    let res = reqwest::get(url).await.ok()?.error_for_status().ok()?;
    let bytes = res.bytes().await.ok()?;
    Some(bytes)
}
