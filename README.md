# GPT Image for Dekopon

Gives a [Dekopon](https://github.com/dekopon-agents/dekopon) agent `image`: draw a picture from a prompt,
or redraw up to five that the chat already holds. It spends a ChatGPT subscription, not an API key. It
calls the route Codex calls, which OpenAI doesn't document and can change. Use your own one account, and
don't pool several.

## Try it offline

No login, chat app or model is needed, only Python 3.11 or newer and
[Dekopon's programs on your path](https://github.com/dekopon-agents/dekopon#install).

```sh
git clone --depth 1 https://github.com/dekopon-agents/dekopon-provider-gpt-image
cd dekopon-provider-gpt-image
base=https://github.com/dekopon-agents/dekopon-provider-gpt-image/releases/latest/download
curl -fsSLO "$base/gpt-image-provider.wasm"
curl -fsSLO "$base/gpt-image-provider.wasm.sha256"
chmod go-w gpt-image-provider.wasm
shasum -a 256 -c gpt-image-provider.wasm.sha256
python3 examples/chat-image-studio/offline.py
```

It draws and redraws against a pretend ChatGPT on your machine, then takes away the permission to redraw.
The last line is `image edit refused before HTTP (0 POSTs, 0 attachments)`.

## Install

These steps add it to Dekopon's [starter](https://github.com/dekopon-agents/dekopon#try-it). Run them in
the directory `render.py` made.

1. Download the plugin and check it.

   ```sh
   cd providers
   base=https://github.com/dekopon-agents/dekopon-provider-gpt-image/releases/latest/download
   curl -fsSLO "$base/gpt-image-provider.wasm"
   curl -fsSLO "$base/gpt-image-provider.wasm.sha256"
   chmod go-w gpt-image-provider.wasm
   shasum -a 256 -c gpt-image-provider.wasm.sha256
   cd ..
   ```

   For a broker that stays up, [install](https://dekopon-agents.github.io/providers/ship/#install)
   `ghcr.io/dekopon-agents/provider-gpt-image` by digest instead, with
   `providerSet: {lockPath: providers.lock.yaml, storePath: store}` in place of `providers:`.

2. In `broker.yaml`, add this under `providers:`

   ```yaml
     - providers/gpt-image-provider.wasm
   ```

   this under `capabilities:`, with its indentation,

   ```yaml
     gpt-image:
       constraints:
         timeoutMs: 240000
         http:
           allowedHosts: [chatgpt.com]
           allowedMethods: [POST]
           maxRequests: 1
           maxRequestBytes: 1048576
           maxResponseBytes: 12582912
         asset: {attach: true}
       capabilities:
         gpt-image.generate: {}
         gpt-image.edit: {}
   ```

   and this at the end, against the left margin. An 8 MiB picture takes 12 MiB in the answer.

   ```yaml
   assets:
     rootPath: broker-assets
     maxInFlightBytes: 67108864
   hostLimits:
     maxHttpResponseBytes: 12582912
     maxTimeoutMs: 300000
   secretMapPath: secret-map.yaml
   agents:
     starter:
       credentials:
         gpt-image: [drn:secret:chatgpt/studio]
   ```

3. Sign the broker in to ChatGPT, as the user the broker runs as. It needs a login of its own: the
   gateway can't share the file, even for the same account. In the starter the gateway runs as you and could
   read it: to use this for real, run the broker as a user of its own.

   If the broker already has a secret map, don't run the download below: it replaces the file. Add the entry
   by hand. If it already has a ChatGPT login, add only the two `bindings` rows to that entry and use its name
   under `credentials`. Never list one login file twice.

   The broker empties `broker-assets` every time it starts. The gateway keeps the chat's pictures in
   `assets`, so never give both the same directory.

   ```sh
   mkdir -m 700 broker-assets
   curl -fsSL https://raw.githubusercontent.com/dekopon-agents/dekopon-provider-gpt-image/main/examples/chat-image-studio/secret-map.yaml.example |
     sed "s|/home/you/studio|$PWD|" >secret-map.yaml
   chmod 600 secret-map.yaml
   dekopon-gatewayd auth chatgpt login --auth-file "$PWD/chatgpt.json"
   ```

   If your broker's settings are a folder of files, keep the secret map and the login outside it.

4. Add this to `policies.cedar`. It lets `alice` use both commands through the agent `starter`.

   ```cedar
   @id("starter-gpt-image")
   permit(principal == Dekopon::Principal::"alice",
          action in [Dekopon::Action::"gpt-image.generate", Dekopon::Action::"gpt-image.edit"],
          resource == Dekopon::Provider::"gpt-image")
   when { context has via && context.via == "dekopon-gatewayd"
        && context has agent && context.agent == "starter" };
   ```

5. In `catalog.yaml`, the agent's `instructions` say it has one command
   and nothing else. Change both: it can also run
   `image`, starting with `image --help`.

6. Check the files, start the broker and the gateway as the starter shows, and ask.

   ```sh
   dekopon-brokerd check --materialized broker.yaml
   dekopon-gatewayd fauxlack post --from alice --in dalice 'Draw a tangerine on a cluttered desk.'
   ```

The agent answers with a reference such as `chat-asset:1`. The picture is made, and nobody has been sent
it. To send pictures, add the [asset plugin](https://github.com/dekopon-agents/dekopon-provider-asset) and
permit `asset.send`. In Slack, the app needs `files:read` to see pictures people attach and
`files:write` to send one.

[examples/chat-image-studio](examples/chat-image-studio) is a whole setup for Slack direct messages, with
instructions for an agent that only draws.

## What it leaves open

- A call that times out, or whose picture can't be attached, may still have used your allowance. Nothing
  is tried again by itself. On 10 September 2026 a call took 23 to 37 seconds, and a 2.4 MB picture to
  redraw counted as about 1,500 input tokens.
- Prompts and pictures go to OpenAI under your account.

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you choose.

Report a security hole [privately, in the main repository](https://github.com/dekopon-agents/dekopon/security/advisories/new),
not in a public issue.
