// src/payout.rs
//
// T3 Agent: verify-vendor-payout function
//
// Flow:
//   1. Verify vendor is approved via /api/vendors (wallet from T3 placeholder)
//   2. Check storage alerts via /api/storage-alerts (warns of pending fees)
//   3. Send SMS notification to vendor via SMSLeopard
//      — phone number comes from T3 placeholder, never exposed in plaintext
//
// SMSLeopard API docs: https://developer.smsleopard.com
// Endpoint: POST https://api.smsleopard.com/v1/sms/send
// Auth: Basic (API key + secret, base64 encoded)
//
// Required secrets in T3 KV store (seeded by deploy.ts):
//   payout_api_key    → SMSLeopard API key
//   payout_api_secret → SMSLeopard API secret
//   sms_sender_id     → your approved SMSLeopard sender ID (e.g. "MAZINGIRA")
//
// T3 placeholders resolved inside the enclave before HTTP egress:
//   {{profile.phone_number}}     → vendor's real phone number
//   {{profile.wallet_address}}   → vendor's wallet (for on-chain verification)
//   {{profile.first_name}}       → vendor's name (personalised SMS)
//   {{secret.payout_api_key}}    → SMSLeopard key from KV store
//   {{secret.payout_api_secret}} → SMSLeopard secret from KV store
//   {{secret.sms_sender_id}}     → approved sender ID

use serde::{Deserialize, Serialize};

const MAZINGIRA_BASE: &str = "https://mazingira-on-mantle-api.vercel.app";
const SMSLEOPARD_ENDPOINT: &str = "https://api.smsleopard.com/v1/sms/send";

// ── Types ────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
struct VendorStatusResponse {
    status: alloc::string::String,
    #[serde(rename = "vendorName")]
    vendor_name: Option<alloc::string::String>,
}

#[derive(Deserialize, Debug)]
struct StorageAlert {
    #[serde(rename = "tokenId")]
    token_id: alloc::string::String,
    urgency: alloc::string::String,   // "warning" | "critical"
    message: alloc::string::String,
}

#[derive(Deserialize, Debug)]
struct StorageAlertsResponse {
    alerts: alloc::vec::Vec<StorageAlert>,
    status: alloc::string::String,
}

#[derive(Serialize)]
struct SmsLeopardRequest {
    source: alloc::string::String,       // sender ID from {{secret.sms_sender_id}}
    message: alloc::string::String,
    destination: alloc::vec::Vec<SmsDestination>,
}

#[derive(Serialize)]
struct SmsDestination {
    number: alloc::string::String,       // {{profile.phone_number}} — resolved by T3
}

#[derive(Deserialize, Debug)]
struct SmsLeopardResponse {
    success: Option<bool>,
    #[serde(rename = "successCount")]
    success_count: Option<u32>,
    #[serde(rename = "messageId")]
    message_id: Option<alloc::string::String>,
}

/// Returned to the T3 runtime after payout verification completes.
#[derive(Serialize, Debug)]
pub struct PayoutResult {
    pub success: bool,
    pub vendor_verified: bool,
    pub vendor_name: Option<alloc::string::String>,
    pub storage_alerts: alloc::vec::Vec<StorageAlertSummary>,
    pub sms_sent: bool,
    pub sms_message_id: Option<alloc::string::String>,
    pub payout_channel: alloc::string::String,
    pub reference: alloc::string::String,
    pub notes: alloc::string::String,
}

#[derive(Serialize, Debug)]
pub struct StorageAlertSummary {
    pub token_id: alloc::string::String,
    pub urgency: alloc::string::String,
    pub message: alloc::string::String,
}

// ── Main entry point ─────────────────────────────────────────────────────────

/// Called by the T3 runtime when the agent executes a vendor payout verification.
///
/// All `*_placeholder` args contain T3 template strings like
/// `{{profile.phone_number}}` that the enclave resolves before HTTP egress.
///
/// `amount_mnt`         — sale amount in MNT
/// `token_id`           — which token was sold
/// `product_category`   — for the SMS message copy
/// `wallet_placeholder` — `{{profile.wallet_address}}`
/// `phone_placeholder`  — `{{profile.phone_number}}`
/// `name_placeholder`   — `{{profile.first_name}}`
/// `api_key_placeholder`    — `{{secret.payout_api_key}}`
/// `api_secret_placeholder` — `{{secret.payout_api_secret}}`
/// `sender_id_placeholder`  — `{{secret.sms_sender_id}}`
pub fn verify_vendor_payout(
    amount_mnt: f64,
    token_id: u64,
    product_category: alloc::string::String,
    wallet_placeholder: alloc::string::String,
    phone_placeholder: alloc::string::String,
    name_placeholder: alloc::string::String,
    api_key_placeholder: alloc::string::String,
    api_secret_placeholder: alloc::string::String,
    sender_id_placeholder: alloc::string::String,
) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {

    // ── Step 1: Verify vendor is approved on Mazingira ───────────────────────
    let vendor_url = alloc::format!(
        "{}/api/vendors?wallet={}",
        MAZINGIRA_BASE, wallet_placeholder
    );

    let vendor_resp = http_get(&vendor_url)?;
    let vendor_body = alloc::string::String::from_utf8(vendor_resp.body.unwrap_or_default())
        .unwrap_or_default();

    let vendor: VendorStatusResponse =
        serde_json::from_str(&vendor_body).unwrap_or(VendorStatusResponse {
            status: alloc::string::String::from("none"),
            vendor_name: None,
        });

    let vendor_verified = vendor.status == "approved";

    // If vendor is not approved, return early — no payout
    if !vendor_verified {
        let result = PayoutResult {
            success: false,
            vendor_verified: false,
            vendor_name: None,
            storage_alerts: alloc::vec![],
            sms_sent: false,
            sms_message_id: None,
            payout_channel: alloc::string::String::from("none"),
            reference: alloc::string::String::from("N/A"),
            notes: alloc::format!(
                "Vendor wallet {} is not approved on Mazingira. \
                 Status: {}. Payout blocked.",
                wallet_placeholder, vendor.status
            ),
        };
        return serde_json::to_vec(&result).map_err(|e| alloc::format!("Serialization error: {e}"));
    }

    // ── Step 2: Check for storage alerts on this vendor's tokens ────────────
    // This protects the buyer — if the vendor has tokens near liquidation,
    // the agent flags it before executing the payout.
    let alerts_url = alloc::format!(
        "{}/api/storage-alerts?wallet={}",
        MAZINGIRA_BASE, wallet_placeholder
    );

    let alerts_resp = http_get(&alerts_url)?;
    let alerts_body = alloc::string::String::from_utf8(alerts_resp.body.unwrap_or_default())
        .unwrap_or_default();

    let storage_alerts_response: StorageAlertsResponse =
        serde_json::from_str(&alerts_body).unwrap_or(StorageAlertsResponse {
            alerts: alloc::vec![],
            status: alloc::string::String::from("ok"),
        });

    let storage_alerts: alloc::vec::Vec<StorageAlertSummary> = storage_alerts_response
        .alerts
        .into_iter()
        .filter(|a| a.token_id == token_id.to_string())
        .map(|a| StorageAlertSummary {
            token_id: a.token_id,
            urgency: a.urgency,
            message: a.message,
        })
        .collect();

    // ── Step 3: Send SMS notification via SMSLeopard ─────────────────────────
    // Build the SMS message — warm, concise, Kenyan business tone
    let amount_kes = (amount_mnt * 150.0).round() as u64; // 1 MNT ≈ 150 KES

    let storage_note = if !storage_alerts.is_empty() {
        let critical = storage_alerts.iter().any(|a| a.urgency == "critical");
        if critical {
            " ⚠️ URGENT: Token near liquidation — redeem soon."
        } else {
            " Note: Storage fees starting soon on your token."
        }
    } else {
        ""
    };

    let sms_message = alloc::format!(
        "Hi {name}, your Mazingira sale is confirmed! \
         Token #{token_id} ({category}) sold for {mnt:.3} MNT (~KES {kes}). \
         Ref: MZG-{ref_id}.{note} - Mazingira on Mantle",
        name     = name_placeholder,
        token_id = token_id,
        category = product_category,
        mnt      = amount_mnt,
        kes      = amount_kes,
        ref_id   = payout_reference(token_id, amount_mnt),
        note     = storage_note,
    );

    // SMSLeopard uses HTTP Basic auth: base64(api_key:api_secret)
    // T3 resolves the placeholders before this request leaves the enclave
    let auth_header = alloc::format!(
        "Basic {}",
        base64_encode(&alloc::format!("{}:{}", api_key_placeholder, api_secret_placeholder))
    );

    let sms_payload = serde_json::to_string(&SmsLeopardRequest {
        source: sender_id_placeholder.clone(),
        message: sms_message.clone(),
        destination: alloc::vec![SmsDestination {
            number: phone_placeholder,
        }],
    })
    .map_err(|e| alloc::format!("SMS payload serialization failed: {e}"))?;

    let sms_resp = crate::host::interfaces::http_with_placeholders::call(&crate::host::interfaces::http_with_placeholders::Request {
        method: crate::host::interfaces::http_with_placeholders::Verb::Post,
        url: alloc::string::String::from(SMSLEOPARD_ENDPOINT),
        headers: Some(alloc::vec![
            (alloc::string::String::from("Authorization"), auth_header),
            (alloc::string::String::from("Content-Type"), alloc::string::String::from("application/json")),
            (alloc::string::String::from("Accept"), alloc::string::String::from("application/json")),
        ]),
        payload: Some(sms_payload.into_bytes()),
    })
    .map_err(|e| alloc::format!("SMSLeopard request failed: {e}"))?;

    let sms_body = alloc::string::String::from_utf8(
        sms_resp.payload.clone()
    )
    .unwrap_or_default();

    let sms_result: SmsLeopardResponse =
        serde_json::from_str(&sms_body).unwrap_or(SmsLeopardResponse {
            success: Some(false),
            success_count: None,
            message_id: None,
        });

    let sms_sent = sms_resp.code == 200
        || sms_result.success == Some(true)
        || sms_result.success_count.unwrap_or(0) > 0;

    let reference = payout_reference(token_id, amount_mnt);

    let notes = if sms_sent {
        alloc::format!(
            "Vendor {} approved and notified. Sale of {:.3} MNT (~KES {}) \
             for Token #{} processed. {}",
            vendor.vendor_name.as_deref().unwrap_or("verified vendor"),
            amount_mnt,
            amount_kes,
            token_id,
            if storage_alerts.is_empty() {
                alloc::string::String::from("No storage alerts.")
            } else {
                alloc::format!("{} storage alert(s) flagged.", storage_alerts.len())
            }
        )
    } else {
        alloc::format!(
            "Vendor verified but SMS delivery uncertain. \
             SMSLeopard response: {}. Manual follow-up may be needed.",
            sms_body
        )
    };

    let result = PayoutResult {
        success: true,
        vendor_verified: true,
        vendor_name: vendor.vendor_name,
        storage_alerts,
        sms_sent,
        sms_message_id: sms_result.message_id,
        payout_channel: alloc::format!("SMSLeopard (sender: {})", sender_id_placeholder),
        reference,
        notes,
    };

    serde_json::to_vec(&result).map_err(|e| alloc::format!("Serialization error: {e}"))
}

// ── Helpers ──────────────────────────────────────────────────────────────────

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
    .map_err(|e| alloc::format!("HTTP GET {url} failed: {e}"))?;

    Ok(HttpResponse {
        code: resp.code,
        body: Some(resp.payload),
    })
}

struct HttpResponse {
    code: u16,
    body: Option<alloc::vec::Vec<u8>>,
}

/// Short deterministic reference string for this payout.
fn payout_reference(token_id: u64, amount: f64) -> alloc::string::String {
    alloc::format!("MZG-{}-{}", token_id, (amount * 1000.0) as u64)
}

/// Minimal base64 encoder (no external crate needed for this subset).
fn base64_encode(input: &str) -> alloc::string::String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = input.as_bytes();
    let mut out = alloc::string::String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i] as u32;
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] as u32 } else { 0 };
        out.push(TABLE[((b0 >> 2) & 0x3F) as usize] as char);
        out.push(TABLE[(((b0 & 0x3) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if i + 1 < bytes.len() { TABLE[(((b1 & 0xF) << 2) | (b2 >> 6)) as usize] as char } else { '=' });
        out.push(if i + 2 < bytes.len() { TABLE[(b2 & 0x3F) as usize] as char } else { '=' });
        i += 3;
    }
    out
}
