#!/usr/bin/env bash

# Shellf CLI - Bash Plugin
# Provides automatic command capture for Bash shells using DEBUG trap
# Much better than the manual wrapper approach!

# Plugin configuration
AI_SHELL_BINARY_NAME="${AI_SHELL_BINARY_NAME:-shellf}"
AI_SHELL_DEBUG="${AI_SHELL_DEBUG:-0}"

# Global variables for command capture
declare -g AI_SHELL_CURRENT_CMD=""
declare -g AI_SHELL_START_TIME=""
declare -g AI_SHELL_TEMP_DIR=""
declare -g AI_SHELL_STDOUT_FILE=""
declare -g AI_SHELL_STDERR_FILE=""
declare -g AI_SHELL_ORIGINAL_PS1="$PS1"

# Check if the binary exists
if ! command -v "$AI_SHELL_BINARY_NAME" >/dev/null 2>&1; then
    echo "Warning: $AI_SHELL_BINARY_NAME binary not found in PATH" >&2
    echo "Please ensure the Shellf CLI is properly installed" >&2
    return 1
fi

# Initialize temp directory
_ai_shell_init_temp_dir() {
    if [[ -z "$AI_SHELL_TEMP_DIR" ]]; then
        AI_SHELL_TEMP_DIR=$(mktemp -d -t shellf.XXXXXX)
        if [[ ! -d "$AI_SHELL_TEMP_DIR" ]]; then
            AI_SHELL_TEMP_DIR="/tmp/shellf.$$"
            mkdir -p "$AI_SHELL_TEMP_DIR"
        fi
        trap "_ai_shell_cleanup_temp_dir" EXIT INT TERM
    fi
}

# Clean up temp directory
_ai_shell_cleanup_temp_dir() {
    if [[ -n "$AI_SHELL_TEMP_DIR" && -d "$AI_SHELL_TEMP_DIR" ]]; then
        rm -rf "$AI_SHELL_TEMP_DIR" 2>/dev/null
        AI_SHELL_TEMP_DIR=""
    fi
}

# Function to capture command output
_ai_shell_capture_output() {
    local cmd="$1"
    local exit_code="$2"
    local timestamp="$3"
    
    if [[ -n "$cmd" && -n "$exit_code" && -n "$timestamp" ]]; then
        # Read captured output from temp files
        local stdout_content=""
        local stderr_content=""
        
        if [[ -f "$AI_SHELL_STDOUT_FILE" ]]; then
            stdout_content="$(cat "$AI_SHELL_STDOUT_FILE" 2>/dev/null)"
        fi
        
        if [[ -f "$AI_SHELL_STDERR_FILE" ]]; then
            stderr_content="$(cat "$AI_SHELL_STDERR_FILE" 2>/dev/null)"
        fi
        
        # Set environment variables for the shellf binary
        export AI_SHELL_STDOUT="$stdout_content"
        export AI_SHELL_STDERR="$stderr_content"
        export AI_SHELL_PID="$$"
        
        # Call the binary to store the command
        "$AI_SHELL_BINARY_NAME" --capture --command="$cmd" --exit-code="$exit_code" --timestamp="$timestamp" 2>/dev/null >/dev/null
        
        # Clean up environment variables and temp files
        unset AI_SHELL_STDOUT AI_SHELL_STDERR AI_SHELL_PID
        rm -f "$AI_SHELL_STDOUT_FILE" "$AI_SHELL_STDERR_FILE" 2>/dev/null
        AI_SHELL_STDOUT_FILE=""
        AI_SHELL_STDERR_FILE=""
    fi
}

# Pre-command hook using DEBUG trap
_ai_shell_preexec() {
    local cmd="$BASH_COMMAND"
    
    # Skip if command is empty, starts with space, or is a shellf command
    if [[ -z "$cmd" || "$cmd" =~ ^[[:space:]] || "$cmd" =~ ^shellf[[:space:]] || "$cmd" =~ ^"$AI_SHELL_BINARY_NAME"[[:space:]] ]]; then
        return
    fi
    
    # Skip internal bash operations and our own functions
    if [[ "$cmd" =~ ^_ai_shell_ || "$cmd" =~ ^\[ || "$cmd" == *"PROMPT_COMMAND"* ]]; then
        return
    fi
    
    # Handle clear command
    if [[ "$cmd" =~ ^clear[[:space:]]*$ ]]; then
        export AI_SHELL_PID="$$"
        "$AI_SHELL_BINARY_NAME" --clear-session 2>/dev/null >/dev/null
        unset AI_SHELL_PID
        return
    fi
    
    # Initialize temp directory if needed
    _ai_shell_init_temp_dir
    
    # Set up temp files for output capture
    AI_SHELL_STDOUT_FILE="$AI_SHELL_TEMP_DIR/stdout.$$"
    AI_SHELL_STDERR_FILE="$AI_SHELL_TEMP_DIR/stderr.$$"
    
    # Store command and start time
    AI_SHELL_CURRENT_CMD="$cmd"
    AI_SHELL_START_TIME="$(date +%s)"
    
    # Use script command to capture output in a more reliable way
    # We'll modify the command to redirect output to our temp files
    if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
        echo "[DEBUG] Capturing command: $cmd" >&2
    fi
}

# Post-command hook using PROMPT_COMMAND
_ai_shell_precmd() {
    local exit_code=$?
    
    # Only process if we have a captured command
    if [[ -n "$AI_SHELL_CURRENT_CMD" && -n "$AI_SHELL_START_TIME" ]]; then
        # Capture the command output
        _ai_shell_capture_output "$AI_SHELL_CURRENT_CMD" "$exit_code" "$AI_SHELL_START_TIME"
        
        # Clean up
        AI_SHELL_CURRENT_CMD=""
        AI_SHELL_START_TIME=""
    fi
}

# Enhanced command execution wrapper using script
_ai_shell_exec_wrapper() {
    local cmd="$1"
    local start_time="$(date +%s)"
    
    # Initialize temp directory
    _ai_shell_init_temp_dir
    
    local stdout_file="$AI_SHELL_TEMP_DIR/stdout.$$"
    local stderr_file="$AI_SHELL_TEMP_DIR/stderr.$$"
    local script_file="$AI_SHELL_TEMP_DIR/script.$$"
    
    # Create a script that runs the command and captures output
    cat > "$script_file" << EOF
#!/bin/bash
exec > >(tee "$stdout_file")
exec 2> >(tee "$stderr_file" >&2)
$cmd
EOF
    
    chmod +x "$script_file"
    
    # Execute the script and capture exit code
    "$script_file"
    local exit_code=$?
    
    # Wait a moment for tee processes to finish
    sleep 0.1
    
    # Store the command in shellf database
    local stdout_content=""
    local stderr_content=""
    
    if [[ -f "$stdout_file" ]]; then
        stdout_content="$(cat "$stdout_file" 2>/dev/null)"
    fi
    
    if [[ -f "$stderr_file" ]]; then
        stderr_content="$(cat "$stderr_file" 2>/dev/null)"
    fi
    
    # Set environment variables for shellf
    export AI_SHELL_STDOUT="$stdout_content"
    export AI_SHELL_STDERR="$stderr_content"
    export AI_SHELL_PID="$$"
    
    # Call shellf to store the command
    "$AI_SHELL_BINARY_NAME" --capture --command="$cmd" --exit-code="$exit_code" --timestamp="$start_time" 2>/dev/null >/dev/null
    
    # Clean up
    unset AI_SHELL_STDOUT AI_SHELL_STDERR AI_SHELL_PID
    rm -f "$stdout_file" "$stderr_file" "$script_file"
    
    return $exit_code
}

# Set up the DEBUG trap for automatic command capture
# Note: This is experimental and may not work perfectly with all commands
if [[ "$BASH_VERSION" ]]; then
    # Enable DEBUG trap
    set -T
    trap '_ai_shell_preexec' DEBUG
    
    # Add our post-command hook to PROMPT_COMMAND
    if [[ -z "$PROMPT_COMMAND" ]]; then
        PROMPT_COMMAND="_ai_shell_precmd"
    else
        PROMPT_COMMAND="_ai_shell_precmd; $PROMPT_COMMAND"
    fi
fi

# Wrapper function for manual command execution with guaranteed capture
sf() {
    if [[ $# -eq 0 ]]; then
        echo "Usage: sf <command>"
        echo "Example: sf ls -la"
        return 1
    fi
    
    local cmd="$*"
    _ai_shell_exec_wrapper "$cmd"
}

# Function to analyze the last command
shellf_last() {
    local last_cmd
    if command -v fc >/dev/null 2>&1; then
        last_cmd=$(fc -ln -1 | sed 's/^[[:space:]]*//')
    else
        last_cmd=$(history 1 | sed 's/^[[:space:]]*[0-9]*[[:space:]]*//')
    fi
    
    if [[ -n "$last_cmd" && "$last_cmd" != "shellf_last" ]]; then
        echo "Analyzing: $last_cmd"
        echo "$last_cmd" | "$AI_SHELL_BINARY_NAME" "analyze this command"
    else
        echo "No previous command found"
    fi
}

# Enhanced prompt with shellf indicator
_ai_shell_setup_prompt() {
    if [[ -z "$AI_SHELL_PROMPT_SETUP" ]]; then
        AI_SHELL_PROMPT_SETUP=1
        # Add a subtle indicator that shellf is active
        PS1="🤖 $PS1"
    fi
}

# Set up the enhanced prompt
_ai_shell_setup_prompt

# Bash completion for shellf command
_shellf_completion() {
    local cur prev opts
    COMPREPLY=()
    cur="${COMP_WORDS[COMP_CWORD]}"
    prev="${COMP_WORDS[COMP_CWORD-1]}"
    opts="--capture --clear-session --stats --cleanup --help --version"
    
    case $prev in
        --capture)
            return 0
            ;;
        *)
            if [[ ${cur} == -* ]]; then
                COMPREPLY=( $(compgen -W "${opts}" -- ${cur}) )
                return 0
            fi
            ;;
    esac
}

# Register completion function if available
if command -v complete >/dev/null 2>&1; then
    complete -F _shellf_completion shellf
fi

# Debug information (only if explicitly enabled)
if [[ "$AI_SHELL_DEBUG" == "1" ]]; then
    echo "[Shellf] Bash plugin loaded with DEBUG trap" >&2
    echo "[Shellf] Binary: $(which "$AI_SHELL_BINARY_NAME")" >&2
    echo "[Shellf] Automatic capture: $(if [[ -n "$BASH_VERSION" ]]; then echo "enabled"; else echo "disabled"; fi)" >&2
fi

# Show usage information
echo "🤖 Shellf Bash plugin loaded!"
echo "   Automatic capture: $(if [[ -n "$BASH_VERSION" ]]; then echo "✅ enabled"; else echo "❌ disabled"; fi)"
echo "   Manual capture: sf <command>"
echo "   Analyze last: shellf_last"
echo "   Pipe mode: <cmd> 2>&1 | shellf"