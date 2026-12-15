# ADR-0008: Mobile Application Dependencies and SDK Range

- **Status**: Accepted
- **Date**: 2026-12-15
- **Scope**: Flutter application's package manifest, SDK constraints, and direct dependencies

## Context

The mobile package was introduced with the initial three-component CI setup. [`mobile/pubspec.yaml`](../../mobile/pubspec.yaml) identifies the Flutter application, declares the supported Dart SDK range, and lists its runtime and development dependencies.

## Decision

Keep the mobile application as the unpublished Flutter package `app`, version `0.1.0+1`. Support Dart SDK versions `>=3.3.0 <4.0.0` and use Flutter's Material support.

Use the declared `http` and `listen` packages as runtime dependencies. Use Flutter's SDK-provided `flutter_test` and the `flutter_lints` package for testing and linting. The manifest and the package lockfile remain authoritative for dependency constraints and resolved versions.

## Rationale

- Flutter is the Android application technology selected in [ADR-0003](0003-use-flutter-for-android.md).
- The declared SDK range constrains the supported Dart toolchain to the current major version.
- Keeping the package unpublished matches the client application's role in this repository.

## Alternatives Considered

| Alternative | Why not |
| ----------- | ------- |
| Publish the package as a reusable library | The manifest declares an application package and sets `publish_to: none`. |
| Depend on a separate HTTP client framework | The current manifest directly declares `http`; a replacement should be evaluated when requirements change. |

## Consequences

### Positive

- Flutter, SDK compatibility, runtime dependencies, and test/lint dependencies are explicit in one manifest.
- The package is not accidentally published to the public package registry.

### Costs and Risks

- SDK and package upgrades must remain compatible with the declared Dart range and Flutter toolchain.
- Dependency constraints do not alone guarantee reproducible resolution; retain and review the package lockfile.

## Follow-up Decisions and Validation

Keep SDK constraints and dependency declarations in `pubspec.yaml`. Run the Flutter test and analysis commands when changing runtime dependencies or the supported SDK range.

## References

- [ADR-0003: Flutter Android application](0003-use-flutter-for-android.md)
- [Mobile package manifest](../../mobile/pubspec.yaml)