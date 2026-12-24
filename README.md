<h1 align="center">j2n</h1>
<p align="center">
  Java Bytecode to Native JNI Compiler — Written in Rust
</p>

j2n is a Rust-based tool designed to transform compiled Java `.jar` archives into native JNI code and shared libraries, with optional obfuscation capabilities.

> [!NOTE]
> Precompiled binaries are available in the [Releases](https://github.com/slate213/j2n/releases).

## Features

- [ ] `.jar` archive support
- [ ] Java bytecode parsing
- [ ] JNI code generation
- [ ] Native shared library generation
- [ ] Java method transformation
- [ ] Native obfuscation
- [ ] Cross-platform compilation

## How It Works

j2n aims to transform Java bytecode into native implementations through JNI. The generated native code is then compiled into platform-specific shared libraries.

## Built With

| Technology | Purpose |
|:---|:---|
| **Rust** | Core implementation |
| **JNI** | Java Native Interface |
| **Java Bytecode** | Input format |

## Project Status

> [!WARNING]
> **Early Development**
>
> j2n is currently in its initial development stage. Features and functionality are subject to change.

## Development

> [!NOTE]
> j2n is primarily developed with the assistance of Large Language Models (LLMs).

## License

See the [LICENSE](https://github.com/slate213/j2n/blob/main/LICENSE) file.
