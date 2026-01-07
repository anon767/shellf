#!/usr/bin/env zsh

# Shellf CLI - Zsh Plugin
# Provides intelligent error analysis and debugging assistance
# Captures command output at execution time using zsh hooks
#
# Installation Instructions:
# ========================
#
# Oh My Zsh:
#   1. Clone to custom plugins directory:
#      git clone <repo-url> ${ZSH_CUSTOM:-~/.oh-my-zsh/custom}/plugins/shellf
#   2. Add 'shellf' to plugins array in ~/.zshrc:
#      plugins=(... shellf)
#   3. Restart shell: exec zsh
#
# Prezto:
#   1. Clone to modules directory:
#      git clone <repo-url> ~/.zprezto/modules/shellf
#   2. Add 'shellf' to zmodules in ~/.zpreztorc:
#      zstyle ':prezto:load' pmodule '...' 'shellf'
#   3. Restart shell: exec zsh
#
# Antigen:
#   Add to ~/.zshrc: antigen bundle <repo-url>
#
# Zinit:
#   Add to ~/.zshrc: zinit load <repo-url>
#
# Manual Installation:
#   1. Source this file in ~/.zshrc:
#      source /path/to/shellf.plugin.zsh
#   2. Ensure 'shellf' binary is in PATH
#
# Requirements:
#   - Zsh shell
#   - shellf binary (Shellf CLI core) in PATH
#   - Configured AI provider (OpenAI, Anthropic, etc.)
#
# Environment Variables:
#   - AI_SHELL_DEBUG=1    : Enable debug output
#   - AI_SHELL_BINARY_NAME: Override binary name (default: shellf)

# Plugin configuration
AI_SHELL_PLUGIN_VERSION="1.0.0"
AI_SHELL_BINARY_NAME="shellf"
AI_SHELL_DEBUG=${AI_SHELL_DEBUG:-0}  # Disabled by default

# Global variables for command capture
typeset -g AI_SHELL_CURRENT_CMD=""
typeset -g AI_SHELL_START_TIME=""
typeset -g AI_SHELL_CLEAR_REQUESTED=0
typeset -g AI_SHELL_STDOUT_FILE=""
typeset -g AI_SHELL_STDERR_FILE=""
typeset -g AI_SHELL_ORIGINAL_STDOUT=""
typeset -g AI_SHELL_ORIGINAL_STDERR=""
typeset -g AI_SHELL_TEMP_DIR=""
typeset -g AI_SHELL_TEE_STDOUT_PID=""
typeset -g AI_SHELL_TEE_STDERR_PID=""

# Initialize temp directory for output capture with proper cleanup
_ai_shell_init_temp_dir() {
    if [[ -z "$AI_SHELL_TEMP_DIR" ]]; then
        AI_SHELL_TEMP_DIR=$(mktemp -d -t shellf.XXXXXX)
        # Clean up temp directory on shell exit
        trap "_ai_shell_cleanup_temp_dir" EXIT INT TERM
    fi
}

# Clean up temp directory and files
_ai_shell_cleanup_temp_dir() {
    if [[ -n "$AI_SHELL_TEMP_DIR" && -d "$AI_SHELL_TEMP_DIR" ]]; then
        rm -rf "$AI_SHELL_TEMP_DIR" 2>/dev/null
        AI_SHELL_TEMP_DIR=""
    fi
}

# Check if terminal is in raw mode (indicates interactive program)
_ai_shell_is_terminal_raw() {
    # Check if stty reports raw mode settings
    local stty_output
    stty_output=$(stty -g 2>/dev/null) || return 1
    
    # Raw mode typically has specific characteristics we can detect
    # This is a heuristic but works for most interactive programs
    if stty -a 2>/dev/null | grep -q "raw\|cbreak"; then
        return 0
    fi
    return 1
}

# Check if command will likely control the TTY
_ai_shell_will_control_tty() {
    local cmd="$1"
    local cmd_name="${cmd%% *}"
    
    # Check if command exists and is likely to be interactive
    if ! command -v "$cmd_name" >/dev/null 2>&1; then
        return 1
    fi
    
    # Use file command to check if it's a known interactive binary type
    local file_info
    file_info=$(file "$(command -v "$cmd_name")" 2>/dev/null)
    
    # Some heuristics for interactive programs
    case "$cmd_name" in
        # Editors
        vi|vim|nvim|emacs|nano|pico)
            return 0
            ;;
        # Pagers
        less|more|most)
            return 0
            ;;
        # Interactive shells and tools
        bash|zsh|fish|sh|python|node|irb|rails|ipython|jupyter)
            # Only if no arguments (interactive mode)
            if [[ "$cmd" == "$cmd_name" ]]; then
                return 0
            fi
            ;;
        # System monitors
        top|htop|iotop|nethogs)
            return 0
            ;;
        # Remote/session tools
        ssh|telnet|tmux|screen)
            return 0
            ;;
        # Database clients (when interactive)
        mysql|psql|sqlite3|redis-cli)
            if [[ "$cmd" == "$cmd_name" || "$cmd" =~ "$cmd_name"[[:space:]]*$ ]]; then
                return 0
            fi
            ;;
    esac
    
    return 1
}

# Check if the binary exists
if ! command -v "$AI_SHELL_BINARY_NAME" >/dev/null 2>&1; then
    echo "Warning: $AI_SHELL_BINARY_NAME binary not found in PATH" >&2
    echo "Please ensure the Shellf CLI is properly installed" >&2
    return 1
fi

# Function to safely capture command output
_ai_shell_capture_output() {
    local cmd="$1"
    local exit_code="$2"
    local timestamp="$3"
    
    # Only capture if we have all required information
    if [[ -n "$cmd" && -n "$exit_code" && -n "$timestamp" ]]; then
        # Set environment variables pointing to temp files for the shellf binary
        export AI_SHELL_STDOUT_FILE="$AI_SHELL_STDOUT_FILE"
        export AI_SHELL_STDERR_FILE="$AI_SHELL_STDERR_FILE"
        export AI_SHELL_PID="$$"  # Current shell PID
        
        # Call the binary to store the command (completely silent)
        "$AI_SHELL_BINARY_NAME" --capture --command="$cmd" --exit-code="$exit_code" --timestamp="$timestamp" 2>/dev/null >/dev/null
        
        # Clean up environment variables and temp files
        unset AI_SHELL_STDOUT_FILE AI_SHELL_STDERR_FILE AI_SHELL_PID
        rm -f "$AI_SHELL_STDOUT_FILE" "$AI_SHELL_STDERR_FILE" 2>/dev/null
        AI_SHELL_STDOUT_FILE=""
        AI_SHELL_STDERR_FILE=""
    fi
}

# preexec hook - called before command execution
_ai_shell_preexec() {
    local cmd="$1"
    
    # Skip if command is empty or starts with space (private command)
    if [[ -z "$cmd" || "$cmd" =~ ^[[:space:]] ]]; then
        return
    fi
    
    # Handle clear command - reset command history for this shell session
    if [[ "$cmd" =~ ^clear[[:space:]]*$ ]]; then
        # Call shellf to clear session after the clear command completes
        # We'll do this in precmd to ensure clear runs first
        AI_SHELL_CLEAR_REQUESTED=1
        AI_SHELL_CURRENT_CMD="$cmd"
        AI_SHELL_START_TIME="$(date +%s)"
        return
    fi
    
    # Skip shellf commands to avoid recursion
    if [[ "$cmd" =~ ^shellf[[:space:]] || "$cmd" =~ ^"$AI_SHELL_BINARY_NAME"[[:space:]] ]]; then
        return
    fi
    
    # Check for opt-in override (AI_SHELL=1 command)
    local force_capture=0
    if [[ "$cmd" =~ ^AI_SHELL=1[[:space:]] ]]; then
        force_capture=1
        # Remove the AI_SHELL=1 prefix for actual execution
        cmd="${cmd#AI_SHELL=1[[:space:]]*}"
    fi
    
    # Smart interactive detection (skip unless forced)
    if [[ "$force_capture" != "1" ]]; then
        # Skip if terminal is in raw mode (interactive program running)
        if _ai_shell_is_terminal_raw; then
            return
        fi
        
        # Skip if command will likely control the TTY
        if _ai_shell_will_control_tty "$cmd"; then
            return
        fi
    fi
    
    # Set up output capture using temp files and tee
    AI_SHELL_STDOUT_FILE="/tmp/shellf_stdout.$$"
    AI_SHELL_STDERR_FILE="/tmp/shellf_stderr.$$"
    
    # Save original file descriptors
    exec {AI_SHELL_ORIGINAL_STDOUT}>&1
    exec {AI_SHELL_ORIGINAL_STDERR}>&2
    
    # Redirect stdout and stderr to tee processes that capture AND display
    exec 1> >(tee "$AI_SHELL_STDOUT_FILE" >&${AI_SHELL_ORIGINAL_STDOUT})
    exec 2> >(tee "$AI_SHELL_STDERR_FILE" >&${AI_SHELL_ORIGINAL_STDERR})
    
    # Store command and start time
    AI_SHELL_CURRENT_CMD="$cmd"
    AI_SHELL_START_TIME="$(date +%s)"
}

# precmd hook - called after command execution
_ai_shell_precmd() {
    local exit_code=$?
    
    # Restore original file descriptors if they were redirected
    if [[ -n "$AI_SHELL_ORIGINAL_STDOUT" ]]; then
        exec 1>&${AI_SHELL_ORIGINAL_STDOUT}
        exec {AI_SHELL_ORIGINAL_STDOUT}>&-
        AI_SHELL_ORIGINAL_STDOUT=""
    fi
    
    if [[ -n "$AI_SHELL_ORIGINAL_STDERR" ]]; then
        exec 2>&${AI_SHELL_ORIGINAL_STDERR}
        exec {AI_SHELL_ORIGINAL_STDERR}>&-
        AI_SHELL_ORIGINAL_STDERR=""
    fi
    

    # Handle clear command - reset command history for this shell session
    if [[ "$AI_SHELL_CLEAR_REQUESTED" == "1" ]]; then
        # Call shellf to clear session history with correct shell PID
        export AI_SHELL_PID="$$"
        "$AI_SHELL_BINARY_NAME" --clear-session 2>/dev/null >/dev/null
        unset AI_SHELL_PID
        AI_SHELL_CLEAR_REQUESTED=0
        AI_SHELL_CURRENT_CMD=""
        AI_SHELL_START_TIME=""
        return
    fi
    
    # Only process if we have a captured command
    if [[ -n "$AI_SHELL_CURRENT_CMD" && -n "$AI_SHELL_START_TIME" ]]; then
        
        # Capture command output
        _ai_shell_capture_output "$AI_SHELL_CURRENT_CMD" "$exit_code" "$AI_SHELL_START_TIME"
        
        # Clean up
        AI_SHELL_CURRENT_CMD=""
        AI_SHELL_START_TIME=""
    fi
}

# Register hooks with zsh
autoload -Uz add-zsh-hook
add-zsh-hook preexec _ai_shell_preexec
add-zsh-hook precmd _ai_shell_precmd

# Debug information (only if explicitly enabled)
if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
    echo "[Shellf] Plugin loaded (version $AI_SHELL_PLUGIN_VERSION)" >&2
    echo "[Shellf] Binary: $(which "$AI_SHELL_BINARY_NAME")" >&2
fi

# Zsh completion for shellf command
_shellf_completion() {
    local context state line
    typeset -A opt_args
    
    local -a commands
    commands=(
        'capture:Capture command output'
        'analyze:Analyze captured command failures with AI'
    )
    
    local -a analyze_modes
    analyze_modes=(
        'explain:Get detailed explanation of the last error'
        'fix:Start interactive debugging session'
        'summarize:Get brief summary of the issue'
        'why:Understand the root cause of the failure'
    )
    
    _arguments -C \
        '1: :->command' \
        '*: :->args' && return 0
    
    case $state in
        command)
            _describe 'shellf commands' commands
            ;;
        args)
            case $words[2] in
                analyze)
                    _describe 'analysis modes' analyze_modes
                    _message 'or enter custom prompt in quotes'
                    ;;
                capture)
                    _message 'command exit_code timestamp'
                    ;;
                *)
                    _message 'command arguments'
                    ;;
            esac
            ;;
    esac
}

# Register completion function (only if completion system is available)
if command -v compdef >/dev/null 2>&1; then
    compdef _shellf_completion shellf
elif [[ "$AI_SHELL_DEBUG" == "1" ]]; then
    echo "[Shellf] Completion system not available, skipping completion setup" >&2
fi

# Plugin manager compatibility checks
_ai_shell_check_framework() {
    if [[ -n "$ZSH" ]]; then
        echo "oh-my-zsh"
    elif [[ -n "$ZPREZTODIR" ]]; then
        echo "prezto"
    elif [[ -n "$ANTIGEN_HS_HOME" ]]; then
        echo "antigen"
    elif [[ -n "$ZINIT_HOME" ]]; then
        echo "zinit"
    else
        echo "manual"
    fi
}

# Framework-specific initialization
_ai_shell_framework_init() {
    local framework="$(_ai_shell_check_framework)"
    
    case "$framework" in
        oh-my-zsh)
            # Oh My Zsh specific setup
            if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
                echo "[Shellf] Detected Oh My Zsh framework" >&2
            fi
            ;;
        prezto)
            # Prezto specific setup
            if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
                echo "[Shellf] Detected Prezto framework" >&2
            fi
            ;;
        antigen)
            # Antigen specific setup
            if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
                echo "[Shellf] Detected Antigen framework" >&2
            fi
            ;;
        zinit)
            # Zinit specific setup
            if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
                echo "[Shellf] Detected Zinit framework" >&2
            fi
            ;;
        manual)
            # Manual installation
            if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
                echo "[Shellf] Detected Zinit framework" >&2
            fi
            ;;
    esac
}

# Initialize framework-specific features
_ai_shell_framework_init