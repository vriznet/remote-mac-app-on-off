# Remote Mac App On Off

Remote Mac App On Off is a Tauri v2 based remote control system for launching, quitting, and restarting selected macOS apps from an iPhone-style remote app.

The project contains two Tauri apps:

- `apps/remote`: the iPhone Remote app. This is the main UI the user operates.
- `apps/agent`: the Mac Agent app. This runs on the Mac and receives authenticated commands.

## MVP Flow

1. Start the Mac Agent on the Mac you want to control.
2. The Agent shows its local network address, port, and connection token.
3. Start the Remote app.
4. Add the Mac using the Agent connection info.
5. Test the connection.
6. Open the Mac control screen and launch, quit, or restart registered apps.

The Agent exposes an HTTP API on the local network and requires a Bearer token. Unauthorized commands are rejected and logged.

## Requirements

- macOS for the Agent app.
- Node.js 20 or newer.
- Rust stable with Cargo.
- Tauri v2 prerequisites installed for your platform.
- iOS development requires the usual Apple toolchain and Tauri mobile setup. The current MVP is structured for Tauri mobile, and can also be run as desktop windows for local testing.

## Install

```bash
npm install
```

## Run The Mac Agent

```bash
npm run dev:agent
```

The Agent starts a server on port `47177` by default. In the Agent window, note:

- Address, for example `http://192.168.0.24:47177`
- Token
- Default managed apps: Safari, Notion, Visual Studio Code, Claude, Terminal

You can add, edit, delete, and locally test managed apps from the Agent UI.

## Run The iPhone Remote

In another terminal:

```bash
npm run dev:remote
```

Add a Mac with:

- Name: any friendly label, such as `Studio Mac`
- Address: the Agent host only, such as `192.168.0.24`
- Port: `47177`
- Token: the token displayed by the Agent

After saving, tap connection test. If it succeeds, fetch the app list and use the launch, quit, and restart buttons.

## Prepare The iPhone Remote For iOS

Initialize or regenerate the Tauri iOS/Xcode project:

```bash
npm --workspace apps/remote run ios:init
```

This creates the Xcode project at:

```text
apps/remote/src-tauri/gen/apple/remote_mac_remote.xcodeproj
```

The init script also patches the generated iOS `Info.plist` with:

- `NSLocalNetworkUsageDescription`
- `NSAppTransportSecurity.NSAllowsLocalNetworking`

Those keys are needed because the Remote app talks to the Mac Agent over the local network during the MVP.

To verify the iOS build without code signing:

```bash
npm --workspace apps/remote run ios:build:sim
npm --workspace apps/remote run ios:build:device
```

To open the project in Xcode:

```bash
npm --workspace apps/remote run tauri -- ios build --open
```

For installation on a real iPhone or TestFlight upload, set the Apple development team in Xcode or provide `APPLE_DEVELOPMENT_TEAM`. The project currently leaves this unset so the person doing TestFlight can choose the correct Apple team.

## Local End-To-End Test

For a same-machine smoke test:

1. Start the Agent with `npm run dev:agent`.
2. Copy the token from the Agent window.
3. Start the Remote with `npm run dev:remote`.
4. Add a Mac with host `127.0.0.1`, port `47177`, and the copied token.
5. Tap connection test.
6. Open the app list.
7. Try Safari launch, quit, and restart.
8. Check the Agent log panel for each command result.

For a real iPhone-to-Mac local network test, use the Mac's LAN IP address shown in the Agent window. The iPhone and Mac usually need to be on the same Wi-Fi or otherwise reachable on the same local network.

## Authentication

The Agent uses a shared token for the MVP. The Remote stores this token with the registered Mac data. The Agent token is hidden by default in the UI and can be regenerated.

If you regenerate the token, update the saved Mac in the Remote app. Old tokens stop working immediately.

## App Launch And Quit Behavior

The Agent uses macOS commands:

- Launch: `open -b <bundle id>` when a bundle ID is present, otherwise `open -a <app name>`.
- Quit: AppleScript via `osascript`.
- Restart: quit, wait briefly, then launch.

Some apps may need the correct app name or bundle identifier. If launch or quit fails, edit the app entry in the Agent UI.

## Troubleshooting

- Agent not reachable: confirm the Agent app is running and listening.
- Connection timeout: confirm iPhone and Mac are on the same local network.
- Wrong address: use the host shown in the Agent window, without `http://` in the Remote address field.
- Auth failed: copy the Agent token again or regenerate and update the Remote.
- Firewall issue: allow incoming local network connections for the Agent app.
- App not found: check the app name or bundle identifier in the Agent app list.
- Quit did not work: the app may ignore normal quit requests or use a different scriptable app name.
- Broken stored settings: delete the app data JSON files or edit entries from the UI.

## Current MVP Features

- Register, edit, and delete Macs in the Remote app.
- Persist registered Mac settings.
- Test Agent connectivity with token authentication.
- Fetch Agent-managed apps.
- Send launch, quit, and restart commands.
- Display loading, success, auth failure, and network failure messages.
- Manage Agent app list.
- Persist Agent settings, token, apps, and recent logs.
- Reject unauthorized commands.
- Local end-to-end testing over HTTP.

## Future Features

- Automatic Mac discovery.
- Relay server for out-of-home access.
- iPhone widget, Apple Watch, Shortcuts, and Siri integration.
- Menu bar Agent and launch at login.
- Stronger token storage and pairing flow.
- Real-time app status updates.
- Group actions such as Work Mode or Quit All Work Apps.
- Notification support.
- Longer log history and export.

## Useful Commands

```bash
npm run dev:agent
npm run dev:remote
npm run build:agent
npm run build:remote
npm run check
```

Release bundles are separated by app:

- Agent: `target/agent/release/bundle`
- Remote: `target/remote/release/bundle`
