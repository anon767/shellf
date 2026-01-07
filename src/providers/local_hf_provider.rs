use anyhow::{Result, anyhow};
use std::process::{Command, Child, Stdio};
use std::io::{Write, BufRead, BufReader};
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use futures::Stream;
use std::pin::Pin;
use super::{AIProvider, AIResponse, SuggestedTool, RiskLevel, StreamChunk};
use crate::prompt::{PromptBuilder, AIResponseFormat};

pub struct LocalHFProvider {
    model_name: String,
    python_process: Arc<Mutex<Option<Child>>>,
}

impl LocalHFProvider {
    fn get_python_script_path(script_name: &str) -> PathBuf {
        // Try to find the script in the resources directory
        let mut path = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from("."))
            .parent()
            .unwrap_or(&PathBuf::from("."))
            .to_path_buf();
        
        // Look for resources directory relative to binary
        path.push("resources");
        path.push("python");
        path.push(script_name);
        
        if path.exists() {
            return path;
        }
        
        // Fallback: look in current directory (development mode)
        let mut dev_path = PathBuf::from("resources");
        dev_path.push("python");
        dev_path.push(script_name);
        
        if dev_path.exists() {
            return dev_path;
        }
        
        // Last resort: assume it's in PATH or current directory
        PathBuf::from(script_name)
    }
    
    pub async fn new_with_model(preferred_model: &str) -> Result<Self> {
        // Try different models in order of preference (small, fast, good quality)
        let mut models = vec![preferred_model];
        
        // Add fallback models if the preferred one is not in the list
        let fallback_models = vec![
            "distilgpt2",                          // 82M params, fastest, good for text generation
            "gpt2",                                // 124M params, reliable fallback
            "microsoft/DialoGPT-medium",           // 345M params, good for conversation
            "microsoft/DialoGPT-small",            // 117M params, conversational
        ];
        
        for fallback in &fallback_models {
            if !models.contains(fallback) {
                models.push(fallback);
            }
        }
        
        // Check if Python and transformers are available
        Self::check_python_setup()?;
        
        // Try to find an available model
        for model in &models {
            println!("🔍 Checking model: {}", model);
            match Self::is_model_available(model).await {
                Ok(true) => {
                    println!("✅ Using model: {}", model);
                    let provider = Self {
                        model_name: model.to_string(),
                        python_process: Arc::new(Mutex::new(None)),
                    };
                    provider.start_persistent_process().await?;
                    return Ok(provider);
                }
                Ok(false) => {
                    println!("❌ Model {} not available", model);
                    continue;
                }
                Err(e) => {
                    println!("⚠️  Error checking model {}: {}", model, e);
                    continue;
                }
            }
        }
        
        // If no model is available, download the preferred one
        let model_name = preferred_model.to_string();
        Self::download_model(&model_name).await?;
        
        let provider = Self {
            model_name,
            python_process: Arc::new(Mutex::new(None)),
        };
        provider.start_persistent_process().await?;
        Ok(provider)
    }
    
    fn check_python_setup() -> Result<()> {
        // Check if Python 3 is available
        let python_check = Command::new("python3")
            .args(&["-c", "import sys; print(sys.version)"])
            .output();
            
        if python_check.is_err() {
            return Err(anyhow!("Python 3 not found. Please install Python 3."));
        }
        
        // Check if required libraries are available
        let libs_check = Command::new("python3")
            .args(&["-c", "import transformers, torch, psutil; print('OK')"])
            .output();
            
        match libs_check {
            Ok(output) if output.status.success() => Ok(()),
            _ => {
                println!("📦 Installing required libraries...");
                let install_result = Command::new("python3")
                    .args(&["-m", "pip", "install", "transformers", "torch", "psutil", "--user"])
                    .output();
                    
                match install_result {
                    Ok(output) if output.status.success() => {
                        println!("✅ Libraries installed successfully");
                        Ok(())
                    }
                    _ => Err(anyhow!("Failed to install libraries. Please run: pip install transformers torch psutil"))
                }
            }
        }
    }
    
    async fn is_model_available(model_name: &str) -> Result<bool> {
        let script_path = Self::get_python_script_path("check_model_availability.py");
        
        let output = Command::new("python3")
            .arg(&script_path)
            .arg(model_name)
            .output()?;
            
        let result_string = String::from_utf8_lossy(&output.stdout);
        let result = result_string.trim();
        
        if result.starts_with("insufficient_memory") {
            println!("⚠️  {}", result.replace("insufficient_memory: ", ""));
            return Ok(false);
        }
        
        Ok(output.status.success() && result == "available")
    }
    
    async fn start_persistent_process(&self) -> Result<()> {
        let script_path = Self::get_python_script_path("inference_server.py");
        
        let mut child = Command::new("python3")
            .arg(&script_path)
            .arg(&self.model_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        // Wait for model to be ready and capture hardware info
        if let Some(stdout) = child.stdout.as_mut() {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let line = line?;
                if line.starts_with("HARDWARE_INFO:") {
                    println!("🔧 {}", line.replace("HARDWARE_INFO: ", ""));
                } else if line == "MODEL_WARMUP_COMPLETE" {
                    println!("🔥 Model warmed up");
                } else if line == "MODEL_READY" {
                    println!("✅ Model ready with hardware optimizations");
                    break;
                } else if line.starts_with("MODEL_ERROR:") {
                    return Err(anyhow!("Failed to initialize model: {}", line));
                } else if line.starts_with("LOADING_MODEL") {
                    println!("📦 Loading model {}...", self.model_name);
                } else {
                    // Print any other output for debugging
                    println!("🐍 Python: {}", line);
                }
            }
        }

        *self.python_process.lock().unwrap() = Some(child);
        Ok(())
    }
    
    async fn download_model(model_name: &str) -> Result<()> {
        println!("🔄 Downloading HuggingFace model {} (this may take a while)...", model_name);
        
        let script_path = Self::get_python_script_path("download_model.py");
        
        let output = Command::new("python3")
            .arg(&script_path)
            .arg(model_name)
            .output()?;
            
        if output.status.success() {
            println!("✅ Model {} downloaded successfully", model_name);
            Ok(())
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            Err(anyhow!("Failed to download model {}: {}", model_name, error))
        }
    }
    
    async fn run_inference(&self, prompt: &str) -> Result<String> {
        let mut process_guard = self.python_process.lock().unwrap();
        
        if let Some(ref mut child) = *process_guard {
            // Send prompt to persistent process
            if let Some(ref mut stdin) = child.stdin {
                writeln!(stdin, "{}", prompt.replace('\n', " "))?;
                stdin.flush()?;
            }
            
            // Read response
            if let Some(ref mut stdout) = child.stdout {
                let reader = BufReader::new(stdout);
                let mut response = String::new();
                let mut in_response = false;
                
                for line in reader.lines() {
                    let line = line?;
                    if line == "RESPONSE_START" {
                        in_response = true;
                        response.clear();
                    } else if line == "RESPONSE_END" {
                        break;
                    } else if in_response {
                        if !response.is_empty() {
                            response.push('\n');
                        }
                        response.push_str(&line);
                    }
                }
                
                if response.is_empty() {
                    return Ok(r#"{"explanation": "Local model analysis completed", "tools": []}"#.to_string());
                }
                
                return Ok(response);
            }
        }
        
        // Fallback if process is not available
        Err(anyhow!("Python process not available"))
    }
}

impl AIProvider for LocalHFProvider {
    async fn analyze(&self, context: &crate::ai_client::ErrorContext) -> Result<AIResponse> {
        self.analyze_with_query(context, "Analyze this command failure").await
    }

    async fn analyze_with_query(&self, context: &crate::ai_client::ErrorContext, user_query: &str) -> Result<AIResponse> {
        let system_prompt = PromptBuilder::build_system_prompt(context);
        let user_message = PromptBuilder::build_user_message(context, user_query);
        
        let full_prompt = format!("{}\n\nUser: {}\n\nAssistant:", system_prompt, user_message);
        
        let response_text = self.run_inference(&full_prompt).await?;
        
        // Parse the response to extract tools from natural language
        let parsed_response = PromptBuilder::parse_response(&response_text).unwrap_or_else(|_| {
            // If parsing fails, return the content as explanation with no tools
            AIResponseFormat {
                explanation: response_text.clone(),
                tools: None,
            }
        });

        let suggested_tools = parsed_response.tools.map(|tools| {
            tools.into_iter().map(|tool| {
                let risk_level = match tool.risk_level.as_str() {
                    "safe" => RiskLevel::Safe,
                    "moderate" => RiskLevel::Moderate,
                    "high" => RiskLevel::High,
                    _ => RiskLevel::Moderate,
                };
                SuggestedTool {
                    command: tool.command,
                    description: tool.description,
                    risk_level,
                }
            }).collect()
        });

        Ok(AIResponse {
            content: parsed_response.explanation,
            suggested_tools,
        })
    }

    async fn analyze_with_query_stream(&self, context: &crate::ai_client::ErrorContext, user_query: &str) -> Result<Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>> {
        // For local HF models, we'll use the default implementation that converts non-streaming to streaming
        // TODO: Implement actual streaming by modifying the Python inference server
        let response = self.analyze_with_query(context, user_query).await?;
        
        let chunks = vec![
            Ok(StreamChunk::Content(response.content)),
            response.suggested_tools.map(|tools| Ok(StreamChunk::Tools(tools))).unwrap_or(Ok(StreamChunk::Content("".to_string()))),
            Ok(StreamChunk::Done),
        ];
        
        let stream = futures::stream::iter(chunks.into_iter().filter(|chunk| {
            match chunk {
                Ok(StreamChunk::Content(content)) => !content.is_empty(),
                _ => true,
            }
        }));
        
        Ok(Box::pin(stream))
    }
}

impl Drop for LocalHFProvider {
    fn drop(&mut self) {
        // Clean shutdown of persistent process
        if let Ok(mut process_guard) = self.python_process.lock() {
            if let Some(ref mut child) = *process_guard {
                if let Some(ref mut stdin) = child.stdin {
                    let _ = writeln!(stdin, "QUIT");
                    let _ = stdin.flush();
                }
                let _ = child.wait();
            }
        }
    }
}