# Mazingira Backend Setup

The Mazingira backend API lives in a **separate GitHub repo and Vercel project** to keep the T3 agent contract clean and independent.

## Repository Structure

| Repo | Purpose | GitHub | Vercel |
|------|---------|--------|--------|
| **mazingira-t3-agent** (this one) | T3 WASM contract + deployment scripts | [MrKrugen/mazingira-t3-agent](https://github.com/MrKrugen/mazingira-t3-agent) | — |
| **mazingira-on-mantle-api** | Backend API endpoints | [MrKrugen/mazingira-on-mantle-api](https://github.com/MrKrugen/mazingira-on-mantle-api) | `mazingira-on-mantle-api.vercel.app` |

## Deploying the Backend

### 1. Clone the API repo

```bash
cd ~/projects
git clone https://github.com/MrKrugen/mazingira-on-mantle-api.git
cd mazingira-on-mantle-api
```

### 2. Deploy to Vercel

```bash
npm install -g vercel
vercel deploy --prod
```

This will output your Vercel URL, e.g.:
```
✓ Deployed to https://mazingira-on-mantle-api.vercel.app
```

### 3. Update Contract Endpoint

In **this repo** (`mazingira-t3-agent`), update `src/pricing.rs` with your actual Vercel URL:

```rust
// src/pricing.rs, line ~31
const MAZINGIRA_BASE: &str = "https://mazingira-on-mantle-api.vercel.app";  // Update this!
```

### 4. Rebuild & Re-deploy T3 Contract

```bash
# In mazingira-t3-agent directory
cargo build --target wasm32-wasip2 --release
npm run deploy
npm run invoke
```

## API Endpoints

Once deployed, test the backend:

```bash
# Agent analysis
curl -X POST https://mazingira-on-mantle-api.vercel.app/api/agent \
  -H "Content-Type: application/json" \
  -d '{"message":"Give me a market analysis for Token #3","history":[]}'

# Secondary market
curl https://mazingira-on-mantle-api.vercel.app/api/secondary-market?tokenId=3

# Vendors
curl https://mazingira-on-mantle-api.vercel.app/api/vendors?wallet=0x123abc456def789

# Storage alerts
curl https://mazingira-on-mantle-api.vercel.app/api/storage-alerts?wallet=0x123abc456def789
```

## Real Integration (For Bounty Submission)

Update `mazingira-on-mantle-api/api/agent.ts`:

### 1. Add Claude API

```typescript
import Anthropic from '@anthropic-ai/sdk';

const client = new Anthropic();

async function generateMarketAnalysis(message: string): Promise<string> {
  const response = await client.messages.create({
    model: "claude-opus-4-1",
    max_tokens: 1024,
    messages: [{ role: "user", content: message }],
  });
  return response.content[0].type === 'text' ? response.content[0].text : '';
}
```

Add to `package.json`:
```json
"dependencies": {
  "@anthropic-ai/sdk": "^0.x.x",
  "@vercel/node": "^3.0.0"
}
```

### 2. Add Mantle Chain Data

```typescript
import { createPublicClient, http } from 'viem';
import { mantle } from 'viem/chains';

const client = createPublicClient({
  chain: mantle,
  transport: http()
});

// Query real token data from Mantle
```

### 3. Set Environment Variable on Vercel

Go to your Vercel project settings → Environment Variables:
```
ANTHROPIC_API_KEY = your_api_key_here
MANTLE_RPC_URL = https://rpc.mantle.xyz
```

Then redeploy:
```bash
vercel deploy --prod
```

## Troubleshooting

**Q: Getting 404 on `/api/agent`?**
- Check the Vercel deployment succeeded: `vercel ls`
- Verify the URL is correct: check Vercel dashboard

**Q: Contract calls failing?**
- Update `src/pricing.rs` with your exact Vercel URL
- Rebuild: `cargo build --target wasm32-wasip2 --release`
- Re-deploy: `npm run deploy`

**Q: Need to change API response?**
- Edit the `.ts` files in `api/`
- Commit & push to GitHub
- Vercel auto-redeploys on push to `master` branch

---

**Status**: Backend is separate, safe, and ready to deploy! 🚀
