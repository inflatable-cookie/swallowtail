release_internal_patch_packages=(
  swallowtail-acp-client
  swallowtail-core
  swallowtail-host-local
  swallowtail-idioms
  swallowtail-protocol-acp
  swallowtail-protocol-openai-chat
  swallowtail-runtime
  swallowtail-testkit
  swallowtail-transport-acp-remote
  swallowtail-transport-http
)

release_patch_args=()
for release_internal_patch_package in \
  "${release_internal_patch_packages[@]}"
do
  release_patch_args+=(
    --config
    "patch.crates-io.$release_internal_patch_package.path=\"crates/$release_internal_patch_package\""
  )
done

release_stage_1=(
  swallowtail-core
  swallowtail-protocol-acp
  swallowtail-protocol-openai-chat
)

release_stage_2=(
  swallowtail-idioms
)

release_stage_3=(
  swallowtail-runtime
)

release_stage_4=(
  swallowtail-host-local
  swallowtail-testkit
  swallowtail-transport-acp-remote
  swallowtail-transport-http
  swallowtail-acp-client
  swallowtail-adapter-alibaba-model-studio
  swallowtail-adapter-anthropic
  swallowtail-adapter-bedrock
  swallowtail-adapter-claude-agent
  swallowtail-adapter-cline
  swallowtail-adapter-codex
  swallowtail-adapter-command-code
  swallowtail-adapter-copilot-cli
  swallowtail-adapter-cursor
  swallowtail-adapter-deepagents
  swallowtail-adapter-deepseek
  swallowtail-adapter-deepseek-harness
  swallowtail-adapter-gemini
  swallowtail-adapter-goose
  swallowtail-adapter-grok
  swallowtail-adapter-kimi
  swallowtail-adapter-kimi-platform
  swallowtail-adapter-kiro
  swallowtail-adapter-llama-cpp
  swallowtail-adapter-mistral-vibe
  swallowtail-adapter-muse
  swallowtail-adapter-oh-my-pi
  swallowtail-adapter-opencode
  swallowtail-adapter-ollama
  swallowtail-adapter-openai
  swallowtail-adapter-pi
  swallowtail-adapter-qoder
  swallowtail-adapter-qwen
  swallowtail-adapter-xai
  swallowtail-adapter-zcode
)

release_packages=(
  "${release_stage_1[@]}"
  "${release_stage_2[@]}"
  "${release_stage_3[@]}"
  "${release_stage_4[@]}"
)

release_consumer_packages=(
  swallowtail-adapter-codex
  swallowtail-core
  swallowtail-host-local
  swallowtail-runtime
)
