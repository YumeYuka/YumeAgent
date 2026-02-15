## YumeAgent

A custom model implementation written in Rust for JetBrains AI, built on top of Copilot CLI and exposing a custom OpenAI-compatible endpoint.

### Usage

```bash
run ./YumeAgent.exe
```

In JetBrains AI, select a custom model and choose an OpenAI-compatible endpoint.
Set the endpoint URL to:

```
http://localhost:4612/v1
```

Then select the corresponding model from the model dropdown menu.

### Implemented Features

* Chat support
* Git commit message generation
* Documentation comment generation
* Rename suggestions

### Not Supported

* Code completion
* Code context window support


## Build

### Requirements

* Rust (stable toolchain)
* Cargo

Install Rust from:

[https://rustup.rs](https://rustup.rs)

Verify installation:

```bash
rustc --version
cargo --version
```

---

### Build for Current Platform

Release build (recommended):

```bash
cargo build --release
```

Binary output:

```
target/release/YumeAgent
```

On Windows:

```
target/release/YumeAgent.exe
```

---

## Credits

* [https://github.com/github/copilot-sdk](https://github.com/github/copilot-sdk)
* [https://github.com/copilot-community-sdk/copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust)
