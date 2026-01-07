use crate::ai_client::ErrorContext;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSuggestion {
    pub command: String,
    pub description: String,
    pub risk_level: String, // "safe", "moderate", "high"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIResponseFormat {
    pub explanation: String,
    pub tools: Option<Vec<ToolSuggestion>>,
}

pub struct PromptBuilder;

impl PromptBuilder {
    pub fn build_system_prompt(context: &ErrorContext) -> String {
        format!(
            "You are a helpful shell debugging assistant invoked via the command 'shellf' by the user. Your primary job is to help the user with their specific request or question. Any command history or context provided is just background information to help you understand their environment.

System: {} on {}

When you want to run commands to help the user, include them as JSON objects anywhere in your response using this format:
{{\"command\": \"exact command to run\", \"description\": \"what this command does\", \"risk_level\": \"safe|moderate|high\"}}

GUIDELINES:
- Focus on the user's actual request/question first and foremost
- Command history is just context - don't assume they want help with recent commands unless explicitly asked
- Explain clearly in natural language
- Only suggest commands that directly help with their specific request
- Use risk_level: \"safe\" for read-only commands, \"moderate\" for system changes, \"high\" for destructive operations
- You can include multiple JSON command objects in your response
- Any privacy sensitive information is redacted - ask user to provide it in ENV var if needed",
            context.system_info.shell, context.system_info.os
        )
    }

    pub fn build_user_message(context: &ErrorContext, user_query: &str) -> String {
        let mut message = format!("PRIMARY USER REQUEST: {}\n\n", user_query);
        
        message.push_str("The following is context information to help you understand the user's environment, but your main task is to address the user's request above:\n\n");
        
        // Show all recent command history if available
        if !context.recent_commands.is_empty() {
            message.push_str("Recent Command History (most recent first):\n");
            for (i, cmd) in context.recent_commands.iter().enumerate() {
                message.push_str(&format!(
                    "{}. Command: {}\n   Exit Code: {}\n   Working Directory: {}\n",
                    i + 1, cmd.command, cmd.exit_code, cmd.working_dir.display()
                ));
                
                if !cmd.stdout.is_empty() {
                    message.push_str(&format!(
                        "   Stdout: {}\n",
                        cmd.stdout.chars().take(500).collect::<String>()
                    ));
                }
                
                if !cmd.stderr.is_empty() {
                    message.push_str(&format!(
                        "   Stderr: {}\n",
                        cmd.stderr.chars().take(500).collect::<String>()
                    ));
                }
                
                message.push('\n');
            }
        } else if !context.command.is_empty() {
            // Fallback to single command context
            message.push_str(&format!(
                "Recent Command: {}\nExit Code: {}\nWorking Directory: {}\n",
                context.command,
                context.exit_code,
                context.working_dir.display()
            ));
            
            if !context.stdout.is_empty() {
                message.push_str(&format!(
                    "Stdout: {}\n",
                    context.stdout.chars().take(1000).collect::<String>()
                ));
            }
            
            if !context.stderr.is_empty() {
                message.push_str(&format!(
                    "Stderr: {}\n",
                    context.stderr.chars().take(1000).collect::<String>()
                ));
            }
        }
        
        message.push_str("\nPlease focus on helping with the user's request. The context above is only provided for additional information if relevant.");
        
        message
    }

    pub fn parse_response(content: &str) -> Result<AIResponseFormat, serde_json::Error> {
        // Extract JSON tool objects from the natural language response
        let mut tools = Vec::new();
        let mut clean_content = content.to_string();
        
        // Find all JSON objects that look like tool suggestions
        let mut start_pos = 0;
        while let Some(json_start) = clean_content[start_pos..].find('{') {
            let absolute_start = start_pos + json_start;
            
            // Find the matching closing brace
            let mut brace_count = 0;
            let mut json_end = None;
            
            for (i, ch) in clean_content[absolute_start..].char_indices() {
                match ch {
                    '{' => brace_count += 1,
                    '}' => {
                        brace_count -= 1;
                        if brace_count == 0 {
                            json_end = Some(absolute_start + i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            
            if let Some(end_pos) = json_end {
                let json_str = &clean_content[absolute_start..=end_pos];
                
                // Try to parse as a tool suggestion
                if let Ok(tool) = serde_json::from_str::<ToolSuggestion>(json_str) {
                    // Check if it has the required fields for a tool
                    if !tool.command.is_empty() && !tool.description.is_empty() {
                        tools.push(tool);
                        
                        // Remove the JSON from the content to clean it up
                        clean_content.replace_range(absolute_start..=end_pos, "");
                        start_pos = absolute_start;
                        continue;
                    }
                }
                
                start_pos = end_pos + 1;
            } else {
                break;
            }
        }
        
        // Clean up any extra whitespace left from JSON removal
        clean_content = clean_content
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        
        Ok(AIResponseFormat {
            explanation: clean_content,
            tools: if tools.is_empty() { None } else { Some(tools) },
        })
    }
}