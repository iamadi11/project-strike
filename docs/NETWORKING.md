# Networking — Project Strike

Extends `docs/ARCHITECTURE.md` §4–5. Library: **lightyear** (provisional until Spike B, ADR-0003) over UDP, LAN discovery via `mdns-sd`.
Only `strike-net` touches the network, so swapping the library is contained.

## 1. Modes

v1: **Solo** (in-process server), **LAN phone host**, **LAN PC host**. Post-v1: relay-hosted and dedicated.
All modes share the same server simulation and protocol.

## 2. LAN discovery

| Method | Use | Notes |
|---|---|---|
| mDNS / DNS-SD (Bonjour) `_strike._udp` | Primary | iOS: requires `NSLocalNetworkUsageDescription` and `NSBonjourServices` in Info.plist |
| UDP broadcast on a fixed port | Fallback (Android, PC) | iOS multicast/broadcast needs the multicast entitlement — **don't depend on it** |
| Manual IP:port entry + QR code | Always available | QR shown on host lobby screen |
| Phone hotspot guidance | When no router or client isolation | In-app help |

Platform facts checked 2026-12-01 (sources below; re-check when targets change):
- **iOS:** `NSLocalNetworkUsageDescription` plus `NSBonjourServices` = `["_strike._udp"]` are in `Info.plist`.
  Unicast UDP needs nothing more. Raw UDP **multicast/broadcast** sockets on iOS require the
  `com.apple.developer.networking.multicast` entitlement (granted by Apple on request). Bonjour for a declared
  service type through the system APIs (Network framework / dnssd) does not. **So on iOS, discovery must use
  Apple's Bonjour APIs, not a raw-socket mDNS implementation such as `mdns-sd`.** `mdns-sd` stays fine for
  Android and PC. ([TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy),
  [NSBonjourServices](https://developer.apple.com/documentation/bundleresources/information-property-list/nsbonjourservices))
- **Android:** while targetSdk ≤ 36, `INTERNET` implicitly grants local-network access. Don't declare
  `ACCESS_LOCAL_NETWORK` yet. From targetSdk 37 (Android 17), local network is blocked by default: either use the
  NSD system picker (`DiscoveryRequest.FLAG_SHOW_PICKER`) or declare and request `ACCESS_LOCAL_NETWORK` at runtime.
  mDNS on Android needs a `WifiManager.MulticastLock` (`CHANGE_WIFI_MULTICAST_STATE`), held only while browsing.
  ([local network permission](https://developer.android.com/privacy-and-security/local-network-permission),
  [MulticastLock](https://developer.android.com/reference/android/net/wifi/WifiManager.MulticastLock))

Platform notes to verify in Spike B (re-check current docs at the time):
- Android 17 (API 37) enforces local-network permission for apps targeting it; request it with clear rationale.
- Routers with **client isolation** block device-to-device traffic: detect (discovery works on host only / connect
  timeout pattern) and explain.

## 3. Join handshake

```
Client → Host: Hello { protocolVersion, appVersion, gameplayDataVersion, contentHashes[mapId], playerProfile(guest) }
Host  → Client: Accept { matchId, tick, assignedPlayerId, snapshot }  |  Reject { reason, requiredContent?, requiredVersion? }
```

Rejections have user-facing reasons: version mismatch ("Host is on 1.2, you're on 1.1 — update both"),
missing content ("Download Desert Pack (180 MB) to join"), room full, wrong password, banned (online only).

## 4. Simulation & replication

| Aspect | v1 choice |
|---|---|
| Authority | Host/server authoritative for movement validation, hits, damage, score, match state |
| Tick | 30 Hz server; snapshots 20–30 Hz (tune by bandwidth tests) |
| Local player | Client prediction + reconciliation, correction smoothing |
| Remote players | Interpolation, ~100 ms buffer |
| Shooting | Client sends fire input with view tick; server lag-compensates (rewind cap ~200 ms) |
| Channels | Unreliable sequenced for input/snapshots; reliable ordered for match events/chat presets |
| Bandwidth budget | ≤ 64 kbps per client down at 8 players (to validate) |
| Host disconnect | Match ends with results so far; no host migration in v1 |
| Client disconnect | 60 s reconnect window by player token; slot held |

## 5. Security posture

- LAN host is a player: it **can** cheat. LAN is "friends mode"; competitive/ranked play only on dedicated servers
  (post-v1).
- Server validates every input: rate limits, speed/teleport checks, fire-rate checks, line-of-sight for hits.
- Malformed, oversized, replayed (sequence/nonce) or out-of-order packets are dropped and counted, never crash the
  host (G5.protocol-fuzz).
- No secrets in the client. Online (post-v1) uses short-lived session tickets validated by servers.

## 6. Tests (StrikeTestLab)

See `docs/TESTING.md`. Mandatory network scenarios (G3.netsim): 0/50/100/150 ms latency, 2%/5% loss, 100 ms jitter,
client disconnect/reconnect, host quit, full room, version mismatch, content mismatch, invalid packets.
Simulated clients must use the real protocol over real sockets (loopback), never direct method calls.
