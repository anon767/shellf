use anyhow::Result;
use std::process::Command;
use crate::ai_client::ErrorContext;
use crate::providers::{SuggestedTool, RiskLevel};
use crate::risk_assessor::RiskAssessor;

/// Result of tool execution
#[derive(Debug, Clone)]
pub struct ExecutionResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Tool executor for running suggested commands
pub struct ToolExecutor {
    pub risk_assessor: RiskAssessor,
}

impl ToolExecutor {
    pub fn new() -> Self {
        Self {
            risk_assessor: RiskAssessor::new(),
        }
    }

    /// Execute suggested tools with user confirmation
    pub async fn execute_suggested_tools(&self, tools: &[SuggestedTool], _context: &ErrorContext) -> Result<()> {
        if tools.is_empty() {
            return Ok(());
        }
        
        for (i, tool) in tools.iter().enumerate() {
            println!("\n{}. Command: {}", i + 1, tool.command);
            println!("   Description: {}", tool.description);
            
            // Assess risk using both LLM output and heuristics
            let final_risk = self.risk_assessor.assess_tool_risk(tool);
            
            let risk_color = match final_risk {
                RiskLevel::Safe => "\x1b[32m",      // Green
                RiskLevel::Moderate => "\x1b[33m",  // Yellow
                RiskLevel::High => "\x1b[31m",      // Red
            };
            println!("   Risk: {}{:?}\x1b[0m", risk_color, final_risk);
            
            // Get user consent for risky commands using risk assessor
            if !self.risk_assessor.get_user_consent(&tool.command, &final_risk)? {
                println!("   ⏭️  Skipped by user");
                continue;
            }
            
            // Execute the command
            println!("   🔄 Executing...");
            let result = self.execute_command(&tool.command).await?;
            
            if result.exit_code == 0 {
                println!("   ✅ Success");
                if !result.stdout.trim().is_empty() {
                    println!("   Output:");
                    for line in result.stdout.lines() {
                        println!("     {}", line);
                    }
                }
            } else {
                println!("   ❌ Failed (exit code: {})", result.exit_code);
                if !result.stderr.trim().is_empty() {
                    println!("   Error:");
                    for line in result.stderr.lines() {
                        println!("     {}", line);
                    }
                }
            }
        }
        
        Ok(())
    }

    /// Execute a single command
    pub async fn execute_command(&self, command: &str) -> Result<ExecutionResult> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(command)
            .output()?;
        
        Ok(ExecutionResult {
            exit_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        })
    }
}

impl Default for ToolExecutor {
    fn default() -> Self {
        Self::new()
    }
}