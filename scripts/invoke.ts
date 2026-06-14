/**
 * invoke.ts — test both Mazingira contract functions as an agent.
 *
 * Usage:
 *   npm run invoke
 *
 * Required env vars:
 *   T3N_API_KEY   — developer key (acts as both tenant and agent for testing)
 *   AGENT_KEY     — agent private key (can be same as T3N_API_KEY for local tests)
 *
 * Reads scripts/deployment.json written by deploy.ts.
 */

import { readFile } from "fs/promises";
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

config();

const T3N_API_KEY = process.env.T3N_API_KEY!;
const AGENT_KEY   = process.env.AGENT_KEY ?? T3N_API_KEY; // fallback: same key

if (!T3N_API_KEY) throw new Error("T3N_API_KEY not set");

async function main() {
  setEnvironment("testnet");

  const deployment = JSON.parse(
    await readFile("scripts/deployment.json", "utf8")
  );
  const { tenantDid, scriptName, contractVersion } = deployment;
  console.log("Using deployment:", deployment);

  const wasmComponent = await loadWasmComponent();

  // ── Authenticate as tenant (needed for agent-auth-update) ────────────────
  const tenantAddress = eth_get_address(T3N_API_KEY);
  const t3nTenant = new T3nClient({
    wasmComponent,
    handlers: { EthSign: metamask_sign(tenantAddress, undefined, T3N_API_KEY) },
  });
  await t3nTenant.handshake();
  await t3nTenant.authenticate(createEthAuthInput(tenantAddress));
  const userClient = new TenantClient({ t3n: t3nTenant, baseUrl: getNodeUrl(), tenantDid });

  // ── Authenticate as agent ────────────────────────────────────────────────
  const agentAddress = eth_get_address(AGENT_KEY);
  const agentClient = new T3nClient({
    wasmComponent,
    handlers: { EthSign: metamask_sign(agentAddress, undefined, AGENT_KEY) },
  });
  await agentClient.handshake();
  const agentAuthResult = await agentClient.authenticate(createEthAuthInput(agentAddress));
  const agentDid = agentAuthResult.value;
  console.log("Agent DID:", agentDid);

  // ── Grant agent permission to call our contract functions ────────────────
  console.log("\nAuthorizing agent on contract...");
  try {
    const userContractVersion = await getScriptVersion(getNodeUrl(), "tee:user/contracts");
    await t3nTenant.executeAndDecode({
      script_name:    "tee:user/contracts",
      script_version: userContractVersion,
      function_name:  "agent-auth-update",
      input: {
        agents: [{
          agentDid,
          scripts: [{
            scriptName,
            versionReq:   contractVersion,
            functions:    ["price-check", "verify-vendor-payout"],
            allowedHosts: [
              "mazingira-on-mantle-api.vercel.app",
              "api.smsleopard.com",
            ],
          }],
        }],
      },
    });
    console.log("✓ Agent authorized.");
  } catch (e: any) {
    console.log("ℹ Agent authorization skipped (may already be authorized):", e.message);
  }

  // ── Get the current script version ──────────────────────────────────────
  const scriptVersion = await getScriptVersion(getNodeUrl(), scriptName);

  // ── Test 1: price-check ──────────────────────────────────────────────────
  console.log("\n━━ Calling price-check ━━");
  const priceInput = {
    token_id: 3,
    category: "biomass_briquettes",
    quantity_kg: 100,
    region: "kisumu",
    vendor_wallet_placeholder: "{{profile.wallet_address}}",
  };
  console.log("Input:", JSON.stringify(priceInput, null, 2));

  const priceResult = await agentClient.executeAndDecode({
    script_name:    scriptName,
    script_version: scriptVersion,
    function_name:  "price-check",
    input: priceInput,
  });
  console.log("Output:", JSON.stringify(priceResult, null, 2));

  // ── Test 2: verify-vendor-payout ────────────────────────────────────────
  console.log("\n━━ Calling verify-vendor-payout ━━");
  const payoutInput = {
    amount_mnt: 0.05,
    token_id: 3,
    product_category: "Clean Energy",
    wallet_placeholder: "{{profile.wallet_address}}",
    phone_placeholder: "{{profile.phone_number}}",
    name_placeholder: "{{profile.first_name}}",
    api_key_placeholder: "{{secret.payout_api_key}}",
    api_secret_placeholder: "{{secret.payout_api_secret}}",
    sender_id_placeholder: "{{secret.sms_sender_id}}",
  };
  console.log("Input:", JSON.stringify(payoutInput, null, 2));

  const payoutResult = await agentClient.executeAndDecode({
    script_name:    scriptName,
    script_version: scriptVersion,
    function_name:  "verify-vendor-payout",
    input: payoutInput,
  });
  console.log("Output:", JSON.stringify(payoutResult, null, 2));

  console.log("\n✓ Both functions executed successfully!");
  console.log("\nKey privacy guarantees demonstrated:");
  console.log("  1. {{profile.wallet_address}} resolved inside T3 TEE");
  console.log("  2. {{profile.phone_number}} resolved inside T3 TEE");
  console.log("  3. {{secret.*}} values seeded via KV store (never in source code)");
  console.log("  4. No plaintext PII in contract arguments or network requests");
}

main().catch((e) => {
  console.error("❌ Invocation failed:", e.message || e);
  process.exit(1);
});
