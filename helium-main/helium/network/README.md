# Helium network

The launcher uses `wss://network.client.playhelium.click/friends` for contacts. The website on the apex and www can stay on Vercel. The service requires one long-running Node process and persistent disk. Run a single writer against each data directory.

## Host the service

Point an A or AAAA record for `network.client.playhelium.click` at the service host. On Linux, from this directory, run `docker compose up -d --build`. The container listens on the host's loopback port 7010. Import this directory's Caddyfile into the host's Caddy configuration and reload Caddy. It terminates HTTPS, forwards WebSocket upgrades, and overwrites the client IP header. The Compose volume named `accounts` holds contacts and chat. Keep the volume when updating. Take a backup with the service stopped for a consistent snapshot.

Alternatively, install the locked Node dependencies with `npm ci --omit=dev --prefix ../party`, set `HELIUM_DIRECTORY_DATA` to a persistent folder owned by the service user, and run `node ../party/directory.mjs` under a process supervisor. With the full launcher bundle, `./helium-launcher --network-server` runs the same service. It binds to 127.0.0.1:7010 by default. Only enable `HELIUM_TRUST_LOOPBACK_PROXY=1` when the local reverse proxy overwrites X-Real-IP. The service identity and protocol version are at `/health`.

For a local installation of the full bundle, start the network server, then use `HELIUM_NETWORK_ORIGIN=http://127.0.0.1:7010 ./helium-launcher` in a second terminal. A saved directory in Connections overrides the friends endpoint. Two machines need the same service for shared contacts.

## Friends and game accounts

A nickname has a device-specific credential held by the launcher. Choosing the Minecraft account option asks Mojang to verify the selected signed-in profile. Verified profiles use their Minecraft UUID across devices. Nickname and verified-account contact lists are separate. Players can connect by code or use opt-in name discovery. Only mutual contacts can exchange messages or invites. The server retains the newest 80 messages per conversation and the read position. Removing or blocking a contact clears the conversation. Party invites are delivered live. The operator can read stored direct messages. Party audio and party chat use Horizon's encrypted tunnel.

The same service handles Wardrobe discovery on third-party Minecraft servers. A one-use Minecraft session challenge binds a signed-in player's skin and cape to their UUID. Offline profiles publish through the same challenge under their offline-mode UUID without Mojang verification. Only the fixed-size texture pixels are exchanged. Appearance records expire from memory after three minutes. Native Helium servers can share appearances without this service.
