# decruft CLI

Open-source, MIT-licensed Rust CLI for [decruft.io](https://decruft.io) — preview what files get audited, scan for leaked credentials locally before anything leaves your machine, count production LOC, and run codebase bloat audits.

## Install

### macOS & Linux
```sh
curl -fsSL https://decruft.io/install.sh | sh
```

### Windows (PowerShell)
```powershell
irm https://decruft.io/install.ps1 | iex
```

### From source (Cargo)
```sh
cargo install --git https://github.com/nicely-wrong/decruft-cli --tag v0.1.0 decruft
```

## Quickstart

```sh
# 1. Inspect every file that would be included & flag possible secrets (100% offline)
decruft preview

# 2. Authenticate with your decruft.io API key
decruft auth login --server https://decruft.io

# 3. Count production LOC and estimate credit cost
decruft check

# 4. Upload selected source files and start an audit
decruft scan -e standard
```

## Privacy & File Selection

- Only **Git-tracked text files** are included by default (binary/media files, `.git/`, build output, lockfiles, and `.env*` files are skipped).
- Add custom exclusions in a `.decruftignore` file (standard gitignore syntax) or via `-x PATTERN`.
- `decruft preview` runs completely offline and flags potential secrets before upload without printing raw values.

## Building Locally

```sh
cargo build --release -p decruft
```

## License

MIT
