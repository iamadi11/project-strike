# ADR-0012: Free and open-source toolchain only

- Status: Accepted (owner requirement: "everything should be free to develop")
- Date: 2026-12-01

## Decision
Every tool, library, asset and service needed to **develop and test** must be free. Allowed licenses for shipped code
and assets: MIT, Apache-2.0, BSD, Zlib, MPL-2.0, ISC, Unicode, CC0, CC-BY (with attribution file), OFL (fonts).
Not allowed without an ADR: GPL/AGPL code linked into the game, CC-BY-NC/ND, "free for non-commercial use",
region-restricted licenses (e.g. some AI model licenses), paid plugins/services.
Tools that are GPL (Blender, Krita, GIMP, Audacity) are fine because they are not shipped.
Enforced by `cargo-deny` (code) and `docs/ASSET_PROVENANCE.md` + `just validate-assets` (assets).

## Unavoidable costs (publishing, not development)
Apple Developer Program US$99/yr (only to publish/TestFlight; on-device testing works with a free Apple ID with
short-lived provisioning) and Google Play US$25 one-time. Claude usage is the owner's existing subscription.

## Consequences
CI should run on a **public** GitHub repo (standard runners free) or within the private-repo free minutes; iOS builds
on the owner's Mac as a self-hosted runner. Device farm limited to Firebase Test Lab free quota until revenue exists.
