use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};

/// Pattern for filtering sensitive data
#[derive(Debug, Clone)]
struct FilterPattern {
    regex: Regex,
    replacement: String,
    description: String,
}

/// Result of privacy filtering
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilteredOutput {
    pub content: String,
    pub applied_filters: Vec<String>,
    pub original_size: usize,
    pub filtered_size: usize,
}

/// Privacy filter for removing sensitive information
pub struct PrivacyFilter {
    patterns: Vec<FilterPattern>,
    max_output_size: usize,
}

impl PrivacyFilter {
    /// Create a new privacy filter with configuration
    pub fn new(config: &crate::config::PrivacyConfig) -> Result<Self> {
        let mut patterns = Self::create_default_patterns()?;
        
        // Add custom patterns from configuration
        for custom_pattern in &config.custom_filter_patterns {
            patterns.push(FilterPattern {
                regex: Regex::new(custom_pattern)?,
                replacement: "[CUSTOM_FILTERED]".to_string(),
                description: "Custom filter pattern".to_string(),
            });
        }
        
        Ok(Self {
            patterns,
            max_output_size: config.max_output_size_kb * 1024,
        })
    }

    /// Create a new privacy filter with default patterns
    pub fn default() -> Result<Self> {
        let patterns = Self::create_default_patterns()?;
        
        Ok(Self {
            patterns,
            max_output_size: 64 * 1024, // 64KB
        })
    }

    /// Filter command output for sensitive information
    pub fn filter_command_output(&self, output: &str) -> FilteredOutput {
        let original_size = output.len();
        let (mut filtered_content, mut applied_filters) = self.detect_and_filter(output);
        
        // Truncate if too large
        if filtered_content.len() > self.max_output_size {
            filtered_content.truncate(self.max_output_size);
            filtered_content.push_str("\n... [Output truncated to 64KB for privacy and size limits]");
            applied_filters.push("Output size truncation".to_string());
        }
        
        FilteredOutput {
            content: filtered_content.clone(),
            applied_filters,
            original_size,
            filtered_size: filtered_content.len(),
        }
    }

    /// Detect and filter sensitive patterns
    fn detect_and_filter(&self, text: &str) -> (String, Vec<String>) {
        let mut filtered_text = text.to_string();
        let mut applied_filters = Vec::new();
        
        for pattern in &self.patterns {
            if pattern.regex.is_match(&filtered_text) {
                filtered_text = pattern.regex.replace_all(&filtered_text, &pattern.replacement).to_string();
                applied_filters.push(pattern.description.clone());
            }
        }
        
        (filtered_text, applied_filters)
    }

    /// Create default filter patterns
    fn create_default_patterns() -> Result<Vec<FilterPattern>> {
        let patterns = vec![
            // API Keys - various formats
            FilterPattern {
                regex: Regex::new(r"(?i)(api[_-]?key|token|secret)[=:\s]+[a-zA-Z0-9_-]{20,}")?,
                replacement: "[API_KEY_FILTERED]".to_string(),
                description: "API key or token".to_string(),
            },
            // Bearer tokens
            FilterPattern {
                regex: Regex::new(r"(?i)bearer\s+[a-zA-Z0-9_-]{20,}")?,
                replacement: "Bearer [TOKEN_FILTERED]".to_string(),
                description: "Bearer token".to_string(),
            },
            // AWS access keys
            FilterPattern {
                regex: Regex::new(r"AKIA[0-9A-Z]{16}")?,
                replacement: "[AWS_ACCESS_KEY_FILTERED]".to_string(),
                description: "AWS access key".to_string(),
            },
            // GitHub tokens
            FilterPattern {
                regex: Regex::new(r"gh[pousr]_[A-Za-z0-9_]{36,255}")?,
                replacement: "[GITHUB_TOKEN_FILTERED]".to_string(),
                description: "GitHub token".to_string(),
            },
            // JWT tokens
            FilterPattern {
                regex: Regex::new(r"eyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]*\.[A-Za-z0-9_-]*")?,
                replacement: "[JWT_TOKEN_FILTERED]".to_string(),
                description: "JWT token".to_string(),
            },
            // File paths with user directories (Unix)
            FilterPattern {
                regex: Regex::new(r"/(?:home|Users)/[^/\s]+")?,
                replacement: "/[USER_HOME]".to_string(),
                description: "User home directory path".to_string(),
            },
            // File paths with user directories (Windows)
            FilterPattern {
                regex: Regex::new(r"C:\\Users\\[^\\]+")?,
                replacement: "C:\\Users\\[USER]".to_string(),
                description: "Windows user directory path".to_string(),
            },
            // IP addresses (IPv4)
            FilterPattern {
                regex: Regex::new(r"\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}\b")?,
                replacement: "[IP_ADDRESS]".to_string(),
                description: "IPv4 address".to_string(),
            },
            // IP addresses (IPv6)
            FilterPattern {
                regex: Regex::new(r"\b(?:[0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}\b")?,
                replacement: "[IPV6_ADDRESS]".to_string(),
                description: "IPv6 address".to_string(),
            },
            // Email addresses
            FilterPattern {
                regex: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Z|a-z]{2,}\b")?,
                replacement: "[EMAIL_FILTERED]".to_string(),
                description: "Email address".to_string(),
            },
            // URLs with credentials
            FilterPattern {
                regex: Regex::new(r"https?://[^:]+:[^@]+@[^\s]+")?,
                replacement: "https://[USER]:[PASSWORD]@[HOST]".to_string(),
                description: "URL with credentials".to_string(),
            },
            // Environment variables with sensitive names
            FilterPattern {
                regex: Regex::new(r"(?i)(password|secret|key|token|auth|credential)=[^\s]+")?,
                replacement: "$1=[FILTERED]".to_string(),
                description: "Sensitive environment variable".to_string(),
            },
            // SSH private keys
            FilterPattern {
                regex: Regex::new(r"-----BEGIN [A-Z ]+PRIVATE KEY-----[\s\S]*?-----END [A-Z ]+PRIVATE KEY-----")?,
                replacement: "[SSH_PRIVATE_KEY_FILTERED]".to_string(),
                description: "SSH private key".to_string(),
            },
            // Database connection strings
            FilterPattern {
                regex: Regex::new(r"(?i)(mysql|postgres|mongodb)://[^:]+:[^@]+@[^\s]+")?,
                replacement: "$1://[USER]:[PASSWORD]@[HOST]".to_string(),
                description: "Database connection string".to_string(),
            },
            // Credit card numbers (basic pattern)
            FilterPattern {
                regex: Regex::new(r"\b(?:\d{4}[-\s]?){3}\d{4}\b")?,
                replacement: "[CREDIT_CARD_FILTERED]".to_string(),
                description: "Credit card number".to_string(),
            },
        ];
        
        Ok(patterns)
    }
}

impl Default for PrivacyFilter {
    fn default() -> Self {
        Self::default().expect("Failed to create default PrivacyFilter")
    }
}