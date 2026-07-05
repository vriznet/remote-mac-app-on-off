import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";

const dist = "apps/remote/dist";
const iosAssets = "apps/remote/src-tauri/gen/apple/assets";

if (!existsSync(dist)) {
  console.error(`Missing ${dist}. Run the Remote frontend build first.`);
  process.exit(1);
}

if (!existsSync("apps/remote/src-tauri/gen/apple")) {
  process.exit(0);
}

rmSync(iosAssets, { recursive: true, force: true });
mkdirSync(iosAssets, { recursive: true });
cpSync(dist, iosAssets, { recursive: true });
console.log(`Synced Remote web assets to ${iosAssets}`);
