# OpenCraft Network Service Terms (version 2)

Please read these terms before enabling the OpenCraft network service ("the Service"). Clicking "Agree and enable" means you have read and accept all of them. If you do not agree, simply leave the Service off – every other feature of the launcher keeps working.

## 1. What the Service does
The Service provides multiplayer rooms (peer-to-peer connections — direct or via UDP hole punching — with a relay fallback) and lobby / room chat for Open Craft Launcher users. It is off by default. The launcher only connects to a network server after you enable the Service, accept these terms and sign in, and disconnects immediately when you turn it off.

## 2. Account and sign-in
The Service requires signing in, in either of two ways:
- **OC account** – a username and password registered on the network server you use. The server stores the username, a salted scrypt hash of the password (never the password itself) and sign-in times.
- **Minecraft account verification** – using a Microsoft or authlib-injector account already added to the launcher. The launcher makes the same "join server" request to that account's session server (Mojang or the skin site) that the game makes when joining an online-mode server, and the network server checks it with the session server. The network server only learns your profile name and UUID (plus the skin site's domain for authlib-injector accounts); it **never** receives your password or access token.

After signing in the server issues a sign-in token valid for 30 days, stored in the launcher's configuration file and revoked when you sign out. Other users see your account name.

## 3. Data that is transmitted
- **Account name** – visible to other users.
- **Network addresses** – the server sees your public IP. When you host or join a room, your LAN IP, IPv6 address, public address and UDP port mapping are sent to the other side so a peer-to-peer connection can be made. To learn the UDP mapping the launcher queries the network server and public STUN servers (such as stun.miwifi.com, stun.qq.com, stun.cloudflare.com and stun.l.google.com), which see your public IP.
- **Chat** – lobby messages are broadcast to everyone online; room messages only to members of that room. The official server keeps recent lobby messages in memory only.
- **Relay traffic** – if no peer-to-peer connection can be made, game traffic is forwarded through the relay. It is passed through, not inspected or stored.
- The Service **never** receives your Microsoft tokens, passwords or any game account credentials.

## 4. Third-party servers
You may point the launcher at any third-party or self-hosted OpenCraft network server. Those servers are run by their operators and may handle data differently; decide for yourself whether to trust them.

## 5. Acceptable use
Do not use the Service to register or use accounts impersonating others, post illegal, harassing, hateful or sexual content, impersonate others, spread malware, attack other devices or servers, bypass game authentication or otherwise violate the Minecraft EULA. Operators may disconnect users who do.

## 6. Safety
Peer-to-peer play reveals your network address to other players. Only join rooms you trust and protect private rooms with a password. Hosts are responsible for in-game whitelists and permissions.

## 7. Disclaimer
The Service is provided "as is", without any guarantee of availability. The developers are not liable for losses caused by network conditions, third-party servers or other players.

## 8. Changes and withdrawal
When these terms change their version number changes and you will be asked to agree again before using the Service. You can turn the Service off, sign out or withdraw your consent at any time on the multiplayer page. To delete an OC account, contact the operator of the network server you use.

Open Craft Launcher is an open-source project and is not affiliated with Mojang Studios or Microsoft.
