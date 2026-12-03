# Contributing to Falcon

Thank you for your interest in Falcon. This guide explains what the project accepts and how to propose a change. Read it before you write code. A pull request that breaks these rules is closed, even when its code is good.

## Project Scope

Falcon is an open-source asset manager in Rust, and its target is feature parity with Eagle 4.0.0. Three files define what belongs in the project:

- [PARITY.md](PARITY.md): every Eagle feature, with the status of each one in Falcon.
- [FORMATS.md](FORMATS.md): every file format that Falcon handles.
- [ROADMAP.md](ROADMAP.md): what is done, what is left and what comes later.

A change is in scope when it does one of these:

- It fixes a bug.
- It closes a gap that one of these files lists.
- It makes an existing feature faster or more reliable.

Every other feature is a proposal. It needs the maintainer's agreement before work starts. Each merged feature is code that the maintainer keeps working in every release. Thus the answer to a useful idea can still be no.

## Proposals Before Code

- **Bug fixes:** open a pull request directly. Describe how to reproduce the bug, and link the issue if one exists.
- **New features and behavior changes:** open an issue first. Describe the problem, who has it and the change that you propose. Start work only after the maintainer accepts the issue. A feature pull request without an accepted issue is closed.
- **Large features:** agree on a plan in the issue that splits the work into small pull requests.
- **New languages:** open an issue first. A language is accepted when a contributor commits to keeping it complete as the interface changes.

## Pull Request Size

One pull request does one thing. Keep it under about 1,000 changed lines. Lockfiles, translation files and generated files do not count. Split larger work into steps. Each step must build, pass the tests and leave the app in a working state. A pull request with many thousands of lines is closed, with a request to split it.

The workspace is formatted with `rustfmt`, and CI rejects unformatted code. If your branch started before the workspace was formatted, run `cargo fmt --all` on it before you rebase onto `main`. Most conflicts then go away.

## Requirements

Do these steps before you ask for a review:

1. Run `cargo fmt --all`.
2. Make sure that `cargo clippy --workspace --all-targets -- -D warnings` passes.
3. Make sure that `cargo test --workspace` passes.
4. Make sure that CI passes on macOS, Windows and Linux.
5. Test the change in the app. Describe how you tested it. For a visible change, add screenshots or a short video.
6. Add tests only for behavior that a person relies on. Add a regression test when a bug can return silently and lose data or show wrong data.
7. Update PARITY.md, FORMATS.md or the documentation when a status or a behavior changes.

Do not add a dependency, network access, telemetry or a background service unless the issue for the change agrees to it.

## Automated Review

CodeRabbit reviews every pull request automatically. Fix or answer each Major or Critical finding before you ask for a maintainer review. If you disagree with a finding, give a short reason in its thread.

## Areas With Extra Review

Changes in these areas get a slower and stricter review. Each one needs a test that shows the failure case:

- **File operations:** code that moves, renames, overwrites or deletes user files, including library moves across volumes.
- **Local services:** the local HTTP API, the MCP server and the browser extension routes. Read [SECURITY.md](SECURITY.md) first.
- **Untrusted files:** decoders must check size limits before they allocate memory, and they must limit compressed input.
- **The UI thread:** long work, such as a walk of a large folder or a slow volume, must not block the interface.

## AI-Assisted Contributions

You may use AI tools. You are responsible for each line that you submit. You must understand the change, test it in the app and answer review questions yourself. A generated pull request follows the same rules for scope, issues and size.

## Declined Contributions

The maintainer declines these contributions:

- Features outside the scope files without an accepted issue.
- Pull requests that combine unrelated changes.
- Large rewrites or new subsystems that the maintainer did not plan.
- Changes that send data off the machine without an explicit user setting.

A declined pull request is closed with a short reason. Out-of-scope work can return after an issue discussion.

## Security Issues

Do not report a vulnerability in a public issue or pull request. Follow [SECURITY.md](SECURITY.md).

## License

Falcon is dual licensed under MIT or Apache-2.0, as the [README](README.md#license) states. Unless you explicitly state otherwise, each contribution that you submit is dual licensed in the same way, without additional terms or conditions.
