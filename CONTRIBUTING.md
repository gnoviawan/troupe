# Contributing to Troupe

Thank you for your interest in contributing to Troupe! This document provides guidelines and instructions for contributing.

## Code of Conduct

By participating in this project, you agree to maintain a respectful and inclusive environment for everyone.

## How to Contribute

### Reporting Bugs

Before submitting a bug report:

1. Check the [existing issues](https://github.com/gnoviawan/troupe/issues) to avoid duplicates
2. Use the latest version to see if the bug still exists

When submitting a bug report, include:

- A clear, descriptive title
- Steps to reproduce the issue
- Expected behavior vs actual behavior
- Your environment (OS, Troupe version, install method)
- Screenshots if applicable
- Error messages or logs

### Suggesting Features

Feature requests are welcome! Please:

1. Check existing issues for similar suggestions
2. Provide a clear use case
3. Explain why this feature would benefit users

### Pull Requests

#### Getting Started

1. Fork the repository
2. Clone your fork:
   ```bash
   git clone https://github.com/YOUR_USERNAME/troupe.git
   cd troupe
   ```
3. Install dependencies:
   ```bash
   bun install
   ```
4. Create a feature branch from `dev`, the default branch:
   ```bash
   git checkout dev
   git checkout -b feature/your-feature-name
   ```

#### Development Workflow

1. Before making architectural or implementation changes, read `AGENTS.md` for the repository's current policies, boundaries, and known pitfalls.
2. Make your changes. A new feature or user-visible change goes into both the React client and the Rune client (see [Moving to Rune](#moving-to-rune))
3. Run tests:
   ```bash
   bun run test
   ```
4. Run type checking:
   ```bash
   bun run typecheck
   ```
5. Run linting:
   ```bash
   bun run lint
   ```
6. Test the app manually:
   ```bash
   bun run dev
   ```
7. For UI changes, run the parity matrix on the surfaces you touched (see `tools/parity/README.md`):
   ```bash
   bun run parity:matrix --only <surface> --client rune-web --against react
   ```

#### Commit Guidelines

We follow conventional commit messages:

- `feat:` - New feature
- `fix:` - Bug fix
- `docs:` - Documentation changes
- `style:` - Code style changes (formatting, etc.)
- `refactor:` - Code refactoring
- `test:` - Adding or updating tests
- `chore:` - Maintenance tasks

Examples:

```
feat: add workspace export functionality
fix: terminal not resizing correctly on window resize
docs: update installation instructions
```

#### Submitting Your PR

1. Push your branch:
   ```bash
   git push origin feature/your-feature-name
   ```
2. Open a Pull Request on GitHub against the `dev` branch. Search open and closed PRs first, and keep the PR to one problem and 50 changed files or fewer
3. Fill in the PR template with:
   - Description of changes
   - Related issue (if any)
   - A `Proof` section (see [Proof, not approval](#proof-not-approval))
   - Screenshots of both clients (for UI changes)
   - Testing steps

### Moving to Rune

Troupe is moving to Rune. The Rust client in `apps/rune/` replaces the React renderer and the Tauri shell, and Tauri will be removed. `troupe-server` stays. Until Tauri is gone, both clients ship:

- Every new feature ships in the Rune client with 1:1 parity: the same states, copy, layout, shortcuts, and empty, loading and error states. If Rune lacks the screen the feature lives in, port that screen first in the same PR stack.
- Do not add Tauri-only capabilities. New host behavior goes behind a `troupe-server` route, because Rune reaches the host only through `troupe-server`.
- Tauri-specific code gets bug fixes only.

The full rules are in the "Rune migration" section of [AGENTS.md](AGENTS.md).

### Proof, not approval

Agents and LLM contributors may open and merge PRs without a human approving the diff first. The PR's `Proof` section replaces that approval, and the same rule applies to human contributors. Proof means:

- Evidence for every behavior claim, taken from this branch: the command and its output, or a screenshot or recording of the real app. "It compiles" and "tests should pass" are not proof.
- Each claim labeled measured, inferred, or guess.
- Bug fixes show the failure before the fix and the same check passing after.
- UI changes show the React and Rune clients and the parity matrix result.
- Checks you did not run are named, with the reason.
- Long or multi-phase work attaches a decision trail: what was decided, why, and a pointer to the evidence.

A PR merges once required CI checks pass, review findings are fixed or rebutted, and the proof is complete. Releases, deploys, signing keys, and force-pushes to shared branches still need a maintainer. The full rules are in the "Proof of work" section of [AGENTS.md](AGENTS.md).

### Code Style

- Use TypeScript in `src/` and Rust in `src-tauri/`, `crates/` and `apps/rune/`
- A feature or UI change goes into both the React client and the Rune client with 1:1 parity. See [Moving to Rune](#moving-to-rune)
- Follow the existing code patterns
- Keep components focused and single-purpose
- Use meaningful variable and function names
- Add comments only when the logic isn't self-evident

### Project Structure

```
src/
├── renderer/       # React frontend
│   ├── components/ # UI components
│   ├── hooks/      # Custom hooks
│   ├── pages/      # Page components
│   └── stores/     # Zustand stores
├── shared/         # Shared types
src-tauri/          # troupe-server, shared Rust services, and the Tauri shell (to be removed)
crates/
└── troupe-protocol/ # Socket message types shared by src-tauri and apps/rune
apps/rune/          # Rust client on Rune, replacing the React renderer and the Tauri shell
tools/parity/       # Store vectors the Rune model replays
docs/rune/          # Rune decisions and design notes
```

### Testing

- Write tests for new functionality
- Ensure existing tests pass before submitting
- Place test files next to the code they test (e.g., `component.tsx` and `component.test.tsx`)

### Documentation

- Update README.md if you add new features
- Add JSDoc comments for public APIs
- Update type definitions as needed

## Development Setup

### Prerequisites

- Bun 1.3+
- Git

### Running Locally

> **Prerequisite:** Before running `bun run dev`, install the Rust toolchain (`rustup`, `rustc`, and `cargo`) plus any platform-specific Tauri dependencies listed in the README [Prerequisites](README.md#prerequisites) section.

```bash
# Install dependencies
bun install

# Start the Tauri app in development mode
bun run dev

# Run tests
bun run test

# Build for production
bun run build
```

### Platform Builds

> **Prerequisite:** Platform-specific Tauri builds require the Rust toolchain, the required compilation targets, and the OS dependencies documented in the README [Prerequisites](README.md#prerequisites) section.

```bash
bun run build:tauri:win        # Windows (x64)
bun run build:tauri:mac-arm    # macOS (Apple Silicon)
bun run build:tauri:mac-x64    # macOS (Intel)
bun run build:tauri:linux      # Linux (x64)
```

## Release Management (Maintainers Only)

### Creating a Release

Releases are automated via GitHub Actions when a version tag is pushed:

1. Ensure version numbers match in `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`
2. Push a version tag, using the release version from step 1 in place of `X.Y.Z` (for example `0.7.1`; the release workflow rejects any tag that is not `v` plus a numeric version): `git tag vX.Y.Z && git push origin vX.Y.Z`
3. CI will build, sign, and publish a draft release
4. Verify the release assets include `.sig` files and `latest.json`
5. Publish the draft release

### Signing Key Management

Update signing is secured with a minisign keypair. The public key is embedded in the app in the `pubkey` field of `src-tauri/tauri.conf.json`, and the private key is stored in the GitHub secret `TAURI_SIGNING_PRIVATE_KEY`.

**Important**: If you need to rotate signing keys, coordinate with the other maintainers first (see "Operational Risks and Release Checklist" in [docs/deployment-guide.md](docs/deployment-guide.md#operational-risks-and-release-checklist)). The key rotation must ship the new public key in a release signed with the old key BEFORE rotating the private key in CI, otherwise existing users will fail to verify future updates.

Current key ID: `6E47FAD95783D992`

## Questions?

Feel free to open an issue for any questions or concerns.

Thank you for contributing!
