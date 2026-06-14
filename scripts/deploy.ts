/**
 * deploy.ts — register Mazingira agent contract on T3 Network and seed secrets.
 *
 * Usage:
 *   npm run deploy
 *
 * Required env vars (set in .env):
 *   T3N_API_KEY         — developer private key from https://terminal3.io/claim-page
 *   PAYOUT_API_KEY      — SMSLeopard API key
 *   PAYOUT_API_SECRET   — SMSLeopard API secret
 *   SMS_SENDER_ID       — your approved SMS sender ID (default: "MAZINGIRA")
 */

import { readFile, writeFile } from "fs/promises";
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
} from "@terminal3/t3n-sdk";

config(); // load .env

const T3N_API_KEY       = process.env.T3N_API_KEY!;
const PAYOUT_API_KEY    = process.env.PAYOUT_API_KEY!;
const PAYOUT_API_SECRET = process.env.PAYOUT_API_SECRET!;
const SMS_SENDER_ID     = process.env.SMS_SENDER_ID ?? "MAZINGIRA";

if (!T3N_API_KEY)       throw new Error("T3N_API_KEY not set");
if (!PAYOUT_API_KEY)    throw new Error("PAYOUT_API_KEY not set");
if (!PAYOUT_API_SECRET) throw new Error("PAYOUT_API_SECRET not set");

const WASM_PATH      = "target/wasm32-wasip2/release/z_mazingira_agent.wasm";
const CONTRACT_TAIL  = "mazingira-agent";
const CONTRACT_VERSION = "0.3.1";

async function main() {
  setEnvironment("testnet");

  // ── 1. Authenticate as tenant ────────────────────────────────────────────
  console.log("Loading WASM component...");
  const wasmComponent = await loadWasmComponent();
  const address = eth_get_address(T3N_API_KEY);

  const t3n = new T3nClient({
    wasmComponent,
    handlers: {
      EthSign: metamask_sign(address, undefined, T3N_API_KEY),
    },
  });

  await t3n.handshake();
  const did = await t3n.authenticate(createEthAuthInput(address));
  const tenantDid = did.value;
  console.log("Tenant DID:", tenantDid);

  const tenant = new TenantClient({ t3n, baseUrl: getNodeUrl(), tenantDid });

  // ── 2. Register the WASM contract ────────────────────────────────────────
  console.log(`\nRegistering contract '${CONTRACT_TAIL}' v${CONTRACT_VERSION}...`);
  const wasmBytes = await readFile(WASM_PATH);

  const result = await tenant.contracts.register({
    tail:    CONTRACT_TAIL,
    version: CONTRACT_VERSION,
    wasm:    wasmBytes,
  });

  const contractId = result.contract_id;
  console.log("✓ Contract registered. contract_id:", contractId);

  // ── 3. Create the secrets KV map ─────────────────────────────────────────
  console.log("\nCreating 'secrets' KV map...");
  try {
    await tenant.maps.create({
      tail:       "secrets",
      visibility: "private",
      writers:    { only: [contractId] },
      readers:    { only: [contractId] },
    });
    console.log("✓ Map created.");
  } catch (e: any) {
    if (e?.message?.includes("already exists") || e?.detail?.includes("already exists") || e?.message?.includes("MapAlreadyExists") || e?.code === "MapAlreadyExists") {
      console.log("ℹ Map already exists — skipping creation.");
    } else {
      throw e;
    }
  }

  // ── 4. Seed the three secrets ───────────────────────────────────────────
  console.log("\nSeeding secrets into z:<tid>:secrets map...");

  const secrets = [
    { key: "payout_api_key", value: PAYOUT_API_KEY },
    { key: "payout_api_secret", value: PAYOUT_API_SECRET },
    { key: "sms_sender_id", value: SMS_SENDER_ID },
  ];

  for (const secret of secrets) {
    await tenant.executeControl("map-entry-set", {
      map_name: tenant.canonicalName("secrets"),
      key:      secret.key,
      value:    secret.value,
    });
    console.log(`  ✓ Seeded: ${secret.key}`);
  }

  // ── 5. Write deployment record ───────────────────────────────────────────
  const deployment = {
    tenantDid,
    contractId,
    contractTail: CONTRACT_TAIL,
    contractVersion: CONTRACT_VERSION,
    scriptName: `z:${tenantDid.replace("did:t3n:", "")}:${CONTRACT_TAIL}`,
    deployedAt: new Date().toISOString(),
  };

  await writeFile("scripts/deployment.json", JSON.stringify(deployment, null, 2));
  console.log("\n✓ Deployment info saved to scripts/deployment.json");
  console.log(deployment);
  console.log("\n✓ Done. Next: run 'npm run invoke' to test the contract.");
}

main().catch((e) => {
  console.error("❌ Deployment failed:", e.message || e);
  process.exit(1);
});
