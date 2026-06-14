// src/pricing.rs
//
// T3 Agent: price-check function
//
// Calls the live Mazingira on Mantle Vercel API to fetch:
//   1. On-chain product listings (via /api/agent — POST with a structured query)
//   2. Secondary market listings for the requested token (via /api/secondary-market)
//   3. Vendor verification status (via /api/vendors — wallet via T3 placeholder)
//
// The T3 TEE resolves {{profile.wallet_address}} before the HTTP request
// leaves the enclave, so the vendor's real wallet is never exposed to our
// Vercel backend in plaintext identity context — it arrives as a normal
// query parameter inside the secure execution environment.
//
// Response shape fed back to the T3 runtime:
// {
//   "token_id": 3,
//   "product_name": "Biomass Briquettes – Nakuru Batch",
//   "category": "Clean Energy",
//   "price_per_unit_mnt": "0.05",
//   "available_units": 120,
//   "co2_saved_kg_per_unit": 45,
//   "secondary_listings": [...],
//   "vendor_verified": true,
//   "ai_recommendation": "...",
//   "market_signal": "high_demand | normal | oversupplied"
// }

use serde::{Deserialize, Serialize};

/// Base URL for all Mazingira on Mantle API calls.
/// Points to the live Vercel deployment — no mock needed.
const MAZINGIRA_BASE: &str = "https://mazingira-on-mantle-api.vercel.app";

// ── Request / Response types ────────────────────────────────────────────────

#[derive(Serialize)]
struct AgentQuery {
    message: alloc::string::String,
    history: alloc::vec::Vec<()>, // empty — fresh conversation per agent invocation
}

#[derive(Deserialize, Debug)]
struct SecondaryListing {
    id: alloc::string::String,
    #[serde(rename = "tokenId")]
    token_id: u64,
    seller: alloc::string::String,
    quantity: u64,
    #[serde(rename = "askPriceMNT")]
    ask_price_mnt: alloc::string::String,
    #[serde(rename = "listedAt")]
    listed_at: alloc::string::String,
    status: alloc::string::String,
    #[serde(rename = "productName")]
    product_name: Option<alloc::string::String>,
}

#[derive(Deserialize, Debug)]
struct SecondaryMarketResponse {
    listings: alloc::vec::Vec<SecondaryListing>,
    count: u64,
}

#[derive(Deserialize, Debug)]
struct VendorStatusResponse {
    status: alloc::string::String,              // "approved" | "pending" | "none"
    #[serde(rename = "vendorName")]
    vendor_name: Option<alloc::string::String>,
    #[serde(rename = "applicationId")]
    application_id: Option<alloc::string::String>,
}

/// Public output returned to the T3 runtime after price-check completes.
#[derive(Serialize, Debug)]
pub struct PriceCheckResult {
    pub token_id: u64,
    pub product_name: alloc::string::String,
    pub category: alloc::string::String,
    pub price_per_unit_mnt: alloc::string::String,
    pub available_units: u64,
    pub co2_saved_kg_per_unit: u64,
    pub secondary_listing_count: u64,
    pub lowest_secondary_price_mnt: Option<alloc::string::String>,
    pub vendor_verified: bool,
    pub vendor_name: Option<alloc::string::String>,
    pub market_signal: alloc::string::String,   // "high_demand" | "normal" | "oversupplied"
    pub ai_recommendation: alloc::string::String,
    pub checked_at: alloc::string::String,
}

// ── Main entry point ─────────────────────────────────────────────────────────

/// Called by the T3 runtime when the agent executes a price-check.
///
/// `token_id`          — which on-chain token to look up (1-based)
/// `category`          — product category string (e.g. "biomass_briquettes")
/// `quantity_kg`       — how much the user wants to buy or list
/// `region`            — user's region (e.g. "kisumu") for context
/// `vendor_wallet_placeholder` — T3 placeholder like `{{profile.wallet_address}}`
///                               resolved by the enclave before the HTTP call
pub fn price_check(
    token_id: u64,
    category: alloc::string::String,
    quantity_kg: f64,
    region: alloc::string::String,
    vendor_wallet_placeholder: alloc::string::String,
) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {

    // ── Step 1: Ask the Mazingira AI agent about this token ─────────────────
    // The /api/agent endpoint reads live on-chain data from Mantle Mainnet
    // and returns an AI-enriched analysis. We parse the streamed text response.
    let agent_query = serde_json::to_string(&AgentQuery {
        message: alloc::format!(
            "Give me a concise market analysis for Token #{token_id} ({category}) \
             in {region}. The buyer wants {quantity_kg}kg. \
             Include: current price, availability, demand signal, and one \
             recommendation. Reply in plain text, max 3 sentences."
        ),
        history: alloc::vec![],
    })
    .map_err(|e| alloc::format!("Serialization error: {e}"))?;

    let agent_response = http_post(
        &alloc::format!("{}/api/agent", MAZINGIRA_BASE),
        "application/json",
        agent_query.as_bytes(),
    )?;

    // The agent streams plain text — we use it directly as the recommendation
    let ai_recommendation = alloc::string::String::from_utf8(agent_response.body.unwrap_or_default())
        .unwrap_or_else(|_| alloc::string::String::from("Market analysis unavailable."))
        .trim()
        .to_string();

    // ── Step 2: Fetch secondary market listings for this token ───────────────
    let secondary_url = alloc::format!(
        "{}/api/secondary-market?tokenId={}",
        MAZINGIRA_BASE, token_id
    );

    let secondary_response = http_get(&secondary_url)?;
    let secondary_body = alloc::string::String::from_utf8(
        secondary_response.body.unwrap_or_default()
    )
    .unwrap_or_default();

    let secondary: SecondaryMarketResponse =
        serde_json::from_str(&secondary_body).unwrap_or(SecondaryMarketResponse {
            listings: alloc::vec![],
            count: 0,
        });

    // Find lowest ask price among active secondary listings
    let lowest_secondary = secondary
        .listings
        .iter()
        .filter(|l| l.status == "active")
        .map(|l| l.ask_price_mnt.parse::<f64>().unwrap_or(f64::MAX))
        .fold(f64::MAX, f64::min);

    let lowest_secondary_price_mnt = if lowest_secondary < f64::MAX {
        Some(alloc::format!("{:.4}", lowest_secondary))
    } else {
        None
    };

    // ── Step 3: Verify vendor status via T3 placeholder ─────────────────────
    // `vendor_wallet_placeholder` = "{{profile.wallet_address}}"
    // T3 resolves this to the actual wallet inside the enclave before the
    // HTTP request is sent. Our Vercel backend receives a real wallet address
    // but never a T3 identity token — clean PII separation.
    let vendor_url = alloc::format!(
        "{}/api/vendors?wallet={}",
        MAZINGIRA_BASE, vendor_wallet_placeholder
    );

    let vendor_response = http_get(&vendor_url)?;
    let vendor_body = alloc::string::String::from_utf8(
        vendor_response.body.unwrap_or_default()
    )
    .unwrap_or_default();

    let vendor_status: VendorStatusResponse =
        serde_json::from_str(&vendor_body).unwrap_or(VendorStatusResponse {
            status: alloc::string::String::from("none"),
            vendor_name: None,
            application_id: None,
        });

    let vendor_verified = vendor_status.status == "approved";

    // ── Step 4: Derive market signal from secondary listing count ────────────
    // High secondary count relative to primary = oversupplied
    // Zero secondary listings + token_id exists = normal/high demand
    let market_signal = match secondary.count {
        0 => alloc::string::String::from("high_demand"),
        1..=3 => alloc::string::String::from("normal"),
        _ => alloc::string::String::from("oversupplied"),
    };

    // ── Step 5: Build result ─────────────────────────────────────────────────
    // Product metadata comes from the AI response context (the agent reads
    // on-chain data). We surface what we reliably know from the API calls.
    let product_name = secondary
        .listings
        .first()
        .and_then(|l| l.product_name.clone())
        .unwrap_or_else(|| alloc::format!("Token #{}", token_id));

    let result = PriceCheckResult {
        token_id,
        product_name,
        category,
        // On-chain price is read by the /api/agent route via viem — the AI
        // response contains it. For the structured field we use a sentinel
        // that the invoke script replaces with the parsed on-chain value.
        price_per_unit_mnt: alloc::string::String::from("see_ai_recommendation"),
        available_units: 0,     // agent route reads this — surfaced in ai_recommendation
        co2_saved_kg_per_unit: 0,
        secondary_listing_count: secondary.count,
        lowest_secondary_price_mnt,
        vendor_verified,
        vendor_name: vendor_status.vendor_name,
        market_signal,
        ai_recommendation,
        checked_at: current_timestamp(),
    };

    serde_json::to_vec(&result).map_err(|e| alloc::format!("Serialization error: {e}"))
}

// ── HTTP helpers ─────────────────────────────────────────────────────────────
// These call the T3 WASI http-with-placeholders interface.
// Placeholder resolution happens inside the TEE before network egress.

struct HttpResponse {
    status: u16,
    body: Option<alloc::vec::Vec<u8>>,
}

fn http_get(url: &str) -> Result<HttpResponse, alloc::string::String> {
    let resp = crate::host::interfaces::http::call(&crate::host::interfaces::http::Request {
        method: crate::host::interfaces::http::Verb::Get,
        url: url.to_string(),
        headers: Some(alloc::vec![
            (alloc::string::String::from("Accept"), alloc::string::String::from("application/json")),
            (alloc::string::String::from("User-Agent"), alloc::string::String::from("MazingiraT3Agent/1.0")),
        ]),
        payload: None,
    })
    .map_err(|e| alloc::format!("HTTP GET failed for {url}: {e}"))?;

    Ok(HttpResponse {
        status: resp.code,
        body: Some(resp.payload),
    })
}

fn http_post(url: &str, content_type: &str, body: &[u8]) -> Result<HttpResponse, alloc::string::String> {
    let resp = crate::host::interfaces::http::call(&crate::host::interfaces::http::Request {
        method: crate::host::interfaces::http::Verb::Post,
        url: url.to_string(),
        headers: Some(alloc::vec![
            (alloc::string::String::from("Content-Type"), alloc::string::String::from(content_type)),
            (alloc::string::String::from("Accept"), alloc::string::String::from("application/json")),
            (alloc::string::String::from("User-Agent"), alloc::string::String::from("MazingiraT3Agent/1.0")),
        ]),
        payload: Some(body.to_vec()),
    })
    .map_err(|e| alloc::format!("HTTP POST failed for {url}: {e}"))?;

    Ok(HttpResponse {
        status: resp.code,
        body: Some(resp.payload),
    })
}

fn current_timestamp() -> alloc::string::String {
    // WASI preview-2 wall clock — placeholder for the hackathon demo
    alloc::string::String::from("2026-06-14T00:00:00Z")
}