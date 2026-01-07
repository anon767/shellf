# Design Document: AI Shell CLI

## Overview

AI Shell CLI is a zsh plugin with a Rust core that provides intelligent error analysis and debugging assistance. The system captures command output at execution time using zsh hooks and offers AI-powered analysis through multiple providers. The tool features an iterative debugging workflow where AI can suggest and execute fixes with user approval.

## Architecture

The system follows a modular architecture with clear separation between the zsh plugin layer, Rust core, and AI provider integrations:

```
┌─────────────────┐    ┌─────────────────┐    ┌─────────────────┐
│   Zsh Plugin    │    │   Rust Core     │    │  AI Providers   │
│                 │    │                 │    │                 │
│ • preexec hook  │───▶│ • Output Store  │───▶│ • OpenAI        │
│ • precmd hook   │    │ • AI Client     │    │ • Anthropic     │
│ • ai command    │    │ • Tool Executor │    │ • Gemini        │
│ • completion    │    │ • Privacy Filter│    │ • Bedrock       │
└─────────────────┘    │ • Config Mgmt   │    │ • HuggingFace   │
                       └─────────────────┘    └─────────────────┘
```

### Component Responsibilities

- **Zsh Plugin**: Command interception, output capture, user interface
- **Rust Core**: Data processing, AI integration, tool execution, privacy filtering
- **AI Providers**: Error analysis, fix suggestions, iterative debugging

## Components and Interfaces

### 1. Zsh Plugin Layer

**File**: `ai-shell.plugin.zsh`

The zsh plugin provides the shell integration and user interface:

```zsh
# Core hooks for command capture
preexec() {
    # Capture command before execution
    AI_SHELL_CURRENT_CMD="$1"
    AI_SHELL_START_TIME=$(date +%s)
}

precmd() {
    local exit_code=$?
    if [[ $exit_code -ne 0 && -n "$AI_SHELL_CURRENT_CMD" ]]; then
        # Capture failed command output
        ai-shell-core capture "$AI_SHELL_CURRENT_CMD" "$exit_code" "$AI_SHELL_START_TIME"
    fi
    unset AI_SHELL_CURRENT_CMD AI_SHELL_START_TIME
}

# Main user command
ai() {
    ai-shell-core analyze "$@"
}
```

**Key Features**:
- Uses `preexec` to capture commands before execution
- Uses `precmd` to capture exit codes and trigger storage for failed commands
- Provides the `ai` command as the main user interface
- Includes shell completion for subcommands

### 2. Rust Core Binary

**Binary**: `ai-shell-core`

The Rust core handles all data processing, AI integration, and tool execution:

```rust
// Main command structure
enum Command {
    Capture { cmd: String, exit_code: i32, timestamp: u64 },
    Analyze { args: Vec<String> },
}

// Core modules
mod output_store;    // Command output storage and retrieval
mod ai_client;       // Multi-provider AI integration
mod tool_executor;   // Command execution with feedback
mod privacy_filter;  // Sensitive data removal
mod config;          // Configuration management
```

### 3. Output Storage System

**Module**: `output_store`

Manages captured command output with efficient storage and retrieval:

```rust
pub struct OutputStore {
    storage_path: PathBuf,
    max_entries: usize,
    max_output_size: usize, // 64KB limit
}

pub struct CommandEntry {
    pub command: String,
    pub exit_code: i32,
    pub timestamp: u64,
    pub stdout: String,
    pub stderr: String,
    pub working_dir: PathBuf,
}

impl OutputStore {
    pub fn store_failed_command(&mut self, entry: CommandEntry) -> Result<()>;
    pub fn get_latest_failure(&self) -> Option<CommandEntry>;
    pub fn cleanup_old_entries(&mut self) -> Result<()>;
}
```

**Storage Strategy**:
- SQLite database for structured storage and efficient queries
- Automatic cleanup of entries older than 7 days
- Size limits: 64KB per command output, maximum 100 recent failures
- Only stores failed commands (exit code != 0)

### 4. AI Client System

**Module**: `ai_client`

Provides unified interface to multiple AI providers using the `genai` crate:

```rust
use genai::{Client, ChatRequest, ChatMessage};

pub struct AIClient {
    client: Client,
    config: AIConfig,
}

pub struct AIConfig {
    pub primary_provider: String,
    pub fallback_providers: Vec<String>,
    pub api_keys: HashMap<String, String>,
    pub custom_endpoints: HashMap<String, String>,
}

impl AIClient {
    pub async fn analyze_error(&self, context: &ErrorContext) -> Result<AIResponse>;
    pub async fn execute_with_feedback(&self, initial_context: &ErrorContext) -> Result<()>;
}

pub struct ErrorContext {
    pub command: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub system_info: SystemInfo,
    pub working_dir: PathBuf,
}
```

**Provider Integration**:
- Uses `genai` crate for unified multi-provider support
- Supports OpenAI, Anthropic, Gemini, Bedrock, HuggingFace
- Automatic fallback to secondary providers on failure
- Custom endpoint support for enterprise deployments

### 5. Tool Execution System

**Module**: `tool_executor`

Handles iterative AI-suggested command execution with user approval:

```rust
pub struct ToolExecutor {
    spinner: ProgressBar,
}

pub struct ExecutionResult {
    pub command: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration: Duration,
}

impl ToolExecutor {
    pub async fn execute_iterative_session(&self, ai_client: &AIClient, context: &ErrorContext) -> Result<()> {
        let mut conversation_history = Vec::new();
        
        loop {
            // Get AI response with tool suggestions
            let response = ai_client.get_response(&context, &conversation_history).await?;
            
            // Display natural language output
            self.display_ai_response(&response.content);
            
            // Check for tool suggestions
            if let Some(tools) = response.suggested_tools {
                for tool in tools {
                    if self.confirm_tool_execution(&tool)? {
                        let result = self.execute_tool(&tool).await?;
                        conversation_history.push(ToolResult { tool, result });
                        
                        // Continue loop for AI to process results
                        break;
                    }
                }
            } else {
                // No more tools suggested, session complete
                break;
            }
        }
    }
    
    async fn execute_tool(&self, tool: &SuggestedTool) -> Result<ExecutionResult>;
    fn confirm_tool_execution(&self, tool: &SuggestedTool) -> Result<bool>;
}
```

**Execution Flow**:
1. AI analyzes error and suggests tools
2. Display natural language explanation
3. Present suggested commands for user approval
4. Execute approved commands and capture output
5. Feed results back to AI for further analysis
6. Repeat until AI indicates completion or no more tools

### 6. Privacy Filter System

**Module**: `privacy_filter`

Removes sensitive information before sending data to AI providers:

```rust
pub struct PrivacyFilter {
    patterns: Vec<FilterPattern>,
}

struct FilterPattern {
    regex: Regex,
    replacement: String,
    description: String,
}

impl PrivacyFilter {
    pub fn filter_command_output(&self, output: &str) -> FilteredOutput;
    pub fn filter_system_info(&self, info: &SystemInfo) -> FilteredSystemInfo;
    
    fn detect_and_filter(&self, text: &str) -> (String, Vec<String>) {
        // Returns (filtered_text, list_of_applied_filters)
    }
}

pub struct FilteredOutput {
    pub content: String,
    pub applied_filters: Vec<String>,
    pub original_size: usize,
    pub filtered_size: usize,
}
```

**Filter Patterns**:
- API keys and tokens (various formats)
- File paths containing sensitive directories (`/home/user`, `/Users/user`)
- IP addresses and hostnames
- Environment variables with sensitive names
- Large output truncation (64KB limit)

## Data Models

### Configuration Schema

```rust
#[derive(Serialize, Deserialize)]
pub struct Config {
    pub ai: AIConfig,
    pub privacy: PrivacyConfig,
    pub storage: StorageConfig,
    pub ui: UIConfig,
}

#[derive(Serialize, Deserialize)]
pub struct AIConfig {
    pub primary_provider: String,           // "openai", "anthropic", etc.
    pub fallback_providers: Vec<String>,
    pub timeout_seconds: u64,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub custom_endpoints: HashMap<String, String>,
}

#[derive(Serialize, Deserialize)]
pub struct PrivacyConfig {
    pub max_output_size_kb: usize,         // Default: 64
    pub filter_file_paths: bool,           // Default: true
    pub filter_api_keys: bool,             // Default: true
    pub filter_ip_addresses: bool,         // Default: true
    pub custom_filter_patterns: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct StorageConfig {
    pub max_entries: usize,                // Default: 100
    pub retention_days: u32,               // Default: 7
    pub storage_path: Option<PathBuf>,     // Default: ~/.ai-shell/
}

#[derive(Serialize, Deserialize)]
pub struct UIConfig {
    pub spinner_style: String,             // Default: "dots"
    pub show_command_preview: bool,        // Default: true
    pub auto_confirm_safe_commands: bool,  // Default: false
}
```

### System Information Schema

```rust
#[derive(Serialize, Deserialize)]
pub struct SystemInfo {
    pub os: String,                        // "macOS", "Linux", "Windows"
    pub shell: String,                     // "zsh", "bash"
    pub shell_version: String,
    pub working_directory: PathBuf,
    pub environment_vars: HashMap<String, String>, // Filtered
    pub detected_languages: Vec<LanguageInfo>,
}

#[derive(Serialize, Deserialize)]
pub struct LanguageInfo {
    pub language: String,                  // "python", "rust", "node"
    pub version: String,
    pub detected_from: String,             // "command", "file_extension", "shebang"
}
```

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system—essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

Based on the prework analysis, I've identified properties that can be universally tested across all inputs, while noting that some requirements are better tested as specific examples or are not programmatically testable.

### Property Reflection

After reviewing all testable criteria from the prework, I've identified several areas where properties can be consolidated:

- **Output capture properties** (1.2, 1.3, 1.4) can be combined into comprehensive capture behavior
- **Privacy filtering properties** (6.1, 6.2, 6.3, 6.5, 6.6) can be consolidated into comprehensive filtering behavior  
- **Tool execution properties** (4.1, 4.2, 4.3, 4.6, 4.7) can be combined into iterative execution workflow
- **AI provider properties** (3.6, 3.7) can be combined into provider selection behavior
- **Configuration validation properties** (5.2, 5.4) can be combined into configuration handling
- **Display properties** (7.2, 7.3, 7.4) can be combined into output formatting behavior
- **Language detection properties** (8.1, 8.2, 8.3, 8.4) can be combined into error analysis behavior

### Core Properties

Property 1: Command Output Capture Behavior
*For any* executed command, the output capture system should store failed commands (non-zero exit code) with complete information (command, exit code, timestamp, stdout, stderr) and should not store successful commands (zero exit code)
**Validates: Requirements 1.2, 1.3, 1.4**

Property 2: Privacy Filtering Completeness  
*For any* command output or system information, the privacy filter should remove all sensitive data (API keys, tokens, sensitive file paths) and indicate filtered content with placeholders, while preserving non-sensitive information
**Validates: Requirements 6.1, 6.2, 6.3, 6.5, 6.6**

Property 3: AI Provider Selection and Fallback
*For any* AI analysis request, the system should use the configured primary provider, and when the primary provider fails, should attempt configured fallback providers in order
**Validates: Requirements 3.6, 3.7**

Property 4: Tool Execution Workflow
*For any* AI-suggested tool execution, the system should present commands for user confirmation, execute approved commands, capture their output, and feed results back to the AI for further analysis
**Validates: Requirements 4.1, 4.2, 4.3, 4.6, 4.7**

Property 5: Iterative Session Management
*For any* debugging session, the tool executor should continue the iterative process when AI suggests additional tools after feedback, and should terminate the session when no more tools are suggested or AI indicates completion
**Validates: Requirements 4.4, 4.5**

Property 6: Configuration Validation
*For any* configuration file or startup scenario, the system should validate existing configurations and prompt for missing required fields when configurations are incomplete
**Validates: Requirements 5.2, 5.4**

Property 7: Output Display Consistency
*For any* analysis completion, error occurrence, or AI natural language response, the system should display results in a readable format with clear error messages and prominent natural language output
**Validates: Requirements 7.2, 7.3, 7.4**

Property 8: Language Detection and Analysis
*For any* error analysis, the system should attempt to identify the programming language or tool, provide language-specific suggestions when detected, and focus on appropriate error types (compilation vs runtime)
**Validates: Requirements 8.1, 8.2, 8.3, 8.4**

Property 9: Context Provision Completeness
*For any* AI analysis request, the system should include all required context information (shell command, exit code, stderr/stdout) in the prompt to the AI provider
**Validates: Requirements 9.2**

## Error Handling

The system implements comprehensive error handling across all components:

### AI Provider Errors
- **Network failures**: Automatic retry with exponential backoff
- **API rate limits**: Respect rate limit headers and implement queuing
- **Authentication errors**: Clear error messages with configuration guidance
- **Provider unavailability**: Automatic fallback to secondary providers

### Command Execution Errors
- **Permission denied**: Clear error messages with suggested fixes
- **Command not found**: Suggestions for installation or alternatives
- **Timeout handling**: Configurable timeouts with user notification
- **Resource exhaustion**: Graceful degradation with error reporting

### Storage Errors
- **Disk space**: Automatic cleanup of old entries when space is low
- **Permission issues**: Fallback to temporary storage with user notification
- **Corruption**: Database repair attempts with backup restoration
- **Concurrent access**: File locking to prevent data corruption

### Configuration Errors
- **Invalid format**: Detailed validation errors with fix suggestions
- **Missing required fields**: Interactive prompts for missing information
- **Invalid API keys**: Clear authentication error messages
- **File system errors**: Fallback to default configuration with warnings

## Testing Strategy

The testing strategy employs both unit tests and property-based tests to ensure comprehensive coverage:

### Property-Based Testing
Property-based tests validate universal properties across all inputs using the `proptest` crate:

- **Minimum 100 iterations** per property test to ensure thorough coverage
- **Random input generation** for commands, configurations, and error scenarios
- **Shrinking support** to find minimal failing cases when properties fail
- **Tagged tests** with format: **Feature: ai-shell-cli, Property {number}: {property_text}**

Each correctness property will be implemented as a separate property-based test:

```rust
#[cfg(test)]
mod property_tests {
    use proptest::prelude::*;
    
    // Feature: ai-shell-cli, Property 1: Command Output Capture Behavior
    proptest! {
        #[test]
        fn command_capture_behavior(
            command in ".*",
            exit_code in any::<i32>(),
            stdout in ".*",
            stderr in ".*"
        ) {
            let mut store = OutputStore::new_temp();
            let entry = CommandEntry { command, exit_code, stdout, stderr, .. };
            
            if exit_code != 0 {
                store.store_failed_command(entry.clone()).unwrap();
                assert!(store.get_latest_failure().is_some());
            } else {
                // Should not store successful commands
                let initial_count = store.count_entries();
                store.store_failed_command(entry).unwrap();
                assert_eq!(store.count_entries(), initial_count);
            }
        }
    }
}
```

### Unit Testing
Unit tests focus on specific examples, edge cases, and integration points:

- **Configuration loading**: Test various configuration file formats and edge cases
- **Privacy filtering**: Test specific patterns and edge cases for sensitive data
- **Command parsing**: Test various command formats and shell escaping
- **Error scenarios**: Test specific error conditions and recovery mechanisms

### Integration Testing
Integration tests verify end-to-end workflows:

- **Zsh plugin integration**: Test hook registration and command capture
- **AI provider integration**: Test with mock providers and real API calls
- **Tool execution**: Test command execution and output capture
- **Configuration management**: Test first-run setup and configuration updates

### Test Configuration
- **Property tests**: Minimum 100 iterations, configurable via environment variable
- **Timeout handling**: 30-second timeout for network-dependent tests
- **Mock providers**: Use mock AI providers for deterministic testing
- **Temporary storage**: Use temporary directories for storage tests to avoid conflicts

<function_calls>
<invoke name="prework">
<parameter name="featureName">ai-shell-cli