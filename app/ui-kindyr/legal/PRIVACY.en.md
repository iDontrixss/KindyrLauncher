# Kindyr Launcher: Privacy Policy

**Version:** 0.3 (beta) · **Effective date:** December 16, 2026

> This document is governed by the laws of the Oriental Republic of Uruguay. The official and legally binding version is the one written in Spanish; this translation is provided for information purposes only.

This Privacy Policy (the "Policy") describes what information Kindyr Launcher ("Kindyr") stores, what information the third-party services it communicates with receive, and what rights the User has. It complements the Terms of Use. Terms defined in the Terms of Use have the same meaning in this Policy.

## 1. Summary

1.1. Kindyr does not operate its own telemetry or analytics servers and does not automatically send User information to Kindyr or to Loryq. The only exception is information that the User voluntarily decides to send to Loryq, for example when requesting support (clause 3.5).

1.2. The information that Kindyr stores remains on the User's device.

1.3. Certain features require Kindyr to communicate directly with Third-Party Services, which receive the information needed for each feature and handle it in accordance with their own policies.

## 2. Controller and contact

2.1. Kindyr is developed by Loryq, the name of the team of developers of Kindyr Launcher, based in Uruguay. iDontrixss is the public identifier of one of its members.

2.2. Privacy enquiries may be sent to KindyrSupport@gmail.com.

## 3. Information stored locally

3.1. All information that Kindyr persists locally is stored in its data folder: `%APPDATA%\com.kindyr.launcher` on Windows and `~/.local/share/com.kindyr.launcher` on Linux (or the folder indicated by `XDG_DATA_HOME`). If the folder of the previous version of Kindyr exists (`%APPDATA%\KindyrLauncher` on Windows), Kindyr uses it to detect that version's data and writes the `bridge.log` log to it.

3.2. The data folder contains the following:

| Information | File or folder | Details |
| --- | --- | --- |
| Settings and preferences | `settings.json` (and its copy `settings.json.bak`) | Language, theme, account type, offline username, approved Java installations, simultaneous download limit, custom background (`background.<extension>`), acceptance of the Terms (version and date) and, if the User configures it, the encrypted CurseForge key |
| Microsoft accounts | `accounts.dat` | Accounts and session tokens, encrypted (clause 3.3). They do not contain the account password |
| Encryption key (Linux only, without a keyring) | `.kindyr-keys/master.key` | Key used to encrypt the accounts and the CurseForge key when the system does not provide a keyring (clause 3.3) |
| Instances | `instances/<id>/instance.json` (and its copy `instance.json.bak`) and the other files of each instance | Minecraft version, loader, settings and files of the instance |
| Updater history | `update-history.json` | Versions of Kindyr that have run on the device |
| Play history | `stats/sessions.jsonl` | For each game: account, start and end, instance, Minecraft version, loader, active mods, and the worlds and servers played on. It is stored only on the User's computer and can be erased by deleting the file |
| Cache and runtime environment | `cache/`, `runtime/` | Temporary files and downloaded Java versions |
| Logs | `instances/<id>/launcher-logs/`, Minecraft logs and `bridge.log` | Technical diagnostic information (clause 3.5) |
| Set-aside copies | `*.corrupt-<timestamp>` | Damaged or unreadable files that Kindyr sets aside without deleting them, so that they can be recovered manually |

3.3. Accounts. Kindyr does not receive or store the Microsoft account password. Tokens are stored encrypted:

- On Windows, with DPAPI, the data protection mechanism of the Windows user account, so they can only be decrypted in that Windows account.
- On Linux, with AES-256-GCM. The encryption key is stored in the system keyring (Secret Service, such as GNOME Keyring or KWallet) under the name "KindyrLauncher". If no keyring is available, the key is stored in the `.kindyr-keys/master.key` file in the data folder, accessible only to the system user; in that case, protection depends solely on the file system permissions.

If the accounts file is damaged or cannot be decrypted, Kindyr sets it aside without deleting it as `accounts.dat.corrupt-<timestamp>`, starts without an online session and allows offline accounts to continue to be used. The launcher interface has no access to the tokens.

3.4. CurseForge key. If the User configures their own key, it is stored encrypted inside `settings.json`, using the same mechanism as the account tokens (clause 3.3). If the User does not configure one, Kindyr uses a key included in the application, stored in obfuscated form, which is decrypted only in memory when needed and is not written to disk. Obfuscation is not a secrecy protection: the method is public in the source code, so the included key must be considered non-secret.

3.5. Logs. Depending on the operation performed, logs may include usernames, local paths, server addresses, JVM arguments or other diagnostic information. They are saved in the `launcher-logs/` folder of each instance and in `bridge.log`, are stored only on the User's device, and Kindyr does not automatically send them to Loryq. If the User voluntarily decides to send them in order to receive support, Loryq may process them for the sole purpose of answering the enquiry, will keep them only for as long as necessary for that purpose and will delete them at the User's request sent to KindyrSupport@gmail.com. Users are advised to remove personal data from logs before sharing them.

## 4. Third-Party Services

4.1. Depending on the features used, Kindyr communicates directly with the services in the table. The skin preview library is included in Kindyr and does not require an external connection.

| Service or provider | Purpose | Information that may be involved |
| --- | --- | --- |
| Microsoft, Xbox and Minecraft | Sign-in, authentication, profiles, versions and skins | Authentication tokens and account, profile or skin information needed for the operation |
| Mojang | Game resources and profile lookup by name | Information identifying the requested resources; the username looked up |
| Modrinth | Searching, retrieving and downloading content; identifying installed mods | Search terms, content identifiers and request information; to identify mods, the SHA-512 hash of the local files |
| CurseForge | Searching, retrieving and downloading content | Search terms, content identifiers and request information; the API key is sent only to the CurseForge API |
| Adoptium and the download host indicated in its response | Java distributions | Java version, architecture and operating system |
| Fabric, Quilt, Forge and NeoForge | Loader repositories | Information needed to obtain loader versions and files |
| GitHub | Checking for and downloading updates, including the manual check from Settings | Update requests and information identifying the requested version or files |
| Hosts of libraries and files indicated by the version or loader metadata, and by `.mrpack` modpacks | Downloading libraries and modpack files | Identifier of the requested file |
| mc-heads.net | Avatars, skin preview and skin download | Account identifier (UUID), included in the request address |
| Websites chosen by a project's author | Images in the descriptions of Modrinth and CurseForge projects (clause 6.5 of the Terms) | The technical connection information (clause 4.2) |
| Discord | Presence (optional, enabled by default and configurable in Settings) | That the User is using Kindyr and what they are playing; Kindyr communicates locally with the Discord client, which may show it on the User's profile according to their account's privacy settings, and Discord handles it in accordance with its own policies |

4.2. These services receive the usual technical information of a network connection, such as the IP address and user agent. Depending on the feature used, they may also receive search queries, identifiers of the requested content, authentication tokens, account or profile data, skin data or other information needed for the requested operation.

4.3. Kindyr does not send this information to its own servers. Each service receives it directly from the launcher and handles it in accordance with its own terms and privacy policies, which Users are advised to read.

4.4. When the User joins a Minecraft server, that server receives their username and IP address, and installed mods may establish their own connections. These circumstances are beyond Kindyr's control.

4.5. Kindyr automatically queries GitHub when it starts and every 30 minutes to check for updates, so GitHub may learn the User's IP address during those queries. Downloading each update requires the User's confirmation. A downloaded update is installed when Kindyr is closed, in accordance with clause 10.3 of the Terms of Use.

4.6. The website https://kindyrlauncher.pages.dev/ is hosted on Cloudflare Pages, which may log visits according to its own policy. The website detects the visitor's language and region from their browser settings (preferred language and time zone), within the visitor's own browser and without its own tracking, in order to display itself automatically in their language, and loads fonts from Google Fonts, so Google may learn the visitor's IP address.

4.7. Third-Party Services may process information on servers located outside Uruguay. Communications with them are established directly from the User's device and Loryq does not operate its own servers for that purpose; each service handles them in accordance with its own policies.

## 5. Purpose of processing

5.1. Information stored locally is used exclusively for the operation of Kindyr: signing in, managing instances, downloading content and remembering settings.

5.2. Loryq does not use the information for advertising or profiling purposes, and does not sell or share it.

## 6. Minors

6.1. Kindyr is not directed at children under 13 and Loryq does not knowingly collect information from them on its own servers. When features involving communications with Third-Party Services are used, those services may process information in accordance with their own policies.

6.2. Persons under 18 must use Kindyr with the authorization of their mother, father or guardian, in accordance with the Terms of Use.

## 7. User rights and data deletion

7.1. Since Loryq does not receive the User's information on its own servers, the User retains direct control over their data from their device:

- Accounts can be removed from the launcher.
- Uninstalling Kindyr does not automatically delete the User's data, in order to avoid losing instances. To delete them completely, the application must be closed and the data folder indicated in clause 3.1 deleted, together with, if it exists, the folder of the previous version (`%APPDATA%\KindyrLauncher`). Account tokens are in `accounts.dat`, inside that folder, so deleting it also deletes them. On Windows, Kindyr does not store a key of its own in the credential store: DPAPI uses the user account key, which is managed by the operating system. On Linux, the encryption key may remain in the system keyring under the name "KindyrLauncher", without the encrypted data, and can be deleted from the keyring manager.
- Rights regarding information held by Third-Party Services must be exercised directly with them, without prejudice to requests concerning information for whose processing Loryq is responsible (clause 7.3).

7.2. In Uruguay, Law No. 18,331 on the Protection of Personal Data recognizes the rights of access, rectification, updating, inclusion and deletion, without prejudice to the right to apply to the Personal Data Regulatory and Control Unit (URCDP). Users residing in the European Union or in other jurisdictions may have equivalent rights.

7.3. Any enquiry about exercising these rights, including the deletion of information voluntarily sent to support, may be sent to KindyrSupport@gmail.com.

## 8. Security

8.1. Account tokens are stored encrypted, in accordance with clause 3.3, and are not exposed to the launcher interface.

8.2. No software is infallible. Users are advised to keep their device up to date, not to share configuration files and to report any security issue in accordance with the Terms of Use. If Loryq becomes aware of a security breach affecting personal data, it will handle it and make the notifications required by applicable regulations.

## 9. Changes

9.1. Loryq may update this Policy. The new version will be published in the official repository and, when the change is substantial, for example if Kindyr began collecting information on its own servers, it will also be communicated on the website and, whenever technically possible, within the application, at least 15 days before it takes effect.

## 10. Acceptance

10.1. This Policy is an informational notice about data processing. Acceptance of the Terms of Use does not in itself constitute consent to processing that requires specific consent.

**Kindyr Launcher** · Loryq (iDontrixss) · Uruguay · Beta version 0.3
