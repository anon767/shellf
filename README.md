# Shellf - AI Shell Assistant

An intelligent shell assistant that provides contextual AI help when commands fail or when you need guidance.

## Features

- **Tool Risk Assessor** - Color-coded safety levels for suggested commands
- **Privacy Filter** - Automatically filters sensitive data before sending to AI
- **Command Piping** - Analyze any command output with `command 2>&1 | shellf`
- **Session Memory** - Remembers command history for better context
- **Multiple AI Providers** - AWS Bedrock, OpenAI, Anthropic, or local models
- **Shell Integration** - Works with Zsh and Bash

## Quick Demo

```bash
# Your command fails
$ docker run -p 80:8080 myapp
docker: Error response from daemon: driver failed programming external connectivity

# Ask for help
$ shellf "fix this docker error"

shellf@bedrock > The error indicates port 80 is already in use. Solutions:

Suggested commands:
1. docker run -p 8080:8080 myapp (Safe)
2. sudo lsof -i :80 (Safe)  
3. docker run -p 3000:8080 myapp (Safe)
```

## Installation

### From Source
```bash
git clone https://github.com/anon767/shellf.git
cd shellf
cargo build --release
sudo cp target/release/shellf /usr/local/bin/
```

### Shell Integration

**Zsh (Recommended):**
```bash
echo 'source /path/to/shellf/shellf.plugin.zsh' >> ~/.zshrc
source ~/.zshrc
```

**Bash:**
```bash
echo 'source /path/to/shellf/shellf.plugin.bash' >> ~/.bashrc
source ~/.bashrc
```

## Usage

### Basic Commands
```bash
shellf "how do I compress a folder?"
shellf "fix npm permissions error"
```

### Pipe Command Output
```bash
make 2>&1 | shellf "compilation failed"
docker logs container 2>&1 | shellf "what's wrong?"
```

### Configuration
```bash
# Set up AI provider (choose one)
export OPENAI_API_KEY="your-key"
export ANTHROPIC_API_KEY="your-key"
aws configure  # for AWS Bedrock

# Copy example config
cp config.example.toml ~/.shellf/config.toml
```