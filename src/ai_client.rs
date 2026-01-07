use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use futures::Stream;
use std::pin::Pin;

use crate::providers::{AIProvider, AIResponse, BedrockProvider, GenAIProvider, LocalHFProvider, StreamChunk};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIConfig {
    pub primary_provider: String,
    pub fallback_providers: Vec<String>,
    pub api_keys: HashMap<String, String>,
    pub custom_endpoints: HashMap<String, String>,
    pub timeout_seconds: u64,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub huggingface_model: Option<String>,
    pub bedrock_model: Option<String>,
}

impl Default for AIConfig {
    fn default() -> Self {
        Self {
            primary_provider: "bedrock".to_string(),
            fallback_providers: vec!["huggingface".to_string(), "openai".to_string()],
            api_keys: HashMap::new(),
            custom_endpoints: HashMap::new(),
            timeout_seconds: 30,
            max_tokens: Some(4096),
            temperature: Some(0.7),
            huggingface_model: Some("microsoft/DialoGPT-small".to_string()),
            bedrock_model: Some("anthropic.claude-3-sonnet-20240229-v1:0".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub architecture: String,
    pub shell: String,
    pub shell_version: String,
    pub working_directory: PathBuf,
    pub environment_vars: HashMap<String, String>,
    pub detected_languages: Vec<LanguageInfo>,
    pub system_uptime: Option<Duration>,
    pub available_memory: Option<u64>,
    pub cpu_info: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageInfo {
    pub language: String,
    pub version: String,
    pub detected_from: String,
}

#[derive(Debug, Clone)]
pub struct ErrorContext {
    pub command: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub system_info: SystemInfo,
    pub working_dir: PathBuf,
    pub recent_commands: Vec<crate::output_store::CommandEntry>,
}

pub struct AIClient {
    config: AIConfig,
}

impl AIClient {
    pub fn new(config: AIConfig) -> Result<Self> {
        Ok(Self { config })
    }

    pub async fn analyze_query(&self, context: &ErrorContext, user_query: &str) -> Result<AIResponse> {
        // Try primary provider
        if let Ok(response) = self.try_provider(&self.config.primary_provider, context, user_query).await {
            return Ok(response);
        }

        // Try fallback providers
        for provider in &self.config.fallback_providers {
            if let Ok(response) = self.try_provider(provider, context, user_query).await {
                return Ok(response);
            }
        }

        Err(anyhow!("All AI providers failed"))
    }

    pub async fn analyze_query_stream(&self, context: &ErrorContext, user_query: &str) -> Result<Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>> {
        // Try primary provider first
        if let Ok(stream) = self.try_provider_stream(&self.config.primary_provider, context, user_query).await {
            return Ok(stream);
        }

        // Try fallback providers
        for provider in &self.config.fallback_providers {
            if let Ok(stream) = self.try_provider_stream(provider, context, user_query).await {
                return Ok(stream);
            }
        }

        Err(anyhow!("All AI providers failed"))
    }

    async fn try_provider(&self, provider: &str, context: &ErrorContext, user_query: &str) -> Result<AIResponse> {
        match provider {
            "bedrock" => {
                let model = self.config.bedrock_model.as_deref().unwrap_or("anthropic.claude-3-sonnet-20240229-v1:0");
                let bedrock = BedrockProvider::new_with_model(model).await?;
                bedrock.analyze_with_query(context, user_query).await
            }
            "huggingface" => {
                let model = self.config.huggingface_model.as_deref().unwrap_or("distilgpt2");
                let hf = LocalHFProvider::new_with_model(model).await?;
                hf.analyze_with_query(context, user_query).await
            }
            "openai" | "anthropic" | "gemini" => {
                let genai = GenAIProvider::new(provider)?;
                genai.analyze_with_query(context, user_query).await
            }
            _ => Err(anyhow!("Unsupported provider: {}", provider))
        }
    }

    async fn try_provider_stream(&self, provider: &str, context: &ErrorContext, user_query: &str) -> Result<Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>> {
        match provider {
            "bedrock" => {
                let model = self.config.bedrock_model.as_deref().unwrap_or("anthropic.claude-3-sonnet-20240229-v1:0");
                let bedrock = BedrockProvider::new_with_model(model).await?;
                bedrock.analyze_with_query_stream(context, user_query).await
            }
            "huggingface" => {
                let model = self.config.huggingface_model.as_deref().unwrap_or("distilgpt2");
                let hf = LocalHFProvider::new_with_model(model).await?;
                hf.analyze_with_query_stream(context, user_query).await
            }
            "openai" | "anthropic" | "gemini" => {
                let genai = GenAIProvider::new(provider)?;
                genai.analyze_with_query_stream(context, user_query).await
            }
            _ => Err(anyhow!("Unsupported provider: {}", provider))
        }
    }
}

impl ErrorContext {
    pub fn from_command_entries(entries: &[crate::output_store::CommandEntry]) -> Result<Self> {
        if entries.is_empty() {
            return Err(anyhow!("No command entries provided"));
        }

        let primary = &entries[0];
        let system_info = SystemInfo::collect()?;

        Ok(Self {
            command: primary.command.clone(),
            exit_code: primary.exit_code,
            stdout: primary.stdout.clone(),
            stderr: primary.stderr.clone(),
            system_info,
            working_dir: primary.working_dir.clone(),
            recent_commands: entries.to_vec(),
        })
    }

    pub fn from_query(query: &str) -> Result<Self> {
        let system_info = SystemInfo::collect()?;
        let working_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        Ok(Self {
            command: format!("User query: {}", query),
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
            system_info,
            working_dir,
            recent_commands: Vec::new(),
        })
    }
}

impl SystemInfo {
    pub fn collect() -> Result<Self> {
        use std::process::Command;
        
        let os = std::env::consts::OS.to_string();
        let architecture = std::env::consts::ARCH.to_string();
        
        let shell = std::env::var("SHELL")
            .unwrap_or_else(|_| "unknown".to_string())
            .split('/')
            .last()
            .unwrap_or("unknown")
            .to_string();

        let shell_version = if shell == "zsh" {
            Command::new("zsh").arg("--version").output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .unwrap_or_else(|| "unknown".to_string())
                .lines()
                .next()
                .unwrap_or("unknown")
                .to_string()
        } else {
            "unknown".to_string()
        };

        Ok(Self {
            os: os.clone(),
            os_version: "unknown".to_string(),
            architecture,
            shell,
            shell_version,
            working_directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            environment_vars: HashMap::new(),
            detected_languages: Vec::new(),
            system_uptime: None,
            available_memory: None,
            cpu_info: None,
        })
    }
}