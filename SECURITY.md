# Security policy

Laghu is pre-1.0 software. Security fixes are made on the current main branch and in the next release. Older releases do not receive separate security backports.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability that could expose user data, bypass a permission or capability check, escape a declared budget in a harmful way, corrupt persisted state, or execute unintended code.

Use GitHub private vulnerability reporting for this repository if it is available. Include the Laghu version, a minimal `.laghu` program or generated-code excerpt, the Android version and device when relevant, and the smallest reproduction you have.

If private reporting is unavailable, open a public issue that says only that you have a security report and asks for a private channel. Do not include exploit details in that issue.

## Scope

Reports about the compiler, generated native code, generated Kotlin host, state serialization and migration, permission and capability checks, facade seams, hot reload, signing identity, and vendored dependency handling are in scope.

Third-party components keep their own security processes. GeckoView is the largest example. A Laghu issue is still useful when the defect is in how Laghu declares, pins, or calls the component.
