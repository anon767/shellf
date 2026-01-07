pub mod bedrock;
pub mod genai_provider;
pub mod local_hf_provider;

use anyhow::Result;
use futures::Stream;
use std::pin::Pin;

#[derive(Debug, Clone)]
pub struct AIResponse {
    pub content: String,
    pub suggested_tools: Option<Vec<SuggestedTool>>,
}

#[derive(Debug, Clone)]
pub struct SuggestedTool {
    pub command: String,
    pub description: String,
    pub risk_level: RiskLevel,
}

#[derive(Debug, Clone)]
pub enum RiskLevel {
    Safe,
    Moderate,
    High,
}

// Streaming response chunk
#[derive(Debug, Clone)]
pub enum StreamChunk {
    Content(String),
    Tools(Vec<SuggestedTool>),
    Done,
}

pub trait AIProvider {
    async fn analyze(&self, context: &crate::ai_client::ErrorContext) -> Result<AIResponse>;
    
    async fn analyze_with_query(&self, context: &crate::ai_client::ErrorContext, _user_query: &str) -> Result<AIResponse> {
        // Default implementation uses the existing analyze method with user query in context
        self.analyze(context).await
    }
    
    // New streaming method - returns a stream of response chunks
    async fn analyze_with_query_stream(&self, context: &crate::ai_client::ErrorContext, user_query: &str) -> Result<Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>> {
        // Default implementation: convert non-streaming response to stream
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

// Re-export providers for easier access
pub use bedrock::BedrockProvider;
pub use genai_provider::GenAIProvider;
pub use local_hf_provider::LocalHFProvider;