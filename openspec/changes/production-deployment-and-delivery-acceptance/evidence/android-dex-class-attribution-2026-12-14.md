# Android DEX class-name attribution — 2026-12-14

This is a partial Android package-composition check for the current local Debug APKs and unsigned Release APKs. The four detailed reports bind each APK SHA-256 and DEX member hash to exact class descriptors; the shared [Gradle runtime inventory](android-gradle-runtime-dependencies-2026-12-14.json) binds the selected AAR/JAR artifact hashes and Android build/lock inputs.

| APK | SHA-256 | DEX classes | Gradle class-name matches | Project compiler-output matches | Unattributed | Ambiguous | Gradle components matched |
|---|---|---:|---:|---:|---:|---:|---:|
| Controller Debug | `8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613` | 17,869 | 12,032 | 200 | 5,637 | 0 | 63 |
| Agent Debug | `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719` | 17,680 | 12,032 | 203 | 5,445 | 0 | 63 |
| Controller Release unsigned | `23f0df73662dbe75cb1493fa7fa02f386b19dee6736da466ebedcb40c1925d86` | 17,090 | 12,032 | 200 | 4,858 | 0 | 63 |
| Agent Release unsigned | `a1f4ced9636cb97ff9036884b66e8f6c70cb655b7acb8595f94160269abfc929` | 17,094 | 12,032 | 203 | 4,859 | 0 | 63 |

All 85/85 AAR/JAR files selected for each release runtime configuration were found in the local Gradle cache and matched the inventory's size and SHA-256. A further 200 Controller and 203 Agent DEX classes matched exact names in the corresponding local Kotlin/Javac compiler outputs; these records include each `.class` SHA-256 and its safe `SourceFile` basename. No ambiguous DEX class-name match was assigned. Classes without a unique exact `.class` entry name remain unattributed; the report does not infer that they are app code or compiler-generated.

The reports are [controller Debug](android-controller-debug-dex-class-attribution-2026-12-14.json), [agent Debug](android-agent-debug-dex-class-attribution-2026-12-14.json), [controller unsigned Release](android-controller-release-dex-class-attribution-2026-12-14.json), and [agent unsigned Release](android-agent-release-dex-class-attribution-2026-12-14.json). `tools/map_android_dex_classes.py` records tool SHA-256 `f300c17828c3b08b0f3a7fc55477653cba397a3570accba8316a735321f468ea`; eleven focused parser/archive/compiler-output security tests pass.

Attribution is by DEX class descriptor versus a class-file entry name inside a hash-verified Gradle AAR/JAR or local Kotlin/Javac output; `SourceFile` contributes only a basename. It does **not** compare DEX bytecode to `.class` bytes, map source lines, establish the Gradle cache's original download provenance, cover Android framework/SDK or Gradle plugins, resolve the unattributed classes, verify license approval, or establish a complete APK SBOM. The Release APKs here are unsigned; the signed Release package path now emits corresponding reports but was not run against a release signing identity in this evidence round. This work does not close production task 5.2 or prove installation, upgrade, or device runtime behavior.
