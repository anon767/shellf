# Implementation Plan: AI Shell CLI

## Overview

This implementation plan breaks down the AI Shell CLI into discrete coding tasks that build incrementally. The approach starts with core Rust infrastructure, adds the zsh plugin integration, implements AI provider support, and finishes with advanced features like tool execution and privacy filtering.

## Tasks

- [x] 1. Set up project structure and core Rust binary
  - Create Cargo.toml with required dependencies (genai, clap, serde, tokio, indicatif, proptest)
  - Set up basic CLI structure with subcommands (capture, analyze)
  - Create core module structure (output_store, ai_client, tool_executor, privacy_filter, config)
  - _Requirements: All requirements depend on this foundation_

- [x] 2. Implement output storage system
  - [x] 2.1 Create CommandEntry and OutputStore data structures
    - Define CommandEntry struct with command, exit_code, timestamp, stdout, stderr, working_dir
    - Implement OutputStore with SQLite backend for persistent storage
    - Add methods for storing failed commands and retrieving latest failure
    - _Requirements: 1.2, 1.3, 1.4_

  - [ ]* 2.2 Write property test for output storage behavior
    - **Property 1: Command Output Capture Behavior**
    - **Validates: Requirements 1.2, 1.3, 1.4**

  - [x] 2.3 Add storage cleanup and size management
    - Implement automatic cleanup of entries older than 7 days
    - Add 64KB output size limits and entry count limits (100 max)
    - Handle concurrent access with file locking
    - _Requirements: 6.3_

- [x] 3. Create configuration management system
  - [x] 3.1 Define configuration schema and default values
    - Create Config, AIConfig, PrivacyConfig, StorageConfig, UIConfig structs
    - Implement serialization/deserialization with serde
    - Add default configuration generation for first run
    - _Requirements: 5.1, 5.3, 5.5_

  - [ ]* 3.2 Write property test for configuration validation
    - **Property 6: Configuration Validation**
    - **Validates: Requirements 5.2, 5.4**

  - [x] 3.3 Add configuration file loading and validation
    - Implement configuration file discovery (~/.shellf/config.toml)
    - Add validation for required fields and API key environment variables
    - Handle missing configuration with interactive prompts
    - _Requirements: 5.2, 5.4_

- [x] 4. Implement privacy filtering system
  - [x] 4.1 Create privacy filter with pattern matching
    - Define FilterPattern struct with regex patterns for sensitive data
    - Implement filters for API keys, tokens, file paths, IP addresses
    - Add output size truncation to 64KB with indication of filtering
    - _Requirements: 6.1, 6.2, 6.3, 6.5, 6.6_

  - [ ]* 4.2 Write property test for privacy filtering completeness
    - **Property 2: Privacy Filtering Completeness**
    - **Validates: Requirements 6.1, 6.2, 6.3, 6.5, 6.6**

- [x] 5. Checkpoint - Core infrastructure complete
  - Ensure all tests pass, ask the user if questions arise.

- [x] 6. Implement AI client system
  - [x] 6.1 Set up multi-provider AI integration using genai crate
    - Create AIClient struct with genai::Client integration
    - Add support for OpenAI, Anthropic, Gemini, Bedrock, HuggingFace providers
    - Implement provider configuration and API key management
    - _Requirements: 3.1, 3.2, 3.3, 3.4, 3.5_

  - [ ]* 6.2 Write property test for AI provider selection and fallback
    - **Property 3: AI Provider Selection and Fallback**
    - **Validates: Requirements 3.6, 3.7**

  - [x] 6.3 Create error analysis context and system prompts
    - Define ErrorContext struct with command, exit code, output, system info
    - Implement system prompt construction for debugging assistant role
    - Add language detection from command output and file extensions
    - _Requirements: 8.1, 8.2, 8.3, 8.4, 9.1, 9.2_

  - [ ]* 6.4 Write property test for context provision completeness
    - **Property 9: Context Provision Completeness**
    - **Validates: Requirements 9.2**

  - [ ]* 6.5 Write property test for language detection and analysis
    - **Property 8: Language Detection and Analysis**
    - **Validates: Requirements 8.1, 8.2, 8.3, 8.4**

- [x] 7. Implement tool execution system
  - [x] 7.1 Create tool executor with user confirmation
    - Define ToolExecutor struct with indicatif spinner integration
    - Implement command execution with output capture
    - Add user confirmation prompts for suggested commands
    - _Requirements: 4.1, 4.2, 7.1, 7.5_

  - [ ]* 7.2 Write property test for tool execution workflow
    - **Property 4: Tool Execution Workflow**
    - **Validates: Requirements 4.1, 4.2, 4.3, 4.6, 4.7**

  - [x] 7.3 Add iterative AI-tool feedback loop
    - Implement conversation history tracking for tool results
    - Add session management for iterative debugging workflow
    - Handle session termination when AI indicates completion
    - _Requirements: 4.3, 4.4, 4.5, 4.6, 4.7_

  - [ ]* 7.4 Write property test for iterative session management
    - **Property 5: Iterative Session Management**
    - **Validates: Requirements 4.4, 4.5**

- [x] 8. Create main CLI interface and subcommands
  - [x] 8.1 Implement capture subcommand for zsh integration
    - Add capture subcommand that stores failed command output
    - Handle command-line argument parsing for command, exit code, timestamp
    - Integrate with output storage and privacy filtering
    - _Requirements: 1.2, 1.3, 1.4_

  - [x] 8.2 Implement analyze subcommand with AI integration
    - Add analyze subcommand with support for explain, fix, summarize, why modes
    - Integrate AI client, privacy filtering, and tool execution
    - Add loading spinner and result display formatting
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.5, 2.6, 7.1, 7.2, 7.3, 7.4_

  - [ ]* 8.3 Write property test for output display consistency
    - **Property 7: Output Display Consistency**
    - **Validates: Requirements 7.2, 7.3, 7.4**

- [ ] 9. Create zsh plugin integration
  - [x] 9.1 Write zsh plugin with preexec/precmd hooks
    - Create shellf.plugin.zsh with command capture hooks
    - Implement preexec hook to capture command before execution
    - Implement precmd hook to capture exit code and trigger storage
    - Add shellf command wrapper that calls shellf binary
    - _Requirements: 1.1, 1.2, 1.5_

  - [x] 9.2 Add shell completion and user interface
    - Implement zsh completion for ai subcommands (explain, fix, summarize, why)
    - Add installation instructions and plugin manager compatibility
    - Test integration with common zsh frameworks (oh-my-zsh, prezto)
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.5_

- [ ] 10. Checkpoint - Core functionality complete
  - Ensure all tests pass, ask the user if questions arise.

- [-] 11. Add advanced features and polish
  - [x] 11.1 Implement system information collection
    - Add SystemInfo struct with OS, shell, language version detection
    - Implement safe system information collection with privacy filtering
    - Add working directory and environment variable capture
    - _Requirements: 6.6, 8.1_

  - [ ] 11.2 Add error handling and recovery
    - Implement comprehensive error handling for all components
    - Add graceful degradation for network failures and API errors
    - Implement automatic retry with exponential backoff for transient failures
    - _Requirements: 3.7, 7.3_

  - [ ]* 11.3 Write integration tests for end-to-end workflows
    - Test zsh plugin integration with mock commands
    - Test AI provider integration with mock responses
    - Test complete debugging workflow from command failure to fix
    - _Requirements: All requirements_

- [ ] 12. Final checkpoint and documentation
  - [ ] 12.1 Create installation and usage documentation
    - Write README with installation instructions for various package managers
    - Add configuration examples for different AI providers
    - Create troubleshooting guide for common issues
    - _Requirements: 5.1, 5.3, 5.5_

  - [ ] 12.2 Final testing and validation
    - Run all property tests with increased iteration counts (1000+)
    - Test with real AI providers and various error scenarios
    - Validate privacy filtering with real sensitive data patterns
    - _Requirements: All requirements_

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- Each task references specific requirements for traceability
- Checkpoints ensure incremental validation and user feedback
- Property tests validate universal correctness properties with 100+ iterations
- Unit tests validate specific examples and edge cases
- The implementation builds incrementally from core infrastructure to advanced features