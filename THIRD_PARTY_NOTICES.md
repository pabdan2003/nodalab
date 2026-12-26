# Third-party notices

[Español](THIRD_PARTY_NOTICES.es.md)

[LICENSE](LICENSE) covers NODALAB's original code. Third-party dependencies and assets carry their own notices.

- [License and attribution guide](desktop/LICENSES.md) · [Español](desktop/LICENCIAS.md)
- [Notice texts and source provenance](desktop/notices/PROVENANCE.md) · [Español](desktop/notices/PROVENANCE.es.md)
- [Checked-in notice files](desktop/notices/)
- [Historical macOS arm64 dependency inventory](desktop/notices/macOS-arm64.inventory.json)

Each macOS build generates its own inventory and dependency notice files. Find them in `NODALAB.app/Contents/Resources/Licenses/`. Start with `inventory.json` for the dependency list and the versioned folders for the notice texts. The [packaging script](scripts/package_rust_notices.py) gathers these files for the selected build.

## Notice completion in 0.1.11

The [0.1.11 release](https://github.com/pabdan2003/nodalab/releases/tag/v0.1.11) includes the full notice texts for read-fonts 0.22.7 and faer 0.24.4 in its macOS source and licenses ZIP. The macOS Apple Silicon and Linux release build scripts use [the same notice supplement](scripts/release-notices/) and record its source URLs and hashes in the generated inventory.
