import { existsSync } from "node:fs";
import { execFileSync } from "node:child_process";

const plistPath = "apps/remote/src-tauri/gen/apple/remote_mac_remote_iOS/Info.plist";

if (!existsSync(plistPath)) {
  console.error(`Missing ${plistPath}. Run npm --workspace apps/remote run ios:init first.`);
  process.exit(1);
}

function plutil(args) {
  execFileSync("plutil", args, { stdio: "ignore" });
}

function setValue(keyPath, type, value) {
  try {
    plutil(["-replace", keyPath, type, value, plistPath]);
  } catch {
    plutil(["-insert", keyPath, type, value, plistPath]);
  }
}

function setBool(keyPath, value) {
  try {
    plutil(["-replace", keyPath, "-bool", value ? "YES" : "NO", plistPath]);
  } catch {
    plutil(["-insert", keyPath, "-bool", value ? "YES" : "NO", plistPath]);
  }
}

try {
  plutil(["-insert", "NSAppTransportSecurity", "-xml", "<dict/>", plistPath]);
} catch {
  // The dictionary already exists.
}

setValue(
  "NSLocalNetworkUsageDescription",
  "-string",
  "Remote Mac Remote connects to your Mac Agent on the local network to launch, quit, and restart registered apps.",
);
setBool("NSAppTransportSecurity.NSAllowsLocalNetworking", true);

console.log(`Prepared iOS Info.plist: ${plistPath}`);
