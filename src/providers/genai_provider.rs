use anyhow::{Result, anyhow};
use genai::{Client, chat::{ChatRequest, ChatMessage}};
use std::env;
use futures::Stream;
use std::pin::Pin;
use super::{AIProvider, AIResponse, SuggestedTool, RiskLevel, StreamChunk};
use crate::prompt::{PromptBuilder, AIResponseFormat};

pub struct GenAIProvider {
    client: Client,
    model: String,
}

impl GenAIProvider {
    pub fn new(provider: &str) -> Result<Self> {
        let model = match provider {
            "openai" => "gpt-4",
            "anthropic" => "claude-3-sonnet-20240229", 
            "gemini" => "gemini-pro",
            _ => return Err(anyhow!("Unsupported provider: {}", provider)),
        };

        // Check API key
        let env_var = match provider {
            "openai" => "OPENAI_API_KEY",
            "anthropic" => "ANTHROPIC_API_KEY",
            "gemini" => "GEMINI_API_KEY", 
            _ => return Err(anyhow!("Unknown provider: {}", provider)),
        };

        if env::var(env_var).is_err() {
            return Err(anyhow!("API key not found for {}. Set {} environment variable", provider, env_var));
        }

        Ok(Self {
            client: Client::default(),
            model: model.to_string(),
        })
    }
}

impl AIProvider for GenAIProvider {
    async fn analyze(&self, context: &crate::ai_client::ErrorContext) -> Result<AIResponse> {
        self.analyze_with_query(context, "Analyze this command failure").await
    }

    async fn analyze_with_query(&self, context: &crate::ai_client::ErrorContext, user_query: &str) -> Result<AIResponse> {
        let system_msg = PromptBuilder::build_system_prompt(context);
        let user_msg = PromptBuilder::build_user_message(context, user_query);

        let chat_req = ChatRequest::new(vec![
            ChatMessage::system(system_msg),
            ChatMessage::user(user_msg),
        ]);

        let response = self.client
            .exec_chat(&self.model, chat_req, None)
            .await
            .map_err(|e| anyhow!("GenAI call failed: {}", e))?;

        let content = response.content_text_as_str().unwrap_or("No response").to_string();

        // Parse the response to extract tools from natural language
        let parsed_response = PromptBuilder::parse_response(&content).unwrap_or_else(|_| {
            // If parsing fails, return the content as explanation with no tools
            AIResponseFormat {
                explanation: content.clone(),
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
        // For now, use the default implementation that converts non-streaming to streaming
        // TODO: Implement actual streaming when genai crate supports it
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