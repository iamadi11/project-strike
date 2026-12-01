# assets/

Runtime assets bundled into builds: `.glb` (glTF 2.0), KTX2 textures, audio, and gameplay data in `data/*.ron`.
Binary formats are stored in Git LFS (`.gitattributes`). Every shipped asset must be listed in
`docs/ASSET_PROVENANCE.md`. Android (Gradle) and iOS (Xcode) package this folder as-is.
