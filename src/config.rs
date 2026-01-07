use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::env;
use std::io::{self, Write};
use crate::ai_client::AIConfig;

/// Main configuration structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub ai: AIConfig,
    pub privacy: PrivacyConfig,
    pub storage: StorageConfig,
    pub ui: UIConfig,
}

/// Privacy configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyConfig {
    pub max_output_size_kb: usize,
    pub filter_file_paths: bool,
    pub filter_api_keys: bool,
    pub filter_ip_addresses: bool,
    pub custom_filter_patterns: Vec<String>,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            max_output_size_kb: 64,
            filter_file_paths: true,
            filter_api_keys: true,
            filter_ip_addresses: true,
            custom_filter_patterns: vec![],
        }
    }
}

/// Storage configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    pub max_entries: usize,
    pub retention_days: u32,
    pub storage_path: Option<PathBuf>,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            max_entries: 100,
            retention_days: 7,
            storage_path: None,
        }
    }
}

/// UI configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIConfig {
    pub spinner_style: String,
    pub show_command_preview: bool,
    pub auto_confirm_safe_commands: bool,
}

impl Default for UIConfig {
    fn default() -> Self {
        Self {
            spinner_style: "dots".to_string(),
            show_command_preview: true,
            auto_confirm_safe_commands: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ai: AIConfig::default(),
            privacy: PrivacyConfig::default(),
            storage: StorageConfig::default(),
            ui: UIConfig::default(),
        }
    }
}

impl Config {
    /// Load configuration from file or create default
    pub fn load() -> Result<Self> {
        let config_path = Self::get_config_path()?;
        
        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let mut config: Config = toml::from_str(&content)?;
            
            // Load API keys from environment variables
            config.load_api_keys_from_env()?;
            
            // Validate the configuration
            config.validate()?;
            
            Ok(config)
        } else {
            // Create default configuration with interactive prompts
            let mut config = Config::default();
            config.setup_first_run()?;
            config.save()?;
            Ok(config)
        }
    }

    /// Save configuration to file
    pub fn save(&self) -> Result<()> {
        let config_path = Self::get_config_path()?;
        
        // Create directory if it doesn't exist
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&config_path, content)?;
        
        println!("Configuration saved to: {}", config_path.display());
        Ok(())
    }

    /// Get the configuration file path
    fn get_config_path() -> Result<PathBuf> {
        let config_dir = dirs::home_dir()
            .ok_or_else(|| anyhow!("Could not determine home directory"))?
            .join(".shellf");
        
        Ok(config_dir.join("config.toml"))
    }

    /// Load API keys from environment variables
    fn load_api_keys_from_env(&mut self) -> Result<()> {
        // Common environment variable names for AI providers
        let env_mappings = [
            ("openai", "OPENAI_API_KEY"),
            ("anthropic", "ANTHROPIC_API_KEY"),
            ("gemini", "GEMINI_API_KEY"),
            ("huggingface", "HUGGINGFACE_API_KEY"),
        ];

        for (provider, env_var) in env_mappings {
            if let Ok(api_key) = env::var(env_var) {
                if !api_key.is_empty() {
                    self.ai.api_keys.insert(provider.to_string(), api_key);
                }
            }
        }

        // For Bedrock, check for AWS credentials or profile
        if self.has_aws_credentials() {
            self.ai.api_keys.insert("bedrock".to_string(), "aws_profile".to_string());
        }

        Ok(())
    }

    /// Check if AWS credentials are available (either via environment or profile)
    fn has_aws_credentials(&self) -> bool {
        // Check for explicit AWS credentials
        if env::var("AWS_ACCESS_KEY_ID").is_ok() && env::var("AWS_SECRET_ACCESS_KEY").is_ok() {
            return true;
        }

        // Check for AWS profile
        if env::var("AWS_PROFILE").is_ok() {
            return true;
        }

        // Check for default AWS credentials file
        if let Some(home) = dirs::home_dir() {
            let credentials_path = home.join(".aws").join("credentials");
            if credentials_path.exists() {
                return true;
            }
        }

        false
    }

    /// Setup configuration for first run with interactive prompts
    fn setup_first_run(&mut self) -> Result<()> {
        println!("Welcome to Shellf CLI!");
        println!("Setting up configuration for first run...\n");

        // Prompt for primary AI provider
        self.prompt_for_primary_provider()?;
        
        // Prompt for API keys if not in environment
        self.prompt_for_api_keys()?;

        // Set up storage path
        if self.storage.storage_path.is_none() {
            let default_path = dirs::home_dir()
                .ok_or_else(|| anyhow!("Could not determine home directory"))?
                .join(".shellf");
            self.storage.storage_path = Some(default_path);
        }

        println!("\nConfiguration setup complete!");
        Ok(())
    }

    /// Prompt user for primary AI provider
    fn prompt_for_primary_provider(&mut self) -> Result<()> {
        println!("Available AI providers:");
        println!("1. OpenAI (GPT-4, GPT-3.5)");
        println!("2. Anthropic (Claude)");
        println!("3. Google Gemini");
        println!("4. AWS Bedrock");
        println!("5. HuggingFace (Local models)");

        print!("Select primary provider (1-5) [default: 4]: ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let choice = input.trim();

        self.ai.primary_provider = match choice {
            "1" => "openai".to_string(),
            "2" => "anthropic".to_string(),
            "3" => "gemini".to_string(),
            "4" => "bedrock".to_string(),
            _ => "bedrock".to_string(), // Default to AWS Bedrock
        };

        // If HuggingFace is selected, prompt for model selection
        if self.ai.primary_provider == "huggingface" {
            self.prompt_for_huggingface_model()?;
        }

        // If Bedrock is selected, prompt for model selection
        if self.ai.primary_provider == "bedrock" {
            self.prompt_for_bedrock_model()?;
        }

        println!("Selected: {}", self.ai.primary_provider);
        Ok(())
    }

    /// Prompt user for Bedrock model selection
    fn prompt_for_bedrock_model(&mut self) -> Result<()> {
        println!("\nAvailable AWS Bedrock models:");
        println!("1. anthropic.claude-3-sonnet-20240229-v1:0 (Recommended - balanced performance)");
        println!("2. anthropic.claude-3-haiku-20240307-v1:0 (Fast and cost-effective)");
        println!("3. anthropic.claude-3-opus-20240229-v1:0 (Most capable, slower)");
        println!("4. anthropic.claude-v2:1 (Previous generation Claude)");
        println!("5. Custom model (enter model ID)");

        print!("Select model (1-5) [default: 1]: ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let choice = input.trim();

        self.ai.bedrock_model = Some(match choice {
            "2" => "anthropic.claude-3-haiku-20240307-v1:0".to_string(),
            "3" => "anthropic.claude-3-opus-20240229-v1:0".to_string(),
            "4" => "anthropic.claude-v2:1".to_string(),
            "5" => {
                print!("Enter custom model ID: ");
                io::stdout().flush()?;
                let mut custom_input = String::new();
                io::stdin().read_line(&mut custom_input)?;
                custom_input.trim().to_string()
            },
            _ => "anthropic.claude-3-sonnet-20240229-v1:0".to_string(), // Default
        });

        println!("Selected model: {}", self.ai.bedrock_model.as_ref().unwrap());
        Ok(())
    }

    /// Prompt user for HuggingFace model selection
    fn prompt_for_huggingface_model(&mut self) -> Result<()> {
        println!("\nAvailable HuggingFace models (local inference):");
        println!("1. microsoft/DialoGPT-small (Fast, good for conversations)");
        println!("2. microsoft/DialoGPT-medium (Balanced speed/quality)");
        println!("3. distilgpt2 (Very fast, basic responses)");
        println!("4. gpt2 (Standard GPT-2 model)");
        println!("5. Custom model (enter model name)");

        print!("Select model (1-5) [default: 1]: ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let choice = input.trim();

        self.ai.huggingface_model = Some(match choice {
            "2" => "microsoft/DialoGPT-medium".to_string(),
            "3" => "distilgpt2".to_string(),
            "4" => "gpt2".to_string(),
            "5" => {
                print!("Enter custom model name: ");
                io::stdout().flush()?;
                let mut custom_input = String::new();
                io::stdin().read_line(&mut custom_input)?;
                custom_input.trim().to_string()
            },
            _ => "microsoft/DialoGPT-small".to_string(), // Default
        });

        println!("Selected model: {}", self.ai.huggingface_model.as_ref().unwrap());
        Ok(())
    }

    /// Prompt user for API keys if not found in environment
    fn prompt_for_api_keys(&mut self) -> Result<()> {
        // Load any existing keys from environment
        self.load_api_keys_from_env()?;

        // Check if primary provider has API key
        if !self.ai.api_keys.contains_key(&self.ai.primary_provider) {
            if self.ai.primary_provider == "bedrock" {
                println!("\nAWS credentials for Bedrock not found.");
                println!("Bedrock uses AWS credentials. You can configure them by:");
                println!("1. Setting AWS_PROFILE environment variable (recommended)");
                println!("2. Setting AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY");
                println!("3. Using AWS CLI: aws configure");
                println!("4. Using AWS credentials file (~/.aws/credentials)");
                
                if self.has_aws_credentials() {
                    println!("AWS credentials detected - Bedrock is ready to use!");
                    self.ai.api_keys.insert("bedrock".to_string(), "aws_profile".to_string());
                } else {
                    println!("No AWS credentials found. Please configure AWS credentials to use Bedrock.");
                }
            } else {
                println!("\nAPI key for {} not found in environment variables.", self.ai.primary_provider);
                println!("You can either:");
                println!("1. Set the environment variable (recommended)");
                println!("2. Enter it now (will be stored in config file)");
                
                let env_var = match self.ai.primary_provider.as_str() {
                    "openai" => "OPENAI_API_KEY",
                    "anthropic" => "ANTHROPIC_API_KEY",
                    "gemini" => "GEMINI_API_KEY",
                    "huggingface" => "HUGGINGFACE_API_KEY",
                    _ => "API_KEY",
                };

                println!("Environment variable: {}", env_var);
                print!("Enter API key (or press Enter to skip): ");
                io::stdout().flush()?;

                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                let api_key = input.trim();

                if !api_key.is_empty() {
                    self.ai.api_keys.insert(self.ai.primary_provider.clone(), api_key.to_string());
                    println!("API key saved to configuration.");
                } else {
                    println!("Skipped API key setup. You can configure it later via environment variables.");
                }
            }
        } else {
            if self.ai.primary_provider == "bedrock" {
                println!("AWS credentials for Bedrock found and ready to use.");
            } else {
                println!("API key for {} found in environment variables.", self.ai.primary_provider);
            }
        }

        Ok(())
    }

    /// Validate configuration
    pub fn validate(&self) -> Result<()> {
        // Validate AI configuration
        if self.ai.primary_provider.is_empty() {
            return Err(anyhow!("Primary AI provider must be specified"));
        }

        // Check if primary provider is supported
        let supported_providers = ["openai", "anthropic", "gemini", "bedrock", "huggingface"];
        if !supported_providers.contains(&self.ai.primary_provider.as_str()) {
            return Err(anyhow!("Unsupported primary provider: {}", self.ai.primary_provider));
        }

        // Validate fallback providers
        for provider in &self.ai.fallback_providers {
            if !supported_providers.contains(&provider.as_str()) {
                return Err(anyhow!("Unsupported fallback provider: {}", provider));
            }
        }

        // Validate timeout
        if self.ai.timeout_seconds == 0 {
            return Err(anyhow!("Timeout must be greater than 0"));
        }

        // Validate storage configuration
        if self.storage.max_entries == 0 {
            return Err(anyhow!("Max entries must be greater than 0"));
        }

        if self.storage.retention_days == 0 {
            return Err(anyhow!("Retention days must be greater than 0"));
        }

        // Validate privacy configuration
        if self.privacy.max_output_size_kb == 0 {
            return Err(anyhow!("Max output size must be greater than 0"));
        }

        // Validate custom filter patterns (basic regex check)
        for pattern in &self.privacy.custom_filter_patterns {
            if let Err(e) = regex::Regex::new(pattern) {
                return Err(anyhow!("Invalid regex pattern '{}': {}", pattern, e));
            }
        }

        // Validate UI configuration
        let valid_spinner_styles = ["dots", "line", "arc", "bar"];
        if !valid_spinner_styles.contains(&self.ui.spinner_style.as_str()) {
            return Err(anyhow!("Invalid spinner style: {}", self.ui.spinner_style));
        }

        // Check for API key availability (warn but don't fail)
        if !self.has_api_key_for_provider(&self.ai.primary_provider) {
            eprintln!("Warning: No API key found for primary provider '{}'", self.ai.primary_provider);
            eprintln!("Set the appropriate environment variable or configure it in the config file");
        }

        Ok(())
    }

    /// Check if API key is available for a provider
    fn has_api_key_for_provider(&self, provider: &str) -> bool {
        // Check in configuration
        if self.ai.api_keys.contains_key(provider) {
            return true;
        }

        // Special handling for providers that don't need API keys
        if provider == "bedrock" {
            return self.has_aws_credentials();
        }
        
        if provider == "huggingface" {
            // Local HuggingFace provider doesn't need an API key
            return true;
        }

        // Check in environment variables for API-based providers
        let env_var = match provider {
            "openai" => "OPENAI_API_KEY",
            "anthropic" => "ANTHROPIC_API_KEY",
            "gemini" => "GEMINI_API_KEY",
            _ => return false,
        };

        env::var(env_var).is_ok()
    }

    /// Get the storage directory path
    pub fn get_storage_path(&self) -> PathBuf {
        self.storage.storage_path.clone().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".shellf")
        })
    }
}