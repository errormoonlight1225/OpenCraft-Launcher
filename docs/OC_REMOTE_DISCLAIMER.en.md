# OC Remote Service disclaimer

Version 1 · applies to the "OC Remote Service" built into Open Craft Launcher

Read this in full before turning the service on. Turning it on means you understand and accept the following. If you do not, leave it off: while it is off, the launcher connects to no server for the remote service.

## 1. What it is

The OC Remote Service lets the Minecraft server you are playing on send commands to your launcher. The server uses a server plugin, a server-side mod or an HTTP API. Commands include:

- read the mod list of the running instance (file name, size, SHA-1, mod id and version);
- install or disable mods (effective the next time the game starts);
- run an anti-cheat self check and report the result to the server;
- read the resource pack list;
- show a message in the launcher;
- other commands handled by launcher plugins you installed.

## 2. What you control

- The service is off by default. You must turn it on and accept this disclaimer.
- You allow or refuse each kind of command separately (Settings → Remote service). The launcher rejects kinds you did not allow.
- The first time a server makes a request, the launcher asks whether you trust it. Your answer is remembered, and you can revoke it at any time.
- A server can use the service only after its owner proves they control it, by putting a claim code in the server MOTD.
- Every command received is listed on the Remote service page.

## 3. Risks

- **Installing a mod means running code.** If you allow "install / disable mods", a server you trusted can make the launcher download mods that run the next time you start the game. A checksum on the download only proves the file was not altered, not that it is safe. Grant this only to servers you fully trust.
- Your mod list, anti-cheat results, launcher version and operating system are sent to the server owner. They may keep this information and use it when deciding on bans.
- The anti-cheat self check runs on your computer and can report false positives or miss things. OpenCraft has nothing to do with any action a server takes based on it.
- Server owners may abuse their access. The operator of an OpenCraft network server cannot review what each server does.

## 4. Liability

- The service is provided "as is", with no warranty of availability, accuracy or fitness for a particular purpose.
- You and the owner of the server that sent a command bear any loss caused by commands from servers you trusted. This includes, but is not limited to, mods installed, mods disabled, information sent and bans issued. Losses include lost data, damaged worlds, banned accounts, damaged devices and leaked personal information. The authors and contributors of Open Craft Launcher and the operators of OpenCraft network servers are not liable.
- Server owners must follow applicable law and the Minecraft usage guidelines. They must not use the service to spread malware, to collect personal information unrelated to the game, or for any other unlawful purpose.
- This disclaimer may change. When its version number changes, the launcher asks you to read and accept it again.

## 5. Opting out

Turn the switch off in Settings → Remote service to disconnect at once. You can also revoke trust for a single server in the trusted list. Mods that were already installed are not removed automatically; remove them yourself in the instance's mod manager.
