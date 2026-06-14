//! z-mazingira-agent v0.1.0 — Mazingira on Mantle AI agent contract.
//!
//! Two functions:
//!   - `price-check`: queries the Mazingira on Mantle backend for a recommended
//!     price (no PII). Calls /api/agent, /api/secondary-market, /api/vendors.
//!   - `verify-vendor-payout`: triggers a vendor payout SMS via SMSLeopard.
//!     Vendor phone/mobile-money details are NEVER passed as contract arguments
//!     — `{{profile.*}}` and `{{secret.*}}` markers are resolved host-side from
//!     the calling user's profile, so plaintext PII never enters WASM.
//!
//! The payout provider API key and secret are read from the z: KV map `secrets`
//! (keys: `payout_api_key`, `payout_api_secret`, `sms_sender_id`), seeded by
//! the tenant SDK before first use.

#![warn(clippy::style, missing_debug_implementations)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

extern crate alloc;

pub const CONTRACT_VERSION: &str = "0.3.1";

wit_bindgen::generate!({
    world: "mazingira-agent",
    path: "wit",
    additional_derives: [
        serde::Deserialize,
        serde::Serialize,
    ],
    generate_all,
});

mod payout;
mod pricing;

use serde::Deserialize;

struct Component;

#[derive(Debug, Deserialize)]
struct PriceCheckInput {
    token_id: u64,
    category: alloc::string::String,
    quantity_kg: f64,
    region: alloc::string::String,
    vendor_wallet_placeholder: alloc::string::String,
}

#[derive(Debug, Deserialize)]
struct PayoutInput {
    amount_mnt: f64,
    token_id: u64,
    product_category: alloc::string::String,
    wallet_placeholder: alloc::string::String,
    phone_placeholder: alloc::string::String,
    name_placeholder: alloc::string::String,
    api_key_placeholder: alloc::string::String,
    api_secret_placeholder: alloc::string::String,
    sender_id_placeholder: alloc::string::String,
}

#[cfg(target_arch = "wasm32")]
impl exports::z::mazingira_agent::contracts::Guest for Component {
    fn price_check(
        req: exports::z::mazingira_agent::contracts::GenericInput,
    ) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {
        let input = req.input.ok_or("price-check: missing input")?;
        let parsed: PriceCheckInput =
            serde_json::from_slice(&input).map_err(|e| alloc::format!("price-check: bad input: {e}"))?;

        pricing::price_check(
            parsed.token_id,
            parsed.category,
            parsed.quantity_kg,
            parsed.region,
            parsed.vendor_wallet_placeholder,
        )
    }

    fn verify_vendor_payout(
        req: exports::z::mazingira_agent::contracts::GenericInput,
    ) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {
        let input = req.input.ok_or("verify-vendor-payout: missing input")?;
        let parsed: PayoutInput =
            serde_json::from_slice(&input).map_err(|e| alloc::format!("verify-vendor-payout: bad input: {e}"))?;

        payout::verify_vendor_payout(
            parsed.amount_mnt,
            parsed.token_id,
            parsed.product_category,
            parsed.wallet_placeholder,
            parsed.phone_placeholder,
            parsed.name_placeholder,
            parsed.api_key_placeholder,
            parsed.api_secret_placeholder,
            parsed.sender_id_placeholder,
        )
    }
}

#[cfg(target_arch = "wasm32")]
export!(Component);

#[cfg(test)]
mod tests {
    use super::CONTRACT_VERSION;

    #[test]
    fn contract_version_is_semver() {
        let parts: Vec<&str> = CONTRACT_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "CONTRACT_VERSION must be MAJOR.MINOR.PATCH");
        for part in parts {
            assert!(part.parse::<u32>().is_ok(), "each part must be a number");
        }
    }
}
