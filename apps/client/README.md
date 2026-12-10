# Native client

A desktop client for your Puppet Master controller.

## Build the Mac app

On an Apple Silicon Mac:

```sh
app=$(./apps/client/bundle-macos.sh)
open "$app"
```

Set `APPLE_TEAM_ID` or `APPLE_SIGNING_IDENTITY` to sign with your certificate.
Without either, the bundle is ad hoc signed.

To build a notarized disk image for distribution, you need a Developer ID
Application certificate and a notarytool profile:

```sh
xcrun notarytool store-credentials pm-notary --apple-id <apple id> --team-id <team id>
APPLE_TEAM_ID=<team id> PM_NOTARY_PROFILE=pm-notary make client-dmg
```

The image is written to `apps/client/dist/`.

## Browser build

The client also builds for the browser with WebGPU. It needs Node.js and the
matching `wasm-bindgen` CLI:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
./apps/client/build-web.sh
cd apps/client
PM_CLIENT_CONTROLLER=https://pm.example npm run serve:web -- --port 46321
```

## Test

```sh
make client-test
```

## Fonts

The interface uses Inter and JetBrains Mono, both under the SIL Open Font
License 1.1. Their licenses are in `fonts/LICENSE` and `terminal/fonts/OFL.txt`.
