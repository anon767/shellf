use clap::Parser;
use anyhow::Result;
use std::path::PathBuf;
use std::env;
use std::io::{self, Read, IsTerminal, Write};

mod output_store;
mod ai_client;
mod tool_executor;
mod privacy_filter;
mod config;
mod providers;
mod risk_assessor;
mod prompt;

use output_store::{OutputStore, CommandEntry};
use ai_client::{AIClient, ErrorContext};
use config::Config;
use privacy_filter::PrivacyFilter;
use tool_executor::ToolExecutor;

#[derive(Parser)]
#[command(name = "shellf")]
#[command(about = "AI-powered shell assistant")]
#[command(version)]
struct Cli {
    /// Your query or question about shell commands, errors, or system issues
    query: Vec<String>,
    
    /// Capture mode - used internally by zsh plugin
    #[arg(long, hide = true)]
    capture: bool,
    
    /// Command to capture (used with --capture)
    #[arg(long, hide = true)]
    command: Option<String>,
    
    /// Exit code (used with --capture)
    #[arg(long, hide = true)]
    exit_code: Option<i32>,
    
    /// Timestamp (used with --capture)
    #[arg(long, hide = true)]
    timestamp: Option<u64>,
    
    /// Clean up old database entries
    #[arg(long)]
    cleanup: bool,
    
    /// Clear command history for current shell session
    #[arg(long)]
    clear_session: bool,
    
    /// Show database statistics
    #[arg(long)]
    stats: bool,
}

fn get_query_input(cli: &Cli) -> Result<String> {
    if !cli.query.is_empty() {
        // Query provided as arguments
        Ok(cli.query.join(" "))
    } else {
        // Check if input is piped
        if !io::stdin().is_terminal() {
            let mut buffer = String::new();
            io::stdin().read_to_string(&mut buffer)?;
            Ok(buffer.trim().to_string())
        } else {
            // No query provided and no piped input
            Err(anyhow::anyhow!("No query provided. Usage: shellf <query> or echo 'query' | shellf"))
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Load configuration
    let config = Config::load()?;

    if cli.capture {
        // Internal capture mode used by zsh plugin
        handle_capture(
            cli.command.unwrap_or_default(),
            cli.exit_code.unwrap_or(0),
            cli.timestamp.unwrap_or_else(|| std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()),
            &config
        ).await
    } else if cli.clear_session {
        // Clear session mode - clear command history for current shell
        handle_clear_session(&config).await
    } else {
        // Main query mode - get query from args or stdin
        let query = get_query_input(&cli)?;
        handle_query(query, &config).await
    }
}

async fn handle_capture(command: String, exit_code: i32, timestamp: u64, config: &Config) -> Result<()> {
    // Use configured storage path
    let storage_path = config.get_storage_path();
    let mut store = OutputStore::new_with_path(storage_path)?;
    
    // Get current working directory
    let working_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    
    // Read stdout and stderr from temp files set by the zsh plugin
    let stdout_file = env::var("AI_SHELL_STDOUT_FILE").unwrap_or_default();
    let stderr_file = env::var("AI_SHELL_STDERR_FILE").unwrap_or_default();
    
    let stdout = if !stdout_file.is_empty() && std::path::Path::new(&stdout_file).exists() {
        std::fs::read_to_string(&stdout_file).unwrap_or_default()
    } else {
        String::new()
    };
    
    let stderr = if !stderr_file.is_empty() && std::path::Path::new(&stderr_file).exists() {
        std::fs::read_to_string(&stderr_file).unwrap_or_default()
    } else {
        String::new()
    };
    
    // Get shell PID from environment variable set by zsh plugin
    let shell_pid = env::var("AI_SHELL_PID")
        .unwrap_or_else(|_| std::process::id().to_string())
        .parse::<u32>()
        .unwrap_or_else(|_| std::process::id());
    
    // Apply privacy filtering to the output before storage
    let privacy_filter = PrivacyFilter::new(&config.privacy)?;
    let filtered_stdout = privacy_filter.filter_command_output(&stdout);
    let filtered_stderr = privacy_filter.filter_command_output(&stderr);
    
    // Create command entry with filtered output
    let entry = CommandEntry {
        command: command.clone(),
        exit_code,
        timestamp,
        stdout: filtered_stdout.content,
        stderr: filtered_stderr.content,
        working_dir,
        shell_pid,
    };
    
    store.store_command(entry)?;
    
    // Periodic cleanup - run cleanup every 10th command to keep database lean
    use std::time::{SystemTime, UNIX_EPOCH};
    let current_time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    if current_time % 10 == 0 {
        let _ = store.cleanup_old_entries(); // Ignore cleanup errors to not break command capture
    }
    
    Ok(())
}

async fn handle_clear_session(config: &Config) -> Result<()> {
    // Get shell PID from environment variable (same logic as capture)
    let shell_pid = env::var("AI_SHELL_PID")
        .unwrap_or_else(|_| std::process::id().to_string())
        .parse::<u32>()
        .unwrap_or_else(|_| std::process::id());
    
    // Use configured storage path
    let storage_path = config.get_storage_path();
    let mut store = OutputStore::new_with_path(storage_path)?;
    
    // Clear entries for this shell session
    store.clear_session_entries(shell_pid)?;
    
    println!("\x1b[32m✅ Cleared command history for shell session {}\x1b[0m", shell_pid);
    Ok(())
}

async fn handle_query(query: String, config: &Config) -> Result<()> {
    // Initialize components
    let ai_client = AIClient::new(config.ai.clone())?;
    let tool_executor = ToolExecutor::new();
    
    // Get recent commands for context
    let storage_path = config.get_storage_path();
    let store = OutputStore::new_with_path(storage_path)?;
    let commands = store.get_recent_commands(5);
    
    // Create context - always include system info, optionally include recent commands
    let mut context = if !commands.is_empty() {
        // Create context with recent commands
        ErrorContext::from_command_entries(&commands)?
    } else {
        // Create context with just system info and user query
        ErrorContext::from_query(&query)?
    };
    

    // Apply privacy filtering to command output if present
    let privacy_filter = PrivacyFilter::new(&config.privacy)?;
    
    if !context.stdout.is_empty() || !context.stderr.is_empty() {
        let filtered_stdout = privacy_filter.filter_command_output(&context.stdout);
        let filtered_stderr = privacy_filter.filter_command_output(&context.stderr);
        
        context.stdout = filtered_stdout.content;
        context.stderr = filtered_stderr.content;
        
        let total_filters = filtered_stdout.applied_filters.len() + filtered_stderr.applied_filters.len();
        if total_filters > 0 {
            println!("\x1b[33m🔒 Applied {} privacy filter(s)\x1b[0m", total_filters);
        }
    }
    
    // Display AI response with colored preamble
    let provider_display = match config.ai.primary_provider.as_str() {
        "huggingface" => {
            let model = config.ai.huggingface_model.as_deref().unwrap_or("distilgpt2");
            format!("huggingface/{}", model)
        }
        "bedrock" => "bedrock/claude".to_string(),
        "openai" => "openai/gpt-4".to_string(),
        "anthropic" => "anthropic/claude".to_string(),
        "gemini" => "gemini/pro".to_string(),
        _ => config.ai.primary_provider.clone(),
    };
    
    // Create and start spinner for AI processing
    print!("\n\x1b[36mshellf@{}\x1b[0m \x1b[90m>\x1b[0m ", provider_display);
    std::io::stdout().flush().unwrap();
    
    // Stream AI response
    let mut stream = ai_client.analyze_query_stream(&context, &query).await?;
    let mut accumulated_content = String::new();
    let mut suggested_tools: Option<Vec<crate::providers::SuggestedTool>> = None;
    
    use futures::StreamExt;
    while let Some(chunk) = stream.next().await {
        match chunk? {
            crate::providers::StreamChunk::Content(content) => {
                if !content.is_empty() {
                    print!("{}", content);
                    std::io::stdout().flush().unwrap();
                    accumulated_content.push_str(&content);
                }
            }
            crate::providers::StreamChunk::Tools(tools) => {
                suggested_tools = Some(tools);
            }
            crate::providers::StreamChunk::Done => {
                break;
            }
        }
    }
    
    println!(); // New line after streaming content
    
    // Check for suggested tools and execute with risk assessment
    if let Some(tools) = suggested_tools {
        if !tools.is_empty() {
            println!("\n\x1b[32m🔧 Suggested commands:\x1b[0m");
            for (i, tool) in tools.iter().enumerate() {
                let risk_color = match tool.risk_level {
                    crate::providers::RiskLevel::Safe => "\x1b[32m",      // Green
                    crate::providers::RiskLevel::Moderate => "\x1b[33m",  // Yellow
                    crate::providers::RiskLevel::High => "\x1b[31m",      // Red
                };
                println!("{}. \x1b[1m{}\x1b[0m {}({:?})\x1b[0m", 
                    i + 1, tool.command, risk_color, tool.risk_level);
                println!("   \x1b[90m{}\x1b[0m", tool.description);
            }
            
            // Execute tools with iterative feedback
            execute_tools_with_feedback(&ai_client, &tool_executor, &tools, &mut context, &query, &provider_display).await?;
        }
    }
    
    Ok(())
}

async fn execute_tools_with_feedback(
    ai_client: &AIClient,
    tool_executor: &ToolExecutor,
    initial_tools: &[crate::providers::SuggestedTool],
    context: &mut ErrorContext,
    original_query: &str,
    provider_display: &str,
) -> Result<()> {
    use indicatif::{ProgressBar, ProgressStyle};
    
    let mut current_tools = initial_tools.to_vec();
    let mut iteration = 0;
    let max_iterations = 5; // Prevent infinite loops
    let mut execution_history = Vec::new();
    
    while !current_tools.is_empty() && iteration < max_iterations {
        iteration += 1;
        println!("\n\x1b[36m🔄 Tool execution iteration {}\x1b[0m", iteration);
        
        // Execute current batch of tools using the tool_executor
        let mut tool_results = Vec::new();
        for (i, tool) in current_tools.iter().enumerate() {
            println!("\n{}. Command: {}", i + 1, tool.command);
            println!("   Description: {}", tool.description);
            
            // Use the tool executor's risk assessment and execution
            let risk_assessor = &tool_executor.risk_assessor;
            let final_risk = risk_assessor.assess_tool_risk(tool);
            
            if !risk_assessor.get_user_consent(&tool.command, &final_risk)? {
                println!("   ⏭️  Skipped by user");
                continue;
            }
            
            // Execute using tool executor's method
            println!("   🔄 Executing...");
            let result = tool_executor.execute_command(&tool.command).await?;
            
            if result.exit_code == 0 {
                println!("   ✅ Success");
                if !result.stdout.is_empty() {
                    println!("   Output: {}", result.stdout.lines().next().unwrap_or(""));
                }
            } else {
                println!("   ❌ Failed (exit code: {})", result.exit_code);
                if !result.stderr.is_empty() {
                    println!("   Error: {}", result.stderr.lines().next().unwrap_or(""));
                }
            }
            
            tool_results.push((tool.clone(), result));
        }
        
        // If no tools were executed, break
        if tool_results.is_empty() {
            break;
        }
        
        // Add results to execution history
        execution_history.extend(tool_results.clone());
        
        // Create feedback prompt with tool execution results
        let feedback_prompt = create_feedback_prompt(original_query, &tool_results, iteration);
        
        // Update context with latest tool execution results
        if let Some((_, last_result)) = tool_results.last() {
            context.stdout = last_result.stdout.clone();
            context.stderr = last_result.stderr.clone();
            context.exit_code = last_result.exit_code;
        }
        
        // Ask AI to analyze results and suggest next steps
        let spinner = ProgressBar::new_spinner();
        spinner.set_style(
            ProgressStyle::default_spinner()
                .template("{spinner:.cyan} {msg}")
                .unwrap()
        );
        spinner.set_message("Analyzing tool results...");
        spinner.enable_steady_tick(std::time::Duration::from_millis(120));
        
        let follow_up_response = ai_client.analyze_query(context, &feedback_prompt).await?;
        spinner.finish_and_clear();
        
        // Display follow-up response
        println!("\n\x1b[36mshellf@{}\x1b[0m \x1b[90m>\x1b[0m", provider_display);
        println!("{}", follow_up_response.content);
        
        // Check if AI suggests more tools
        if let Some(new_tools) = follow_up_response.suggested_tools {
            if !new_tools.is_empty() {
                println!("\n\x1b[32m🔧 Additional suggested commands:\x1b[0m");
                for (i, tool) in new_tools.iter().enumerate() {
                    let risk_color = match tool.risk_level {
                        crate::providers::RiskLevel::Safe => "\x1b[32m",
                        crate::providers::RiskLevel::Moderate => "\x1b[33m",
                        crate::providers::RiskLevel::High => "\x1b[31m",
                    };
                    println!("{}. \x1b[1m{}\x1b[0m {}({:?})\x1b[0m", 
                        i + 1, tool.command, risk_color, tool.risk_level);
                    println!("   \x1b[90m{}\x1b[0m", tool.description);
                }
                current_tools = new_tools;
            } else {
                println!("\n\x1b[32m✅ No additional tools suggested - task appears complete\x1b[0m");
                break;
            }
        } else {
            println!("\n\x1b[32m✅ No additional tools suggested - task appears complete\x1b[0m");
            break;
        }
    }
    
    if iteration >= max_iterations {
        println!("\n\x1b[33m⚠️  Reached maximum iterations ({}), stopping tool execution\x1b[0m", max_iterations);
    }
    
    Ok(())
}

fn create_feedback_prompt(
    original_query: &str,
    tool_results: &[(crate::providers::SuggestedTool, crate::tool_executor::ExecutionResult)],
    iteration: u32,
) -> String {
    let mut prompt = format!(
        "Original user query: {}\n\nIteration {}: I executed the following commands and got these results:\n\n",
        original_query, iteration
    );
    
    for (i, (tool, result)) in tool_results.iter().enumerate() {
        prompt.push_str(&format!(
            "{}. Command: {}\n   Description: {}\n   Exit code: {}\n",
            i + 1, tool.command, tool.description, result.exit_code
        ));
        
        if !result.stdout.is_empty() {
            prompt.push_str(&format!("   Stdout: {}\n", result.stdout.trim()));
        }
        
        if !result.stderr.is_empty() {
            prompt.push_str(&format!("   Stderr: {}\n", result.stderr.trim()));
        }
        
        prompt.push('\n');
    }
    
    prompt.push_str("Based on these results, please:\n");
    prompt.push_str("1. Analyze if the original query has been answered\n");
    prompt.push_str("2. If not, suggest the next commands to run\n");
    prompt.push_str("3. Otherwise confirm completion and summarize what was accomplished\n");
    
    prompt
}