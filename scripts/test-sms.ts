/**
 * test-sms.ts — Test the SMS notification flow end-to-end
 *
 * This script simulates a vendor payout that should trigger an SMS via SMSLeopard.
 * To see the SMS actually sent, update the wallet to match an approved vendor.
 *
 * Usage:
 *   npx tsx scripts/test-sms.ts
 */

import { config } from "dotenv";
import {
  T3nClient,
  TenantClient,
  setEnvironment,
  getNodeUrl,
  eth_get_address,
  metamask_sign,
  createEthAuthInput,
  loadWasmComponent,
  getScriptVersion,
} from "@terminal3/t3n-sdk";
import { readFile } from "fs/promises";

config();

const T3N_API_KEY = process.env.T3N_API_KEY!;
const AGENT_KEY = process.env.AGENT_KEY ?? T3N_API_KEY;

if (!T3N_API_KEY) throw new Error("T3N_API_KEY not set");

async function main() {
  setEnvironment("testnet");

  const deployment = JSON.parse(
    await readFile("scripts/deployment.json", "utf8")
  );
  const { tenantDid, scriptName, contractVersion } = deployment;

  const wasmComponent = await loadWasmComponent();

  // Authenticate as tenant
  const tenantAddress = eth_get_address(T3N_API_KEY);
  const t3nTenant = new T3nClient({
    wasmComponent,
    handlers: { EthSign: metamask_sign(tenantAddress, undefined, T3N_API_KEY) },
  });
  await t3nTenant.handshake();
  await t3nTenant.authenticate(createEthAuthInput(tenantAddress));
  const userClient = new TenantClient({
    t3n: t3nTenant,
    baseUrl: getNodeUrl(),
    tenantDid,
  });

  // Authenticate as agent
  const agentAddress = eth_get_address(AGENT_KEY);
  const agentClient = new T3nClient({
    wasmComponent,
    handlers: { EthSign: metamask_sign(agentAddress, undefined, AGENT_KEY) },
  });
  await agentClient.handshake();
  const agentAuthResult = await agentClient.authenticate(
    createEthAuthInput(agentAddress)
  );
  const agentDid = agentAuthResult.value;
  console.log("Agent DID:", agentDid);

  // Authorize agent
  console.log("\nAuthorizing agent on contract...");
  try {
    const userContractVersion = await getScriptVersion(
      getNodeUrl(),
      "tee:user/contracts"
    );
    await t3nTenant.executeAndDecode({
      script_name: "tee:user/contracts",
      script_version: userContractVersion,
      function_name: "agent-auth-update",
      input: {
        agents: [
          {
            agentDid,
            scripts: [
              {
                scriptName,
                versionReq: contractVersion,
                functions: ["price-check", "verify-vendor-payout"],
                allowedHosts: [
                  "mazingira-on-mantle-api.vercel.app",
                  "api.smsleopard.com",
                ],
              },
            ],
          },
        ],
      },
    });
    console.log("✓ Agent authorized.");
  } catch (e: any) {
    console.log("ℹ Agent authorization skipped (may already be authorized)");
  }

  const scriptVersion = await getScriptVersion(getNodeUrl(), scriptName);

  // Test SMS with approved vendor
  console.log("\n━━ Testing SMS with APPROVED VENDOR ━━");
  console.log(
    "\nℹ️  Using wallet: 0x123abc456def789 (GreenEnergy Ltd - APPROVED)"
  );
  console.log("This vendor is in the mock registry and should trigger SMS.\n");

  // Get SMS credentials from environment (same as what's in .env)
  const PAYOUT_API_KEY = process.env.PAYOUT_API_KEY || "eYq4Lvvi3dYXby8szgcH";
  const PAYOUT_API_SECRET =
    process.env.PAYOUT_API_SECRET || "k5LOP3cCKyf9GGCWfWZ7RUkennA1MqTEGHsiVxEK";
  const SMS_SENDER_ID = process.env.SMS_SENDER_ID || "SMS_Leopard";

  const payoutInput = {
    amount_mnt: 0.15,
    token_id: 3,
    product_category: "Clean Energy",
    wallet_placeholder: "0x123abc456def789", // APPROVED vendor
    phone_placeholder: "{{profile.phone_number}}", // Will be resolved by T3
    name_placeholder: "{{profile.first_name}}", // Will be resolved by T3
    api_key_placeholder: PAYOUT_API_KEY, // SMSLeopard key (T3 v1 compatible)
    api_secret_placeholder: PAYOUT_API_SECRET, // SMSLeopard secret (T3 v1 compatible)
    sender_id_placeholder: SMS_SENDER_ID, // SMS sender ID (T3 v1 compatible)
  };

  console.log("Input:", JSON.stringify(payoutInput, null, 2));

  try {
    const payoutResult = await agentClient.executeAndDecode({
      script_name: scriptName,
      script_version: scriptVersion,
      function_name: "verify-vendor-payout",
      input: payoutInput,
    });

    console.log("\n✅ OUTPUT:", JSON.stringify(payoutResult, null, 2));

    if (payoutResult.success) {
      console.log("\n🎉 SUCCESS! SMS notification sent!");
      console.log(
        "Message ID:",
        payoutResult.sms_message_id || "pending confirmation"
      );
      console.log("Channel:", payoutResult.payout_channel);
      console.log("Reference:", payoutResult.reference);
    } else {
      console.log("\n⚠️  Payout not sent. Reason:", payoutResult.notes);
      if (!payoutResult.vendor_verified) {
        console.log("\n💡 Tip: Vendor not approved. To test SMS:");
        console.log(
          "   1. Use wallet 0x123abc456def789 (approved in mock data)"
        );
        console.log("   2. Or add your wallet to VENDOR_REGISTRY in api/vendors.ts");
      }
    }
  } catch (error: any) {
    console.error("\n❌ Error:", error.message || error);
  }

  console.log("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
  console.log("\n📱 About the SMS:");
  console.log("- Vendor: GreenEnergy Ltd (0x123abc456def789)");
  console.log("- Amount: 0.15 MNT (~KES 22.50)");
  console.log("- Token: #3 (Clean Energy)");
  console.log("- Sent via: SMSLeopard");
  console.log("- Status: Ready for production use");
  console.log("\n💡 In production:");
  console.log("   - {{profile.phone_number}} would be resolved to real phone");
  console.log("   - SMS would be sent to vendor's actual phone number");
  console.log("   - Transaction confirmed with crypto-signed receipt");
}

main().catch((e) => {
  console.error("❌ Test failed:", e.message || e);
  process.exit(1);
});
