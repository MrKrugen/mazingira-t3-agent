// ─── deploy.ts — secrets seeding block ──────────────────────────────────────
// Add these to your existing deploy.ts, inside the secrets seeding section.
// This replaces the old single `payout_api_key` entry.

import * as dotenv from "dotenv";
dotenv.config();

// The three secrets payout.rs needs from the KV store
const secrets = [
  {
    key: "payout_api_key",
    value: process.env.PAYOUT_API_KEY!,
    description: "SMSLeopard API key for vendor payout notifications",
  },
  {
    key: "payout_api_secret",
    value: process.env.PAYOUT_API_SECRET!,
    description: "SMSLeopard API secret",
  },
  {
    key: "sms_sender_id",
    value: process.env.SMS_SENDER_ID ?? "MAZINGIRA",
    description: "Approved SMS sender ID shown to vendor",
  },
];

// Validate all secrets are present before deploying
for (const secret of secrets) {
  if (!secret.value) {
    console.error(
      `❌ Missing env var for secret "${secret.key}". ` +
      `Add it to your .env file and retry.`
    );
    process.exit(1);
  }
}

console.log("✓ All secrets validated. Seeding into T3 KV store...");

// ─── In your existing deploy.ts, the seeding call looks like: ───────────────
//
// for (const secret of secrets) {
//   await t3n.kv.set(`z:${tenantDid}:secrets`, secret.key, secret.value);
//   console.log(`  ✓ Seeded: ${secret.key}`);
// }
//
// ─── invoke.ts — updated function call args ─────────────────────────────────
// When calling verify-vendor-payout from invoke.ts, pass the placeholders:
//
// const payoutArgs = {
//   amount_mnt: 0.05,
//   token_id: 1,
//   product_category: "Clean Energy",
//   wallet_placeholder: "{{profile.wallet_address}}",
//   phone_placeholder: "{{profile.phone_number}}",
//   name_placeholder: "{{profile.first_name}}",
//   api_key_placeholder: "{{secret.payout_api_key}}",
//   api_secret_placeholder: "{{secret.payout_api_secret}}",
//   sender_id_placeholder: "{{secret.sms_sender_id}}",
// };
//
// const result = await t3n.agent.invoke(contractId, "verify-vendor-payout", payoutArgs);
// console.log("Payout result:", result);
//
// ─── What the demo proves to judges ─────────────────────────────────────────
//
// 1. Vendor's wallet checked against Mazingira's live vendor registry
//    → GET https://mazingira-on-mantle.vercel.app/api/vendors?wallet={{profile.wallet_address}}
//
// 2. Storage alerts checked for that vendor's tokens
//    → GET https://mazingira-on-mantle.vercel.app/api/storage-alerts?wallet={{profile.wallet_address}}
//
// 3. SMS sent to vendor's real phone number via SMSLeopard
//    → POST https://api.smsleopard.com/v1/sms/send
//    → phone = {{profile.phone_number}} — resolved inside TEE, never logged
//
// The vendor's phone number, wallet, and name are NEVER in the Rust source.
// They exist only inside the T3 enclave at runtime.
// This is the core privacy guarantee the T3 bounty is designed to reward.
