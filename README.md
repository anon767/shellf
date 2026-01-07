# 🤖 Shellf - Your AI Shell Companion

**Never get stuck in the terminal again.** Shellf is an intelligent shell assistant that watches your commands, learns from failures, and provides instant AI-powered help when things go wrong.

## ✨ What Makes Shellf Special

- � **Contewxtual AI Help** - Knows what you just ran and why it failed
- � ***Privacy-First** - Filters out sensitive data before sending to AI
- ⚡ **Instant Suggestions** - Get help without leaving your terminal
- 🎯 **Smart Risk Assessment** - Color-coded safety levels for suggested commands
- 🔄 **Multiple AI Providers** - AWS Bedrock, OpenAI, Anthropic, or local models
- 📊 **Session Memory** - Remembers your command history for better context

## 🚀 Quick Demo

```bash
# Your command fails
$ docker run -p 80:8080 myapp
docker: Error response from daemon: driver failed programming external connectivity

# Just ask for help
$ shellf "fix this docker error"

🤖 shellf@bedrock > The error indicates port 80 is already in use. Here are solutions:

🔧 Suggested commands:
1. docker run -p 8080:8080 myapp (Safe)
   Use a different host port that's not in use
2. sudo lsof -i :80 (Safe)  
   Check what's using port 80
3. docker run -p 3000:8080 myapp (Safe)
   Try port 3000 instead

Would you like me to run any of these? [y/N]
```

## 📦 Installation

### Option 1: Quick Install (Recommended)

```bash
# Install from source
git clone https://github.com/yourusername/shellf.git
cd shellf
cargo build --release
sudo cp target/release/shellf /usr/local/bin/

# Auto-setup for Zsh
echo 'source ~/shellf/shellf.plugin.zsh' >> ~/.zshrc
source ~/.zshrc
```

### Option 2: Zsh Plugin Managers

**Oh My Zsh:**
```bash
git clone https://github.com/yourusername/shellf.git ${ZSH_CUSTOM:-~/.oh-my-zsh/custom}/plugins/shellf
# Add 'shellf' to plugins array in ~/.zshrc
plugins=(git shellf)
```

**Zinit:**
```bash
zinit load "yourusername/shellf"
```

**Antigen:**
```bash
antigen bundle yourusername/shellf
```

### Option 3: Bash Support

```bash
# Add to ~/.bashrc
source ~/shellf/shellf.plugin.bash
```

> **Note:** Bash support is experimental. Zsh provides the best experience with advanced command capture.

### Option 4: Manual Setup

```bash
# Just the binary (no automatic command capture)
cargo install --path .
# Then use: command 2>&1 | shellf
```

## 🎯 Use Cases

### 1. **Debug Failed Commands**
```bash
$ npm install
npm ERR! EACCES: permission denied

$ shellf "fix npm permissions"
# Gets instant help with safe solutions
```

### 2. **Learn New Tools**
```bash
$ shellf "how do I compress a folder with tar?"
# Get examples and explanations
```

### 3. **Pipe Errors Directly**
```bash
$ complex-command 2>&1 | shellf "what went wrong?"
# Analyze any command output
```

### 4. **System Administration**
```bash
$ systemctl status nginx
● nginx.service - A high performance web server
   Loaded: loaded (/lib/systemd/system/nginx.service; enabled; vendor preset: enabled)
   Active: failed (Result: exit-code) since...

$ shellf "nginx won't start"
# Get specific troubleshooting steps
```

### 5. **Git Workflow Help**
```bash
$ git push
fatal: The current branch has no upstream branch

$ shellf "fix git upstream"
# Learn proper git workflows
```

### 6. **File Operations**
```bash
$ chmod 755 script.sh
chmod: cannot access 'script.sh': No such file

$ shellf "file not found error"
# Understand file paths and permissions
```

## ⚙️ Configuration

### First Run Setup
```bash
shellf "help me get started"
# Interactive setup wizard guides you through:
# - AI provider selection
# - API key configuration  
# - Privacy settings
```

### AI Provider Options

**🏆 AWS Bedrock (Recommended)**
- Most reliable and cost-effective
- No API key needed if you have AWS credentials
- Multiple Claude models available

```bash
aws configure  # Set up AWS credentials
# Shellf will auto-detect and use Bedrock
```

**🔑 OpenAI**
```bash
export OPENAI_API_KEY="your-key-here"
```

**🧠 Anthropic**
```bash
export ANTHROPIC_API_KEY="your-key-here"
```

**💻 Local Models (No API Key)**
```bash
# Uses HuggingFace transformers locally
# Automatically downloads small, fast models
# Perfect for privacy-conscious users
```

### Privacy Controls

Shellf automatically filters sensitive data:
- API keys and tokens
- File paths and usernames  
- IP addresses and URLs
- Custom patterns you define

```toml
# ~/.shellf/config.toml
[privacy]
filter_api_keys = true
filter_file_paths = true
filter_ip_addresses = true
custom_filter_patterns = ["secret-.*", "password.*"]
```

## 🛠️ Advanced Usage

### Session Management
```bash
clear              # Clears shellf history for current session
shellf --stats     # Show command history statistics
shellf --cleanup   # Remove old entries
```

### Custom Queries
```bash
shellf "explain this error in simple terms"
shellf "what are the security implications?"
shellf "show me alternative approaches"
shellf "is this command safe to run?"
```

### Pipe Integration
```bash
# Analyze any command output
make 2>&1 | shellf "compilation failed"
docker logs container 2>&1 | shellf "container issues"
journalctl -u service 2>&1 | shellf "service problems"
```

## 🔧 Shell Compatibility

| Shell | Status | Features | Recommendation |
|-------|--------|----------|----------------|
| **Zsh** | ✅ Full Support | Auto-capture, session memory, all features | **Recommended** |
| **Bash** | ⚠️ Limited | DEBUG trap capture, manual wrapper | Use `sf` command or piping |
| **Fish** | 🔄 Planned | Coming soon | - |
| **Any Shell** | ✅ Manual Mode | Use piping: `command 2>&1 \| shellf` | Universal fallback |

### Bash Usage Notes
Bash support uses the `DEBUG` trap which has limitations:
- Some complex commands may not be captured properly
- Use `sf <command>` for guaranteed capture
- Piping is the most reliable method: `command 2>&1 | shellf`

## 🚨 Troubleshooting

### Plugin Not Working?
```bash
# Check if shellf binary is in PATH
which shellf

# Reload shell configuration
source ~/.zshrc  # or ~/.bashrc

# Enable debug mode
export AI_SHELL_DEBUG=1
```

### AI Provider Issues?
```bash
# Test AWS Bedrock access
aws bedrock list-foundation-models --region us-east-1

# Test OpenAI API
curl -H "Authorization: Bearer $OPENAI_API_KEY" https://api.openai.com/v1/models

# Use local models (no internet required)
shellf --provider huggingface "test local AI"
```

### Reset Everything
```bash
rm -rf ~/.shellf/  # Clear all data and config
```