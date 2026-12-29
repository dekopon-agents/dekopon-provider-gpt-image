# Chat image studio

A mapped Slack sender can prompt `chat-image-studio` in a direct message. Each command
attaches one PNG to the conversation. Delivery requires a separate grant.

## First offline exercise

Use a fresh [provider checkout](../../README.md) on Unix with Python 3.11+, Rust 1.98.1
(including `wasm32-unknown-unknown`) and wasm-tools 1.264.0. Run from the repository root.
If the daemons are missing, install the tested pair locally with Rust 1.100.1 first.

```sh
cargo +1.100.1 install --locked --debug --root "$PWD/target/tools" \
  --target-dir "$PWD/target/tools-build" --version 0.183.0 dekopon-brokerd dekopon-gatewayd
export PATH="$PWD/target/tools/bin:$PATH"
```

Build the component and run the [exercise](offline.py). Once the tools and dependencies
are installed, this works offline without a Slack app, model server or login.

```sh
cargo build --locked --release --target wasm32-unknown-unknown --lib
wasm-tools component new target/wasm32-unknown-unknown/release/dekopon_gpt_image_provider.wasm -o gpt-image-provider.wasm
python3 examples/chat-image-studio/offline.py
```

The exercise copies the bundle into an empty private directory, substitutes your UID and
a synthetic auth file, then runs these checks there with both daemons at **0.183.0**.

```sh
dekopon-brokerd check broker.yaml --materialized
dekopon-gatewayd check gatewayd.yaml
```

After validation it redirects only the temporary copy to a loopback HTTP server. It submits
the mapped Slack DM through the broker socket, standing in for the gateway. The server checks
the subscription headers and [cassette](../../tests/cassettes/gpt-image/README.md) requests.
The exercise reads back each attached [PNG](../../tests/fixtures/synthetic-output.png), then
restarts the broker with just the edit permit removed from the temporary [policy](policies.cedar).

| Studio policy | `image generate` | `image edit` with two sample PNGs | `asset.send` |
|---|---|---|---|
| As shipped | 1 POST, 1 attachment | 1 POST, 1 attachment | unavailable |
| Without edit | 1 POST, 1 attachment | refused before HTTP, 0 attachments | unavailable |

The gateway check warns about Slack variables and in-memory history. The second broker
start warns that edit has no permit. Both are expected. The exercise removes its directory on exit.

## Broker subscription

For an operator installation, put [broker.yaml](broker.yaml), [policies.cedar](policies.cedar),
[gatewayd.yaml](gatewayd.yaml), [dekopon.yaml](dekopon.yaml) and `gpt-image-provider.wasm` together
in a private directory outside the checkout. Use mode 0700 for the directory and its empty
`assets/` subdirectory, and 0600 for files. The broker clears its asset spool on startup.
Use `broker.yaml` as a single file. If merging into a broker fragment directory, keep the map
and auth file **outside** it and set `secretMapPath` to the map's absolute path.

- **Existing broker login** — Find the `chatgptSubscription` entry for `chatgpt.com` in your
  broker's map. Append only the two `bindings` rows from [secret-map.yaml.example](secret-map.yaml.example).
  Keep its DRN, source and other bindings. Use that DRN in
  `agents.chat-image-studio.credentials.gpt-image` in the broker config. The first entry
  is the default. Never register the same auth file twice.
- **New broker login** — Install the [template](secret-map.yaml.example) as `secret-map.yaml`
  next to `broker.yaml`. Set `source.authFile` to the absolute path of a dedicated broker-owned
  ChatGPT login. As the broker user, use Dekopon's `dekopon-gatewayd auth chatgpt login --auth-file PATH`
  to create it. Keep the map and login owner-only, regular, single-link files.

The broker alone refreshes this login and injects the bearer and account headers.
The gateway's local `qwen3` model uses its own endpoint. Any gateway model login needs
an independent session and file, even for the same account.

| Binding | Exact POST destination |
|---|---|
| `gpt-image.generate` | `https://chatgpt.com/backend-api/codex/images/generations` |
| `gpt-image.edit` | `https://chatgpt.com/backend-api/codex/images/edits` |

## Gateway and limits

In this single-UID example, set broker `uid` and gateway `serverUid` to `id -u`.
Replace the sample workspace ID in the attestor namespace and the `artist` mapping.
Replace the user ID in the mapping. Keep the socket paths aligned. The gateway needs the two named Slack
environment variables at startup and Slack `files:read` for input attachments. Run both
checks above from the installation directory before serving.

The catalog supplies instructions. Cedar permits the prompt and each capability separately.
The gateway resolves references such as `chat-asset:1` out of band. Edits take one to five
PNG, JPEG or WebP references, up to 8 MiB each and 40 MiB decoded per invocation.
The 64 MiB spool budget covers in-flight assets. Each command allows one POST, 1 MiB
of literal request bytes and headers, and 12 MiB for the streamed base64 JSON response.
The 300-second host ceiling accommodates the 240-second capability timeout.
A timeout or attachment failure can still cost quota. Never retry automatically.

## Optional delivery

The gateway assigns a new `chat-asset:N` reference to an attachment. To send it to Slack,
install the independent `dekopon-provider-asset` component, register it in the broker,
configure its `asset.send` constraints and grant that action separately in Cedar for the
same artist, gateway and agent. Slack delivery needs `files:write`. Use the asset provider's
command help to send the returned reference. Image generation and editing alone send nothing.
