# OpenCraft Network Service Terms (version 1)

Please read these terms before enabling the OpenCraft network service ("the Service"). Clicking "Agree and enable" means you have read and accept all of them. If you do not agree, simply leave the Service off – every other feature of the launcher keeps working.

## 1. What the Service does
The Service provides multiplayer rooms (peer-to-peer connections — direct or via UDP hole punching — with a relay fallback) and lobby / room chat for Open Craft Launcher users. It is off by default. The launcher only connects to a network server after you enable the Service and accept these terms, and disconnects immediately when you turn it off.

## 2. Data that is transmitted
- **Nickname** – your game account name by default (changeable in Settings), visible to other users.
- **Network addresses** – the server sees your public IP. When you host or join a room, your LAN IP, IPv6 address, public address and UDP port mapping are sent to the other side so a peer-to-peer connection can be made. To learn the UDP mapping the launcher queries the network server and public STUN servers (such as stun.miwifi.com, stun.qq.com, stun.cloudflare.com and stun.l.google.com), which see your public IP.
- **Chat** – lobby messages are broadcast to everyone online; room messages only to members of that room. The official server keeps recent lobby messages in memory only.
- **Relay traffic** – if no peer-to-peer connection can be made, game traffic is forwarded through the relay. It is passed through, not inspected or stored.
- The Service **never** receives your Microsoft tokens, passwords or any game account credentials.

## 3. Third-party servers
You may point the launcher at any third-party or self-hosted OpenCraft network server. Those servers are run by their operators and may handle data differently; decide for yourself whether to trust them.

## 4. Acceptable use
Do not use the Service to post illegal, harassing, hateful or sexual content, impersonate others, spread malware, attack other devices or servers, bypass game authentication or otherwise violate the Minecraft EULA. Operators may disconnect users who do.

## 5. Safety
Peer-to-peer play reveals your network address to other players. Only join rooms you trust and protect private rooms with a password. Hosts are responsible for in-game whitelists and permissions.

## 6. Disclaimer
The Service is provided "as is", without any guarantee of availability. The developers are not liable for losses caused by network conditions, third-party servers or other players.

## 7. Changes and withdrawal
When these terms change their version number changes and you will be asked to agree again before using the Service. You can turn the Service off or withdraw your consent at any time in Settings → Multiplayer.

Open Craft Launcher is an open-source project and is not affiliated with Mojang Studios or Microsoft.
