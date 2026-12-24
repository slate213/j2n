# j2n

**Java bytecode to native JNI compiler written in Rust.**

j2n is a Rust-based tool that converts compiled Java `.jar` archives into native JNI code and shared libraries.

The goal is to provide a native Java code transformation tool with optional obfuscation capabilities.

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

j2n aims to transform Java bytecode into native implementations using JNI. The generated code is then compiled into platform-specific shared libraries.

## Built With

- **Rust** – Core implementation
- **JNI** – Java Native Interface
- **Java Bytecode** – Input format

> [!NOTE]
> j2n is primarily developed with the assistance of Large Language Models (LLMs).

## Project Status

**Early Development**

j2n is currently in its initial development stage. Features and functionality are subject to change.

## License

[LICENSE](https://github.com/slate213/j2n/blob/main/LICENSE)
