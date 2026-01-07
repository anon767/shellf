use std::collections::HashSet;
use std::io::{self, Write};
use anyhow::Result;
use crate::providers::{SuggestedTool, RiskLevel};

/// Risk assessor for evaluating command safety
pub struct RiskAssessor {
    high_risk_commands: HashSet<String>,
    high_risk_patterns: Vec<&'static str>,
}

impl Default for RiskAssessor {
    fn default() -> Self {
        Self::new()
    }
}

impl RiskAssessor {
    pub fn new() -> Self {
        let mut high_risk_commands = HashSet::new();
        
        // Destructive commands
        for cmd in ["rm", "rmdir", "dd", "mkfs", "fdisk", "format", "del", "deltree",
                   "sudo", "su", "chmod", "chown", "passwd", "usermod", "userdel",
                   "iptables", "ufw", "firewall-cmd"] {
            high_risk_commands.insert(cmd.to_string());
        }
        
        let high_risk_patterns = vec![
            r"rm\s+.*-[rf]",           // rm with -r or -f flags
            r">\s*/dev/",              // Redirecting to device files
            r"curl.*\|\s*sh",          // Piping curl to shell
            r"wget.*\|\s*sh",          // Piping wget to shell
            r"chmod\s+777",            // Making files world writable
            r"sudo\s+",                // Any sudo command
        ];
        
        Self {
            high_risk_commands,
            high_risk_patterns,
        }
    }
    
    /// Assess the risk of a command using both LLM output and heuristics
    pub fn assess_command_risk(&self, command: &str, llm_risk: Option<RiskLevel>) -> RiskLevel {
        let heuristic_risk = self.assess_heuristic_risk(command);
        
        // Take the higher of LLM and heuristic risks
        match (llm_risk, heuristic_risk) {
            (Some(RiskLevel::High), _) | (_, RiskLevel::High) => RiskLevel::High,
            (Some(RiskLevel::Moderate), _) | (_, RiskLevel::Moderate) => RiskLevel::Moderate,
            _ => RiskLevel::Safe,
        }
    }
    
    /// Assess risk using heuristics only
    fn assess_heuristic_risk(&self, command: &str) -> RiskLevel {
        let parts: Vec<&str> = command.split_whitespace().collect();
        if parts.is_empty() {
            return RiskLevel::Safe;
        }
        
        let cmd = parts[0];
        
        // Check for high-risk commands
        if self.high_risk_commands.contains(cmd) {
            return match cmd {
                "rm" if !command.contains("-r") && !command.contains("-f") => RiskLevel::Moderate,
                "chmod" if !command.contains("777") && !command.contains("666") => RiskLevel::Moderate,
                "sudo" => RiskLevel::Moderate, // sudo is moderate, not high
                _ => RiskLevel::High,
            };
        }
        
        // Check high-risk patterns
        for pattern in &self.high_risk_patterns {
            if let Ok(regex) = regex::Regex::new(pattern) {
                if regex.is_match(command) {
                    return if pattern.contains("sudo") { RiskLevel::Moderate } else { RiskLevel::High };
                }
            }
        }
        
        // Check for moderate risk indicators
        if self.is_moderate_risk(command, &parts) {
            return RiskLevel::Moderate;
        }
        
        RiskLevel::Safe
    }
    
    /// Check for moderate risk indicators
    fn is_moderate_risk(&self, command: &str, parts: &[&str]) -> bool {
        let cmd = parts[0];
        
        // Package managers, file operations, network operations
        matches!(cmd, "npm" | "pip" | "gem" | "cargo" | "go" | "composer" | 
                     "cp" | "mv" | "ln" | "mkdir" | "curl" | "wget" | "ssh" | "scp") ||
        command.contains('>') || command.contains(">>") ||
        command.contains("| sh") || command.contains("| bash")
    }
    
    /// Assess the risk of a suggested tool, combining LLM and heuristic assessment
    pub fn assess_tool_risk(&self, tool: &SuggestedTool) -> RiskLevel {
        self.assess_command_risk(&tool.command, Some(tool.risk_level.clone()))
    }
    
    /// Check if a risk level requires user consent
    pub fn requires_user_consent(&self, risk_level: &RiskLevel) -> bool {
        matches!(risk_level, RiskLevel::High | RiskLevel::Moderate)
    }
    
    /// Get user consent for risky commands
    pub fn get_user_consent(&self, command: &str, risk_level: &RiskLevel) -> Result<bool> {
        if !self.requires_user_consent(risk_level) {
            return Ok(true);
        }
        
        let (warning, prompt) = match risk_level {
            RiskLevel::High => (
                format!("⚠️  WARNING: '{}' is potentially destructive!", command),
                "Type 'yes' to confirm: "
            ),
            RiskLevel::Moderate => (
                format!("'{}' may modify your system.", command),
                "Execute? (y/N): "
            ),
            RiskLevel::Safe => return Ok(true),
        };
        
        println!("\n{}", warning);
        print!("{}", prompt);
        io::stdout().flush()?;
        
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim().to_lowercase();
        
        Ok(match risk_level {
            RiskLevel::High => input == "yes",
            RiskLevel::Moderate => input.starts_with('y'),
            RiskLevel::Safe => true,
        })
    }
}