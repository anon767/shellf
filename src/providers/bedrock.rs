use anyhow::{Result, anyhow};
use aws_sdk_bedrockruntime::{Client as BedrockClient, primitives::Blob};
use serde_json::{json, Value};
use futures::Stream;
use std::pin::Pin;
use super::{AIProvider, AIResponse, SuggestedTool, RiskLevel, StreamChunk};
use crate::prompt::{PromptBuilder, AIResponseFormat};

pub struct BedrockProvider {
    client: BedrockClient,
    model_id: String,
    max_tokens: u32,
    temperature: f32,
}

impl BedrockProvider {
    pub async fn new_with_model(model_id: &str) -> Result<Self> {
        let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .load()
            .await;
        
        Ok(Self {
            client: BedrockClient::new(&config),
            model_id: model_id.to_string(),
            max_tokens: 4096,
            temperature: 0.7,
        })
    }
}

impl AIProvider for BedrockProvider {
    async fn analyze(&self, context: &crate::ai_client::ErrorContext) -> Result<AIResponse> {
        self.analyze_with_query(context, "Analyze this command failure").await
    }

    async fn analyze_with_query(&self, context: &crate::ai_client::ErrorContext, user_query: &str) -> Result<AIResponse> {
        let system_prompt = PromptBuilder::build_system_prompt(context);
        let user_message = PromptBuilder::build_user_message(context, user_query);

        let request_body = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": self.max_tokens,
            "temperature": self.temperature,
            "system": system_prompt,
            "messages": [{"role": "user", "content": user_message}]
        });

        let body = Blob::new(request_body.to_string().as_bytes());
        
        let response = self.client
            .invoke_model()
            .model_id(&self.model_id)
            .content_type("application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| anyhow!("Bedrock API call failed: {}", e))?;

        let response_body = response.body().as_ref();
        let response_json: Value = serde_json::from_slice(response_body)
            .map_err(|e| anyhow!("Failed to parse Bedrock response: {}", e))?;

        let content = response_json["content"][0]["text"]
            .as_str()
            .ok_or_else(|| anyhow!("Invalid response format from Bedrock"))?
            .to_string();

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
        let system_prompt = PromptBuilder::build_system_prompt(context);
        let user_message = PromptBuilder::build_user_message(context, user_query);

        let request_body = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": self.max_tokens,
            "temperature": self.temperature,
            "system": system_prompt,
            "messages": [{"role": "user", "content": user_message}]
        });

        let body = Blob::new(request_body.to_string().as_bytes());
        
        let response = self.client
            .invoke_model_with_response_stream()
            .model_id(&self.model_id)
            .content_type("application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| anyhow!("Bedrock streaming API call failed: {}", e))?;

        let mut stream = response.body;
        let mut accumulated_content = String::new();
        
        // Create a stream that processes AWS events
        let stream = async_stream::stream! {
            loop {
                match stream.recv().await {
                    Ok(Some(event)) => {
                        // Handle the streaming event - check for payload data
                        match event {
                            aws_sdk_bedrockruntime::types::ResponseStream::Chunk(chunk) => {
                                if let Some(chunk_data) = chunk.bytes() {
                                    if let Ok(chunk_str) = std::str::from_utf8(chunk_data.as_ref()) {
                                        if let Ok(chunk_json) = serde_json::from_str::<Value>(chunk_str) {
                                            if let Some(delta) = chunk_json.get("delta") {
                                                if let Some(text) = delta.get("text").and_then(|t| t.as_str()) {
                                                    accumulated_content.push_str(text);
                                                    yield Ok(StreamChunk::Content(text.to_string()));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {
                                // Handle other event types if needed
                            }
                        }
                    }
                    Ok(None) => {
                        // End of stream
                        break;
                    }
                    Err(e) => {
                        yield Err(anyhow!("Stream error: {}", e));
                        return;
                    }
                }
            }
            
            // At the end of the stream, parse the accumulated content for tools
            let parsed_response = PromptBuilder::parse_response(&accumulated_content).unwrap_or_else(|_| {
                AIResponseFormat {
                    explanation: accumulated_content.clone(),
                    tools: None,
                }
            });

            if let Some(tools) = parsed_response.tools {
                let suggested_tools: Vec<SuggestedTool> = tools.into_iter().map(|tool| {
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
                }).collect();
                
                yield Ok(StreamChunk::Tools(suggested_tools));
            }
            
            yield Ok(StreamChunk::Done);
        };

        Ok(Box::pin(stream))
    }
}