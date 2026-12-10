use crate::{EndpointDescriptor, failure};
use std::num::NonZeroU64;
use swallowtail_core::ModelId;
use swallowtail_protocol_openai_chat::{
    ChatMessage, ChatRequest, CodecLimits, Payload, ProtocolError, SseDecoder, SseRecord,
    decode_payload, encode_request,
};
use swallowtail_runtime::{OperationContent, RuntimeFailure, TokenUsage};
use swallowtail_transport_http::{BodyDecoder, StreamError};

pub(crate) fn encode_chat(
    endpoint: &EndpointDescriptor,
    model: &ModelId,
    content: &OperationContent,
    maximum: NonZeroU64,
) -> Result<Vec<u8>, RuntimeFailure> {
    let mut request = ChatRequest::new(
        model.as_str(),
        vec![ChatMessage::new("user", content.as_str())],
        true,
        true,
    );
    request
        .insert_extension(
            endpoint.output_limit_field(),
            serde_json::json!(maximum.get()),
        )
        .and_then(|()| encode_request(&request, CodecLimits::default()))
        .map_err(|_| {
            failure(
                "swallowtail.openai_compatible.invalid_request",
                "Chat request exceeded the compatible wire bounds",
            )
        })
}

#[derive(Default)]
pub(crate) struct Decoder(SseDecoder);

impl BodyDecoder for Decoder {
    type Item = SseRecord;
    type Error = ProtocolError;

    fn push(&mut self, chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error> {
        self.0.push(chunk)
    }

    fn decode_chunk<'a>(
        &'a mut self,
        chunk: &'a [u8],
    ) -> impl Iterator<Item = Result<Self::Item, Self::Error>> + 'a {
        self.0.decode_chunk(chunk)
    }

    fn finish(self) -> Result<(), Self::Error> {
        self.0.finish()
    }
}

pub(crate) fn stream_failure(error: StreamError<ProtocolError>) -> RuntimeFailure {
    match error {
        StreamError::Status { .. } => failure(
            "swallowtail.openai_compatible.http_status",
            "The endpoint rejected the Chat Completions request",
        ),
        StreamError::Decode(_) => malformed(),
        StreamError::Transport(_) => failure(
            "swallowtail.openai_compatible.transport_failed",
            "The Chat Completions exchange failed",
        ),
    }
}

fn malformed() -> RuntimeFailure {
    failure(
        "swallowtail.openai_compatible.stream_rejected",
        "The endpoint returned an unsupported Chat Completions stream",
    )
}

pub(crate) enum Update {
    Chunk {
        text: Option<String>,
        usage: Option<TokenUsage>,
    },
    Complete,
}

#[derive(Default)]
pub(crate) struct StreamState {
    response_id: Option<String>,
    model_reported: bool,
    finished: bool,
    usage_reported: bool,
}

impl StreamState {
    pub(crate) fn apply(
        &mut self,
        record: SseRecord,
        model: &ModelId,
        endpoint: &EndpointDescriptor,
    ) -> Result<Update, RuntimeFailure> {
        let SseRecord::Data(data) = record else {
            if !self.model_reported {
                return Err(failure(
                    "swallowtail.openai_compatible.model_missing",
                    "The completed stream did not report the selected model",
                ));
            }
            return if self.finished {
                Ok(Update::Complete)
            } else {
                Err(malformed())
            };
        };
        let Payload::Chunk(chunk) =
            decode_payload(&data, CodecLimits::default()).map_err(|_| malformed())?
        else {
            return Err(failure(
                "swallowtail.openai_compatible.provider_error",
                "The endpoint reported a Chat Completions error",
            ));
        };
        if chunk
            .model
            .as_deref()
            .is_some_and(|reported| reported != model.as_str())
        {
            return Err(failure(
                "swallowtail.openai_compatible.model_mismatch",
                "The returned model did not match the caller-selected model",
            ));
        }
        self.model_reported |= chunk.model.is_some();
        if chunk
            .object
            .as_deref()
            .is_some_and(|object| object != "chat.completion.chunk")
            || chunk.unknown_fields.iter().any(|field| {
                !matches!(field.name(), "system_fingerprint" | "service_tier")
                    || !(field.value().is_string() || field.value().is_null())
            })
        {
            return Err(malformed());
        }
        if let Some(id) = chunk.id {
            if self
                .response_id
                .as_ref()
                .is_some_and(|previous| previous != &id)
            {
                return Err(malformed());
            }
            self.response_id = Some(id);
        }

        let text = match chunk.choices.as_slice() {
            [] if chunk.usage.is_some() => None,
            [choice]
                if !self.finished
                    && choice.index == 0
                    && choice
                        .unknown_fields
                        .iter()
                        .all(|field| field.name() == "logprobs" && field.value().is_null()) =>
            {
                if choice
                    .delta
                    .role
                    .as_deref()
                    .is_some_and(|role| role != "assistant")
                    || choice.delta.unknown_fields.iter().any(|field| {
                        !(endpoint.permits_reasoning_metadata()
                            && field.name() == "reasoning_content"
                            && (field.value().is_string() || field.value().is_null()))
                    })
                {
                    return Err(malformed());
                }
                if let Some(reason) = &choice.finish_reason {
                    if !matches!(reason.as_str(), "stop" | "length") {
                        return Err(malformed());
                    }
                    self.finished = true;
                }
                choice.delta.content.clone().filter(|text| !text.is_empty())
            }
            _ => return Err(malformed()),
        };
        let usage = if let Some(usage) = chunk.usage {
            if !self.finished
                || self.usage_reported
                || usage
                    .unknown_fields
                    .iter()
                    .any(|field| !match field.name() {
                        "prompt_tokens_details" | "completion_tokens_details" => {
                            field.value().is_object() || field.value().is_null()
                        }
                        "cached_tokens"
                            if endpoint.output_limit_field() == "max_completion_tokens" =>
                        {
                            field.value().is_u64()
                        }
                        _ => false,
                    })
            {
                return Err(malformed());
            }
            self.usage_reported = true;
            Some(TokenUsage::new(
                usage.prompt_tokens,
                usage.completion_tokens,
            ))
        } else {
            None
        };
        Ok(Update::Chunk { text, usage })
    }
}
